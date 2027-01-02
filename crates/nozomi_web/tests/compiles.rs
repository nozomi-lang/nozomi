//! The compiler also has to compile for a web page, which has no files and no other programs.

use std::path::Path;
use std::process::Command;

const TARGET: &str = "wasm32-unknown-unknown";

#[test]
fn it_compiles_for_a_web_page() {
    let found = Command::new("rustc").args(["--print", "target-libdir", "--target", TARGET]).output().unwrap();

    if !Path::new(String::from_utf8_lossy(&found.stdout).trim()).is_dir() {
        eprintln!("skipped: `{TARGET}` isn't installed: `rustup target add {TARGET}`");
        return;
    }

    let check = ["check", "--offline", "--quiet", "--lib", "--target", TARGET];
    let out = Command::new(env!("CARGO")).args(check).current_dir(env!("CARGO_MANIFEST_DIR")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}
