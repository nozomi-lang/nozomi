//! A word that is not a command says which command may have been meant.

use std::process::Command;

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().expect("run nozomi");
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
