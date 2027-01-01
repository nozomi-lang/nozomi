//! `nozomi fmt` on real programs: it must accept everything the compiler
//! does, settle after one run, and never change what a program does.

use std::path::{Path, PathBuf};

use nozomi_compiler::ast::{FnDef, Stmt};
use nozomi_compiler::check::builtin_members;
use nozomi_compiler::lanes;
use nozomi_syntax::format::{format, WITH_ARGUMENT};
use nozomi_syntax::parser::parse_file;
use std::collections::BTreeSet;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files_in(dir: &str, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(root().join(dir)).unwrap() {
        let path = entry.unwrap().path();

        if path.extension().is_some_and(|e| e == "nz" || e == "nzi") {
            out.push(path);
        }
    }
}

fn sources() -> Vec<(String, String)> {
    let mut paths = Vec::new();

    for dir in [
        "std",
        "std/core",
        "tests/programs",
        "tests/native",
        "examples",
        "tests/type-errors",
        "tests/ownership-errors",
        "tests/build-errors",
        "tests/modules/shop",
        "tests/modules/shop/order",
        "tests/modules/bank",
    ] {
        files_in(dir, &mut paths);
    }

    paths.sort();
    paths
        .into_iter()
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
        .collect()
}

/// `(= (* n) 1)` as `(= n 1)`.
fn without_deref(tree: &str) -> String {
    let mut out = String::new();
    let mut rest = tree;

    while let Some(at) = rest.find("= (* ") {
        let (before, after) = rest.split_at(at + 2);
        out.push_str(before);
        let end = after.find(')').unwrap();
        let target = &after[3..end];

        if target.contains(' ') {
            out.push_str(&after[..3]); // `(* d d)`: a product
            rest = &after[3..];
        } else {
            out.push_str(target);
            rest = &after[end + 1..];
        }
    }

    out + rest
}

