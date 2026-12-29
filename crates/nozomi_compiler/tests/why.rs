//! `nozomi why` says which checks a program keeps. That has to be what the build writes, so this
//! compares it with the Rust that the same program becomes.

use nozomi_compiler::build::BuildError;
use nozomi_compiler::rust::print;
use nozomi_compiler::why::{checks, Why};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn of_text(path: &str, text: &str) -> Why {
    checks(path, text).unwrap_or_else(|e| match e {
        BuildError::Program(errors, _) => panic!("{path}: {:?}", errors.iter().map(|e| &e.message).collect::<Vec<_>>()),
        BuildError::Tool(m) | BuildError::Elsewhere(m) => panic!("{path}: {m}"),
    })
}

/// The functions that look for something wrong, and the sign that `why` has for each.
const CHECKS: &[(&str, &str)] = &[
    ("nz::at(", "[]"),
    ("nz::at_mut(", "[]"),
    ("nz::rust_at_mut(", "[]"),
    ("nz::Num::add(", "+"),
    ("nz::Num::sub(", "-"),
    ("nz::Num::mul(", "*"),
    ("nz::Num::div(", "/"),
    ("nz::Num::rem(", "%"),
    ("nz::Num::neg(", "neg"),
    ("nz::Length::add(", "+"),
    ("nz::Length::sub(", "-"),
    ("nz::Length::mul(", "*"),
    ("nz::Length::times(", "*"),
    ("nz::Length::div(", "/"),
    ("nz::Int::shl(", "<<"),
    ("nz::Int::wrap_shl(", "<<%"),
    ("nz::Int::shr(", ">>"),
    ("nz::WholeLanes::shl(", "<<"),
    ("nz::WholeLanes::wrap_shl(", "<<%"),
    ("nz::WholeLanes::shr(", ">>"),
    ("nz::add_all(", "sum"),
    ("nz::items_sum(", "sum"),
    ("nz::items_product(", "product"),
    ("nz::int_pow(", "pow"),
    ("nz::int_abs(", "abs"),
    ("nz::vector_part(", "[..]"),
    ("nz::vector_part_from(", "[..]"),
    ("nz::string_part(", "[..]"),
    ("nz::vector_slice(", "[..]"),
    ("nz::vector_slice_from(", "[..]"),
    ("nz::vector_cut(", "[..]"),
    ("nz::vector_cut_from(", "[..]"),
    ("nz::part(", "[..]"),
    ("nz::part_mut(", "[..]"),
    ("nz::vector_swap(", "swap"),
    ("nz::part_swap(", "swap"),
    ("nz::vector_insert(", "insert"),
    ("nz::vector_remove(", "remove"),
    ("nz::vector_split_off(", "split_off"),
    ("nz::lanes_load(", "lanes"),
    ("nz::lanes_store(", "lanes"),
    ("nz::lanes_at(", "lanes"),
    ("nz::lanes_sum(", "sum"),
    ("nz::lanes_abs(", "abs"),
];

/// The arguments of the call that starts here, and `None` for a function that isn't called.
fn arguments(rust: &str) -> Vec<&str> {
    let (mut depth, mut start, mut found) = (0, 0, Vec::new());
    let mut chars = rust.char_indices();

    while let Some((at, c)) = chars.next() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' if depth == 0 => {
                found.push(rust[start..at].trim());
                break;
            }
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                found.push(rust[start..at].trim());
                start = at + 1;
            }
            '"' => while !matches!(chars.next(), Some((_, '"')) | None) {},
            _ => {}
        }
    }

    found.retain(|x| !x.is_empty());
    found
}

/// `nz::lanes_load(` for `nz::lanes_load::<u8, 16>(`
fn without_types(rust: &str) -> String {
    let mut parts = rust.split("::<");
    let first = parts.next().unwrap_or_default().to_string();
    parts.fold(first, |all, part| match part.split_once(">(") {
        Some((types, rest)) if !types.contains(['(', ';']) => all + "(" + rest,
        _ => all + "::<" + part,
    })
}

