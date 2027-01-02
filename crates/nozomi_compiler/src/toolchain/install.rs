//! Downloads Rust into a folder of Nozomi's own, and removes it again.

use super::sha256::sha256;
use super::System;
use std::ffi::OsStr;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// The Rust that Nozomi downloads.
///
/// To take a newer one, change `VERSION`, `URL` with the date of the release, and
/// the tables:
///
/// - The date and the sums (`xz_hash`) are in
///   `https://static.rust-lang.org/dist/channel-rust-<version>.toml`.
/// - Each file has its sum next to it too, with `.sha256` at the end. Compare
///   both, and compare them with `shasum -a 256` of the files.
/// - The size on the disk is what `du -sk` says after an installation.
pub(super) const VERSION: &str = "1.100.1";
const URL: &str = "https://static.rust-lang.org/dist/2026-11-27";

/// The system, and the megabytes that its files need on the disk.
pub(super) type Target = (&'static str, u64, [(&'static str, u64, &'static str); 3]);
/// The files of each system that `release.yml` builds Nozomi for, with their
/// sizes and SHA-256 sums. `rustdoc` is in `rustc`.
pub(super) const TARGETS: [Target; 4] = [
    (
        "aarch64-apple-darwin",
        540,
        [
            ("rustc", 51397900, "48a4996564c1abca4cc127fb6c4a074fa3f30a5a4e28541352410507dd994201"),
            ("rust-std", 30476744, "8095a1b29a4ea8cc9233515a47aacc7708c2ff79a5b9b914242ce4dff1627b84"),
            ("cargo", 8912408, "cac3f5071773bce283547d7077c6503762d416f30eaf6cfdb0fca7664bd1887f"),
        ],
    ),
    (
        "x86_64-apple-darwin",
        620,
        [
            ("rustc", 61572716, "443b5a764d1d9ab3ccd3b21d21a9fb24068efa5165eb6e202c6b53277b50db7b"),
            ("rust-std", 30370904, "c3e882195d02fc6af0444a67e2929431f041d867ca1018a853acb61052108c4c"),
            ("cargo", 9561576, "fdca44fb047b4a105cdf507c5698fa880990d7130edeb7ba21dcf017c4c560ba"),
        ],
    ),
    (
        "aarch64-unknown-linux-gnu",
        610,
        [
            ("rustc", 69853288, "1c195c642704e29d908f784e4df6b3fd90bc792f8ac8a1b222b1dfa36c8f9e40"),
            ("rust-std", 31528640, "0d3133492cb063e54073458f05dc59d7ec05a944f6942f47854b6aef74b6ec26"),
            ("cargo", 10570804, "c1996df187de68a3b637a211424ad17988c78eed483199067333081f38989ee9"),
        ],
    ),
    (
        "x86_64-unknown-linux-gnu",
        710,
        [
            ("rustc", 84930740, "e8e8f0a79da23a7526aea34f2da59e96ea8f51e4ef5e5a3831f71f41e63a495e"),
            ("rust-std", 31378852, "27c6ff8ce7d6a968dc98c74e0c214a92a1e7b61d7c2b027189040bc649a4bdc1"),
            ("cargo", 10932160, "f0a81f7ea2e3238e85fadb3b9f5bc03111ed368697a04dd350567f6ed836d638"),
        ],
    ),
];
/// The source of Rust's own library, which `rustdoc` reads for `use Rust.std`.
/// It is the same for every system.
const SOURCE: (u64, &str) = (5942796, "7fa2b6310c255785f6567c5745b38a7c75070703f777d0c8c53a867019b31128");

/// Rust's library for the systems that `nozomi build --target` makes programs for, with its size
/// and SHA-256 sum.
const CROSS: [(&str, u64, &str); 2] = [
    ("x86_64-unknown-linux-musl", 41120120, "077a34ee391534782ff4b33e7d47f9517f694b92ae7c60e2a8526cce043da8ad"),
    ("aarch64-unknown-linux-musl", 30973780, "af15016b12ee0e63c54c6142c4dd141a6cdbd98cba2ccecbc1e1ab22eadc7353"),
];

/// What to download, and from where.
#[derive(Clone)]
pub(super) struct Release {
    pub url: String,
    /// What `curl` may use: `=https`.
    pub protocol: &'static str,
    /// Megabytes, once it is unpacked.
    pub disk: u64,
    pub archives: Vec<Archive>,
}

#[derive(Clone)]
pub(super) struct Archive {
    /// `rustc-1.100.1-aarch64-apple-darwin`: the name of the file without its
    /// ending, and of the folder in it.
    pub name: String,
    /// The folder in that one, and what Nozomi needs of it.
    pub part: String,
    pub keep: &'static [&'static str],
    pub size: u64,
    pub sum: String,
}