fn report(failures: Vec<String>) {
    assert!(failures.is_empty(), "{} failed:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn the_formatter_parses_what_the_compiler_does() {
    let mut failures = Vec::new();

    for (name, source) in sources() {
        if !nozomi_syntax::parser::parse_file(&source).1.is_empty() {
            continue;
        }

        for e in nozomi_syntax::parse(&source).errors {
            let line = source[..e.range.start].matches('\n').count();
            failures.push(format!("{name}:{}: {}: {}", line + 1, e.message, source.lines().nth(line).unwrap_or("")));
        }
    }

    report(failures);
}

#[test]
fn formatting_twice_changes_nothing_more() {
    let mut failures = Vec::new();

    for (name, source) in sources() {
        let once = format(&source);
        let twice = format(&once);

        if once != twice {
            let (a, b) = once.lines().zip(twice.lines()).find(|(a, b)| a != b).unwrap_or(("", ""));
            failures.push(format!("{name}:\n  once:  {a}\n  twice: {b}"));
        }
    }

    report(failures);
}

/// They have closures that `nozomi fmt` writes in another way. That those do the
/// same is checked by running them, in `programs.rs`.
const OTHER: [&str; 2] = ["odd_spellings.nz", "operators-as-values.nz"];

/// Formatted programs are checked and compared as the compiler reads them.
/// Only `*n = 1`, which becomes `n = 1`, may differ, and not in `OTHER`.
#[test]
fn formatting_keeps_the_meaning() {
    let mut failures = Vec::new();

    for (name, source) in sources() {
        let (before, errors) = nozomi_syntax::parser::parse_file(&source);

        if !errors.is_empty() || OTHER.contains(&name.as_str()) {
            continue;
        }

        let formatted = format(&source);
        let (after, errors) = nozomi_syntax::parser::parse_file(&formatted);

        if let Some(e) = errors.first() {
            let line = formatted[..e.range.start].lines().count();
            failures.push(format!(
                "{name}: doesn't parse any more: {}: {}",
                e.message,
                formatted.lines().nth(line.saturating_sub(1)).unwrap_or("")
            ));
            continue;
        }

        let (before, after) = (
            without_deref(&nozomi_compiler::print::file(&before)),
            without_deref(&nozomi_compiler::print::file(&after)),
        );

        if before != after {
            let (a, b) = before.lines().zip(after.lines()).find(|(a, b)| a != b).unwrap_or(("", ""));
            failures.push(format!("{name}: means something else:\n  before: {a}\n  after:  {b}"));
        }
    }

    report(failures);
}

/// The library is an example of how Nozomi looks.
#[test]
fn the_library_is_formatted() {
    let mut paths = Vec::new();
    files_in("std", &mut paths);
    files_in("std/core", &mut paths);
    let failures = paths
        .iter()
        .filter(|p| {
            let source = std::fs::read_to_string(p).unwrap();
            format(&source) != source
        })
        .map(|p| format!("{} (run `nozomi fmt`)", p.display()))
        .collect();
    report(failures);
}

#[test]
fn next_distinct_and_continue_are_formatted() {
    let source = "type Id=distinct u32\nlet next (distinct:u32)=distinct\nlet main () =\n  for next in 0..3\n    continue if next==1\n    if next == 2 then continue\n    let Some distinct = Some next else continue\n";
    let formatted = "type Id = distinct u32\nlet next (distinct: u32) = distinct\nlet main () =\n  for next in 0..3\n    continue if next == 1\n    if next == 2 then continue\n    let Some distinct = Some next else continue\n";
    assert_eq!(format(source), formatted);
    // The old spelling is left for `nozomi fix`.
    let old = "let main () =\n  for n in 0..3\n    next if n == 1\n    next\n";
    assert_eq!(format(old), old);
}

/// Does a function with this signature need an argument, beside its `self`?
fn needs_argument(sig: &str) -> bool {
    let mut depth = 0;
    let mut params = vec![String::new()];

    for c in sig.replace("->", "→").chars() {
        depth += ['(', '<'].contains(&c) as i32 - [')', '>'].contains(&c) as i32;

        if c == '→' && depth == 0 {
            params.push(String::new());
        } else {
            params.last_mut().unwrap().push(c);
        }
    }

    params.pop();
    params.iter().any(|p| !["()", "self", "&self", "&mut self"].contains(&p.trim()) && !p.contains(" = "))
}

/// `text.split()` is an error, and without its `()` it would be a function that nothing calls.
#[test]
fn what_needs_an_argument_keeps_its_parens() {
    // The names with an argument, and those without one.
    let (mut with, mut without) = (BTreeSet::new(), BTreeSet::new());
    let mut add = |name: &str, needs: bool| if needs { &mut with } else { &mut without }.insert(name.to_string());
    let types = ["String", "Vector", "Map", "Option", "Result", "u32", "i32", "f64", "char", "f32x4"];

    for of in types.into_iter().chain(["Atomic", "Tasks", "Task", "Io", "Ptr"]) {
        for (name, sig) in builtin_members(of, true) {
            add(name, needs_argument(sig));
        }

        for (name, sig) in builtin_members(of, false) {
            add(name, sig.split_once(" -> ").is_some_and(|(_, rest)| needs_argument(rest)));
        }
    }

    for name in ["store", "equal", "less", "greater", "mul_add"] {
        add(name, needs_argument(lanes::method("f32x4", name).unwrap().split_once(" -> ").unwrap().1));
    }

    let mut files = Vec::new();
    files_in("std", &mut files);

    for path in files {
        match std::fs::read_to_string(path.with_extension("nzi")) {
            Ok(interface) => {
                for line in interface.lines().filter_map(|line| line.trim_start().strip_prefix("val ")) {
                    let (name, sig) = line.split_once(" : ").unwrap();
                    add(name.split('<').next().unwrap(), needs_argument(sig));
                }
            }
            Err(_) => each_function(&parse_file(&std::fs::read_to_string(path).unwrap()).0.items, &mut |f| {
                add(f.name.rsplit('.').next().unwrap(), f.params.iter().any(|p| p.default.is_none()));
            }),
        }
    }

    let listed: Vec<&str> = WITH_ARGUMENT.split_whitespace().collect();
    let wrong: Vec<_> = listed.iter().filter(|name| !with.contains(name.rsplit('.').next().unwrap())).collect();
    assert!(wrong.is_empty(), "nothing with this name needs an argument: {wrong:?}");
    let missing: Vec<_> = with.difference(&without).filter(|name| !listed.contains(&name.as_str())).collect();
    assert!(missing.is_empty(), "`WITH_ARGUMENT` doesn't have them: {missing:?}");

    assert_eq!(format("let n = names.get()\n"), "let n = names.get ()\n");
    assert_eq!(format("let n = Json.parse()\n"), "let n = Json.parse ()\n");
    assert_eq!(format("let n = names.len()\n"), "let n = names.len\n");
    assert_eq!(format("let n = text.parse()\n"), "let n = text.parse\n");
}

fn each_function(items: &[Stmt], f: &mut impl FnMut(&FnDef)) {
    for item in items {
        match item {
            Stmt::Fns { fns, .. } => fns.iter().for_each(&mut *f),
            Stmt::Impl(imp) => each_function(&imp.items, f),
            _ => {}
        }
    }
}
