//! `benches/ai/run.py`: saved answers tried with a new compiler, and the folders
//! that keep answers of another guide or commit apart.

use std::path::Path;
use std::process::Command;

fn in_repo(program: &str, args: &[&str]) -> (bool, String, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = Command::new(program)
        .args(args)
        .current_dir(&root)
        .env("NOZOMI", env!("CARGO_BIN_EXE_nozomi"))
        .output()
        .unwrap_or_else(|e| panic!("cannot run {program}: {e}"));
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn replay_tries_saved_answers_without_a_model() {
    let (ok, out, err) = in_repo("python3", &["benches/ai/run.py", "--replay", "rpn", "bank"]);
    assert!(ok, "{out}{err}");
    assert!(out.lines().next().is_some_and(|l| l.starts_with("commit ")), "{out}");
    assert!(out.lines().any(|l| l.starts_with("answers as written: ") && l.ends_with("/2")), "{out}");
    assert!(out.lines().any(|l| l.starts_with("after `fix`: ") && l.ends_with("/2")), "{out}");
    assert!(out.contains("errors left without an edit:"), "{out}");
}

#[test]
fn another_guide_or_commit_gets_another_folder_and_report() {
    let script = r#"
import sys
sys.path.insert(0, "benches/ai")
import run
one = run.label("nozomi", "guide one")
two = run.label("nozomi", "guide two")
assert one != two, (one, two)
assert run.short_hash("guide one") in one, one
assert run.commit() in one, one
run.commit = lambda: "0000000"
assert run.label("nozomi", "guide one") != one

rows = [
    {"language": "nozomi", "task": "rpn", "solved": True, "problems": [], "written": 1, "read": 1, "characters": 1, "dollars": 0.0, "fixed": True},
]
run.report(rows, "guide one")
"#;
    let (ok, out, err) = in_repo("python3", &["-c", script]);
    assert!(ok, "{out}{err}");
    assert!(out.contains("after `fix`"), "{out}");
    assert!(out.contains("1/1"), "{out}");
    assert!(out.lines().next().is_some_and(|l| l.starts_with("guide ") && l.contains(", commit 0000000")), "{out}");
}
