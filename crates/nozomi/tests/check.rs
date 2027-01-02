//! `nozomi check <file.nz>`: exit 0 and no output for a good file, exit 1
//! and every error for a broken one.

use nozomi_compiler::disk::{for_test, side_by_side, TEST_LIMIT};
use std::path::{Path, PathBuf};
use std::process::Command;

fn check(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().expect("failed to run nozomi");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The programs in a folder of `tests/`.
fn programs(folder: &str) -> Vec<PathBuf> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests").join(folder);
    let files = std::fs::read_dir(folder).expect("the folder of programs").map(|file| file.expect("a file").path());
    let programs: Vec<PathBuf> = files.filter(|file| file.extension().is_some_and(|e| e == "nz")).collect();
    assert!(!programs.is_empty());
    programs
}

fn fixture(name: &str) -> String {
    format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn good_file_exits_zero_with_no_output() {
    let (code, stdout, stderr) = check(&["check", &fixture("check-good.nz")]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(stdout, "");
}

#[test]
fn broken_file_exits_one_and_reports_position() {
    let path = fixture("check-broken.nz");
    let (code, stdout, stderr) = check(&[&path]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    // The `)` sits on line 2, column 13 (after `let label = `).
    assert!(stderr.starts_with("error[syntax]"), "unexpected output:\n{stderr}");
    assert!(stderr.contains(&format!("{path}:2:13")), "unexpected output:\n{stderr}");
}

#[test]
fn missing_file_exits_one() {
    let (code, _stdout, stderr) = check(&["check", "/nonexistent/file.nz"]);
    assert_eq!(code, Some(1), "stderr: {stderr}");
}

#[test]
fn help_prints_usage() {
    for args in [&["--help"][..], &["help"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().expect("run nozomi");
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).starts_with("usage:"));
    }
    for args in [&["build", "--help"][..], &["fmt", "-h"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().expect("run nozomi");
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).starts_with(&format!("nozomi {}", args[0])));
    }
}

#[test]
fn help_shows_only_one_command() {
    let commands = [
        "new",
        "init",
        "add",
        "remove",
        "update",
        "run",
        "eval",
        "repl",
        "test",
        "build",
        "check",
        "lint",
        "fix",
        "explain",
        "guide",
        "why",
        "asm",
        "types",
        "interface",
        "fmt",
        "lsp",
        "toolchain",
        "bench",
    ];
    let run = "nozomi run <file.nz> [args…]    run a program, as `nozomi <file.nz> [args…]`\n                                does too: --check-unsafe, before the file,\n                                stops at a wrong use of memory. It shows no\n                                warnings, which `nozomi check` does";

    for command in commands {
        let by_flag = check(&[command, "--help"]);
        let by_help = check(&["help", command]);
        assert_eq!(by_flag, by_help, "{command}");
        let (code, stdout, stderr) = by_flag;
        assert_eq!(code, Some(0), "{command}: {stderr}");
        assert!(stdout.starts_with(&format!("nozomi {command}")), "{command}: {stdout}");
        assert!(
            stdout.lines().all(|line| line.starts_with(' ') || line.split_whitespace().nth(1) == Some(command)),
            "{command}: {stdout}"
        );
        if command == "run" {
            assert_eq!(stdout.trim_end(), run);
        }
    }

    let full = check(&["--help"]);
    assert_eq!(full.0, Some(0));
    for command in commands {
        assert!(full.1.contains(&format!("nozomi {command}")), "{command}");
    }
}

#[test]
fn run_help_after_the_file_goes_to_the_program() {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("help-args.nz");
    std::fs::write(&file, "let main () = print \"#{Env.args:?}\"\n").unwrap();
    let (code, stdout, stderr) = check(&["run", file.to_str().unwrap(), "--help"]);
    assert_eq!((code, stdout.as_str()), (Some(0), "[\"--help\"]\n"), "{stderr}");
}

#[test]
fn no_arguments_prints_usage() {
    let (code, _stdout, stderr) = check(&[]);
    assert_eq!(code, Some(1));
    assert!(stderr.contains("usage"), "unexpected stderr:\n{stderr}");
}

#[test]
fn canonical_file_exits_zero_with_no_output() {
    // "## Canonical Form": a canonical file has one spelling, so
    // `nozomi check --canonical` is silent and exits 0.
    let (code, stdout, stderr) = check(&["check", "--canonical", &fixture("check-good.nz")]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(stdout, "");
}

#[test]
fn non_canonical_file_exits_one_and_reports_regions() {
    // One `error[non-canonical]` line per changed region, naming the pass
    // that rewrote it: `.iter()` before `for` on line 1 and the
    // `_` before the type of a number on line 3. Line 2 is
    // canonical, so it reports nothing.
    let path = fixture("check-noncanonical.nz");
    let (code, stdout, stderr) = check(&["check", "--canonical", &path]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert!(
        stdout.contains(&format!("{path}:1:20: error[non-canonical]: `iter_removal`")),
        "unexpected output:\n{stdout}"
    );
    assert!(
        stdout.contains(&format!("{path}:3:14: error[non-canonical]: `number_suffixes`")),
        "unexpected output:\n{stdout}"
    );
    assert_eq!(stdout.lines().count(), 2, "one line per changed region, nothing else:\n{stdout}");
}

#[test]
fn canonical_mode_also_reports_parse_errors() {
    // The formatter formats broken code too, and CI wants both: a broken
    // file still reports its parse error alongside the regions.
    let path = fixture("check-broken.nz");
    let (code, _stdout, stderr) = check(&["check", "--canonical", &path]);
    assert_eq!(code, Some(1));
    assert!(stderr.contains(&format!("{path}:2:13")), "unexpected output:\n{stderr}");
}

/// Also in functions that nothing calls, and in a file without `main`.
#[test]
fn errors_are_found_everywhere() {
    for (file, errors) in [
        ("check-types.nz", &["error[type-mismatch]", "error[unknown-name]", "2 errors"][..]),
        ("check-ownership.nz", &["error[not-mutable]", "1 error"]),
    ] {
        let (code, _stdout, stderr) = check(&["check", &fixture(file)]);
        assert_eq!(code, Some(1));

        for error in errors {
            assert!(stderr.contains(error), "no {error}:\n{stderr}");
        }
    }
}

/// Nothing calls them, and each is right for some type.
#[test]
fn unused_generic_functions_can_be_right() {
    let (code, _stdout, stderr) = check(&["check", &fixture("check-right-generics.nz")]);
    assert!(code == Some(0) && !stderr.contains("error"), "{stderr}");
}

/// A module's file is checked as a part of its program, wherever `check`
/// runs, and only its own errors are shown.
#[test]
fn modules_are_checked_in_their_program() {
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let run = |folder: &str, file: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        let out = command.args(["check", file]).current_dir(tests.join(folder)).output().expect("run nozomi");
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };

    for (folder, file) in [
        ("modules/bank", "account.nz"),
        ("modules/shop", "order.nz"),
        ("modules/shop", "order/pricing.nz"),
        ("modules/shop/order", "pricing.nz"),
    ] {
        assert_eq!(run(folder, file), (true, String::new()), "{file}");
    }

    let (is_good, errors) = run("module-errors/mismatch", "vault.nz");
    assert!(!is_good && errors.contains("6 errors") && !errors.contains("main.nz"), "{errors}");
    let (is_good, errors) = run("module-errors/private", "vault.nz");
    assert!(!is_good && errors.contains("another file has errors"), "{errors}");
}

/// `each_at_once` of the module `Twice` isn't `Twice_each_at_once`.
#[test]
fn a_function_of_a_module_has_its_written_name() {
    let (code, _, stderr) = check(&["check", &fixture("functions-of-a-module/main.nz")]);
    let found: Vec<&str> = stderr.lines().filter(|l| l.starts_with("error")).collect();
    let expected = [
        "error[data-race]: `each_at_once` calls this function from several threads, so it can't change `sum`",
        "error[missing-impl]: `copied` needs a lazy chain that can be copied",
        "error[unsupported]: `deep` calls itself, so it can't take a lazy chain",
    ];
    assert_eq!((code, &found[..]), (Some(1), &expected[..]), "{stderr}");
}

/// The old engine can't run these, so `run` builds those that the new one can't run either. Where it
/// has to end in another way than the build, a file with `.run.err` says how.
#[test]
fn run_builds_what_it_has_to() {
    side_by_side(&programs("native"), |path| {
        let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).arg("run").arg(path).output().expect("run nozomi");

        let error = ["run.err", "err"].iter().find_map(|end| std::fs::read_to_string(path.with_extension(end)).ok());

        if let Some(error) = error {
            let errors = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success() && errors.contains(error.trim()), "{}: {errors}", path.display());
            return;
        }

        let expected = std::fs::read_to_string(path.with_extension("out")).expect("the output it should have");
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "{}", path.display());
    });
}