impl Release {
    /// The one for this system, if there is one.
    pub fn here() -> Option<Release> {
        let target = match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => "aarch64-apple-darwin",
            ("macos", "x86_64") => "x86_64-apple-darwin",
            ("linux", "aarch64") if cfg!(target_env = "gnu") => "aarch64-unknown-linux-gnu",
            ("linux", "x86_64") if cfg!(target_env = "gnu") => "x86_64-unknown-linux-gnu",
            _ => return None,
        };

        TARGETS.iter().find(|t| t.0 == target).map(Release::of)
    }

    pub fn of((target, disk, files): &Target) -> Release {
        let archive = |&(part, size, sum): &(&str, u64, &str)| Archive {
            name: format!("{part}-{VERSION}-{target}"),
            part: if part == "rust-std" { format!("rust-std-{target}") } else { part.into() },
            keep: match part {
                "rustc" => &["bin", "lib"],
                "cargo" => &["bin"],
                _ => &["lib"],
            },
            size,
            sum: sum.into(),
        };
        let source = Archive {
            name: format!("rust-src-{VERSION}"),
            part: "rust-src".into(),
            keep: &["lib"],
            size: SOURCE.0,
            sum: SOURCE.1.into(),
        };
        let archives = files.iter().map(archive).chain([source]).collect();
        Release { url: URL.into(), protocol: "=https", disk: *disk, archives }
    }

    /// `97 MB`
    pub fn size(&self) -> String {
        megabytes(self.archives.iter().map(|a| a.size).sum())
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1_000_000))
}

/// The name of the folder that a finished installation has. One that isn't
/// finished has `.part` at its end, and nothing ever runs a program in it.
pub(super) fn folder_name() -> String {
    format!("rust-{VERSION}")
}

/// Is this the name of a folder that this or another Nozomi installed Rust in?
fn is_ours(name: &OsStr) -> bool {
    let version = name.to_str().and_then(|n| n.strip_prefix("rust-"));
    let version = version.map(|v| v.strip_suffix(".part").unwrap_or(v));
    version.is_some_and(|v| v.split('.').count() == 3 && v.split('.').all(|n| n.parse::<u32>().is_ok()))
}

impl System {
    /// Downloads Rust, unless it is there already. Gives its folder.
    pub(super) fn install(&self, say: &mut dyn Write) -> Result<PathBuf, String> {
        let release = self.release.as_ref().ok_or("Nozomi has no Rust for this system: see https://rustup.rs")?;
        let folder = self.folder.as_ref().ok_or(NO_HOME)?;
        let _lock = lock(folder, say)?;

        // Another Nozomi may have installed it while this one waited.
        if let Some(there) = self.own_folder() {
            return Ok(there);
        }

        let (part, done) = (folder.join(folder_name() + ".part"), folder.join(folder_name()));
        let interrupt = Interrupt::catch();
        let installed = delete(&part).and_then(|_| self.fill(release, &part, &interrupt, say)).and_then(|_| {
            std::fs::rename(&part, &done).map_err(|e| format!("cannot name the folder `{}`: {e}", done.display()))
        });

        if let Err(problem) = installed {
            let _ = delete(&part);
            let _ = std::fs::remove_dir(folder);

            if interrupt.is_there() {
                // The progress of `curl` is still on this line.
                let _ = writeln!(say);
                return Err(STOPPED.into());
            }

            return Err(problem);
        }

        Ok(done)
    }

    /// Downloads and checks every file, and only then unpacks them.
    fn fill(&self, release: &Release, part: &Path, interrupt: &Interrupt, say: &mut dyn Write) -> Result<(), String> {
        for tool in ["curl", "tar"] {
            self.which(tool).ok_or_else(|| format!("downloading Rust needs `{tool}`, which isn't installed"))?;
        }

        // The `tar` of Linux runs this for `.xz` files, and that of macOS doesn't.
        if cfg!(target_os = "linux") && self.which("xz").is_none() {
            return Err("unpacking Rust needs `xz`, which isn't installed: \
                        the package manager has it as `xz` or `xz-utils`"
                .into());
        }

        std::fs::create_dir_all(part).map_err(|e| format!("cannot make the folder `{}`: {e}", part.display()))?;
        let _ = writeln!(say, "downloading Rust {VERSION}, {}", release.size());

        for archive in &release.archives {
            let file = part.join(&archive.name).with_added_extension("tar.xz");
            self.download(release, archive, &file, say)?;
            interrupt.check()?;
        }

        let _ = writeln!(say, "unpacking it");

        for archive in &release.archives {
            let file = part.join(&archive.name).with_added_extension("tar.xz");
            self.unpack(archive, &file, part)?;
            interrupt.check()?;
        }

        // It may be made for a newer system than this one.
        let said = Command::new(part.join("bin/rustc")).arg("-V").output();
        let said = said.map_err(|e| format!("the downloaded `rustc` doesn't run here: {e}"))?;

        if !said.status.success() {
            return Err(format!("the downloaded `rustc` doesn't run here:\n{}", text(&said.stderr)));
        }

        interrupt.check()
    }

