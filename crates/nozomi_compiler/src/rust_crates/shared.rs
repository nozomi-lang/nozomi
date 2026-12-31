//! The folder in the cache where Cargo builds the crates of all projects on this computer. The
//! second project that uses a crate finds it built.
//!
//! Cargo alone decides what in there is still right. It gives each crate a hash of its version,
//! features, options and Rust, and a file of its own. Once it is done, a project takes copies of
//! what it needs. So a project that is built needs neither this folder nor its lock, and all in
//! here can go at any time.

use super::progress::{Line, WAITING};
use crate::disk::{bytes_in, files_in, Locked};
use crate::json::{parse, Json};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// So many bytes stay. What no project used for the longest time goes first.
const MOST_BYTES: u64 = 2_000_000_000;
/// What is newer always stays.
const NEW: Duration = Duration::from_secs(60);

pub struct Shared {
    folder: PathBuf,
    most: u64,
}

impl Shared {
    /// `None` if this user can't write there or lock a file.
    pub fn new(cache: &Path) -> Option<Shared> {
        let shared = Shared { folder: cache.join("crates"), most: MOST_BYTES };
        fs::create_dir_all(shared.build()).ok()?;
        let can_lock = !matches!(shared.lock().ok()?.try_lock(), Err(TryLockError::Error(_)));
        can_lock.then_some(shared)
    }
    /// Where Cargo works.
    pub fn build(&self) -> PathBuf {
        self.folder.join("build")
    }
    fn lock(&self) -> std::io::Result<File> {
        File::create(self.folder.join("lock"))
    }

    /// One project at a time, from the start of Cargo until the copies are made. Otherwise another
    /// Cargo could build the same crate again in between, with other variables.
    pub fn alone(&self) -> std::io::Result<Locked> {
        let file = self.lock()?;

        if file.try_lock().is_err() {
            let _line = Line::new(WAITING);
            file.lock()?;
        }

        Ok(Locked::held(file))
    }

    /// Notes that these are used now. `said` is what Cargo said about its build of them.
    pub fn use_now(&self, said: &str) {
        let used = self.folder.join("used");
        _ = fs::create_dir_all(&used);

        for hash in hashes(said) {
            _ = File::create(used.join(hash)).and_then(|file| file.set_modified(SystemTime::now()));
        }
    }

    /// Removes the oldest if all of it is too much now, unless a Cargo that isn't ours works here.
    pub fn tidy(&self, _alone: &Locked) {
        let (mut units, mut locks) = (HashMap::new(), Vec::new());
        find(&self.folder, 0, &mut units, &mut locks);
        let locks: Vec<_> = locks.iter().map(|lock| File::open(lock).ok().and_then(Locked::now)).collect();

        if locks.iter().any(Option::is_none) {
            return;
        }

        let mut units: Vec<_> = units.into_iter().map(|(hash, paths)| self.unit(&hash, paths)).collect();
        units.sort();
        let mut all: u64 = units.iter().map(|unit| unit.1).sum();
        // A folder leaves its place at once, so that Cargo never finds a half of it.
        let old = self.folder.join("old");
        _ = fs::remove_dir_all(&old);
        _ = fs::create_dir_all(&old);

        for (used, bytes, paths) in units {
            if all <= self.most || used.elapsed().is_ok_and(|age| age < NEW) {
                break;
            }

            for (i, path) in paths.iter().enumerate() {
                _ = fs::rename(path, old.join(format!("{all}-{i}")));
            }

            all -= bytes;
        }

        _ = fs::remove_dir_all(&old);
    }
    /// When it was used, how large it is, and what belongs to it.
    fn unit(&self, hash: &str, mut paths: Vec<PathBuf>) -> (SystemTime, u64, Vec<PathBuf>) {
        // In older versions of Cargo `.fingerprint/…` says that `build/…` and `deps/…` are there.
        paths.sort();
        let time = |path: &Path| path.metadata().and_then(|m| m.modified()).ok();
        let used = time(&self.folder.join("used").join(hash)).or_else(|| paths.iter().filter_map(|p| time(p)).max());
        (used.unwrap_or(SystemTime::UNIX_EPOCH), paths.iter().map(|p| bytes_in(p)).sum(), paths)
    }

    /// The docs of a crate that Cargo built as `made` says, for all projects that call it `name`.
    pub fn docs(&self, name: &str, made: &str) -> Option<PathBuf> {
        let hash = made.lines().next().filter(|hash| is_hash(hash))?;
        Some(self.folder.join("docs").join(format!("{name}-{hash}.docs")))
    }
}

