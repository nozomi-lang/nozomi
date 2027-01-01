//! The version that `nozomi --version` says: with the commit, unless this is a release.

use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    // A debug build is for the tests, and would be compiled again after each commit.
    let is_for_use = env::var("PROFILE").is_ok_and(|profile| profile == "release");
    let commit = is_for_use.then(|| commit(&version)).flatten();
    let whole = commit.map_or(version.clone(), |commit| format!("{version} ({commit})"));
    println!("cargo::rustc-env=NOZOMI_VERSION={whole}");
}

/// The commit of the source, if that is from Git and has no tag for this version.
fn commit(version: &str) -> Option<String> {
    let root = Path::new(&env::var_os("CARGO_MANIFEST_DIR")?).join("../..").canonicalize().ok()?;
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).current_dir(&root).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };

    // An unpacked archive can be in a folder of another repository.
    if Path::new(&git(&["rev-parse", "--show-toplevel"])?).canonicalize().ok()? != root {
        return None;
    }

    // Git writes a line there when the commit is another one.
    let log = root.join(git(&["rev-parse", "--git-path", "logs/HEAD"])?);

    if log.exists() {
        println!("cargo::rerun-if-changed={}", log.display());
    }

    let is_release = git(&["tag", "--points-at", "HEAD"])?.lines().any(|tag| tag == format!("v{version}"));
    (!is_release).then(|| git(&["rev-parse", "--short=9", "HEAD"])).flatten()
}
