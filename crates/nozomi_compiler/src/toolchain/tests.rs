//! These use small archives in a folder, and never the network.

use super::install::TARGETS;
#[cfg(unix)]
use super::install::{folder_name, Archive};
use super::*;
#[cfg(unix)]
use crate::disk::for_test;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{symlink, PermissionsExt};
#[cfg(unix)]
use std::path::Path;

/// A folder that has the "server" in it, the programs on `PATH`, and a place
/// for Nozomi's own files with a space in its name. Its programs are shell scripts.
#[cfg(unix)]
struct Place {
    root: PathBuf,
    system: System,
}

#[cfg(unix)]
fn script(file: &Path, text: &str) {
    fs::write(file, format!("#!/bin/sh\n{text}\n")).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
const NEW: &str = "echo 'rustc 1.100.1 (made for a test)'";

#[cfg(unix)]
impl Place {
    /// `PATH` has a linker and what `install` runs, but no Rust.
    fn new(name: &str) -> Place {
        let root = for_test(&format!("toolchain-{name}"));
        let (server, bin) = (root.join("server"), root.join("bin"));
        fs::create_dir_all(&server).unwrap();
        fs::create_dir_all(&bin).unwrap();
        let real = System::here();

        for tool in ["curl", "tar", "xz"] {
            real.which(tool).inspect(|path| symlink(path, bin.join(tool)).unwrap());
        }

        script(&bin.join("cc"), "");
        let archives = vec![
            archive(&server, "rustc", &["bin", "lib"], &[("bin/rustc", NEW), ("lib/driver", ""), ("share/doc", "")]),
            archive(&server, "cargo", &["bin"], &[("bin/cargo", "echo \"$RUSTC|$CARGO_HOME|$(command -v rustc)\"")]),
        ];
        let release = Release { url: format!("file://{}", server.display()), protocol: "=file", disk: 3, archives };
        let system = System {
            path: bin.into(),
            folder: Some(root.join("my files/nozomi")),
            release: Some(release),
            has_terminal: false,
            reason: None,
        };
        Place { root, system }
    }

    fn program(&self, name: &str, text: &str) {
        let file = self.root.join("bin").join(name);
        let _ = fs::remove_file(&file);
        script(&file, text);
    }

    fn folder(&self) -> &Path {
        self.system.folder.as_deref().unwrap()
    }

    fn release(&mut self) -> &mut Release {
        self.system.release.as_mut().unwrap()
    }

    /// The Rust it finds, or the error, and what a person sees.
    fn find(&self, needs: Needs, answers: Option<&str>) -> (Result<Rust, String>, String) {
        let mut answers = answers.map(str::as_bytes);
        let mut said = Vec::new();
        let found =
            self.system.find(self.system.on_path(), needs, answers.as_mut().map(|a| a as &mut dyn BufRead), &mut said);
        (found, String::from_utf8(said).unwrap())
    }

    fn install(&self) -> Result<PathBuf, String> {
        self.system.install(&mut Vec::new())
    }

    /// Neither a Rust nor a part of one.
    fn is_empty(&self) -> bool {
        self.system.own().is_none() && !self.folder().exists()
    }
}

/// Like those of Rust: `rustc-1/rustc/bin/rustc`, next to files that nobody needs.
#[cfg(unix)]
fn archive(server: &Path, part: &str, keep: &'static [&'static str], files: &[(&str, &str)]) -> Archive {
    let name = format!("{part}-1");

    for (file, text) in files {
        let file = server.join(&name).join(part).join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        script(&file, text);
    }

    let file = server.join(format!("{name}.tar.xz"));
    let made = Command::new("tar").arg("-cf").arg(&file).arg("-C").arg(server).arg(&name).status().unwrap();
    assert!(made.success());
    let bytes = fs::read(&file).unwrap();
    let sum = sha256::sha256(&bytes[..]).unwrap();
    Archive { name, part: part.into(), keep, size: bytes.len() as u64, sum }
}

#[test]
#[cfg(unix)]
fn without_a_person_it_says_what_to_run() {
    let mut place = Place::new("error");
    place.release().archives[0].size = 96_100_000;
    let error = "building needs the Rust compiler, which isn't installed: \
                 `nozomi toolchain install` downloads Rust for Nozomi only (97 MB)";
    let (found, said) = place.find(Needs::Rustc, None);
    assert_eq!((found.unwrap_err().as_str(), said.as_str()), (error, ""));
    assert!(place.is_empty());
}