/// Everything that belongs to one build of one crate has its hash in the name. `locks` are Cargo's.
fn find(folder: &Path, depth: usize, units: &mut HashMap<String, Vec<PathBuf>>, locks: &mut Vec<PathBuf>) {
    for path in files_in(folder) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();

        if name.starts_with(".cargo") && name.ends_with("lock") {
            locks.push(path);
        } else if let Some(hash) = hash_in(&name) {
            units.entry(hash.to_string()).or_default().push(path.clone());
        } else if depth < 6 && path.is_dir() && !path.is_symlink() {
            // `build/aarch64-apple-darwin/release/build/serde/3f…`
            find(&path, depth + 1, units, locks);
        }
    }
}

fn is_hash(text: &str) -> bool {
    text.len() == 16 && text.bytes().all(|b| b.is_ascii_hexdigit())
}
/// `73ed65a0b60d0d96` of `libitoa-73ed65a0b60d0d96.rlib`.
fn hash_in(name: &str) -> Option<&str> {
    let words = name.split(|c: char| !c.is_ascii_alphanumeric());
    words.rev().find(|word| is_hash(word))
}
/// The hashes in all paths that Cargo names.
fn hashes(said: &str) -> HashSet<&str> {
    said.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| is_hash(word)).collect()
}

/// Copies what Cargo built outside the folder `own` of a project to the folder `to` in it, and
/// gives what Cargo said with the new places.
pub fn take(said: &str, own: &Path, to: &Path) -> Result<String, String> {
    fs::create_dir_all(to).map_err(|e| format!("cannot make `{}`: {e}", to.display()))?;
    let mut out = String::new();

    for line in said.lines() {
        out.push_str(&match parse(line) {
            Some(message) => take_one(line, &message, own, to)?,
            None => line.to_string(),
        });
        out.push('\n');
    }

    Ok(out)
}
fn take_one(line: &str, message: &Json, own: &Path, to: &Path) -> Result<String, String> {
    let mut line = line.to_string();
    let mut moved = |old: &Path, new: &Path| {
        let text = |path: &Path| Json::Str(path.display().to_string()).to_json_string();
        let (old, new) = (text(old), text(new));
        // Without the last `"`: a library is in a folder of this one.
        line = line.replace(&old[1..old.len() - 1], &new[1..new.len() - 1]);
    };

    match message.get("reason").and_then(Json::str) {
        Some("compiler-artifact") => {
            let kinds = message.get("target").and_then(|t| t.get("kind")).map(Json::items).unwrap_or_default();

            // A build script did its work.
            if kinds.iter().any(|kind| kind.str() == Some("custom-build")) {
                return Ok(line);
            }

            let files = message.get("filenames").map(Json::items).unwrap_or_default();

            for file in files.iter().filter_map(Json::str).map(Path::new).filter(|file| !file.starts_with(own)) {
                let new = to.join(file.file_name().unwrap_or_default());
                copy(file, &new)?;

                if let Some(made) = fingerprint(file) {
                    let failed = |e| format!("cannot write to `{}`: {e}", to.display());
                    fs::write(new.with_extension(MADE), made).map_err(failed)?;
                }

                moved(file, &new);
            }
        }
        Some("build-script-executed") => {
            let made = message.get("out_dir").and_then(Json::str).map(Path::new);

            if let Some(folder) = made.filter(|folder| !folder.starts_with(own)) {
                // `ring/3f…/out`, or from older versions of Cargo `ring-3f…/out`.
                let place = folder.display().to_string();
                let hash = hash_in(&place).unwrap_or_default();
                let new = to.join("out").join(hash);
                copy(folder, &new)?;
                moved(folder, &new);
            }
        }
        _ => {}
    }

    Ok(line)
}

/// Next to a library: its hash, and Cargo's hash of all that decides what is in it.
pub const MADE: &str = "made";

fn fingerprint(library: &Path) -> Option<String> {
    let hash = hash_in(library.file_name()?.to_str()?)?;
    let near = library.parent()?.parent()?;
    // Older versions of Cargo have all of them in one folder.
    let newer = near.join("fingerprint");
    let folder = if newer.is_dir() {
        newer
    } else {
        files_in(&near.join(".fingerprint")).into_iter().find(|f| f.to_string_lossy().ends_with(hash))?
    };
    let is_it = |file: &PathBuf| {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        file.extension().is_none() && name.starts_with("lib-")
    };
    let print = fs::read_to_string(files_in(&folder).into_iter().find(is_it)?).ok()?;
    Some(format!("{hash}\n{print}"))
}

