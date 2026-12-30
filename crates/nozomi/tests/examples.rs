//! `examples/task_list`, `examples/logs`, `examples/notes`, `examples/shortener`, `examples/teas` and
//! `examples/room`, whose tests need no terminal and only this computer's own network.

use nozomi_compiler::disk::run_within;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// A copy of the example. The crates stay in its `target`, so they are built only once.
fn example(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let (from, to) = (root.join("examples").join(name), root.join("target/examples-tested").join(name));
    fs::create_dir_all(to.join("src")).unwrap();

    for folder in ["", "src"] {
        for entry in fs::read_dir(from.join(folder)).unwrap().map(Result::unwrap) {
            if entry.file_type().unwrap().is_file() {
                fs::copy(entry.path(), to.join(folder).join(entry.file_name())).unwrap();
            }
        }
    }

    to
}

/// Did it end well, and what did it print? The first time it builds many crates.
fn run(command: &mut Command) -> (bool, String) {
    let out = run_within(command, Duration::from_secs(1500)).unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

/// Its `package.lock` has to be up to date: a change of the copy would be lost.
fn tests_pass(folder: &Path) {
    let (is_good, out) = run(Command::new(env!("CARGO_BIN_EXE_nozomi")).args(["test", "--locked"]).current_dir(folder));
    assert!(is_good && out.ends_with(" tests passed\n"), "{out}");
}

#[test]
fn the_task_list_draws_itself() {
    tests_pass(&example("task_list"));
}

/// What it prints isn't a terminal, so there are no colours.
#[test]
fn the_logs_are_read_in_parts() {
    let folder = example("logs");
    tests_pass(&folder);

    let mut build = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    let (is_built, out) = run(build.args(["build", "--locked", "-o", "target/logs"]).current_dir(&folder));
    assert!(is_built, "{out}");

    let logs = |args: &[&str]| run(Command::new(folder.join("target/logs")).args(args).current_dir(&folder));
    let (is_read, out) = logs(&["stats", "sample.log"]);
    assert!(is_read && out.starts_with("13 lines, 2 of them have another form\n"), "{out}");
    let one = "2026-12-29T10:15:40Z WARN db: the query for order 18 took=340ms\n";
    assert_eq!(logs(&["find", "order 18", "sample.log", "--level", "warn"]), (true, one.into()));
    assert_eq!(logs(&["find", "-c", "took=", "sample.log"]), (true, "6\n".into()));
    let (is_read, out) = logs(&["top", "sample.log", "-n", "1"]);
    assert!(is_read && out.trim_start().starts_with("4 the query for order "), "{out}");
    let (is_read, out) = logs(&["stats", "no.log"]);
    assert!(!is_read && out.contains("No such file"), "{out}");
}

#[test]
fn the_notes_can_be_found_again() {
    let folder = example("notes");
    tests_pass(&folder);

    let mut build = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    let (is_built, out) = run(build.args(["build", "-o", "target/notes"]).current_dir(&folder));
    assert!(is_built, "{out}");

    let file = folder.join("target/notes.db");
    _ = fs::remove_file(&file);
    let notes = |args: &[&str]| run(Command::new(folder.join("target/notes")).args(args).env("NOTES_FILE", &file));
    assert_eq!(notes(&["add", "Buy", "green", "tea", "--tag", "shop"]), (true, "note 1\n".into()));
    let (is_found, out) = notes(&["search", "tea"]);
    assert!(is_found && out.contains("Buy green tea #shop\n      Buy green [tea]\n"), "{out}");
    assert_eq!(notes(&["show", "7"]), (false, "error: there is no note #7\n".into()));
}

#[test]
fn the_shortener_answers() {
    answers("shortener");
}

#[test]
fn the_handlers_of_axum_answer() {
    answers("teas");
}

#[test]
fn the_measurements_go_out_live() {
    tests_pass(&example("room"));
}

fn answers(name: &str) {
    let folder = example(name);
    let listed = fs::read_to_string(folder.join("package.toml")).unwrap();
    // The copy is one folder deeper, below `target`.
    fs::write(folder.join("package.toml"), listed.replace("../../packages/", "../../../packages/")).unwrap();
    tests_pass(&folder);
}

/// It uses the SQLite of the system, which not every computer has.
#[test]
fn the_nearest_cities_come_from_sqlite() {
    let has_sqlite = Command::new("pkg-config").args(["--exists", "sqlite3"]).status().is_ok_and(|s| s.success());

    if !has_sqlite {
        eprintln!("skipped: `pkg-config` finds no `sqlite3`");
        return;
    }

    let folder = example("cities");
    tests_pass(&folder);
    let near = run(Command::new(env!("CARGO_BIN_EXE_nozomi")).args(["run", "--", "Zagreb"]).current_dir(&folder));
    assert_eq!(near, (true, "   268 km  Vienna\n   289 km  Sarajevo\n  2200 km  Lisbon\n".into()));
}
