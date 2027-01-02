//! `Test.check` in a test, and what `nozomi test` shows of the input that breaks it.

use nozomi_compiler::disk::for_test;
use std::path::Path;
use std::process::Command;

fn run(program: &Path, args: &[&str], folder: &Path) -> (Option<i32>, String) {
    // The search for a smaller input ends after some tries here, and not after a time: another
    // computer, or a busy one, has to find the same.
    let out = Command::new(program).args(args).env("NOZOMI_TRIES", "5000").current_dir(folder).output().unwrap();
    (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

/// `nozomi test` with these arguments, on a program with these tests.
fn test(name: &str, tests: &str, args: &[&str]) -> (Option<i32>, String) {
    let folder = for_test(&format!("made-up-{name}"));
    std::fs::write(folder.join("main.nz"), format!("use Nozomi.Test\n\n{tests}\nlet main () = ()\n")).unwrap();
    run(Path::new(env!("CARGO_BIN_EXE_nozomi")), &[&["test", "main.nz"], args].concat(), &folder)
}

const UNIQUE: &str = "\
/// Leaves out what is there twice.
let unique (xs: &Vector<i32>) =
  let mut found = []

  for x in xs
    if found.last != Some x then found.push x

  found

#[test]
let unique_keeps_one_of_each () =
  Test.check fun gen ->
    let xs = gen.vector (fun g -> g.i32)
    let found = unique xs

    for x in &xs
      assert (found.filter (fun f -> f == x)).len == 1
";

#[test]
fn a_small_input_is_shown() {
    let expected = "\
`unique_keeps_one_of_each` failed, main.nz:13:1
error: this isn't true: `(found.filter (fun f -> f == x)).len == 1`
  left:  2
  right: 1
 --> main.nz:19:14
the smallest input found:
  [0, 1, 0]
to run it again: `nozomi test unique_keeps_one_of_each --seed 1`

1 test failed, 0 passed
";
    assert_eq!(test("unique", UNIQUE, &["--seed", "1"]), (Some(1), expected.into()));
}

#[test]
fn the_shown_seed_gives_the_same_again() {
    let first = test("seed", UNIQUE, &[]).1;
    let seed = first.split("--seed ").nth(1).and_then(|rest| rest.split('`').next()).unwrap();
    assert_eq!(test("seed", UNIQUE, &["unique_keeps_one_of_each", "--seed", seed]).1, first);
}

/// What each of these rules needs to be broken, and no more.
#[test]
fn small_inputs_of_every_kind() {
    let rules = [
        ("let n = gen.i32", "n < 1000", "1000"),
        ("let n = gen.i64", "n > -1000", "-1000"),
        ("let n = gen.u32", "100 / n < 1000", "0"),
        ("let n = gen.u64", "n < 18_446_744_073_709_551_615", "18446744073709551615"),
        ("let x = gen.f64", "x > -0.5", "-1.0"),
        ("let c = gen.char", "c.is_alphanumeric", "'.'"),
        ("let text = gen.string", "!(text.contains \"z\")", "\"z\""),
        ("let way = gen.choose [\"up\", \"down\", \"left\"]", "way != \"left\"", "\"left\""),
        ("let xs = gen.vector (fun g -> g.bool)", "xs.len < 3", "[false, false, false]"),
        ("let xs = gen.vector (fun g -> g.u32)", "xs.sum >= 0", "[1, 4294967295]"),
        ("let xs = gen.vector (fun g -> (g.string, g.below 200))", "xs.iter.all (fun x -> x.1 < 100)", "[(\"\", 100)]"),
        ("let (a, b) = (gen.below 1000, gen.below 1000)", "a + b < 1500", "501\n  999"),
    ];
    let tests = rules.iter().enumerate().map(|(i, (input, rule, _))| {
        format!("#[test]\nlet rule_{i} () =\n  Test.check fun gen ->\n    {input}\n    assert {rule}\n\n")
    });
    let (_, said) = test("kinds", &tests.collect::<String>(), &["--seed", "4"]);

    for (i, (input, _, smallest)) in rules.iter().enumerate() {
        let shown =
            format!("the smallest input found:\n  {smallest}\nto run it again: `nozomi test rule_{i} --seed 4`");
        assert!(said.contains(&shown), "{input}\n{shown}\n--- in\n{said}");
    }
}

/// They are made of whole numbers only, so no computer or build can change them.
#[test]
fn a_seed_means_the_same_inputs_everywhere() {
    let tests = "\
#[test]
let inputs () =
  let mut seen = []
  Test.check ~cases:4 fun gen ->
    seen.push \"#{gen.i32} #{gen.u64} #{gen.f64} #{gen.char:?} #{gen.below 50}\"
  assert seen.join \"; \" == \"\"
";
    let (_, said) = test("same", tests, &["--seed", "3"]);
    let inputs = r"3501102 12052134 5.920266776520293 '\\u{10ffff}' 30; -393 4765878060514305989 -1374955797.0 'G' 4; 34 554000824797336 15052801865.0 'G' 13; -113534 406754933 -145386.0 'y' 46";
    assert!(said.contains(&format!("\n  left:  \"{inputs}\"\n")), "{said}");
}

#[test]
fn a_rule_that_holds() {
    let tests = "\
#[test]
let holds () =
  let mut cases: u32 = 0
  Test.check fun gen ->
    cases += 1
    let xs = gen.vector (fun g -> g.string)
    assert xs.len <= 100 && xs.iter.all (fun x -> x.chars.count <= 100)
  assert cases == 100
";
    assert_eq!(test("holds", tests, &[]), (Some(0), "1 test passed\n".into()));
}

/// Only the last input counts, and only for the check that it broke.
#[test]
fn a_test_with_two_checks() {
    let tests = "\
#[test]
let second () =
  print \"before\"
  Test.check fun gen -> assert gen.u32 >= 0
  Test.check fun gen ->
    let n = gen.u32
    print \"it is #{n}\"
    assert n < 77

#[test]
let after () =
  Test.check fun gen -> assert gen.u32 >= 0
  assert 1u32 == 2
";
    let expected = "\
`second` failed, main.nz:4:1
before
it is 77
error: this isn't true: `n < 77`
  left:  77
  right: 77
 --> main.nz:10:12
the smallest input found:
  77
to run it again: `nozomi test second --seed 5`

`after` failed, main.nz:13:1
error: this isn't true: `1u32 == 2`
  left:  1
  right: 2
 --> main.nz:15:10

2 tests failed, 0 passed
";
    assert_eq!(test("two", tests, &["--seed", "5"]).1, expected);
}

/// Without `nozomi test`, nobody looks for a smaller input.
#[test]
fn a_check_in_a_program() {
    let folder = for_test("made-up-program");
    let source = "\
use Nozomi.Test

let main () =
  Test.check fun gen -> assert gen.u32 >= 0
  Test.check fun gen ->
    let word = gen.choose [\"only\"]
    assert word.is_empty
";
    std::fs::write(folder.join("main.nz"), source).unwrap();
    let nozomi = Path::new(env!("CARGO_BIN_EXE_nozomi"));
    let expected = "\
error: this isn't true: `word.is_empty`
 --> main.nz:7:12
with this input:
  \"only\"
";
    assert_eq!(run(nozomi, &["run", "main.nz"], &folder), (Some(1), expected.into()));
    assert_eq!(run(nozomi, &["build", "main.nz", "-o", "program"], &folder), (Some(0), String::new()));
    assert_eq!(run(&folder.join("program"), &["2", "3"], &folder), (Some(1), expected.into()));
}

/// The test is gone before it can say what its input was, but the seed is known.
#[test]
fn a_test_that_is_stopped() {
    let tests = "\
let depth (n: u32) : u32 = 1 + depth (if n == 0 then 0 else n - 1)

#[test]
let too_deep () = Test.check fun gen -> assert depth gen.u32 > 0
";
    let (_, said) = test("stopped", tests, &["--seed", "6"]);
    // On such a Mac this is an error like others.
    let is_an_error = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let why =
        if is_an_error { "\nerror: the call stack is too deep\n --> main.nz:3:32\n" } else { "\nit was stopped: " };
    assert!(said.contains(why), "{said}");
    assert!(said.contains("\nto run it again: `nozomi test too_deep --seed 6`\n\n1 test failed"), "{said}");
}

/// Miri ends the test too, and the seed only means the same there.
#[test]
fn a_test_that_miri_stops() {
    let tests = "\
use Nozomi.Block

#[test]
let taken_twice () =
  Test.check fun gen ->
    let mut words: Block<String> = Block.new 1
    // SAFETY: wrong, the String is gone after `take`.
    unsafe
      words.write 0 gen.string
      drop (words.take 0)
      assert (words.at 0).len < 1000
";
    let (_, said) = test("miri", tests, &["--check-unsafe", "--seed", "6"]);

    if said.contains("needs Miri") {
        eprintln!("skipped: Miri isn't installed");
        return;
    }

    let again = "\nto run it again: `nozomi test taken_twice --check-unsafe --seed 6`\n\n1 test failed";
    assert!(said.contains(again), "{said}");
}
