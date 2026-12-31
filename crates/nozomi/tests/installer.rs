//! `packaging/install.sh`: it downloads and checks a release archive, and the program it
//! installs makes and runs a project without the repository.

// Every test here runs `packaging/install.sh` with `/bin/sh`.
#![cfg(unix)]

use nozomi_compiler::disk::for_test;
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/install.sh")
}

fn host_target() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        (os, arch) => panic!("no release archive for {os} {arch}"),
    }
}

fn sha256_file(path: &Path) -> String {
    for (tool, args) in [("sha256sum", &[][..]), ("shasum", &["-a", "256"][..])] {
        if let Ok(out) = Command::new(tool).args(args).arg(path).output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                return text.split_whitespace().next().expect("a digest").to_string();
            }
        }
    }
    panic!("neither sha256sum nor shasum is available");
}

/// A `PATH` with the tools of the installer, and no `rustc`.
fn tools_without_rustc(folder: &Path) -> PathBuf {
    let bin = folder.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let names = [
        "uname",
        "mktemp",
        "sed",
        "curl",
        "tar",
        "gzip",
        "awk",
        "sha256sum",
        "shasum",
        "mkdir",
        "cp",
        "chmod",
        "mv",
        "rm",
    ];

    for name in names {
        if let Some(tool) = folders.iter().map(|folder| folder.join(name)).find(|tool| tool.is_file()) {
            symlink(tool, bin.join(name)).unwrap();
        }
    }

    bin
}

/// An archive of `binary`, named for this computer, and its `SHA256SUMS`.
fn release(folder: &Path, binary: &Path) -> PathBuf {
    let dist = folder.join("dist");
    let stage = folder.join("stage");
    fs::create_dir_all(&dist).unwrap();
    fs::create_dir_all(&stage).unwrap();
    fs::copy(binary, stage.join("nozomi")).unwrap();
    fs::set_permissions(stage.join("nozomi"), fs::Permissions::from_mode(0o755)).unwrap();
    let archive = dist.join(format!("nozomi-{}.tar.gz", host_target()));
    let tar = Command::new("tar").args(["-czf"]).arg(&archive).arg("-C").arg(&stage).arg("nozomi").output().unwrap();
    assert!(tar.status.success(), "{}", String::from_utf8_lossy(&tar.stderr));
    let name = archive.file_name().unwrap().to_str().unwrap();
    fs::write(dist.join("SHA256SUMS"), format!("{}  {name}\n", sha256_file(&archive))).unwrap();
    dist
}

fn install(folder: &Path, bin: &Path, base: &Path, name: &str) -> (Option<i32>, String, String) {
    let install_dir = folder.join(name);
    let home = folder.join("home");
    fs::create_dir_all(&home).unwrap();
    let out = Command::new("/bin/sh")
        .arg(script())
        .env("PATH", bin)
        .env("HOME", &home)
        .env("NOZOMI_INSTALL_DIR", &install_dir)
        .env("NOZOMI_DOWNLOAD_BASE", format!("file://{}", base.display()))
        .output()
        .unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    (out.status.code(), text(out.stdout), text(out.stderr))
}

#[test]
fn installs_without_the_repository_and_makes_a_project() {
    let folder = for_test("installer-works");
    let bin = tools_without_rustc(&folder);
    let dist = release(&folder, Path::new(env!("CARGO_BIN_EXE_nozomi")));
    let install_dir = folder.join("installed");
    let (code, out, err) = install(&folder, &bin, &dist, "installed");
    assert_eq!(code, Some(0), "stdout: {out}\nstderr: {err}");
    assert!(out.contains(&format!("Installed nozomi to {}/nozomi", install_dir.display())), "{out}");
    assert!(out.contains("Note: `rustc` was not found on PATH."), "{out}");
    assert!(out.contains("nozomi toolchain install"), "{out}");

    let nozomi = install_dir.join("nozomi");
    let work = folder.join("work");
    fs::create_dir_all(&work).unwrap();
    let run = |args: &[&str]| {
        let out =
            Command::new(&nozomi).args(args).current_dir(&work).env("PATH", &bin).env("HOME", &work).output().unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    assert_eq!(
        run(&["new", "hello"]),
        (Some(0), "made the project `hello`\nrun it with `cd hello` and `nozomi run`\n".into(), "".into())
    );
    let hello = work.join("hello");
    let out =
        Command::new(&nozomi).arg("run").current_dir(&hello).env("PATH", &bin).env("HOME", &work).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.stdout, b"Hello, world!\n");
}

#[test]
fn refuses_a_different_archive() {
    let folder = for_test("installer-checksum");
    let bin = tools_without_rustc(&folder);
    let fake = folder.join("fake-nozomi");
    fs::write(&fake, "#!/bin/sh\necho nozomi\n").unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let dist = release(&folder, &fake);
    let name = format!("nozomi-{}.tar.gz", host_target());

    fs::write(dist.join("SHA256SUMS"), format!("{}  {name}\n", "0".repeat(64))).unwrap();
    let (code, out, err) = install(&folder, &bin, &dist, "wrong");
    assert_eq!(code, Some(1), "stdout: {out}\nstderr: {err}");
    assert!(err.contains(&format!("checksum mismatch for {name}: expected {}, got ", "0".repeat(64))), "{err}");
    assert!(!folder.join("wrong/nozomi").exists());

    fs::write(dist.join("SHA256SUMS"), "another.tar.gz  0000\n").unwrap();
    let (code, _, err) = install(&folder, &bin, &dist, "missing");
    assert_eq!(code, Some(1));
    assert!(err.contains(&format!("no checksum entry for {name} in SHA256SUMS")), "{err}");
    assert!(!folder.join("missing/nozomi").exists());
}

#[test]
fn says_how_to_build_from_source_when_the_download_fails() {
    let folder = for_test("installer-no-release");
    let bin = tools_without_rustc(&folder);
    let empty = folder.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let (code, _, err) = install(&folder, &bin, &empty, "nothing");
    assert_eq!(code, Some(1));
    assert!(err.contains("failed to download") && err.contains("build from source"), "{err}");
    assert!(!folder.join("nothing/nozomi").exists());
}
