//! A name that isn't there is an error wherever it is written, also in what nothing uses. Each
//! name of a program is replaced by one that doesn't exist, if it isn't the place that makes it.
//!
//! `NOZOMI_FUZZ_SEED=7` takes other programs, `NOZOMI_FUZZ_RUNS` more names, and
//! `NOZOMI_NAMES_IN` takes the programs from other folders, such as `tests/native`.

mod common;

use common::Rng;
use nozomi_compiler::build::{check, BuildError};
use nozomi_syntax::lexer::{hole_end, lex, TokenKind};
use nozomi_syntax::parser::parse_file;
use std::ops::Range;
use std::path::Path;

/// Has every construct of the language once, and uses nothing of it.
const UNUSED: &str = include_str!("unknown_names.nz");

const SHOW: &str = "trait Show\n  val show : &self -> String\n\n";
const PAIR: &str = "struct Pair<A, B>\n  a: A\n  b: B\n\nstruct Cup deriving Debug\n  size: f64\n\n";

/// The names of a program, and those in the holes of its texts.
fn names(source: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();

    for token in lex(source).tokens {
        let (start, text) = (token.range.start, &source[token.range.clone()]);

        if token.kind == TokenKind::Ident && !matches!(text, "_" | "self" | "main") {
            found.push(token.range.clone());
        }

        if token.kind != TokenKind::Literal || !text.starts_with('"') {
            continue;
        }

        let mut at = 0;

        while let Some(hole) = text[at..].find("#{").map(|hole| at + hole) {
            let is_hole = !text[..hole].ends_with('\\');
            let inside = hole + 2;
            at = if is_hole { hole_end(text.as_bytes(), inside) } else { inside };

            if is_hole && at > inside && text.is_char_boundary(at) {
                let within = names(&text[inside..at]).into_iter();
                found.extend(within.map(|r| r.start + start + inside..r.end + start + inside));
            }
        }
    }

    found
}

/// Does the program make `name` somewhere, as a `let`, a parameter or a field does?
fn is_made(source: &str, name: &str) -> bool {
    let shown = format!("{:?}", parse_file(source).0.items);
    let name = format!("\"{name}\"");
    let has = |before: &str, after: &str| shown.contains(&format!("{before}{name}{after}"));

    // `Cup { size: 1 }` uses the field `size`, and `size: u32` makes it.
    if has("(", ", Pat {") || has("(", ", Expr {") {
        return false;
    }

    let makers = [
        "Bind { name: ",
        "StructDef { name: ",
        "EnumDef { name: ",
        "VariantDef { name: ",
        "TraitDef { name: ",
        "TypeItem { name: ",
        "Const { name: ",
        "Bound { param: ",
        "ValParam { label: Some(",
        "Rest(Some(",
        "Rest { name: Some(",
    ];
    let within = |start: &str, end: &str| {
        let parts = shown.split(start).skip(1);
        parts.filter_map(|rest| rest.split(end).next()).any(|part| part.contains(&name))
    };

    makers.iter().any(|before| has(before, ""))
        || name.starts_with(|c: char| c == '"') && name[1..].starts_with(char::is_lowercase) && has("(", ", ")
        || within("FnDef { ", ", generics")
        || within("ValDef { ", ", bounds")
        || within("ExternDef { ", ", items")
        || within("generics: [", "]")
}

fn is_right(source: &str) -> bool {
    check("names.nz", source).is_ok()
}

/// What is still a right program with a name that isn't there in the place of `name`.
fn lost(source: &str, name: &Range<usize>) -> Option<String> {
    let is_type = source[name.clone()].starts_with(char::is_uppercase);
    let other = if is_type { "Nowhere" } else { "nowhere" };
    let changed = format!("{}{other}{}", &source[..name.start], &source[name.end..]);

    if is_made(&changed, other) || !is_right(&changed) {
        return None;
    }

    let start = source[..name.start].rfind('\n').map_or(0, |at| at + 1);
    Some(format!("`{}` in `{}`", &source[name.clone()], source[start..].lines().next()?.trim()))
}