/// A copy is there whole or not at all, also if this is stopped in the middle.
fn copy(from: &Path, to: &Path) -> Result<(), String> {
    if is_copy(from, to) {
        return Ok(());
    }

    // This project is locked, so nobody else has these names.
    let [part, old] = ["part", "old"].map(|end| {
        let mut name = to.as_os_str().to_owned();
        name.push(format!(".{end}"));
        PathBuf::from(name)
    });
    let remove = |path: &Path| _ = fs::remove_dir_all(path).or_else(|_| fs::remove_file(path));
    remove(&part);
    remove(&old);
    let done = copy_part(from, &part).and_then(|_| {
        // A new file can take the place of an old one, but a folder can't.
        if to.is_dir() { fs::rename(to, &old) } else { Ok(()) }.and_then(|_| fs::rename(&part, to))
    });
    remove(&part);
    remove(&old);
    done.map_err(|e| format!("cannot copy `{}` to `{}`: {e}", from.display(), to.display()))
}

fn about(file: &Path) -> std::io::Result<(u64, SystemTime)> {
    file.metadata().and_then(|m| Ok((m.len(), m.modified()?)))
}

fn is_copy(from: &Path, to: &Path) -> bool {
    if !from.is_dir() {
        return !to.is_dir() && about(from).is_ok_and(|now| about(to).is_ok_and(|there| there == now));
    }

    let (all, there) = (files_in(from), files_in(to));
    let has = |file: &PathBuf| is_copy(file, &to.join(file.file_name().unwrap_or_default()));
    to.is_dir() && all.len() == there.len() && all.iter().all(has)
}

fn copy_part(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        fs::create_dir_all(to)?;
        return files_in(from)
            .iter()
            .try_for_each(|file| copy_part(file, &to.join(file.file_name().unwrap_or_default())));
    }

    // A link of a build script to nothing.
    if from.is_symlink() && !from.exists() {
        return Ok(());
    }

    // Never a hard link: Cargo could write to the same file. Some file systems share the space.
    fs::copy(from, to)?;
    // Without the time it is only copied again next time.
    _ = File::open(to).and_then(|file| file.set_modified(about(from)?.1));
    Ok(())
}

