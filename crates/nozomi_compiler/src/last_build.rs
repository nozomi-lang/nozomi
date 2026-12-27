//! What `rustc` made of a program the last time, so that the next `nozomi build --debug`
//! compiles only what changed. It takes a lot of space, so there is a limit.

use crate::rust_crates::{cache, find_manifest};
use std::collections::HashMap;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// All the programs of one project may take so many bytes, and all those without a project.
const MOST_BYTES: u64 = 1_000_000_000;
/// So much is needed for a program, and for each byte of its Rust code. While `rustc` works,
/// it has the files of the last build and the new ones.
const BYTES_OF_PROGRAM: u64 = 15_000_000;
const BYTES_FOR_EACH: u64 = 100;
/// On a Mac, so many builds of a program keep the files with their line numbers. Someone may
/// have a copy of an older one.
const MOST_LINES: usize = 10;
/// Older versions of `rustc` give the files of each build the same names, so that an older
/// program would find the lines of a newer one.
const OLDEST_RUSTC: u32 = 88;

/// Another build of the same program can't use it until this is dropped.
pub struct LastBuild {
    folder: PathBuf,
    lock: File,
}

impl LastBuild {
    /// It is in the `target` of the project, or in the cache of this computer for a program
    /// without one. `None` if another build uses it now, or if there is no space for the
    /// so many bytes of Rust code.
    pub fn of(program: &Path, rust: usize, rustc: u32) -> Option<LastBuild> {
        if rustc < OLDEST_RUSTC {
            return None;
        }

        let all = match find_manifest(program) {
            Some(manifest) => manifest.with_file_name("target").join("nozomi/changes"),
            None => cache().join("changes"),
        };
        let needs = BYTES_OF_PROGRAM + rust as u64 * BYTES_FOR_EACH;
        LastBuild::within(&all, program, MOST_BYTES.checked_sub(needs)?)
    }

    /// The other programs in `all` may keep `others` bytes.
    fn within(all: &Path, program: &Path, others: u64) -> Option<LastBuild> {
        let program = std::path::absolute(program).ok()?;
        let mut hasher = DefaultHasher::new();
        program.hash(&mut hasher);
        let name = program.file_stem()?.to_string_lossy();
        let folder = std::path::absolute(all).ok()?.join(format!("{name}-{:016x}", hasher.finish()));

        fs::create_dir_all(all).ok()?;
        // Held until this one is taken, so that nobody removes it.
        let _one_at_a_time = wait_for(all)?;
        fs::create_dir_all(&folder).ok()?;
        let lock = File::create(folder.join("lock")).ok()?;
        lock.try_lock().ok()?;

        if !leaves_at_most(all, &folder, others) {
            return None;
        }

        fs::write(folder.join("made-from"), program.as_os_str().as_encoded_bytes()).ok()?;
        Some(LastBuild { folder, lock })
    }

    /// Where the Rust code goes. If it were somewhere else each time, `rustc` would compile
    /// all of it again.
    pub fn code(&self) -> PathBuf {
        self.folder.join("code")
    }

    pub fn compiled(&self) -> PathBuf {
        self.folder.join("compiled")
    }

    /// Where `rustc` writes the program `out`. That has to stay the same too, and a program
    /// on a Mac says that its line numbers are in the files there.
    pub fn program(&self, out: &Path) -> PathBuf {
        let lines = self.folder.join("lines");

        if cfg!(target_os = "macos") && fs::create_dir_all(&lines).is_ok() {
            return lines.join("program");
        }

        out.to_path_buf()
    }

    /// After something went wrong with it.
    pub fn forget(&self) {
        let _ = fs::remove_dir_all(self.code());
        let _ = fs::remove_dir_all(self.compiled());
    }
}

impl Drop for LastBuild {
    fn drop(&mut self) {
        let _ = self.lock.set_modified(SystemTime::now());
        remove_old_lines(&self.folder.join("lines"));

        if bytes_in(&self.folder) > MOST_BYTES {
            self.forget();
        }
    }
}

/// The files of one build are `program.….1r5fhbo.rcgu.o`, with the same word in each.
fn remove_old_lines(lines: &Path) {
    let mut builds: HashMap<String, (Option<SystemTime>, Vec<PathBuf>)> = HashMap::new();

    for file in files_in(lines) {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Some(word) = name.split('.').nth(2) else { continue };
        let build = builds.entry(word.to_string()).or_default();
        build.0 = build.0.max(file.metadata().and_then(|m| m.modified()).ok());
        build.1.push(file);
    }

    let mut builds: Vec<_> = builds.into_values().collect();
    builds.sort();
    let old = builds.len().saturating_sub(MOST_LINES);
    builds.into_iter().take(old).flat_map(|(_, files)| files).for_each(|f| _ = fs::remove_file(f));
}

/// Removes the programs beside `own` whose file is gone, and the oldest until the others take
/// at most `most` bytes. Says whether they do now: another build may use one of them.
fn leaves_at_most(all: &Path, own: &Path, most: u64) -> bool {
    let built = |folder: &Path| folder.join("lock").metadata().and_then(|m| m.modified()).ok();
    let others = files_in(all).into_iter().filter(|f| f.is_dir() && f != own);
    let mut others: Vec<_> = others.map(|f| (built(&f), bytes_in(&f), f)).collect();
    others.sort();
    let mut bytes: u64 = others.iter().map(|f| f.1).sum();

    for (_, size, folder) in others {
        let is_there = || fs::read_to_string(folder.join("made-from")).is_ok_and(|p| Path::new(&p).exists());
        let is_free = || File::open(folder.join("lock")).map_or(true, |lock| lock.try_lock().is_ok());

        if (bytes > most || !is_there()) && is_free() && fs::remove_dir_all(&folder).is_ok() {
            bytes -= size;
        }
    }

    bytes <= most
}