    /// Downloads Rust's library for another system that `--target` builds for, into the folder
    /// that already has Nozomi's own Rust.
    pub(super) fn install_target(&self, folder: &Path, target: &str, say: &mut dyn Write) -> Result<(), String> {
        let Some(&(_, size, sum)) = CROSS.iter().find(|t| t.0 == target) else {
            return Err(format!("Nozomi has no Rust library for `{target}`"));
        };

        let _lock = lock(folder, say)?;
        let library = folder.join("lib/rustlib").join(target).join("lib");

        if library.is_dir() {
            return Ok(());
        }

        for tool in ["curl", "tar"] {
            self.which(tool).ok_or_else(|| format!("downloading Rust needs `{tool}`, which isn't installed"))?;
        }

        // The `tar` of Linux runs this for `.xz` files, and that of macOS doesn't.
        if cfg!(target_os = "linux") && self.which("xz").is_none() {
            return Err("unpacking Rust needs `xz`, which isn't installed: \
                        the package manager has it as `xz` or `xz-utils`"
                .into());
        }

        let archive = Archive {
            name: format!("rust-std-{VERSION}-{target}"),
            part: format!("rust-std-{target}"),
            keep: &["lib"],
            size,
            sum: sum.into(),
        };
        let release = Release { url: URL.into(), protocol: "=https", disk: 0, archives: Vec::new() };
        let file = folder.join(&archive.name).with_added_extension("tar.xz");
        let _ = writeln!(say, "downloading Rust's library for {target}, {}", megabytes(size));
        self.download(&release, &archive, &file, say)?;
        if let Err(problem) = self.unpack(&archive, &file, folder) {
            let _ = std::fs::remove_file(&file);
            let _ = delete(&folder.join("lib/rustlib").join(target));
            return Err(problem);
        }

        if library.is_dir() {
            Ok(())
        } else {
            let _ = delete(&folder.join("lib/rustlib").join(target));
            Err(format!("`{target}` has no library after unpacking Rust's library"))
        }
    }

    fn download(&self, release: &Release, archive: &Archive, file: &Path, say: &mut dyn Write) -> Result<(), String> {
        let _ = writeln!(say, "  {}, {}", archive.part, megabytes(archive.size));
        let mut curl = self.command("curl");
        curl.args(["--proto", release.protocol, "--tlsv1.2", "--fail", "--location", "--connect-timeout", "30"]);
        // Give up when nearly nothing came for a minute.
        curl.args(["--speed-limit", "1000", "--speed-time", "60"]);
        curl.arg(if self.has_terminal { "--progress-bar" } else { "--silent" }).arg("--show-error");
        curl.arg("--output").arg(file).arg(format!("{}/{}.tar.xz", release.url, archive.name));
        let status = curl.stdin(Stdio::null()).stdout(Stdio::null()).status();
        let status = status.map_err(|e| format!("cannot run `curl`: {e}"))?;

        if !status.success() {
            // `curl` has printed its own words, and `man curl` has the numbers. On a
            // full disk it often says that the server is the problem.
            let is_full = std::fs::write(file.with_extension("test"), vec![0; 1 << 20]).is_err();

            let problem = match status.code() {
                code if is_full || code == Some(23) => {
                    format!("cannot write to `{}`: is the disk full? Rust needs {} MB", file.display(), release.disk)
                }
                Some(5..=7 | 28 | 35) => {
                    "cannot reach the server: is there a network? If it needs a proxy, set `https_proxy`".to_string()
                }
                Some(22) => "the server refused to send Rust: try again later".to_string(),
                _ => "the download stopped before its end: try again".to_string(),
            };

            return Err(problem);
        }

        let sum = File::open(file).and_then(sha256);
        let sum = sum.map_err(|e| format!("cannot read `{}`: {e}", file.display()))?;

        if sum != archive.sum {
            return Err(format!(
                "`{}` isn't the file that Nozomi knows, so nothing was installed. \
                 Something on the way may have changed it: try again, or on another network\n  \
                 its SHA-256 sum: {sum}\n  the right one:   {}",
                archive.name, archive.sum
            ));
        }

        Ok(())
    }

