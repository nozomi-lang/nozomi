//! `tests/popular-crates`: a small program for each of the crates that are used most. They download
//! and build hundreds of crates, so this runs only when somebody asks for it:
//!
//! ```sh
//! cargo test -p nozomi --test popular_crates -- --ignored
//! ```

use nozomi_compiler::disk::{for_test, run_within};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// Its programs are checked, run and built, and print what is in `main.out` both times.
fn work_everywhere(group: &str) {
    let all = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/popular-crates").canonicalize().unwrap();
    let to = for_test("popular");

    for folder in [group, "own", "own/src"] {
        fs::create_dir(to.join(folder)).unwrap();

        for entry in fs::read_dir(all.join(folder)).unwrap().map(Result::unwrap) {
            if entry.file_type().unwrap().is_file() {
                fs::copy(entry.path(), to.join(folder).join(entry.file_name())).unwrap();
            }
        }
    }

    let folder = to.join(group);
    let right = fs::read_to_string(folder.join("main.out")).unwrap();

    let run = |command: &mut Command| {
        let out = run_within(command.current_dir(&folder), Duration::from_secs(1500)).unwrap();
        let (shown, said) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{shown}{said}");
        shown.into_owned()
    };
    let nozomi = |args: &[&str]| run(Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args));

    nozomi(&["check", "--locked", "main.nz"]);
    assert_eq!(nozomi(&["run", "--locked", "main.nz"]), right);
    nozomi(&["build", "--locked", "-o", "all", "main.nz"]);
    assert_eq!(run(&mut Command::new(folder.join("all"))), right);
}

#[test]
#[ignore = "builds many crates"]
fn crates_for_bytes() {
    work_everywhere("bytes");
}

#[test]
#[ignore = "builds many crates"]
fn crates_for_data() {
    work_everywhere("data");
}

#[test]
#[ignore = "builds many crates"]
fn crates_for_json() {
    work_everywhere("json");
}

#[test]
#[ignore = "builds many crates"]
fn crates_for_systems() {
    work_everywhere("system");
}

#[test]
#[ignore = "builds many crates"]
fn crates_for_texts() {
    work_everywhere("texts");
}

#[test]
#[ignore = "builds many crates"]
fn crates_for_values() {
    work_everywhere("values");
}

#[test]
#[ignore = "builds many crates"]
fn crates_that_wait() {
    work_everywhere("waiting");
}