fn wait_for(folder: &Path) -> Option<File> {
    let lock = File::create(folder.join("lock")).ok()?;
    lock.lock().ok()?;
    Some(lock)
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path()).collect()
}

fn bytes_in(folder: &Path) -> u64 {
    let size = |file: &PathBuf| match file.symlink_metadata() {
        Ok(m) if m.is_dir() => bytes_in(file),
        Ok(m) => m.len() / names_of(&m),
        Err(_) => 0,
    };
    files_in(folder).iter().map(size).sum()
}

/// `rustc` gives a file that didn't change one more name, and that takes no space.
#[cfg(unix)]
fn names_of(file: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(file).max(1)
}
#[cfg(not(unix))]
fn names_of(_: &fs::Metadata) -> u64 {
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn folder(name: &str) -> Folder {
        Folder(std::env::temp_dir().join(format!("nozomi-last-build-{}-{name}", std::process::id())))
    }

    /// Starts to build a program there, while the others may keep so many bytes.
    fn start(all: &Folder, name: &str, others: u64) -> Option<LastBuild> {
        fs::create_dir_all(&all.0).unwrap();
        fs::write(all.0.join(name), "").unwrap();
        LastBuild::within(&all.0, &all.0.join(name), others)
    }

    /// Programs that were built so many seconds ago, and take 1,000 bytes each.
    fn built<const N: usize>(all: &Folder, programs: [(&str, u64); N]) -> [PathBuf; N] {
        programs.map(|(name, seconds)| {
            let build = start(all, name, u64::MAX).unwrap();
            fs::create_dir_all(build.compiled()).unwrap();
            fs::write(build.compiled().join("a.o"), [0; 1000]).unwrap();
            let (folder, lock) = (build.folder.clone(), build.lock.try_clone().unwrap());
            drop(build);
            lock.set_modified(SystemTime::now() - Duration::from_secs(seconds)).unwrap();
            folder
        })
    }

    #[test]
    fn the_oldest_programs_make_room() {
        let all = folder("oldest");
        let folders = built(&all, [("a.nz", 10), ("b.nz", 30), ("c.nz", 20)]);
        let are_there = || folders.each_ref().map(|f| f.exists());
        assert!(start(&all, "own.nz", 4000).is_some());
        assert_eq!(are_there(), [true, true, true]);
        assert!(start(&all, "own.nz", 1500).is_some());
        assert_eq!(are_there(), [true, false, false]);
        // What it kept itself doesn't count: that is in what it needs.
        assert!(start(&all, "a.nz", 100).is_some());
        assert_eq!(are_there(), [true, false, false]);
    }

    #[test]
    fn a_program_whose_file_is_gone_goes_too() {
        let all = folder("gone");
        let [a, b] = built(&all, [("a.nz", 10), ("b.nz", 30)]);
        fs::remove_file(all.0.join("a.nz")).unwrap();
        assert!(start(&all, "own.nz", u64::MAX).is_some());
        assert_eq!([a.exists(), b.exists()], [false, true]);
    }

    #[test]
    fn a_program_that_is_built_now_stays() {
        let all = folder("now");
        let [folder] = built(&all, [("busy.nz", 50)]);
        let busy = start(&all, "busy.nz", u64::MAX).unwrap();
        assert!(start(&all, "busy.nz", u64::MAX).is_none());
        assert!(start(&all, "own.nz", 500).is_none(), "there is no space");
        assert!(folder.exists());
        drop(busy);
        assert!(start(&all, "own.nz", 500).is_some());
        assert!(!folder.exists());
    }

    #[test]
    fn a_very_big_program_keeps_nothing() {
        let all = folder("big");
        fs::create_dir_all(&all.0).unwrap();
        fs::write(all.0.join("package.toml"), "").unwrap();
        fs::write(all.0.join("main.nz"), "").unwrap();
        let of = |rust| LastBuild::of(&all.0.join("main.nz"), rust, OLDEST_RUSTC).is_some();
        assert_eq!([of(100_000), of(9_000_000), of(10_000_000)], [true, true, false]);
    }

    #[test]
    fn only_the_newest_builds_keep_their_lines() {
        let lines = folder("lines");
        fs::create_dir_all(&lines.0).unwrap();

        for build in 0..MOST_LINES as u64 + 3 {
            for unit in ["x", "y"] {
                let file = File::create(lines.0.join(format!("program.{unit}.build{build}.rcgu.o"))).unwrap();
                // What didn't change is as old as in the first build.
                let age = if unit == "x" { 1000 } else { 900 - build };
                file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
            }
        }

        remove_old_lines(&lines.0);
        let is_there = |build: usize| lines.0.join(format!("program.x.build{build}.rcgu.o")).exists();
        assert_eq!(files_in(&lines.0).len(), 2 * MOST_LINES);
        assert!(!is_there(2) && is_there(3) && is_there(MOST_LINES + 2));
    }

    #[cfg(unix)]
    #[test]
    fn a_file_with_two_names_counts_once() {
        let all = folder("names");
        fs::create_dir_all(&all.0).unwrap();
        fs::write(all.0.join("a"), [0; 1000]).unwrap();
        fs::hard_link(all.0.join("a"), all.0.join("b")).unwrap();
        assert_eq!(bytes_in(&all.0), 1000);
    }
}