#[test]
#[cfg(unix)]
fn a_no_installs_nothing() {
    let place = Place::new("no");
    let question = "Building needs the Rust compiler, which isn't installed.\n\
                    Download Rust 1.100.1 for Nozomi only? (1 MB, and 3 MB on the disk) [Y/n] ";
    for answer in ["n\n", "No\n", " NO \n", "n"] {
        let (found, said) = place.find(Needs::Rustc, Some(answer));
        assert!(found.unwrap_err().contains("`nozomi toolchain install`"));
        assert_eq!(said, question);
    }

    // The end of the input is a no, and anything unclear asks again.
    let (found, said) = place.find(Needs::Rustc, Some(""));
    assert!(found.is_err() && said == format!("{question}\n"));
    let (found, said) = place.find(Needs::Rustc, Some("what\nyess\nn\ny\n"));
    assert!(found.is_err() && said == question.repeat(3));
    assert!(place.is_empty());
}

#[test]
#[cfg(unix)]
fn after_a_yes_the_build_has_its_rust() {
    for (name, answer) in [("enter", "\n"), ("y", "y\n"), ("yes", "maybe\nYES\n")] {
        let place = Place::new(name);
        let (found, _) = place.find(Needs::Crates, Some(answer));
        let rust = found.unwrap();
        assert_eq!(rust.version, "rustc 1.100.1 (made for a test)");
        let folder = place.folder().join(folder_name());
        assert_eq!(rust.own.as_ref(), Some(&folder));
        let mut files: Vec<_> = fs::read_dir(&folder).unwrap().map(|f| f.unwrap().file_name()).collect();
        files.sort();
        assert_eq!(files, ["bin", "lib"], "the archives are gone, and what nobody needs isn't there");
        // The next one doesn't ask.
        assert_eq!(place.find(Needs::Rustc, Some("n\n")).1, "");
    }
}

#[test]
#[cfg(unix)]
fn its_cargo_uses_its_rustc() {
    let place = Place::new("cargo");
    place.program("rustc", "echo 'rustc 1.90.0 (old)'");
    place.program("cargo", "echo wrong");
    place.program("rustdoc", "");
    place.install().unwrap();
    let rust = place.find(Needs::Crates, None).0.unwrap();
    let out = rust.cargo().output().unwrap().stdout;
    let own = place.folder().join(folder_name());
    let rustc = own.join("bin/rustc");
    let expected = format!("{}|{}|{}\n", rustc.display(), own.join("home").display(), rustc.display());
    assert_eq!(String::from_utf8(out).unwrap(), expected);
    // What the one on `PATH` can do, it does.
    assert!(place.find(Needs::Rustc, None).0.unwrap().own.is_none());
}

/// Each question takes as long as the start of a program.
#[test]
#[cfg(unix)]
fn a_rust_is_asked_once_for_its_system() {
    let place = Place::new("asked");
    let count = place.root.join("count");
    let about = "echo 'rustc 1.100.1 (a)'; echo 'host: x86_64-unknown-linux-gnu'; echo 'LLVM version: 23.1.5'";
    place.program("rustc", &format!("echo \"$*\" >> '{}'\n{about}", count.display()));
    let rust = place.find(Needs::Rustc, None).0.unwrap();
    assert_eq!((&*rust.version, &*rust.host().unwrap()), ("rustc 1.100.1 (a)", "x86_64-unknown-linux-gnu"));
    assert_eq!(fs::read_to_string(count).unwrap(), "-vV\n");
}

#[test]
#[cfg(unix)]
fn an_old_rust_gets_the_same_offer() {
    let place = Place::new("old");
    let refused = |needs: Needs| place.find(needs, None).0.map(|r| r.version).unwrap_err();
    place.program("rustc", "echo 'rustc 1.84.1 (e71f9a9a9 2025-01-27)'");
    assert!(refused(Needs::Rustc).starts_with("building needs `rustc` 1.85 or newer, and this one is 1.84.1: `nozomi"));
    place.program("rustc", "echo 'rustc 1.94.0-nightly (8d670b93d 2025-12-31)'");
    assert!(place.find(Needs::Rustc, None).0.is_ok());
    assert!(
        refused(Needs::Crates).starts_with("Rust crates need `rustc` 1.95 or newer, and this one is 1.94.0: `nozomi")
    );
    // `rustup` without a Rust.
    place.program("rustc", "exit 1");
    assert!(refused(Needs::Rustc).contains("the `rustc` on `PATH` doesn't work"));
    // Some systems have `cargo` in a package of its own.
    place.program("rustc", "echo 'rustc 1.95.0 (59807616e 2026-04-14)'");
    assert!(place.find(Needs::Rustc, None).0.is_ok());
    assert!(refused(Needs::Crates).starts_with("Rust crates need `cargo`, which isn't installed"));

    place.program("rustc", "echo 'rustc 1.84.1 (e71f9a9a9 2025-01-27)'");
    let (found, said) = place.find(Needs::Rustc, Some("y\n"));
    assert!(said.starts_with("Building needs `rustc` 1.85 or newer, and this one is 1.84.1.\nDownload"), "{said}");
    assert!(found.unwrap().own.is_some());
}

