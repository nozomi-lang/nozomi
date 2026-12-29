//! `packages/http` and `examples/links`, against servers on this computer that their tests start.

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

/// `examples/links`, with the package that it uses where it looks for it.
fn link_checker() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let folder = root.join("target/links-example");
    copy(&root.join("packages/http"), &folder.join("packages/http"));
    copy(&root.join("examples/links"), &folder.join("examples/links"));
    folder.join("examples/links")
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

#[test]
fn the_link_checker_finds_dead_links() {
    let links = link_checker();
    let (is_good, out) = nozomi(&links, &["test"]);
    assert!(is_good && out.ends_with(" tests passed\n"), "{out}");

    let pages = links.join("target/pages");
    fs::create_dir_all(&pages).unwrap();
    fs::write(pages.join("a.md"), "# One\n\n[good](a.md#one) [gone](b.md)\n\n`[code](c.md)`\n").unwrap();
    let said = "checked 2 links in 1 files, 1 broken\n";

    let (is_good, out) = nozomi(&links, &["run", "--", "target/pages"]);
    assert!(!is_good && out.contains(":3: b.md: ") && out.contains(said), "{out}");

    // The same library, called from Rust. `build.rs` asks `nozomi` for the crate.
    let mut cargo = Command::new("cargo");
    cargo.args(["run", "--offline", "--quiet", "--", "../target/pages"]).current_dir(links.join("caller"));
    let out = cargo.env("NOZOMI", env!("CARGO_BIN_EXE_nozomi")).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success() && text.contains(":3: b.md: ") && text.contains(said), "{out:?}");
}