/// `run` finds them too, before the program does anything. The same goes for what can't be built yet.
#[test]
fn run_refuses_what_build_refuses() {
    let all = ["ownership-errors", "build-errors"].map(programs).concat();

    side_by_side(&all, |path| {
        let (code, stdout, stderr) = check(&["run", &path.to_string_lossy()]);
        let expected = std::fs::read_to_string(path.with_extension("expect")).expect("the errors it should have");
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "{}", path.display());

        for line in expected.lines() {
            let error = line.split_once(": ").expect("a line number").1;
            assert!(stderr.contains(error), "{}: no {error}:\n{stderr}", path.display());
        }
    });
}

/// Running a program that `run` had to build doesn't compile it again, until
/// it changes.
#[cfg(unix)]
#[test]
fn run_keeps_what_it_built() {
    use std::os::unix::fs::PermissionsExt;
    let folder = for_test("kept");
    // A `rustc` that knows its version and can't compile.
    let version = Command::new("rustc").arg("-vV").output().unwrap().stdout;
    let script = format!("#!/bin/sh\n[ \"$1\" = -vV ] && echo '{}'\n", String::from_utf8_lossy(&version).trim());
    std::fs::write(folder.join("rustc"), script + "exit 0\n").unwrap();
    std::fs::set_permissions(folder.join("rustc"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let program = folder.join("built.nz");
    let write = |last: &str| {
        // A `par for` is always built.
        let text = "let main (args: Vector<String>) =\n  par for _ in 0u8..1\n    print";
        std::fs::write(&program, format!("{text} \"#{{args.join \"-\"}} {last}\"\n")).unwrap();
    };
    let run = |can_compile: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        command.args(["run", program.to_str().unwrap(), "a", "b"]);

        if !can_compile {
            command.env("PATH", &folder);
        }

        String::from_utf8_lossy(&command.output().unwrap().stdout).into_owned()
    };
    // No earlier run of this test has made the same programs.
    let (one, two) = (format!("one {}", std::process::id()), format!("two {}", std::process::id()));
    write(&one);
    assert_eq!(run(true), format!("a-b {one}\n"));
    assert_eq!(run(false), format!("a-b {one}\n"));
    write(&two);
    assert_eq!(run(false), "");
    assert_eq!(run(true), format!("a-b {two}\n"));
}

/// The error is about all of a `match`, and the mistake is in one line of it.
#[test]
fn the_side_with_another_error_is_marked() {
    let (_, _, stderr) = check(&["check", &fixture("../../../../tests/type-errors/wrong_side.nz")]);
    assert!(
        stderr.contains("20 |     Err \"too large\"\n   |     --------------- this has a `String` in it\n"),
        "{stderr}"
    );
}

/// `nozomi fmt` turns it into `deriving Eq`, but until then it does nothing.
#[test]
fn derive_attributes_are_errors() {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("derive.nz");
    std::fs::write(&file, "#[derive(Eq)]\nstruct Cat\n  name: String\n\nlet main () = print \"hi\"\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).arg("check").arg(&file).output().unwrap();
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && text.contains("write `struct Order deriving Eq`"), "{text}");
}

#[test]
fn it_says_its_version() {
    let (code, stdout, _) = check(&["--version"]);
    let version = concat!("nozomi ", env!("CARGO_PKG_VERSION"));
    // A release build has the commit behind it.
    let rest = stdout.trim_end().strip_prefix(version).unwrap_or_else(|| panic!("{stdout}"));
    assert!(code == Some(0) && (rest.is_empty() || rest.starts_with(" (") && rest.ends_with(')')), "{stdout}");
}

#[test]
fn a_script_can_call_the_function_it_names_main() {
    let (code, stdout, stderr) = check(&["run", &fixture("script-calls-main.nz")]);
    assert_eq!((code, stdout.as_str()), (Some(0), "called\n"), "{stderr}");
}

/// A program that stops says which calls led there.
#[test]
fn a_crash_shows_the_calls() {
    let source = "\
struct Bank
  rows: Vector<u32>

impl Bank
  let take &mut self (i: usize) = self.rows.remove i

let last (bank: &mut Bank) (n: usize) : u32 = if n == 0 then bank.take 9 else 1 + last &mut bank (n - 1)

let main () =
  let mut bank = Bank { rows: [1] }
  print (last &mut bank 3)
";
    let folder = for_test("calls");
    let path = folder.join("bank.nz");
    std::fs::write(&path, source).unwrap();
    let out =
        Command::new(env!("CARGO_BIN_EXE_nozomi")).args(["run", "bank.nz"]).current_dir(&folder).output().unwrap();
    let errors = String::from_utf8_lossy(&out.stderr);
    let calls = "
  in `Bank.take`, called at bank.nz:7:62
  in `last`, called at bank.nz:7:83, 3 times
  in `last`, called at bank.nz:11:9
";
    assert!(!out.status.success() && errors.ends_with(calls), "{errors}");
}

/// The same calls as `run`, also where the optimizer would like to make one crash
/// of two.
#[test]
fn a_crash_in_a_built_program_shows_the_calls() {
    let source = "\
trait Shape
  val side : &self -> usize -> u32

struct Square
  sides: Vector<u32>

impl Shape for Square
  let side &self i = self.sides[i]

let pick<T: Copy> (xs: &Vector<T>) (i: usize) : T = xs[i]

let sum (xs: &Vector<u32>) (n: usize) =
  let mut total: u32 = 0
  for i in 0..n
    total += pick xs i
  total

let down (xs: &Vector<u32>) (n: u32) : u32 = if n == 0 then xs[9] else 1 + down xs (n - 1)

let half (n: u32) =
  assert n % 2 == 0
  n / 2

let main (which: u32) =
  let xs: Vector<u32> = [1, 2, 3]
  let square = Square { sides: [4] }
  let shape: &dyn Shape = dyn &square
  match which with
    | 0 -> print (pick xs 7)
    | 1 -> print (pick xs 8)
    | 2 -> print (sum xs 4)
    | 3 -> print (down xs 5)
    | 4 -> print (shape.side 2)
    | 5 -> print (xs.replaced 5 1).len
    | 6 -> print ([1usize, 2].map fun i -> ([7u32].replaced i 1).len).sum
    | 7 -> print (\"ab\".repeat 5000000000000000000)
    | _ -> print (half 3)
";
    // Rust's own library stops this one.
    let in_rust = "\
use Rust.std.time.Duration

let wait (seconds: f64) = Duration.from_secs_f64 seconds

let main () = print (wait (-1.0)).as_millis
";
    let folder = for_test("built-calls");
    std::fs::write(folder.join("crash.nz"), source).unwrap();
    std::fs::write(folder.join("in_rust.nz"), in_rust).unwrap();
    let errors = |command: &mut Command| {
        let out = command.current_dir(&folder).output().unwrap();
        String::from_utf8_lossy(&out.stderr).trim_end().to_string()
    };
    let nozomi = |args: &[&str]| errors(Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args));
    assert_eq!(nozomi(&["build", "crash.nz", "-o", "crash"]), "");

    for which in ["0", "1", "2", "3", "4", "5", "6", "7", "8"] {
        let shown = errors(Command::new(folder.join("crash")).arg(which));
        // What asks for too much memory has the call itself as its place.
        assert!(shown.contains("\n  in `") || which == "7", "{which}: {shown}");
        // `run` shows the line of code, so its first line leaves out the condition.
        let shown = shown.replace(": `n % 2 == 0`", "");
        let ran = nozomi(&["run", "crash.nz", which]);
        let is_code = |line: &&str| line.trim_start_matches(|c: char| c == ' ' || c.is_ascii_digit()).starts_with('|');
        let ran: Vec<&str> = ran.lines().filter(|line| !is_code(line)).map(str::trim).collect();
        assert_eq!(shown.lines().map(str::trim).collect::<Vec<_>>(), ran);
    }

    let shown = nozomi(&["run", "in_rust.nz"]);
    let (start, end) = shown.split_once("\n  in Rust, at library/core/src/time.rs:").expect(&shown);
    assert!(start.ends_with("\n --> in_rust.nz:3:27"), "{shown}");
    assert!(end.ends_with("\n  in `wait`, called at in_rust.nz:5:21"), "{shown}");
}

/// A method of the library that stops says the same in `run` and in a built program.
#[test]
fn a_method_that_stops_says_why() {
    let cases = [
        ("print (u32.from_be_bytes bytes)", "`u32.from_be_bytes` needs 4 bytes, found 3"),
        ("print (u8.from_le_bytes bytes[1..])", "`u8.from_le_bytes` needs 1 byte, found 2"),
        ("print (millis 1 - millis 2)", "a Duration can't be below zero"),
        ("print (nanos u64.MAX + nanos 1)", "a Duration can't be longer than 584 years"),
        ("print (nanos u64.MAX * 2)", "a Duration can't be longer than 584 years"),
        ("print (u128.MAX * nanos 2)", "a Duration can't be longer than 584 years"),
        ("print (secs 1 * minus)", "a Duration can't be below zero"),
        ("print (secs 1 / minus)", "a Duration can't be below zero"),
        ("print (minus * secs 1)", "a Duration can't be below zero"),
        ("print (secs 1 / zero)", "division by zero"),
        // The place is the one of the call, and not one in the library.
        ("print (Json.Value.Number (0.0 / 0.0)).to_text", "JSON has no `NaN`: write `.Null` or a text instead"),
        ("print (deep (1.0 / 0.0)).to_text", "JSON has no `inf`: write `.Null` or a text instead"),
        ("print (deep (-1.0 / 0.0)).to_text", "JSON has no `-inf`: write `.Null` or a text instead"),
    ];
    let arms: String = cases.iter().enumerate().map(|(i, (call, _))| format!("    | {i} -> {call}\n")).collect();
    let source = format!(
        "use Nozomi.Json\nlet main (which: u32) =\n  let bytes: Vector<u8> = [1, 2, 3]\n  let (minus, zero) = (-2i32, 0u8)\n  match which with\n{arms}    | _ -> ()\n\n\
         let deep (n: f64) : Json.Value =\n  let mut fields = Map.new\n  fields[\"n\"] = .List [.Null, .Number n]\n  .Object fields\n"
    );
    let folder = for_test("stops");
    std::fs::write(folder.join("stops.nz"), source).unwrap();
    let errors = |program: &str, args: &[&str]| {
        let out = Command::new(program).args(args).current_dir(&folder).output().unwrap();
        let errors = String::from_utf8_lossy(&out.stderr);
        errors.lines().take(2).map(str::trim).collect::<Vec<_>>().join("\n")
    };
    let nozomi = env!("CARGO_BIN_EXE_nozomi");
    assert_eq!(errors(nozomi, &["build", "stops.nz", "-o", "stops"]), "");
    let built = folder.join("stops");

    for (which, (call, why)) in cases.iter().enumerate() {
        let start = format!("    | {which} -> ").len() + if call.starts_with("print (") { 7 } else { 1 };
        let place = format!("--> stops.nz:{}:{start}", which + 6);
        let expected = format!("error: {why}\n{place}");
        let which = which.to_string();
        assert_eq!(errors(nozomi, &["run", "stops.nz", &which]), expected);
        assert_eq!(errors(built.to_str().unwrap(), &[&which]), expected);
    }
}

/// The functions of a big program are in several modules of the Rust that it becomes.
#[test]
fn a_crash_in_a_big_program_shows_the_calls() {
    let mut source = String::from("let step0 (xs: &Vector<u32>) (i: usize) : u32 = xs[i]\n\n");

    for n in 1..300 {
        source.push_str(&format!("let step{n} (xs: &Vector<u32>) (i: usize) : u32 = step{} xs i + {n}\n\n", n - 1));
    }

    source.push_str("let main (i: usize) =\n  let xs: Vector<u32> = [1, 2]\n  print (step299 xs i)\n");
    let folder = for_test("big-calls");
    std::fs::write(folder.join("big.nz"), &source).unwrap();
    let nozomi =
        |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).current_dir(&folder).output().unwrap();
    let calls = |text: &[u8]| -> Vec<String> {
        String::from_utf8_lossy(text).lines().filter(|l| l.starts_with("  in ")).map(String::from).collect()
    };
    let when_run = calls(&nozomi(&["run", "big.nz", "7"]).stderr);

    for build in [&["build", "big.nz", "-o", "big"][..], &["build", "--debug", "big.nz", "-o", "big"]] {
        let built = nozomi(build);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        let big = |i: &str| Command::new(folder.join("big")).arg(i).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&big("1").stdout), "44852\n");
        let shown = calls(&big("7").stderr);
        assert!(shown[0].starts_with("  in `step0`, called at big.nz:3:"), "{shown:?}");
        assert_eq!(shown, when_run, "{build:?}");
    }
}

