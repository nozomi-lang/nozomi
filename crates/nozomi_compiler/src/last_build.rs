//! What `rustc` made of a program the last time, so that the next `nozomi build --debug`
//! compiles only what changed. It takes a lot of space, so there is a limit.

use crate::disk::{bytes_in, files_in, Locked, Store, MOST_BYTES};
use crate::rust_crates::find_manifest;
use nozomi_syntax::table::{HashMap, New};
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// So much is needed for a program, and for each byte of its Rust code. While `rustc` works,
/// it has the files of the last build and the new ones.
const BYTES_OF_PROGRAM: u64 = 15_000_000;
const BYTES_FOR_EACH: u64 = 40;
/// On a Mac, so many builds of a program keep the files with their line numbers. Someone may
/// have a copy of an older one.
const MOST_LINES: usize = 10;
/// Older versions of `rustc` give the files of each build the same names, so that an older
/// program would find the lines of a newer one.
const OLDEST_RUSTC: u32 = 88;

/// Another build of the same program can't use it until this is dropped.
pub struct LastBuild {
    folder: PathBuf,
    lock: Locked,
}

impl LastBuild {
    /// It is in the `target` of the project, or in the cache of this computer for a program
    /// without one. `None` if another build uses it now, or if there is no space for the
    /// so many bytes of Rust code.
    pub fn of(program: &Path, rust: usize, rustc: u32) -> Option<LastBuild> {
        if let Some(manifest) = find_manifest(program) {
            let all = manifest.with_file_name("target").join("nozomi/changes");
            return LastBuild::in_folder(&all, program, rust, rustc);
        }

        let store = Store::shared();
        LastBuild::within(&store, &store.folder.join("changes"), program, needs(rust, rustc)?)
    }

    /// The same, with a folder for the last builds of all programs.
    pub fn in_folder(all: &Path, program: &Path, rust: usize, rustc: u32) -> Option<LastBuild> {
        LastBuild::within(&Store::new(all.to_path_buf()), all, program, needs(rust, rustc)?)
    }

