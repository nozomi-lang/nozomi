//! `packages/http`, against servers on this computer that its tests start.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();

    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let (path, name) = (entry.path(), entry.file_name());

        match entry.file_type().unwrap().is_dir() {
            true if name == "target" => {}
            true => copy(&path, &to.join(name)),
            false => _ = fs::copy(&path, to.join(name)).unwrap(),
        }
    }
}

/// Did it end well, and what did it print?
fn nozomi(folder: &Path, args: &[&str]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    command.args(args).current_dir(folder);
    command.env("SSL_CERT_FILE", folder.join("tests/certificates/trusted.pem"));
    let out = command.output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

/// The crates stay in `target`, so they are built only once.
fn package() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let folder = root.join("target/http-package");
    copy(&root.join("packages/http"), &folder);
    folder
}

#[test]
fn the_http_package_works_with_good_and_bad_servers() {
    let package = package();
    // It also runs those of the program in `tests`.
    let (is_good, out) = nozomi(&package, &["test"]);
    assert!(is_good && out.ends_with(" tests passed\n"), "{out}");

    // As a release build, too.
    let tests = package.join("tests");
    let (is_built, out) = nozomi(&tests, &["build", "-o", "target/read"]);
    assert!(is_built, "{out}");
    let run = Command::new(tests.join("target/read")).arg("http://127.0.0.1:1/").output().unwrap();
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("error: Net Refused"), "{run:?}");
}