/// What `let main () = print "hi"` gives, and the steps of the compiler for it.
fn steps(test: &str, args: &[&str]) -> (String, Vec<String>) {
    steps_of(test, "let main () = print \"hi\"\n", args)
}

fn steps_of(test: &str, text: &str, args: &[&str]) -> (String, Vec<String>) {
    let folder = for_test(test);
    std::fs::write(folder.join("main.nz"), text).unwrap();
    let mut nozomi = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    let out = nozomi.args(args).current_dir(&folder).env("NOZOMI_STEPS", folder.join("steps")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let steps = std::fs::read_to_string(folder.join("steps")).unwrap();
    let names = steps.lines().filter_map(|l| l.rsplit_once(' ')).map(|(name, _)| name.to_string());
    (String::from_utf8_lossy(&out.stdout).into_owned(), names.filter(|name| name != "parse").collect())
}

#[test]
fn run_checks_a_program_once() {
    let (printed, steps) = steps("checks-once", &["run", "main.nz"]);
    assert_eq!(printed, "hi\n");
    assert_eq!(steps, ["link", "check", "lower", "ownership", "engine"]);
}

/// The interpreter can't run this one, and the build checks it anyway.
#[test]
fn run_checks_a_program_that_it_builds_once() {
    let text = "struct Held\n  n: u32\n\nimpl Drop for Held\n  let drop &mut self = print \"end\"\n\n\
                let main () =\n  let held = Held { n: 1 }\n  print held.n\n";
    let (printed, steps) = steps_of("builds-once", text, &["run", "main.nz"]);
    assert_eq!(printed, "1\nend\n");
    let count = |step: &str| steps.iter().filter(|name| *name == step).count();
    assert_eq!((count("check"), count("lower"), count("ownership")), (1, 1, 1), "{steps:?}");
}

/// Only the new engine calls an own `==` for the items of a list.
#[test]
fn run_builds_nothing_that_the_new_engine_can_run() {
    let text = "struct Word\n  text: String\n\nimpl Eq for Word\n  let eq &self (other: &Word) = self.text.len == other.text.len\n\n\
                let main () = print ([Word { text: \"ab\" }] == [Word { text: \"cd\" }])\n";
    let (printed, steps) = steps_of("builds-nothing", text, &["run", "main.nz"]);
    assert_eq!(printed, "true\n");
    assert_eq!(steps, ["link", "check", "late check", "lower", "ownership", "engine"]);
}

/// Nobody reads the ranges of numbers there, and they take long.
#[test]
fn only_a_build_looks_for_ranges() {
    let check = ["link", "check", "lower", "ownership", "unread", "warnings"];
    assert_eq!(steps("check-steps", &["check", "main.nz"]).1, check);
    assert_eq!(steps("interface-steps", &["interface", "main.nz"]).1, check);
    let (_, build) = steps("build-steps", &["build", "--rust", "main.nz"]);
    assert!(build.iter().any(|name| name == "ranges"), "{build:?}");
}

/// `run` and a built program stop at the same index, after the same calls.
#[test]
fn an_index_out_of_bounds_stops_at_once() {
    let source = "\
struct Row
  cells: Vector<i64>
  name: String

let at (n: usize) : usize =
  print \"at #{n}\"
  n

let value (n: i64) : i64 =
  print \"value #{n}\"
  n

let main (which: u32) =
  let mut m: Vector<Vector<i64>> = [[1, 2], [3]]
  let mut rows = [Row { cells: [1], name: \"a\" }]
  let none: usize? = None
  let lanes = i32x4.all 1
  let mut text = \"žć\"
  match which with
    | 0 -> m[at 5][at 0] = value 1
    | 1 -> m[at 1][at 7] += value 1
    | 2 -> m[at 5].push (value 1)
    | 3 -> rows[at 0].cells[at 3] = 2
    | 4 -> rows[at 2].cells.push (value 2)
    | 5 -> rows[at 2].name.push_str \"x#{value 2}\"
    | 6 -> print m[at 5][at 0]
    | 7 -> print [value 1, 2][at 3]
    | 8 -> print m[(none |> .unwrap_or 2)][0]
    | 9 -> m[(rows.len |> .max 6)][0] = 1
    | 10 -> m[0][(rows.len |> .max 6 |> .min 5)] += 1
    | 11 -> m[(none |> .unwrap_or 2)].push 1
    | 12 -> print m[0][(none |> .expect \"no place\")]
    | 13 -> print lanes[rows.len + 3]
    | 14 -> print lanes[(none |> .unwrap_or 4)]
    | 15 -> print ((9u32.pow 99) / 2)
    | 16 -> print ((4u8.clamp 3 1) + 1)
    | 17 -> text.insert 1 'x'
    | 18 -> text.insert 9 'x'
    | 19 -> print \"#{text.remove 3}\"
    | 20 -> print \"#{(text.remove 4)}\"
    | _ -> m[at 0].swap (at 0) (at 1)
  print \"#{m:?} #{rows.len}\"
";
    let folder = for_test("indices");
    std::fs::write(folder.join("rows.nz"), source).unwrap();
    let run = |program: &str, args: &[&str]| {
        let out = Command::new(program).args(args).current_dir(&folder).output().unwrap();
        let errors = String::from_utf8_lossy(&out.stderr);
        let error: Vec<&str> = errors.lines().take(2).map(str::trim).collect();
        format!("{}{}", String::from_utf8_lossy(&out.stdout), error.join("\n"))
    };
    let nozomi = env!("CARGO_BIN_EXE_nozomi");
    assert_eq!(run(nozomi, &["build", "rows.nz", "-o", "rows"]), "");
    let built = folder.join("rows");

    for which in 0..22 {
        let which = which.to_string();
        let expected = run(nozomi, &["run", "rows.nz", &which]);
        assert_eq!(run(built.to_str().unwrap(), &[&which]), expected, "case {which}");
    }

    let first = run(nozomi, &["run", "rows.nz", "4"]);
    assert_eq!(first, "at 2\nerror: index 2 is out of bounds for length 1\n--> rows.nz:24:17");
    let piped = run(nozomi, &["run", "rows.nz", "8"]);
    assert_eq!(piped, "error: index 2 is out of bounds for length 2\n--> rows.nz:28:20");
}

#[test]
fn a_crash_with_closed_stderr_still_exits() {
    use std::time::{Duration, Instant};

    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("closed-stderr");
    std::fs::create_dir_all(&folder).unwrap();
    let source = "let main () =
  let xs: Vector<u32> = [1, 2, 3]
  print xs[7]
";
    std::fs::write(folder.join("crash.nz"), source).unwrap();
    let nozomi = || Command::new(env!("CARGO_BIN_EXE_nozomi"));
    let build = nozomi().current_dir(&folder).args(["build", "crash.nz", "-o", "crash"]).output().unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));

    let mut run = nozomi();
    run.args(["run", "crash.nz"]);
    for mut command in [run, Command::new(folder.join("crash"))] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let mut child = command.current_dir(&folder).stderr(writer).spawn().unwrap();
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert_eq!(status.code(), Some(1), "{command:?}");
                break;
            }
            if start.elapsed() > TEST_LIMIT {
                let _ = child.kill();
                child.wait().unwrap();
                panic!("{command:?} hung with closed stderr");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Also when no program has the module.
#[test]
fn an_interface_is_checked_with_its_module() {
    let folder = for_test("check-interface");
    let (module, interface) = (folder.join("shapes.nz"), folder.join("shapes.nzi"));
    std::fs::write(&module, "struct Square\n  side: u32\n\nimpl Square\n  let area &self = self.side * self.side\n")
        .unwrap();
    std::fs::write(&interface, "struct Square\n\nimpl Square\n  val area : &self -> u32\n").unwrap();
    assert_eq!(check(&["check", &interface.to_string_lossy()]), (Some(0), String::new(), String::new()));

    std::fs::write(&interface, "struct Square\n\nimpl Square\n  val area : &self -> u64\n").unwrap();
    let of_module = check(&["check", &module.to_string_lossy()]);
    assert_eq!(of_module.0, Some(1));
    assert_eq!(check(&["check", &interface.to_string_lossy()]), of_module);
}
