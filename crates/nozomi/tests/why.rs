//! `nozomi why`: which checks stay in a function, and why.

use nozomi_compiler::disk::for_test;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The output, or the error, of a run in this folder.
fn nozomi(folder: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).current_dir(folder).output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();

    match out.status.success() {
        true => Ok(text(&out.stdout)),
        false => Err(text(&out.stderr)),
    }
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A project with a module, whose main file is `src/main.nz`.
fn project() -> PathBuf {
    let folder = for_test("why");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("package.toml"), "[package]\nname = \"shop\"\n").unwrap();
    let main =
        "mod Hash\n\nlet twice (n: u32) = n * 2\n\nlet main (n: u32) = print \"#{Hash.checksum [1, 2]} #{twice n}\"\n";
    std::fs::write(folder.join("src/main.nz"), main).unwrap();
    let hash = "let checksum (xs: &Vector<u32>) : u32 =\n  let mut sum: u32 = 7\n\n  for x in xs\n    sum = sum * 31 + x\n\n  sum\n";
    std::fs::write(folder.join("src/hash.nz"), hash).unwrap();
    folder
}

#[test]
fn it_shows_the_checks_of_a_benchmark() {
    let found = nozomi(&repository(), &["why", "main", "benches/fannkuch.nz"]).unwrap();
    assert!(found.starts_with("`main` keeps "), "{found}");
    let left = "benches/fannkuch.nz:19:7: overflow in `left -= 1`\n    nothing shows that `left` is at least 1: a test for `left >= 1` before it removes the check\n";
    assert!(found.contains(left), "{found}");
    // `low < high`, so there is always a number after `low`.
    assert!(!found.contains("`low += 1`"), "{found}");
}

#[test]
fn it_looks_at_a_project_and_its_modules() {
    let folder = project();
    let all = nozomi(&folder, &["why"]).unwrap();
    let names: Vec<&str> = all.lines().filter_map(|l| l.split_whitespace().nth(2)).collect();
    assert!(names.contains(&"checksum") && names.contains(&"twice") && !names.contains(&"main"), "{all}");

    for args in [&["why", "checksum"][..], &["why", "checksum", "src/hash.nz"]] {
        let found = nozomi(&folder, args).unwrap();
        assert!(found.starts_with("`checksum` keeps 2 checks in loops\n"), "{found}");
        assert!(found.contains("src/hash.nz:5:11: overflow in `sum * 31`\n"), "{found}");
    }

    let twice = nozomi(&folder, &["why", "twice"]).unwrap();
    assert!(twice.starts_with("`twice` keeps 1 check, and none in a loop\n"), "{twice}");
    let main = nozomi(&folder, &["why", "main"]).unwrap();
    assert_eq!(main, "`main` keeps no overflow or index checks\n");
}

#[test]
fn it_says_what_is_wrong_with_the_command() {
    let folder = project();
    let error = nozomi(&folder, &["why", "chekcsum"]).unwrap_err();
    assert_eq!(error, "error: there is no function `chekcsum` in `src/main.nz`\n  = help: did you mean `checksum`?\n");
    let error = nozomi(&folder, &["why", "twice", "src/hash.nz"]).unwrap_err();
    assert!(error.contains("there is no function `twice` in `src/hash.nz`"), "{error}");
    assert!(nozomi(&folder, &["why", "--all"]).unwrap_err().contains("no `--all`"));
}