/// The checks in the Rust of a program: the sign and the place of each.
fn written(rust: &str, file: &str) -> BTreeSet<(String, String)> {
    let rust = &without_types(rust);
    let mut found = BTreeSet::new();

    for (call, sign) in CHECKS {
        for (at, _) in rust.match_indices(call) {
            let given = arguments(&rust[at + call.len()..]);
            let Some(place) = given.last().and_then(|x| x.strip_prefix('"')?.strip_suffix('"')) else { continue };
            // `4_usize`, which has a name in `place /= 4`
            let number = |x: &str| {
                let named = rust[..at].rsplit_once(&format!("let {x} = "));
                named.map_or(x, |(_, value)| value).split('_').next()?.parse::<u64>().ok()
            };

            // By a plain number, there is nothing left of the check.
            let is_checked = match *sign {
                "/" | "%" => number(given[1]).is_none_or(|n| n == 0),
                ">>" | "<<%" => number(given[1]).is_none(),
                _ => true,
            };

            if place.starts_with(file) && is_checked {
                found.insert((sign.to_string(), place.to_string()));
            }
        }
    }

    found
}

fn listed(why: &Why) -> BTreeSet<(String, String)> {
    let checks = why.functions.iter().flat_map(|f| &f.found);
    checks.map(|c| (c.sign.to_string(), why.sources.place(&c.at))).collect()
}

fn programs() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let all = ["tests/programs", "benches"].iter().flat_map(|folder| std::fs::read_dir(root.join(folder)).unwrap());
    let mut all: Vec<PathBuf> =
        all.map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "nz")).collect();
    all.sort();
    all
}

/// What `why` and the Rust of this program disagree about, and how many checks it has.
fn compare(path: &Path) -> (Vec<String>, usize) {
    let text = std::fs::read_to_string(path).unwrap();

    if text.contains("use Rust.") {
        return (Vec::new(), 0);
    }

    let name = path.to_str().unwrap();
    let why = of_text(name, &text);
    let rust = print(&why.program, &why.sources, &Default::default()).source;
    let (listed, written) = (listed(&why), written(&rust, name));
    // The Rust doesn't say which numbers are whole ones, and only those have checks.
    let has_floats = ["f64", "f32", "Float", ".0", ".5"].iter().any(|float| text.contains(float));
    let missing = written.difference(&listed).filter(|_| !has_floats);
    let mut wrong: Vec<String> = missing.map(|c| format!("written, but not listed: {c:?}")).collect();
    wrong.extend(listed.difference(&written).map(|c| format!("listed, but not written: {c:?}")));
    (wrong, listed.len())
}

#[test]
fn it_lists_the_checks_that_the_build_writes() {
    let all = programs();
    let parts = all.chunks(all.len().div_ceil(4));
    let found: Vec<(Vec<String>, usize)> = std::thread::scope(|threads| {
        let parts: Vec<_> =
            parts.map(|part| threads.spawn(|| part.iter().map(|p| compare(p)).collect::<Vec<_>>())).collect();
        parts.into_iter().flat_map(|part| part.join().expect("a thread that compares")).collect()
    });
    let wrong: Vec<&String> = found.iter().flat_map(|f| &f.0).collect();
    let checks: usize = found.iter().map(|f| f.1).sum();
    assert!(all.len() > 100 && checks > 500, "{} programs with {checks} checks", all.len());
    assert!(wrong.is_empty(), "{} of {checks}: {wrong:#?}", wrong.len());
}

/// The reasons for the checks with this sign in `main`.
fn reasons(source: &str, sign: &str) -> Vec<String> {
    let why = of_text("reasons.nz", source);
    let main = why.functions.into_iter().find(|f| f.name == "main").expect("a `main`");
    main.found.into_iter().filter(|c| c.sign == sign).map(|c| c.why).collect()
}

