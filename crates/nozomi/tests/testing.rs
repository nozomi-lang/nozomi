//! `nozomi test`, on the programs in `tests/testing`.

use nozomi_compiler::disk::for_test;
use std::path::Path;
use std::process::Command;

/// Did it end well, and what did it print?
fn test(args: &[&str]) -> (bool, String) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/testing");
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).arg("test").args(args).current_dir(folder).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

const DOUBLES: &str = "\
`doubles_wrong` failed, main.nz:9:1
about to fail
error: this isn't true
  left:  4
  right: 5
  --> main.nz:11:10
   |
11 |   assert double 2 == 5
   |          ^^^^^^^^^^^^^

";

const HALF: &str = "\
`Order.half_of_an_odd_number` failed, order.nz:13:1
error: 3 is odd

";

const EXAMPLE: &str = "\
`Order.example_total_2` failed, order.nzi:8:9
error: this isn't true
  left:  3
  right: 4
 --> order.nzi:8:16
  |
8 | ///     assert total [1, 2] == total [2, 2]
  |                ^^^^^^^^^^^^^^^^^^^^^^^^^^^^

";

/// A program that is built has no lines to show, so its text is in the error.
const WAITS: &str = "\
`waits_wrong` failed, waiting.nz:9:1
about to fail
error: this isn't true: `await later 1 == 3`
  left:  2
  right: 3
 --> waiting.nz:11:10

";

#[test]
fn all_tests_of_a_program() {
    let expected = format!("{DOUBLES}{HALF}{EXAMPLE}3 tests failed, 3 passed\n");
    assert_eq!(test(&["main.nz"]), (false, expected));
}

#[test]
fn the_tests_of_one_file() {
    let expected = format!("{HALF}{EXAMPLE}2 tests failed, 2 passed\n");
    assert_eq!(test(&["order.nz"]), (false, expected));
    assert_eq!(test(&["order.nzi", "even"]), (true, "1 test passed\n".into()));
}

#[test]
fn the_tests_with_a_name() {
    assert_eq!(test(&["main.nz", "doubles"]), (false, format!("{DOUBLES}1 test failed, 1 passed\n")));
    assert_eq!(test(&["main.nz", "nowhere"]), (false, "there is no test with `nowhere` in its name\n".into()));
}

#[test]
fn a_program_that_must_be_built() {
    assert_eq!(test(&["waiting.nz"]), (false, format!("{WAITS}1 test failed, 1 passed\n")));
}