#[test]
#[cfg(unix)]
fn without_a_linker_it_says_how_to_get_one() {
    let place = Place::new("linker");
    fs::remove_file(place.root.join("bin/cc")).unwrap();
    let (found, said) = place.find(Needs::Rustc, Some("y\n"));
    let how = if cfg!(target_os = "macos") { "`xcode-select --install`" } else { "install `gcc`" };
    assert!(found.unwrap_err().contains(how));
    assert_eq!(said, "", "a download alone wouldn't help");
}

#[test]
#[cfg(unix)]
fn a_wrong_sum_installs_nothing() {
    let mut place = Place::new("sum");
    let right = std::mem::replace(&mut place.release().archives[1].sum, "0".repeat(64));
    // Not even the first archive, which is right, may be unpacked.
    let unpacked = place.root.join("unpacked");
    place.program("tar", &format!("touch '{}'", unpacked.display()));
    let error = place.install().unwrap_err();
    assert!(error.starts_with("`cargo-1` isn't the file that Nozomi knows, so nothing was installed"), "{error}");
    assert!(error.contains(&right));
    assert!(!unpacked.exists() && place.is_empty());
}

#[test]
#[cfg(unix)]
fn a_download_that_stops_installs_nothing() {
    let place = Place::new("half");
    let half = "while [ \"$1\" != --output ]; do shift; done\nprintf half > \"$2\"\n";

    for (code, message) in [
        (18, "stopped before its end"),
        (0, "isn't the file that Nozomi knows"),
        (6, "is there a network?"),
        (5, "set `https_proxy`"),
        (22, "the server refused"),
        (23, "is the disk full? Rust needs 3 MB"),
    ] {
        place.program("curl", &format!("{half}exit {code}"));
        let error = place.install().unwrap_err();
        assert!(error.contains(message), "{error}");
        assert!(place.is_empty());
    }

    // Nothing can be written there any more, and `curl` says something else.
    place.program("curl", &format!("{half}/bin/rm -r \"${{2%/*}}\"\nexit 56"));
    assert!(place.install().unwrap_err().contains("is the disk full?"));
}

#[test]
#[cfg(unix)]
fn a_full_disk_while_unpacking_installs_nothing() {
    let place = Place::new("full");
    place.program("tar", "for i in 1 2 3 4 5; do echo \"tar: $i: No space left on device\" >&2; done; exit 2");
    let error = place.install().unwrap_err();
    assert_eq!(error.matches("No space left on device").count(), 3, "{error}");
    assert!(place.is_empty());
}

#[test]
#[cfg(unix)]
fn a_rust_that_does_not_run_here_is_not_installed() {
    let mut place = Place::new("foreign");
    let server = place.root.join("server");
    let text = "echo 'GLIBC_2.17 not found' >&2; exit 1";
    place.release().archives[0] = archive(&server, "rustc", &["bin"], &[("bin/rustc", text)]);
    let error = place.install().unwrap_err();
    assert_eq!(error, "the downloaded `rustc` doesn't run here:\nGLIBC_2.17 not found");
    assert!(place.is_empty());
}

#[test]
#[cfg(unix)]
fn a_folder_that_cannot_be_written_is_named() {
    let place = Place::new("unwritable");
    fs::write(place.root.join("my files"), "").unwrap();
    let error = place.install().unwrap_err();
    assert!(error.starts_with(&format!("cannot use the folder `{}`: ", place.folder().display())), "{error}");
}

#[test]
#[cfg(unix)]
fn two_at_once_download_it_once() {
    let mut place = Place::new("two");
    let (curl, log) = (System::here().which("curl").unwrap(), place.root.join("log"));
    let text = format!("echo one >> '{}'\nsleep 0.2\nexec '{}' \"$@\"", log.display(), curl.display());
    place.program("curl", &text);
    let archives = place.release().archives.len();
    let place = &place;
    std::thread::scope(|scope| {
        let all: Vec<_> = (0..3).map(|_| scope.spawn(|| place.install())).collect();

        for one in all {
            assert_eq!(one.join().unwrap(), Ok(place.folder().join(folder_name())));
        }
    });
    assert_eq!(fs::read_to_string(log).unwrap().lines().count(), archives);
}

