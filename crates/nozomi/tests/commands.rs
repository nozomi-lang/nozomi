//! A word that is not a command says which command may have been meant.

use nozomi_compiler::disk::for_test;
use std::path::Path;
use std::process::Command;

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().expect("run nozomi");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn run_in(folder: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).current_dir(folder).output().expect("run nozomi");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_wrong_command_suggests_the_right_one() {
    for args in [&["biuld"][..], &["biuld", "app.nz"]] {
        let (code, stdout, stderr) = run(args);
        assert_eq!(code, Some(1), "{args:?}: {stderr}");
        assert_eq!(stdout, "", "{args:?}");
        assert_eq!(stderr, "error: there is no command `biuld`\n  = help: did you mean `build`?\n", "{args:?}");
    }
}

#[test]
fn a_word_far_from_every_command_guesses_none() {
    let (code, stdout, stderr) = run(&["xyz"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(stdout, "");
    assert_eq!(stderr, "error: there is no command `xyz`\n  = help: `nozomi --help` lists them\n");
}

#[test]
fn a_file_still_runs_as_a_program() {
    let path = format!("{}/tests/fixtures/check-good.nz", env!("CARGO_MANIFEST_DIR"));
    let (code, stdout, stderr) = run(&[&path]);
    assert_eq!(code, Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert_eq!(stdout, "");
    assert_eq!(stderr, "");
}

#[test]
fn a_wrong_option_is_refused_by_every_command() {
    let folder = for_test("commands-wrong-options");
    let file = folder.join("app.nz");
    std::fs::write(&file, "let main () = print \"ok\"\n").unwrap();
    let path = file.to_string_lossy().into_owned();
    let cases = [
        ("build", &["build", "--relase", &path][..], "`nozomi build` has no `--relase`"),
        ("build", &["build", "--check-unsafe", &path], "`nozomi build` has no `--check-unsafe`"),
        ("build", &["build", "--foo", &path], "`nozomi build` has no `--foo`"),
        ("build", &["build", "--debg", &path], "`nozomi build` has no `--debg`; did you mean `--debug`?"),
        (
            "build",
            &["build", "--target-cu=native", &path],
            "`nozomi build` has no `--target-cu=native`; did you mean `--target-cpu`?",
        ),
        (
            "build",
            &["build", "--crate", "--chekc", &path, "-o", "out"],
            "`nozomi build` has no `--chekc`; did you mean `--check`?",
        ),
        ("run", &["run", "--relase", &path], "`nozomi run` has no `--relase`"),
        (
            "run",
            &["run", "--check-unsfe", &path],
            "`nozomi run` has no `--check-unsfe`; did you mean `--check-unsafe`?",
        ),
        ("run", &["run", "--check-unsafe", "--foo", &path], "`nozomi run` has no `--foo`"),
        ("check", &["check", "--foo", &path], "`nozomi check` has no `--foo`"),
        ("check", &["check", "--pedantic", &path], "`nozomi check` has no `--pedantic`"),
        ("check", &["check", "--canoncal", &path], "`nozomi check` has no `--canoncal`; did you mean `--canonical`?"),
        ("fmt", &["fmt", "--foo", &path], "`nozomi fmt` has no `--foo`"),
        ("fmt", &["fmt", "--canonical", &path], "`nozomi fmt` has no `--canonical`"),
        ("lint", &["lint", "--foo", &path], "`nozomi lint` has no `--foo`"),
        ("lint", &["lint", "--pedntic", &path], "`nozomi lint` has no `--pedntic`; did you mean `--pedantic`?"),
        ("fix", &["fix", "--foo", &path], "`nozomi fix` has no `--foo`"),
        ("fix", &["fix", "--allow-drty", &path], "`nozomi fix` has no `--allow-drty`; did you mean `--allow-dirty`?"),
        ("types", &["types", "--foo", &path], "`nozomi types` has no `--foo`"),
        ("types", &["types", "--json", &path], "`nozomi types` has no `--json`"),
    ];

    for (cmd, args, expected) in cases {
        let (code, stdout, stderr) = run(args);
        assert_eq!(code, Some(1), "{cmd} {args:?}: stdout={stdout} stderr={stderr}");
        assert_eq!(stdout, "", "{cmd} {args:?}");
        assert_eq!(stderr, format!("error: {expected}\n"), "{cmd} {args:?}");
    }

    let (code, stdout, stderr) = run(&["test", "--promte"]);
    assert_eq!(code, Some(1), "test --promte: {stderr}");
    assert_eq!(stdout, "");
    assert_eq!(stderr, "`nozomi test` has no `--promte`; did you mean `--promote`?\n");
}

#[test]
fn run_passes_arguments_after_the_file_or_dashes_to_the_program() {
    let folder = for_test("commands-run-args");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("package.toml"), "[package]\nname = \"args\"\nversion = \"0.1.0\"\n").unwrap();
    let program = "let main ~(anything = false) (args: Vector<String>) =\n  print \"#{anything}\"\n  for a in args\n    print a\n";
    let file = folder.join("src/main.nz");
    std::fs::write(&file, program).unwrap();
    let file_str = file.to_string_lossy().into_owned();

    let (code, stdout, stderr) = run(&["run", &file_str, "--anything", "--", "--relase"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(stdout, "true\n--relase\n");

    let (code, stdout, stderr) = run(&["run", &file_str, "--help"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(stdout.starts_with("usage: main "), "{stdout}");

    let (code, stdout, stderr) = run_in(&folder, &["run", "--", "--anything", "--", "--relase"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(stdout, "true\n--relase\n");

    let (code, stdout, stderr) = run_in(&folder, &["run", "--", "--help"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert!(stdout.starts_with("usage: main "), "{stdout}");

    let (code, stdout, stderr) = run_in(&folder, &["run", "--locked", "--offline", "--", "--anything"]);
    assert_eq!(code, Some(0), "stderr: {stderr}");
    assert_eq!(stdout, "true\n");

    // Before the file or `--`, a wrong option in a project is still refused.
    let (code, stdout, stderr) = run_in(&folder, &["run", "--relase"]);
    assert_eq!(code, Some(1), "stdout: {stdout} stderr: {stderr}");
    assert_eq!(stderr, "error: `nozomi run` has no `--relase`\n");
}

#[test]
fn documented_options_of_each_command_still_work() {
    let folder = for_test("commands-valid-options");
    let file = folder.join("app.nz");
    std::fs::write(&file, "let main () = print \"ok\"\n").unwrap();
    let path = file.to_string_lossy().into_owned();

    for args in [
        &["build", "--rust", &path][..],
        &["build", "--locked", "--offline", "--rust", &path],
        &["run", "--locked", "--offline", &path],
        &["check", "--canonical", "--json", "--locked", "--offline", &path],
        &["lint", "--pedantic", "--canonical", "--json", &path],
        &["fmt", &path],
        &["fix", "--allow-dirty", &path],
        &["types", &path],
    ] {
        let (code, stdout, stderr) = run(args);
        assert_eq!(code, Some(0), "{args:?}: stdout={stdout}\nstderr={stderr}");
    }
}