/// Programs with one check, and the test that `why` says would remove it.
const REMOVED: &[(&str, &str, &str)] = &[
    ("-", "n >= 3", "let main (n: u32) =\n  TEST\n  print (n - 3)\n"),
    ("-", "n <= 10", "let main (n: u32) =\n  TEST\n  print (10 - n)\n"),
    ("-", "n > -1_000_000", "let main (n: i32) =\n  TEST\n  print (n - 3)\n"),
    ("+", "n < 1_000_000", "let main (n: usize) =\n  TEST\n  print (n + 1)\n"),
    ("+", "n < 100", "let main (n: u8) =\n  TEST\n  print (n + 1)\n"),
    ("*", "n < 1_000_000", "let main (n: u32) =\n  TEST\n  print (n * 1000)\n"),
    (
        "-",
        "left >= 1",
        "let main (n: u32) =\n  let mut left = n\n  while left != 7\n    TEST\n    left -= 1\n  print left\n",
    ),
    ("[]", "i < xs.len", "let main (i: usize) =\n  let xs: Vector<u32> = [2, 3, 5]\n  TEST\n  print xs[i]\n"),
    ("[]", "i + 1 < xs.len", "let main (i: usize) =\n  let xs: Vector<u32> = [2, 3, 5]\n  TEST\n  print xs[i + 1]\n"),
    ("-", "a >= b", "let main (a: u32) (b: u32) =\n  TEST\n  print (a - b)\n"),
    (
        "-",
        "xs.len >= n",
        "let main (n: usize) =\n  let xs: Vector<u32> = Vector.filled (n / 2) 7\n  TEST\n  print (xs.len - n)\n",
    ),
    ("[]", "xs.len > 0", "let main (n: usize) =\n  let xs: Vector<u32> = Vector.filled n 2\n  TEST\n  print xs[0]\n"),
    (
        "-",
        "xs.len >= 1",
        "let main (n: usize) =\n  let xs: Vector<u32> = Vector.filled n 7\n  TEST\n  print (xs.len - 1)\n",
    ),
    ("[]", "i < TWO.len", "const TWO: Vector<u32> = [2, 3]\n\nlet main (i: usize) =\n  TEST\n  print TWO[i]\n"),
];

#[test]
fn the_test_that_it_names_removes_the_check() {
    for (sign, test, source) in REMOVED {
        let found = reasons(&source.replace("TEST", "()"), sign);
        assert!(found.len() == 1 && found[0].contains(&format!("test for `{test}`")), "{source}{found:?}");
        let found = reasons(&source.replace("TEST", &format!("assert ({test})")), sign);
        assert!(found.is_empty(), "still there with `{test}`:\n{source}{found:?}");
    }
}

#[test]
fn it_says_when_a_test_would_not_help() {
    let changed = "let lower (n: &mut u32) =\n  n = 0\n\nlet main (n: u32) (b: u32) =\n  let mut a = n\n  assert (a >= b)\n  lower &mut a\n  print (a - b)\n";
    let expected = "nothing shows that `a` is at least `b`, and `a` can change through a `&mut` or in a closure";
    assert_eq!(reasons(changed, "-"), [expected]);

    let place = "struct Place\n  at: usize\n\nlet main (at: usize) (n: usize) =\n  let place = Place { at }\n  assert (place.at >= n)\n  print (place.at - n)\n";
    let expected = "nothing shows that `place.at` is at least `n`, and Nozomi only follows the limits of variables";
    assert_eq!(reasons(place, "-"), [expected]);
}

#[test]
fn it_says_which_items_of_a_block_are_checked() {
    let changes = "let main () =\n  let mut xs: Vector<u32> = Vector.filled 1000 7\n  for mut x in xs\n    x = x * 3 + 1\n  print (xs[xs.len - 1])\n";
    let expected = "only large numbers and the last few are checked, not a block of numbers up to 1_073_741_823";
    assert_eq!(reasons(changes, "*"), [expected]);
    assert_eq!(reasons(changes, "+"), [expected]);

    let one_by_one = "let main () =\n  let mut xs: Vector<i32> = [1, 7]\n  for mut x in xs\n    if x > 5 then x -= 9\n  print xs[0]\n";
    let expected = "`x` is behind a borrow, and Nozomi doesn't follow how large it is";
    assert_eq!(reasons(one_by_one, "-"), [expected]);
}

#[test]
fn it_says_what_needs_a_name() {
    let grid = "let main (x: usize) =\n  let grid: Vector<Vector<u32>> = [[1, 2]]\n  for y in 0..grid.len\n";
    let found = reasons(&format!("{grid}    if x < grid[y].len then print grid[y][x]\n"), "[]");
    assert_eq!(found, ["Nozomi only knows how long a variable or a field is, so `grid[y]` needs a name of its own"]);
    let named = format!("{grid}    let row = &grid[y]\n    if x < row.len then print row[x]\n");
    assert!(reasons(&named, "[]").is_empty());

    let place = "struct Place\n  at: usize\n\nlet main (at: usize) =\n  let place = Place { at }\n  let xs: Vector<u32> = [2, 3]\n";
    let found = reasons(&format!("{place}  if place.at < xs.len then print xs[place.at]\n"), "[]");
    let expected = "Nozomi only follows variables: with `let i = place.at`, a test for `i < xs.len` removes the check";
    assert_eq!(found, [expected]);
    assert!(reasons(&format!("{place}  let i = place.at\n  if i < xs.len then print xs[i]\n"), "[]").is_empty());
}