#[test]
#[cfg(unix)]
fn a_stopped_installation_is_never_used() {
    let place = Place::new("stopped");
    let part = place.folder().join(folder_name() + ".part");
    fs::create_dir_all(part.join("bin")).unwrap();
    script(&part.join("bin/rustc"), NEW);
    fs::write(part.join("old"), "").unwrap();
    assert!(place.find(Needs::Rustc, None).0.is_err());
    let done = place.install().unwrap();
    assert!(!part.exists() && !done.join("old").exists());
    assert!(place.find(Needs::Rustc, None).0.is_ok());
}

#[test]
#[cfg(unix)]
fn remove_takes_only_what_install_made() {
    let place = Place::new("remove");
    let remove = || place.system.remove(&mut Vec::new()).unwrap();
    assert_eq!(remove(), Vec::<PathBuf>::new());
    let done = place.install().unwrap();
    // Links lead to files of someone else.
    let other = place.root.join("other");
    fs::create_dir_all(other.join("bin")).unwrap();
    fs::write(other.join("bin/file"), "").unwrap();
    symlink(&other, done.join("link")).unwrap();
    symlink(&other, place.folder().join("rust-1.2.3")).unwrap();
    // An older Nozomi made these.
    let (old, part) = (place.folder().join("rust-1.99.0"), place.folder().join("rust-1.99.0.part"));
    fs::create_dir_all(old.join("bin")).unwrap();
    fs::create_dir_all(part.join("bin")).unwrap();

    for name in ["rust-mine", "rust-1.99", "notes"] {
        fs::create_dir_all(place.folder().join(name)).unwrap();
    }

    let mut removed = remove();
    removed.sort();
    assert_eq!(removed, [done, old, part]);
    assert!(other.join("bin/file").exists());
    let mut left: Vec<_> = fs::read_dir(place.folder()).unwrap().map(|f| f.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, ["notes", "rust-1.2.3", "rust-1.99", "rust-mine"]);
}

#[test]
#[cfg(unix)]
fn install_and_remove_leave_no_trace() {
    let place = Place::new("trace");
    place.install().unwrap();
    assert_eq!(place.system.remove(&mut Vec::new()).unwrap().len(), 1);
    assert!(place.is_empty());
    place.install().unwrap();
}

#[test]
#[cfg(unix)]
fn status_says_which_rust_is_used() {
    let place = Place::new("status");
    let own = format!("Nozomi's own Rust 1.100.1, in {}", place.folder().join(folder_name()).display());
    let offer = "`nozomi toolchain install` downloads Rust 1.100.1 for Nozomi only (1 MB)";
    let missing = "building needs the Rust compiler, which isn't installed";
    assert_eq!(place.system.status(), format!("{missing}\n{offer}"));
    let rustc = place.root.join("bin/rustc");
    place.program("rustc", "echo 'rustc 1.90.0 (old)'");
    let old = format!("rustc 1.90.0 (old), in {}", rustc.display());
    let problem = "Rust crates need `rustc` 1.95 or newer, and this one is 1.90.0";
    assert_eq!(place.system.status(), format!("{old}\n{problem}\n{offer}"));
    place.install().unwrap();
    assert_eq!(place.system.status(), format!("{old}\nfor Rust crates: {own}"));
    fs::remove_file(rustc).unwrap();
    assert_eq!(place.system.status(), own);
}

#[test]
#[cfg(unix)]
fn a_person_can_choose_the_own_one() {
    let place = Place::new("choose");
    place.program("rustc", "echo 'rustc 1.100.0 (yours)'");
    place.program("cargo", "");
    place.program("rustdoc", "");
    let yours = format!("rustc 1.100.0 (yours), in {}", place.root.join("bin/rustc").display());
    let error = place.system.choose(true).unwrap_err();
    assert_eq!(error, "Nozomi has no Rust of its own yet: `nozomi toolchain install` downloads it");

    let said = place.system.install_now(&mut Vec::new()).unwrap();
    assert!(said.ends_with("new enough for everything: `nozomi toolchain use own` changes that"), "{said}");
    let own = format!("Nozomi's own Rust 1.100.1, in {}", place.folder().join(folder_name()).display());
    let is_own = |needs: Needs| place.find(needs, None).0.unwrap().own.is_some();
    assert_eq!(place.system.status(), format!("{yours}\nnot used: {own}"));
    assert!(!is_own(Needs::Rustc) && !is_own(Needs::Crates));

    // A second time changes nothing.
    for _ in 0..2 {
        place.system.choose(true).unwrap();
        assert_eq!(place.system.status(), format!("{own}\nnot used: {yours}"));
        assert!(is_own(Needs::Rustc) && is_own(Needs::Crates));
    }

    for _ in 0..2 {
        place.system.choose(false).unwrap();
        assert!(!is_own(Needs::Rustc) && !is_own(Needs::Crates));
    }

    place.system.choose(true).unwrap();
    place.system.remove(&mut Vec::new()).unwrap();
    assert!(place.is_empty() && place.find(Needs::Rustc, None).0.is_ok());
}