/// A `drop` of its own and a `dyn` need no build, and each test starts anew.
#[test]
fn what_the_new_engine_has_is_not_built() {
    let program = "\
struct Loud
  name: String

impl Drop for Loud
  let drop &mut self = print \"end of #{self.name}\"

trait Shape
  val size : &self -> u32

impl Shape for Loud
  let size &self = u32.truncate_from self.name.len

const MOST = [3u32, 9].max

let total (shapes: &[&dyn Shape]) : u32 = shapes.map .size |> .sum

#[test]
let passes () =
  let loud = Loud { name: \"a\" }
  assert total [dyn &loud, dyn &loud] == 2

#[test]
let wrong () =
  let loud = Loud { name: \"one\" }
  print \"start\"
  assert total [dyn &loud] == 4

#[test]
let gives_an_error () : Result<(), String> =
  let _loud = Loud { name: \"two\" }
  Err \"no tea\"

#[test]
let ends () =
  Process.exit 3
";
    let folder = for_test("testing-new-engine");
    std::fs::write(folder.join("main.nz"), program).unwrap();
    let mut run = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    // It refuses what it would have to build.
    let out = run.args(["test", "main.nz"]).env("NOZOMI_ENGINE", "new").current_dir(&folder).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    let expected = "\
`wrong` failed, main.nz:23:1
start
error: this isn't true
  left:  3
  right: 4
  --> main.nz:26:10
   |
26 |   assert total [dyn &loud] == 4
   |          ^^^^^^^^^^^^^^^^^^^^^^

`gives_an_error` failed, main.nz:29:1
end of two
error: no tea

`ends` failed, main.nz:34:1
error: this ends the program with code 3, before the test is over
  --> main.nz:35:3
   |
35 |   Process.exit 3
   |   ^^^^^^^^^^^^^^

3 tests failed, 1 passed
";
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
}

#[test]
fn every_program_in_a_folder() {
    let (is_good, all) = test(&[]);
    assert!(!is_good);
    assert!(all.contains(&format!("{DOUBLES}{HALF}{EXAMPLE}{WAITS}4 tests failed, 4 passed\n")), "{all}");
    assert!(all.contains("error[unknown-name]: `missing` is not defined"), "{all}");
    assert!(all.ends_with("the tests of `broken/broken.nz` didn't run\n"), "{all}");
}

#[test]
fn what_it_cannot_do() {
    assert_eq!(test(&["--slow"]), (false, "`nozomi test` has no `--slow`\n".into()));
    let no_seed = "`--seed` needs the number that a failed test shows: `--seed 2751`\n";
    assert_eq!(test(&["order.nz", "--seed"]), (false, no_seed.into()));
    assert_eq!(test(&["--seed=first", "order.nz"]), (false, no_seed.into()));
    let (is_good, out) = test(&["nowhere.nz"]);
    assert!(!is_good && out.starts_with("nowhere.nz: ") && out.contains("didn't run"), "{out}");
}

/// Without parentheses, a wrong comparison still shows both sides, and
/// the text of the condition is all of it.
#[test]
fn a_wrong_assert_without_parentheses() {
    let folder = for_test("testing-assert");
    let source = "let main () =\n  let a: u32 = 1\n  assert (a + 1) * 2 == 5\n";
    std::fs::write(folder.join("main.nz"), source).unwrap();
    let run = |program: &Path, args: &[&str]| {
        let out = Command::new(program).args(args).current_dir(&folder).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let nozomi = Path::new(env!("CARGO_BIN_EXE_nozomi"));

    let (is_good, err) = run(nozomi, &["run", "main.nz"]);
    assert!(!is_good && err.starts_with("error: this isn't true\n  left:  4\n  right: 5\n"), "{err}");
    assert!(err.contains("3 |   assert (a + 1) * 2 == 5\n  |          ^^^^^^^^^^^^^^^^\n"), "{err}");

    let (is_good, err) = run(nozomi, &["build", "main.nz", "-o", "program"]);
    assert!(is_good, "{err}");
    let (is_good, err) = run(&folder.join("program"), &[]);
    assert!(!is_good && err.starts_with("error: this isn't true: `(a + 1) * 2 == 5`\n  left:  4\n"), "{err}");
}

/// The number that a built program gets isn't one of them.
#[test]
fn a_test_has_no_arguments() {
    let folder = for_test("testing-arguments");
    let is_empty = "#[test]\nlet no_arguments () = assert Env.args.is_empty\n";
    let waits = format!("{is_empty}\n#[test]\nlet async waits () = await Time.sleep (millis 1)\n");

    for source in [is_empty, &waits] {
        std::fs::write(folder.join("main.nz"), format!("{source}\nlet main () = ()\n")).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(["test", "main.nz"]).current_dir(&folder).output();
        let out = out.unwrap();
        assert!(
            out.status.success(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// Only `main` reads the command line, and only `main` gives the code that the program ends with.
#[test]
fn a_test_has_nothing_to_do_with_main() {
    let folder = for_test("testing-main");
    let mains = [
        "let main (path: String) = print path",
        "let main (path: String) ~(count: u32 = twice 3) ~(loud: bool) = print \"#{path} #{count} #{loud}\"",
        "let main (first: u32) (more: Vector<u32>) = print \"#{first} #{more:?}\"",
        "let main () : u8 = 3",
        "let async main () =\n  _ = await Time.sleep (millis 1)",
        "let async main (path: String) ~(count: u32 = 2) =\n  _ = await Time.sleep (millis 1)\n  print \"#{path} #{count}\"",
    ];

    for main in mains {
        let source = format!(
            "let twice (n: u32) : u32 = n * 2\n\n#[test]\nlet passes () = assert twice 2 == 4\n\n\
             #[test]\nlet fails () : Result<(), String> =\n  print \"before\"\n  Err \"no\"\n\n{main}\n"
        );
        std::fs::write(folder.join("main.nz"), source).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(["test", "main.nz"]).current_dir(&folder).output();
        let out = out.unwrap();
        let said = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        let expected = "`fails` failed, main.nz:7:1\nbefore\nerror: no\n\n1 test failed, 1 passed\n";
        assert_eq!(said, expected, "{main}");
    }
}

/// The way to a broken rule is what a failing test shows, and what `main` does.
#[test]
fn a_model_that_breaks_a_rule() {
    let folder = for_test("testing-verify");
    let source = "\
use Nozomi.Verify

let step (n: &u32) (by: &u32) = Some (n + by)

let check () = Verify.check 0 ~actions:[1, 5] ~step ~rules:[(\"small\", fun n -> n < 7)]

#[test]
let stays_small () =
  let proved = try check
  assert proved.states == 7

let main () =
  _ = try check
";
    std::fs::write(folder.join("main.nz"), source).unwrap();
    let run = |program: &Path, args: &[&str]| {
        let out = Command::new(program).args(args).current_dir(&folder).output().unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
    };
    let nozomi = Path::new(env!("CARGO_BIN_EXE_nozomi"));
    let way = "error: the rule \"small\" is broken after 2 steps:\n  start  0\n  5      5\n  5      10\n";

    let failed = format!("`stays_small` failed, main.nz:8:1\n{way}\n1 test failed, 0 passed\n");
    assert_eq!(run(nozomi, &["test", "main.nz"]), (Some(1), failed));
    assert_eq!(run(nozomi, &["run", "main.nz"]), (Some(1), way.to_string()));
    assert_eq!(run(nozomi, &["build", "main.nz", "-o", "program"]).0, Some(0));
    assert_eq!(run(&folder.join("program"), &[]), (Some(1), way.to_string()));
}

/// The examples in the docs of a module run as those of any other file do.
#[test]
fn the_examples_of_the_library() {
    for (module, examples) in [("Verify", 3), ("Test", 3)] {
        let folder = for_test(&format!("testing-examples-{module}"));
        let docs = nozomi_compiler::link::library_types(module).unwrap();
        let docs: Vec<&str> = docs.lines().filter(|line| line.starts_with("///")).collect();
        let docs = docs.join("\n");
        let source = format!("use Nozomi.{module}\n\n{docs}\nlet check () = ()\n\nlet main () = check\n");
        std::fs::write(folder.join("main.nz"), source).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(["test", "main.nz"]).current_dir(&folder).output();
        let out = out.unwrap();
        let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
        assert_eq!(said, format!("{examples} tests passed\n"));
    }
}

#[test]
fn mixed_try_errors_with_library_error_suggests_result_error() {
    let folder = for_test("testing-mixed-try");
    let source = "\
let other () : Result<(), Error> = Ok ()

#[test]
let mixes () =
  try Fs.mkdir_all \"tmp_dir\"
  try other
";
    std::fs::write(folder.join("main.nz"), source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(["check", "main.nz"]).current_dir(&folder).output();
    let out = out.unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{said}");
    assert!(said.contains("write `: Result<(), Error>`"), "{said}");
    assert!(!said.contains("add a variant"), "{said}");
}

/// Else the asserts after it would never run, and the test would pass.
#[test]
fn a_test_cannot_end_the_program() {
    let folder = for_test("testing-exit");
    let source = |start: &str| format!("#[test]\nlet {start} () =\n  Process.exit 0\n  assert 1u32 == 2\n");

    for (start, name) in [("ends", "ends"), ("async waits", "waits")] {
        std::fs::write(folder.join("main.nz"), source(start)).unwrap();
        let mut run = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        let out = run.args(["test", "main.nz"]).current_dir(&folder).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
        let expected = format!(
            "`{name}` failed, main.nz:2:1\nerror: this ends the program with code 0, before the test is over\n \
             --> main.nz:3:3\n"
        );
        assert!(!out.status.success() && said.starts_with(&expected), "{said}");
    }
}

/// A constant that only the program can work out, and that stops, fails each test: also where
/// the test has to be built, as with a `drop`.
#[test]
fn constants_that_stop_fail_each_test() {
    let constants = "const WIDTH = 3\nconst SIZES = \"ab-\".repeat WIDTH |> .split \"-\" |> .map .len |> .collect\n\
                     const LAST = SIZES[WIDTH + 1]\n\n";
    let tests = "#[test]\nlet one () = assert WIDTH == 3\n\n#[test]\nlet two () = assert WIDTH > 1\n";
    let built = "struct Loud\n  n: u8\n\nimpl Drop for Loud\n  let drop &mut self = print self.n\n\n\
                 #[test]\nlet three () =\n  let loud = Loud { n: 1 }\n  assert loud.n == 1\n";
    let folder = for_test("constants-that-stop");

    for (name, text, failed) in
        [("interpreted.nz", format!("{constants}{tests}"), 2), ("built.nz", format!("{constants}{tests}{built}"), 3)]
    {
        let path = folder.join(name);
        std::fs::write(&path, text).unwrap();
        let (ended_well, text) = test(&[path.to_str().unwrap()]);
        assert!(!ended_well && text.ends_with(&format!("{failed} tests failed, 0 passed\n")), "{text}");
        assert_eq!(text.matches("index 4 is out of bounds for length 4").count(), failed, "{text}");
    }
}

/// A test that reads a file next to it finds it from the package, from the folder above and from
/// `src`: the tests of a program run in the folder of its package, as `cargo test` does.
#[test]
fn a_package_runs_in_its_own_folder() {
    let folder = for_test("package-folder");
    let package = folder.join("inner");
    std::fs::create_dir_all(package.join("src")).unwrap();
    std::fs::write(package.join("package.toml"), "[package]\nname = \"inner\"\n").unwrap();
    std::fs::write(package.join("greeting.txt"), "hello\n").unwrap();
    let reads = "#[test]\nlet reads_its_file () =\n  assert try Fs.read \"greeting.txt\" == \"hello\\n\"\n  Ok ()\n\n\
                 let main () = ()\n";
    std::fs::write(package.join("src/main.nz"), reads).unwrap();

    for from in [&package, &folder, &package.join("src")] {
        let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).arg("test").current_dir(from).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
        assert_eq!((out.status.success(), said), (true, "1 test passed\n".into()), "from {}", from.display());
    }
}

/// Two packages can have a file of the same name, so what failed says which one it is in.
#[test]
fn a_failed_test_has_its_path_from_the_folder_of_the_command() {
    let folder = for_test("two-packages");
    // The second one is built, because of its `par for`.
    let mains = ["let main () = ()\n", "let main () =\n  par for _ in 0..2u8\n    ()\n"];

    for (name, main) in ["one", "two"].into_iter().zip(mains) {
        let package = folder.join(name);
        let source = "#[test]\nlet wants_a_file () =\n  assert try Fs.read \"name.txt\" == \"three\"\n  Ok ()\n\n";
        std::fs::create_dir_all(package.join("src")).unwrap();
        std::fs::write(package.join("package.toml"), format!("[package]\nname = \"{name}\"\n")).unwrap();
        std::fs::write(package.join("name.txt"), name).unwrap();
        std::fs::write(package.join("src/main.nz"), format!("{source}{main}")).unwrap();
    }

    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).arg("test").current_dir(&folder).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);

    for name in ["one", "two"] {
        for line in [
            format!("`wants_a_file` failed, {name}/src/main.nz:2:1"),
            format!("  left:  \"{name}\""),
            format!(" --> {name}/src/main.nz:3:10"),
        ] {
            assert!(said.contains(&line), "{line}\n{said}");
        }
    }
}
