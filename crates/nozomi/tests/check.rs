//! `nozomi check <file.nz>`: exit 0 and no output for a good file, exit 1
//! and every error for a broken one.

use std::path::Path;
use std::process::Command;

fn check(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().expect("failed to run nozomi");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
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
    for args in [&["--help"][..], &["build", "--help"], &["fmt", "-h"], &["help"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().expect("run nozomi");
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).starts_with("usage:"));
    }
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
    // literal suffix moving to the binding on line 3. Line 2 is
    // canonical, so it reports nothing.
    let path = fixture("check-noncanonical.nz");
    let (code, stdout, stderr) = check(&["check", "--canonical", &path]);
    assert_eq!(code, Some(1), "stdout: {stdout}\nstderr: {stderr}");
    assert!(
        stdout.contains(&format!("{path}:1:20: error[non-canonical]: `iter_removal`")),
        "unexpected output:\n{stdout}"
    );
    assert!(
        stdout.contains(&format!("{path}:3:10: error[non-canonical]: `literal_suffix_removal`")),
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
    assert!(!is_good && errors.contains("5 errors") && !errors.contains("main.nz"), "{errors}");
    let (is_good, errors) = run("module-errors/private", "vault.nz");
    assert!(!is_good && errors.contains("another file has errors"), "{errors}");
}

/// The interpreter can't run these, so `run` builds them.
#[test]
fn run_builds_what_it_has_to() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/native");
    for entry in std::fs::read_dir(folder).expect("the folder of programs") {
        let path = entry.expect("a file").path();
        if path.extension().is_some_and(|e| e == "nz") {
            let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).arg("run").arg(&path).output().expect("run nozomi");
            if let Ok(error) = std::fs::read_to_string(path.with_extension("err")) {
                let errors = String::from_utf8_lossy(&out.stderr);
                assert!(!out.status.success() && errors.contains(error.trim()), "{}: {errors}", path.display());
                continue;
            }
            let expected = std::fs::read_to_string(path.with_extension("out")).expect("the output it should have");
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "{}", path.display());
        }
    }
}

/// `run` finds them too, before the program does anything.
#[test]
fn run_refuses_ownership_mistakes() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/ownership-errors");
    for entry in std::fs::read_dir(folder).expect("the folder of programs") {
        let path = entry.expect("a file").path();
        if path.extension().is_some_and(|e| e == "nz") {
            let (code, stdout, stderr) = check(&["run", &path.to_string_lossy()]);
            let expected = std::fs::read_to_string(path.with_extension("expect")).expect("the errors it should have");
            assert_eq!((code, stdout.as_str()), (Some(1), ""), "{}", path.display());
            for line in expected.lines() {
                let error = line.split_once(": ").expect("a line number").1;
                assert!(stderr.contains(error), "no {error}:\n{stderr}");
            }
        }
    }
}

/// The interpreter can run what `build` can't compile yet.
#[test]
fn run_allows_what_cant_be_built_yet() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/build-errors");
    for entry in std::fs::read_dir(folder).expect("the folder of programs") {
        let path = entry.expect("a file").path();
        if path.extension().is_some_and(|e| e == "nz") {
            let expected = std::fs::read_to_string(path.with_extension("out")).expect("the output it should have");
            let (code, stdout, stderr) = check(&["run", &path.to_string_lossy()]);
            assert_eq!((code, stdout), (Some(0), expected), "{}: {stderr}", path.display());
        }
    }
}

/// Running a program that `run` had to build doesn't compile it again, until
/// it changes.
#[cfg(unix)]
#[test]
fn run_keeps_what_it_built() {
    use std::os::unix::fs::PermissionsExt;
    let folder = std::env::temp_dir().join(format!("nozomi-kept-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    // A `rustc` that knows its version and can't compile.
    let version = Command::new("rustc").arg("-V").output().unwrap().stdout;
    let script = format!("#!/bin/sh\n[ \"$1\" = -V ] && echo '{}'\n", String::from_utf8_lossy(&version).trim());
    std::fs::write(folder.join("rustc"), script + "exit 0\n").unwrap();
    std::fs::set_permissions(folder.join("rustc"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let program = folder.join("loud.nz");
    let write = |last: &str| {
        let text = "struct Loud\n  name: String\n\nimpl Drop for Loud\n  let drop &mut self = print \"bye\"\n\n";
        std::fs::write(&program, format!("{text}let main (args: Vector<String>) =\n  let l = Loud {{ name: \"x\" }}\n  print \"#{{l.name}} #{{args.join \"-\"}} {last}\"\n")).unwrap();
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
    assert_eq!(run(true), format!("x a-b {one}\nbye\n"));
    assert_eq!(run(false), format!("x a-b {one}\nbye\n"));
    write(&two);
    assert_eq!(run(false), "");
    assert_eq!(run(true), format!("x a-b {two}\nbye\n"));
    let _ = std::fs::remove_dir_all(&folder);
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
    assert_eq!((code, stdout), (Some(0), format!("nozomi {}\n", env!("CARGO_PKG_VERSION"))));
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

let last (bank: &mut Bank) (n: usize) : u32 = if n == 0 then bank.take 9 else last &mut bank (n - 1)

let main () =
  let mut bank = Bank { rows: [1] }
  print (last &mut bank 3)
";
    let folder = std::env::temp_dir().join(format!("nozomi-calls-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("bank.nz");
    std::fs::write(&path, source).unwrap();
    let out =
        Command::new(env!("CARGO_BIN_EXE_nozomi")).args(["run", "bank.nz"]).current_dir(&folder).output().unwrap();
    let errors = String::from_utf8_lossy(&out.stderr);
    let calls = "
  in `Bank.take`, called at bank.nz:7:62
  in `last`, called at bank.nz:7:79, 3 times
  in `last`, called at bank.nz:11:10
";
    assert!(!out.status.success() && errors.ends_with(calls), "{errors}");
    let _ = std::fs::remove_dir_all(&folder);
}