#[test]
fn a_name_that_nothing_has_is_an_error() {
    assert!(is_right(UNUSED));
    let found: Vec<_> = names(UNUSED).iter().filter_map(|name| lost(UNUSED, name)).collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_random_name_that_nothing_has_is_an_error() {
    let folders = std::env::var("NOZOMI_NAMES_IN").unwrap_or("tests/programs".into());
    let folders: Vec<&str> = folders.split(' ').collect();
    let mut rng = Rng::from_seed(common::setting("NOZOMI_FUZZ_SEED").unwrap_or(1));
    let all = common::layout::programs(&folders);
    let mut left = common::setting("NOZOMI_FUZZ_RUNS").unwrap_or(120);
    let mut found = Vec::new();

    while left > 0 {
        let path: &Path = rng.pick(&all);
        let source = std::fs::read_to_string(path).unwrap();

        // A program with a crate takes long, and one with a comment about an error wants that one.
        if source.contains("Rust") || source.contains("expect") || source.len() > 7000 || !is_right(&source) {
            continue;
        }

        let names = names(&source);

        for _ in 0..names.len().min(10) {
            left = left.saturating_sub(1);
            found.extend(lost(&source, rng.pick(&names)).map(|name| format!("{}: {name}", path.display())));
        }
    }

    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The message of the only error in `lines`, and the text that it marks.
fn said(lines: &str) -> (String, String) {
    let source = format!("{lines}\n\nlet main () = print \"a\"\n");

    match check("names.nz", &source) {
        Ok(_) => (String::new(), "no error".into()),
        Err(BuildError::Program(errors, _)) => {
            let all: Vec<&str> = errors.iter().map(|e| e.message.as_str()).collect();
            (all.join(" and "), source[errors[0].span.clone()].into())
        }
        Err(_) => panic!("{source}"),
    }
}

fn say(cases: &[(&str, &str, &str)]) {
    for (lines, message, place) in cases {
        let lines = lines.replace("PAIR", PAIR).replace("SHOW", SHOW);
        assert_eq!(said(&lines), (message.to_string(), place.to_string()), "{lines}");
    }
}

fn are_right(all: &[&str]) {
    for lines in all {
        let lines = lines.replace("PAIR", PAIR).replace("SHOW", SHOW);
        assert_eq!(said(&lines).0, "", "{lines}");
    }
}

#[test]
fn a_type_in_a_line_that_nothing_uses() {
    say(&[
        ("type Cups = Vector<Nope>", "there is no type `Nope`", "Nope"),
        ("type Cups<T> = Map<T, Nope>", "there is no type `Nope`", "Nope"),
        ("trait Store\n  val find : Nope -> &Self -> u32", "there is no type `Nope`", "Nope"),
        ("trait Store\n  val find : &self -> Self.Nope", "`Self` has no type `Nope`", "Self.Nope"),
        ("trait Store\n  type Value: Nope", "no trait named `Nope`", "type Value: Nope"),
        ("SHOWimpl Show for Nope\n  let show &self = \"a\"", "there is no type `Nope`", "Nope"),
        ("impl Display for Nope\n  let fmt &self = \"a\"", "there is no type `Nope`", "Nope"),
        (
            "SHOWimpl<T: Clone> Show for T\n  let show &self = \"v\"",
            "an `impl` is for one type, and `T` can be any",
            "impl<T: Clone> Show for T\n  let show &self = \"v\"",
        ),
    ]);
    are_right(&[
        "SHOWimpl Show for Vector\n  let show &self = \"v\"\n\nimpl Show for Map\n  let show &self = \"m\"",
        "SHOWimpl Show for Result<A, B>\n  let show &self = \"v\"\n\nimpl Show for u32\n  let show &self = \"v\"",
        "type Step<T> = T -> Result<T, String>\n\ntrait Store\n  type Key: Eq\n  val find : &self -> Self.Key -> Self.Key?",
    ]);
}

#[test]
fn a_trait_has_nothing_in_it() {
    say(&[
        ("SHOWlet f<S: Show.Nope> (s: &S) : u32 = 1", "no trait named `Show.Nope`", "Show.Nope"),
        (
            "SHOWtrait Store: Show.Nope\n  val f : &self -> u32",
            "no trait named `Show.Nope`",
            "trait Store: Show.Nope\n  val f : &self -> u32",
        ),
    ]);
}

#[test]
fn the_length_of_a_list() {
    let wrong = "this can't be the length of a list";
    say(&[
        ("let f (x: [u32; nope]) : u32 = 1", "`nope` is not defined", "nope"),
        ("struct Cup\n  sizes: [u32; nope]", "`nope` is not defined", "nope"),
        ("type Sizes = [u32; nope]", "`nope` is not defined", "nope"),
        ("let f (x: [u32; \"a\"]) : u32 = 1", wrong, "\"a\""),
        ("let f (x: [u32; -1]) : u32 = 1", wrong, "-1"),
        ("let size () : u32 = 3\n\nlet f (x: [u32; size]) : u32 = 1", wrong, "size"),
        ("const NAME: String = \"a\"\n\nlet f (x: [u32; NAME]) : u32 = 1", wrong, "NAME"),
        ("let f (n: u32) =\n  let xs: [u32; n] = [1, 2]\n  print xs.len", wrong, "n"),
        ("const SIGNS: [&String; 3] = [\"a\", \"b\"]", "this list has 2 values, and not 3", "[\"a\", \"b\"]"),
        ("const N: u32 = 3\n\nconst NS: [u32; N] = [1]", "this list has one value, and not 3", "[1]"),
        ("const GRID: [[u32; 2]; 2] = [[1, 2], [3]]", "this list has one value, and not 2", "[3]"),
        ("val SIGNS : [u32; 3]\nconst SIGNS = [1, 2]", "this list has 2 values, and not 3", "[1, 2]"),
        ("let f () =\n  const NS: [u32; 1] = [1, 2]\n  print NS.len", "this list has 2 values, and not 1", "[1, 2]"),
    ]);
    are_right(&[
        "const SIGNS: [&String; N] = [\"a\", \"b\"]\n\nconst N: u32 = 2\n\nstruct Row\n  xs: [[u32; 2]; N]",
        "let f (x: [u32; 2]) : u32 =\n  const M: usize = 2\n  let xs: [u32; M] = [1, 2]\n  xs[0]",
        "const NONE: [u32; 0] = []\n\nconst MADE: [u32; 3] = [1, 2, 3].clone",
    ]);
}

#[test]
fn how_many_types_a_type_takes() {
    say(&[
        ("type Z = String<u32>", "`String` takes no type, but has 1", "String"),
        ("let f (x: u32<u8>) : u32 = 1", "`u32` takes no type, but has 1", "u32"),
        ("let f (x: Vector<u32, u8>) : u32 = 1", "`Vector` takes one type, but has 2", "Vector"),
        ("let f<T> (x: T<u32>) : u32 = 1", "`T` takes no type, but has 1", "T"),
        ("PAIRlet f (x: Cup<u32>) : u32 = 1", "`Cup` takes no type, but has 1", "Cup"),
        ("PAIRlet f (x: Pair<u8, u8, u8>) : u32 = 1", "`Pair` takes 2 types, but has 3", "Pair"),
        ("PAIRimpl Cup<u32>\n  let show &self : u32 = 1", "`Cup` takes no type, but has 1", "Cup"),
        ("trait Twin\n  val twin : &self -> Self<u32>", "`Self` takes no type, but has 1", "Self"),
        ("PAIRstruct Row\n  both: Pair<u32>", "`Pair` takes 2 types, but has 1", "Pair"),
        ("PAIRenum Row\n  | Both (Vector<Pair>)", "`Pair` takes 2 types, but has 0", "Pair"),
    ]);
    are_right(&[
        "let f (a: &Atomic<u32>) (b: Range<u32>) (c: *const u32) (d: async u32) : u32 = 1",
        "PAIRlet f (x: Pair) (y: Pair<u32>) : u32 = y.a\n\nconst BOTH: Pair = Pair { a: 1u32, b: 2u8 }\n\ntype Both = Pair",
    ]);
}

#[test]
fn what_a_map_and_an_atomic_can_hold() {
    let key = "a `f64` can't be the key of a Map, which needs `Eq` and `Hash`";
    let held = "an `Atomic` can't hold a `String`";
    say(&[
        ("struct Row\n  by: Map<f64, u32>", key, "Map"),
        ("type By = Map<f64, u32>", key, "Map"),
        ("let f (by: &Map<f64, u32>) : u32 = 1", key, "Map"),
        ("let f (by: &Map<f64, u32>) : bool = by.contains_key 1.5", key, "Map"),
        ("struct Row\n  a: Atomic<String>", held, "Atomic"),
        ("let f () =\n  let a: Atomic<String> = Atomic.new \"a\"\n  print 1u32", held, "Atomic"),
    ]);
    are_right(&["struct Row<K>\n  by: Map<K, u32>", "let f<K> (by: &Map<K, u32>) : u32 = 1"]);
}