/// Removes the copies that none of these files, which have what Cargo said, names.
pub fn remove_unused(copies: &Path, said: &[PathBuf]) {
    let said: Vec<String> = said.iter().filter_map(|file| fs::read_to_string(file).ok()).collect();
    let used: HashSet<&str> = said.iter().flat_map(|text| hashes(text)).collect();

    for file in files_in(copies).into_iter().chain(files_in(&copies.join("out"))) {
        let name = file.file_name().unwrap_or_default().to_string_lossy();

        if hash_in(&name).is_some_and(|hash| !used.contains(hash)) {
            _ = fs::remove_dir_all(&file).or_else(|_| fs::remove_file(&file));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::{for_test, tests::make_older};

    const OLD: &str = "aaaaaaaaaaaaaaaa";
    const LATE: &str = "bbbbbbbbbbbbbbbb";
    const NOW: &str = "cccccccccccccccc";

    fn write(file: &Path, bytes: usize) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, vec![b'x'; bytes]).unwrap();
    }

    /// Crates as new and older versions of Cargo keep them.
    fn full(name: &str) -> Shared {
        let shared = Shared { folder: for_test(name), most: 2_500 };
        let release = shared.build().join("release");
        write(&release.join(format!("build/tea/{OLD}/out/libtea-{OLD}.rlib")), 1_000);
        write(&release.join(format!("build/tea/{OLD}/fingerprint/lib-tea")), 16);
        write(&release.join(format!("deps/libtea-{LATE}.rlib")), 1_000);
        write(&release.join(format!(".fingerprint/tea-{LATE}/lib-tea")), 16);
        write(&shared.build().join(format!("x86_64-unknown-linux-gnu/release/build/tea/{NOW}/out/tea.o")), 1_000);
        write(&shared.docs("tea", &format!("{OLD}\n1")).unwrap(), 10);
        shared.use_now(&format!("/a/{OLD}/tea-{LATE}.rlib \"{NOW}\""));
        make_older(&shared.folder.join("used").join(OLD), 1_000);
        make_older(&shared.folder.join("used").join(LATE), 500);
        shared
    }
    fn hashes_in(shared: &Shared) -> Vec<String> {
        let mut units = HashMap::new();
        find(&shared.folder, 0, &mut units, &mut Vec::new());
        let mut all: Vec<String> = units.into_keys().collect();
        all.sort();
        all
    }

    #[test]
    fn what_was_not_used_for_long_goes_first() {
        let shared = full("shared-crates");
        shared.tidy(&shared.alone().unwrap());
        assert_eq!(hashes_in(&shared), [LATE, NOW]);

        // What was used in the last minute stays, however much it is.
        let shared = Shared { most: 0, ..shared };
        shared.tidy(&shared.alone().unwrap());
        assert_eq!(hashes_in(&shared), [NOW]);
        assert_eq!(files_in(&shared.folder.join("used")), [shared.folder.join("used").join(NOW)]);
        assert!(!shared.folder.join("old").exists());
    }

    #[test]
    fn nothing_goes_away_while_cargo_works() {
        let shared = full("shared-crates-used");
        // Somebody started it by hand.
        let lock = File::create(shared.build().join("release/.cargo-lock")).unwrap();
        lock.lock().unwrap();
        shared.tidy(&shared.alone().unwrap());
        assert_eq!(hashes_in(&shared).len(), 3);
        lock.unlock().unwrap();
        shared.tidy(&shared.alone().unwrap());
        assert_eq!(hashes_in(&shared).len(), 2);
    }

    #[test]
    fn a_copy_is_whole_or_not_there() {
        let folder = for_test("shared-crates-whole");
        let (from, to) = (folder.join("from"), folder.join("to/out"));
        write(&from.join("a.rs"), 5);
        write(&from.join("made/b.rs"), 5);
        // An earlier one was stopped in the middle.
        write(&folder.join("to/out.part/a.rs"), 2);
        copy(&from, &to).unwrap();
        assert!(is_copy(&from, &to));
        assert_eq!(files_in(&folder.join("to")), std::slice::from_ref(&to));

        // What the first build had and this one hasn't goes away.
        fs::remove_file(from.join("a.rs")).unwrap();
        assert!(!is_copy(&from, &to));
        copy(&from, &to).unwrap();
        assert_eq!(files_in(&to), [to.join("made")]);

        // One that fails changes nothing.
        let (gone, file) = (folder.join("gone"), folder.join("to/tea.rlib"));
        write(&file, 5);
        copy(&gone, &file).unwrap_err();
        assert_eq!(fs::read(&file).unwrap(), b"xxxxx");
        assert_eq!(files_in(&folder.join("to")).len(), 2);
    }

    #[test]
    fn a_project_gets_copies() {
        let shared = full("shared-crates-copies");
        let own = for_test("shared-crates-project");
        let unit = shared.build().join("release/build/tea").join(OLD);
        write(&unit.join("out/made/tea.rs"), 5);
        let library = unit.join(format!("out/libtea-{OLD}.rlib"));
        let said = format!(
            "{{\"reason\":\"compiler-artifact\",\"target\":{{\"kind\":[\"lib\"]}},\"filenames\":[\"{0}\",\"{1}/target/x.rlib\"]}}\n\
             {{\"reason\":\"build-script-executed\",\"out_dir\":\"{2}\",\"linked_paths\":[\"native={2}/made\"]}}\n",
            library.display(),
            own.display(),
            unit.join("out").display()
        );
        let to = own.join("crates");
        let now = take(&said, &own, &to).unwrap();
        assert!(!now.contains(&shared.folder.display().to_string()), "{now}");
        assert!(now.contains(&format!("{}/target/x.rlib", own.display())), "{now}");
        assert_eq!(fs::read(to.join("out").join(OLD).join("made/tea.rs")).unwrap(), b"xxxxx");
        let copy = to.join(format!("libtea-{OLD}.rlib"));
        assert_eq!(fs::read_to_string(copy.with_extension(MADE)).unwrap(), format!("{OLD}\n{}", "x".repeat(16)));

        // It stays as it is until Cargo writes another one, also without the shared folder.
        let time = |file: &Path| file.metadata().unwrap().modified().unwrap();
        let first = time(&copy);
        assert_eq!(first, time(&library));
        take(&said, &own, &to).unwrap();
        assert_eq!(time(&copy), first);
        fs::write(&library, "another").unwrap();
        take(&said, &own, &to).unwrap();
        assert_eq!(fs::read(&copy).unwrap(), b"another");
        fs::remove_dir_all(&shared.folder).unwrap();
        assert_eq!(fs::read(&copy).unwrap(), b"another");

        // Until no build of this project uses it.
        fs::write(own.join("build.json"), &now).unwrap();
        remove_unused(&to, &[own.join("build.json"), own.join("release.json")]);
        assert_eq!(files_in(&to).len(), 3);
        remove_unused(&to, &[own.join("release.json")]);
        assert_eq!(files_in(&to), [to.join("out")]);
        assert!(files_in(&to.join("out")).is_empty());
    }
}