    fn unpack(&self, archive: &Archive, file: &Path, part: &Path) -> Result<(), String> {
        let mut tar = self.command("tar");
        tar.arg("-xf").arg(file).arg("-C").arg(part).args(["--strip-components=2", "--no-same-owner"]);
        tar.args(archive.keep.iter().map(|k| format!("{}/{}/{k}", archive.name, archive.part)));
        let out = tar.stdin(Stdio::null()).output().map_err(|e| format!("cannot run `tar`: {e}"))?;

        if !out.status.success() {
            // A full disk is an error for each of the thousands of files.
            let said = text(&out.stderr);
            let said: Vec<&str> = said.lines().take(3).collect();
            return Err(format!("cannot unpack `{}`:\n{}", archive.name, said.join("\n")));
        }

        std::fs::remove_file(file).map_err(|e| format!("cannot remove `{}`: {e}", file.display()))
    }

    /// Removes what `install` made, also by an older Nozomi, and gives the folders.
    pub(super) fn remove(&self, say: &mut dyn Write) -> Result<Vec<PathBuf>, String> {
        let folder = self.folder.as_ref().ok_or(NO_HOME)?;

        if !folder.is_dir() {
            return Ok(vec![]);
        }

        let _lock = lock(folder, say)?;
        let files = std::fs::read_dir(folder).map_err(|e| format!("cannot read `{}`: {e}", folder.display()))?;
        // A link isn't a folder here, whatever it points to.
        let ours = files.flatten().filter(|f| is_ours(&f.file_name()) && f.file_type().is_ok_and(|t| t.is_dir()));
        let mut ours: Vec<PathBuf> = ours.map(|f| f.path()).collect();
        // What an earlier attempt left goes first: its name is needed again.
        ours.sort_by_key(|path| path.extension().is_none_or(|e| e != "part"));

        for path in &ours {
            if path.extension().is_some_and(|e| e == "part") {
                delete(path)?;
                continue;
            }

            // Half of it must not look like a whole one.
            let part = path.with_added_extension("part");
            std::fs::rename(path, &part).map_err(|e| format!("cannot remove `{}`: {e}", path.display()))?;
            delete(&part)?;
        }

        // Only if nothing else is in it.
        let _ = std::fs::remove_dir(folder);
        Ok(ours)
    }
}

const NO_HOME: &str = "there is no folder for Rust: `HOME` isn't set";
const STOPPED: &str = "stopped, and nothing was installed";

/// Removes a folder, if it is there. A link in it is removed too, but not what
/// it points to.
fn delete(folder: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("cannot remove `{}`: {e}", folder.display())),
        _ => Ok(()),
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_string()
}

/// Makes the folder, and waits until no other Nozomi changes it. The system
/// lets go of the lock when the program ends, in any way.
fn lock(folder: &Path, say: &mut dyn Write) -> Result<File, String> {
    let failed = |e: std::io::Error| format!("cannot use the folder `{}`: {e}", folder.display());

    loop {
        std::fs::create_dir_all(folder).map_err(failed)?;
        let file = File::open(folder).map_err(failed)?;

        if file.try_lock().is_err() {
            let _ = writeln!(say, "waiting for another Nozomi that installs or removes Rust");
            file.lock().map_err(failed)?;
        }

        // The other one may have removed the folder.
        let locked = number(&file.metadata().map_err(failed)?);

        if std::fs::metadata(folder).is_ok_and(|m| number(&m) == locked) {
            return Ok(file);
        }
    }
}

/// The number of a folder, which another one of the same name doesn't have.
#[cfg(unix)]
fn number(folder: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::ino(folder)
}

/// Nothing is installed in a browser.
#[cfg(not(unix))]
fn number(_: &std::fs::Metadata) -> u64 {
    0
}

/// While this lives, Ctrl-C stops `curl` and `tar`, but not Nozomi, which then
/// cleans up.
struct Interrupt {
    old: usize,
}

static INTERRUPTED: AtomicBool = AtomicBool::new(false);
const SIGINT: i32 = 2;

extern "C" {
    fn signal(number: i32, handler: usize) -> usize;
}

extern "C" fn interrupted(_: i32) {
    INTERRUPTED.store(true, Ordering::Relaxed);
}

impl Interrupt {
    fn catch() -> Interrupt {
        INTERRUPTED.store(false, Ordering::Relaxed);
        // SAFETY: the handler only stores to an atomic, which is allowed in one.
        Interrupt { old: unsafe { signal(SIGINT, interrupted as extern "C" fn(i32) as usize) } }
    }
    fn is_there(&self) -> bool {
        INTERRUPTED.load(Ordering::Relaxed)
    }
    fn check(&self) -> Result<(), String> {
        if self.is_there() {
            Err(STOPPED.into())
        } else {
            Ok(())
        }
    }
}

impl Drop for Interrupt {
    fn drop(&mut self) {
        // SAFETY: this is the handler that `signal` gave.
        unsafe { signal(SIGINT, self.old) };
    }
}