    /// `all` has the last builds of all programs, and `store` has room for so many bytes.
    fn within(store: &Store, all: &Path, program: &Path, bytes: u64) -> Option<LastBuild> {
        let program = std::path::absolute(program).ok()?;
        let mut hasher = DefaultHasher::new();
        program.hash(&mut hasher);
        let name = program.file_stem()?.to_string_lossy();
        let folder = all.join(format!("{name}-{:016x}", hasher.finish()));

        // Held until this one is taken, so that nobody removes it.
        let _one_at_a_time = store.lock()?;

        if !store.make_room(bytes, &folder) {
            return None;
        }

        let folder = std::path::absolute(folder).ok()?;
        fs::create_dir_all(&folder).ok()?;
        let lock = Locked::now(File::create(folder.join("lock")).ok()?)?;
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

    /// Where the compiled runtimes for all programs are.
    pub fn runtimes() -> PathBuf {
        Store::shared().folder.join("runtimes")
    }

    /// After something went wrong with it.
    pub fn forget(&self) {
        let _ = fs::remove_dir_all(self.code());
        let _ = fs::remove_dir_all(self.compiled());
        let _ = fs::remove_dir_all(self.folder.join("units"));
    }
}

impl Drop for LastBuild {
    fn drop(&mut self) {
        self.lock.use_now();
        remove_old_lines(&self.folder.join("lines"));

        if bytes_in(&self.folder) > MOST_BYTES {
            self.forget();
        }
    }
}

/// So many bytes, if this version of `rustc` can do it.
fn needs(rust: usize, rustc: u32) -> Option<u64> {
    (rustc >= OLDEST_RUSTC).then_some(BYTES_OF_PROGRAM + rust as u64 * BYTES_FOR_EACH)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::tests::{make_older, store};
    use std::time::Duration;

    /// Starts to build a program there that needs so many bytes.
    fn start(all: &Store, name: &str, bytes: u64) -> Option<LastBuild> {
        let folder = &all.folder;
        fs::write(folder.join(name), "").unwrap();
        LastBuild::within(all, folder, &folder.join(name), bytes)
    }

    /// Programs that were built so many seconds ago, and keep 1,000 bytes each.
    fn built<const N: usize>(all: &Store, programs: [(&str, u64); N]) -> [PathBuf; N] {
        programs.map(|(name, seconds)| {
            let build = start(all, name, 0).unwrap();
            fs::create_dir_all(build.compiled()).unwrap();
            fs::write(build.compiled().join("a.o"), [0; 1000]).unwrap();
            let folder = build.folder.clone();
            drop(build);
            make_older(&folder.join("lock"), seconds);
            folder
        })
    }

    #[test]
    fn the_oldest_programs_make_room() {
        let all = store("last-builds", 5000);
        let folders = built(&all, [("a.nz", 100), ("b.nz", 300), ("c.nz", 200)]);
        let are_there = || folders.each_ref().map(|f| f.exists());
        assert!(start(&all, "own.nz", 1000).is_some());
        assert_eq!(are_there(), [true, true, true]);
        assert!(start(&all, "own.nz", 3500).is_some());
        assert_eq!(are_there(), [true, false, false]);
        // What it kept itself doesn't count: that is in what it needs.
        assert!(start(&all, "a.nz", 4800).is_some());
        assert_eq!(are_there(), [true, false, false]);
    }

    #[test]
    fn a_program_whose_file_is_gone_goes_too() {
        let all = store("gone", MOST_BYTES);
        let [a, b] = built(&all, [("a.nz", 100), ("b.nz", 300)]);
        fs::remove_file(all.folder.join("a.nz")).unwrap();
        assert!(start(&all, "own.nz", 0).is_some());
        assert_eq!([a.exists(), b.exists()], [false, true]);
    }

    #[test]
    fn a_program_that_is_built_now_stays() {
        let all = store("now", 1500);
        let [folder] = built(&all, [("busy.nz", 500)]);
        let busy = start(&all, "busy.nz", 0).unwrap();
        make_older(&folder.join("lock"), 500);
        assert!(start(&all, "busy.nz", 0).is_none());
        assert!(start(&all, "own.nz", 1000).is_none(), "there is no space");
        assert!(folder.exists());
        drop(busy);
        make_older(&folder.join("lock"), 500);
        assert!(start(&all, "own.nz", 1000).is_some());
        assert!(!folder.exists());
    }

    #[test]
    fn a_very_big_program_keeps_nothing() {
        let all = store("big", MOST_BYTES);
        let main = all.folder.join("main.nz");
        fs::write(all.folder.join("package.toml"), "").unwrap();
        fs::write(&main, "").unwrap();
        let of = |rust| LastBuild::of(&main, rust, OLDEST_RUSTC).is_some();
        assert_eq!([of(100_000), of(24_000_000), of(25_000_000)], [true, true, false]);
    }

    #[test]
    fn only_the_newest_builds_keep_their_lines() {
        let lines = &store("lines", MOST_BYTES).folder;
        fs::create_dir_all(lines).unwrap();

        for build in 0..MOST_LINES as u64 + 3 {
            for unit in ["x", "y"] {
                let file = File::create(lines.join(format!("program.{unit}.build{build}.rcgu.o"))).unwrap();
                // What didn't change is as old as in the first build.
                let age = if unit == "x" { 1000 } else { 900 - build };
                file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
            }
        }

        remove_old_lines(lines);
        let is_there = |build: usize| lines.join(format!("program.x.build{build}.rcgu.o")).exists();
        assert_eq!(files_in(lines).len(), 2 * MOST_LINES);
        assert!(!is_there(2) && is_there(3) && is_there(MOST_LINES + 2));
        fs::remove_dir_all(lines).unwrap();
    }
}