/// A newer Nozomi has a newer one, which isn't there yet.
#[test]
#[cfg(unix)]
fn a_chosen_one_that_is_gone_is_an_error() {
    let place = Place::new("gone");
    place.program("rustc", "echo 'rustc 1.100.0 (yours)'");
    place.install().unwrap();
    place.system.choose(true).unwrap();
    fs::rename(place.folder().join(folder_name()), place.folder().join("rust-1.99.0")).unwrap();
    let problem = "building needs the Rust that `nozomi toolchain use own` chose, which isn't installed";
    let error = format!(
        "{problem}: `nozomi toolchain install` downloads Rust for Nozomi only (1 MB), \
         and `nozomi toolchain use path` goes back to the one on `PATH`"
    );
    assert_eq!(place.find(Needs::Rustc, None).0.unwrap_err(), error);
    assert!(place.system.status().starts_with(problem), "{}", place.system.status());
    assert!(place.find(Needs::Rustc, Some("y\n")).0.unwrap().own.is_some());
}

#[test]
#[cfg(unix)]
fn a_rust_that_nobody_tested_is_named() {
    let place = Place::new("newer");
    let untested = |version: &str| {
        place.program("rustc", &format!("echo 'rustc {version} (a)'"));
        place.find(Needs::Rustc, None).0.unwrap().untested()
    };
    let line = format!(
        "Nozomi was tested with Rust up to 1.{NEWEST_TESTED}, and this is 1.999: \
         `nozomi toolchain use own` takes one that was tested"
    );
    assert_eq!(untested("1.999.0-nightly"), Some(line.clone()));
    assert!(place.system.status().contains(&line), "{}", place.system.status());
    assert_eq!(untested(&format!("1.{NEWEST_TESTED}.3")), None);
    assert!(!place.system.status().contains("was tested"));
    assert!(rustc_number(&format!("rustc {VERSION}")).unwrap().1 <= NEWEST_TESTED);
}

/// The real list, without downloading it.
#[test]
fn the_list_of_files_is_complete() {
    let workflow = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.github/workflows/release.yml");
    let workflow = fs::read_to_string(workflow).unwrap();
    let mut released: Vec<&str> = workflow.lines().filter_map(|l| l.trim().strip_prefix("- target: ")).collect();
    let mut known: Vec<&str> = TARGETS.iter().map(|t| t.0).collect();
    released.sort();
    known.sort();
    assert_eq!(released, known);
    let mut sums = Vec::new();

    for target in &TARGETS {
        let release = Release::of(target);
        assert!(release.url.starts_with("https://static.rust-lang.org/dist/") && release.protocol == "=https");
        assert_eq!(release.archives.len(), 4);

        for archive in release.archives {
            assert!(archive.sum.len() == 64 && archive.sum.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
            sums.push(archive.sum);
        }
    }

    sums.sort();
    sums.dedup();
    assert_eq!(sums.len(), 13, "three for each system, and the source");
    let version = format!("rustc {VERSION}");
    let minor = rustc_number(&version).unwrap().1;
    assert!(minor >= OLDEST_WITH_CRATES);
}

#[test]
fn llvm_versions_are_compared_by_their_first_number() {
    assert_eq!(llvm_number("rustc 1.100.1 (a)\nrelease: 1.100.1\nLLVM version: 23.1.5"), Some(23));
    assert_eq!(llvm_number("Homebrew LLVM version 23.1.8\n  Optimized build."), Some(23));
    assert_eq!(llvm_number("LLVM (http://llvm.org/):\n  LLVM version 22.1.0"), Some(22));
    assert_eq!(llvm_number("Apple LLVM version 21.0.0\n  Optimized build."), None);
}
