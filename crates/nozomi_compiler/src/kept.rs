//! The programs that `nozomi run` had to build, kept so that an unchanged one
//! starts at once.

use crate::disk::{is_free, own_name, use_now, Held, Store};
use crate::release::Options;
use crate::rust_crates::{cache, Libraries};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How many programs stay, and on a Mac the lines of how many. `disk` has the limit in bytes.
const MOST: usize = 100;
/// What is newer always stays: many programs may be built at the same time.
const NEW: Duration = Duration::from_secs(60);
/// So many commands can build the same program at the same time, and all have its lines.
const TOGETHER: usize = 10;
/// The file that says where the lines of a program are that was compiled in pieces.
const PIECES: &str = "pieces";

/// Where the program for this Rust code and build options is, or will be, once this
/// `rustc` made it.
pub fn place_for(rust: &str, options: &Options, rustc_version: &str, libraries: &Libraries) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    (rust, &options.flags, options.extra, rustc_version, &libraries.folders, &libraries.native, &libraries.package)
        .hash(&mut hasher);
    options.place.hash(&mut hasher);

    for (name, file) in &libraries.crates {
        // Cargo writes a crate again when anything in it changed.
        let meta = file.metadata().ok();
        let written = meta.as_ref().and_then(|m| m.modified().ok());
        let len = meta.as_ref().map(|m| m.len());
        (name, file, written, len).hash(&mut hasher);
    }

    for library in &libraries.c {
        library.version.hash(&mut hasher);
    }

    for file in libraries.c.iter().flat_map(|c| c.files()) {
        let meta = file.metadata().ok();
        (&file, meta.as_ref().map(|m| m.len()), meta.and_then(|m| m.modified().ok())).hash(&mut hasher);
    }

    folder().join(format!("{:016x}", hasher.finish()))
}

/// Are two files identical in content?
pub fn same_file(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (std::fs::metadata(a), std::fs::metadata(b)) else { return false };

    if ma.len() != mb.len() {
        return false;
    }

    let (Ok(mut fa), Ok(mut fb)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    let (mut ba, mut bb) = ([0u8; 65536], [0u8; 65536]);

    loop {
        let Ok(na) = read_chunk(&mut fa, &mut ba) else { return false };
        let Ok(nb) = read_chunk(&mut fb, &mut bb) else { return false };

        if na != nb || ba[..na] != bb[..nb] {
            return false;
        }

        if na == 0 {
            return true;
        }
    }
}

fn read_chunk(file: &mut std::fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0;

    while total < buf.len() {
        let n = file.read(&mut buf[total..])?;

        if n == 0 {
            break;
        }

        total += n;
    }

    Ok(total)
}

/// Copies a cached program to `out`, replacing it atomically.
pub fn copy_to(src: &Path, out: &Path) -> std::io::Result<()> {
    if src == out {
        return Ok(());
    }

    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }

    let part = out.with_file_name(own_name(&format!(".{}.part", name_of(out))));
    std::fs::copy(src, &part)?;

    if let Err(err) = std::fs::rename(&part, out) {
        let _ = std::fs::remove_file(&part);
        return Err(err);
    }

    Ok(())
}

/// Notes that a program is used now, and says whether it is there, with its lines.
pub fn is_there(program: &Path) -> bool {
    let mut needed = vec![program.to_path_buf()];

    if cfg!(target_os = "macos") {
        let start = format!("{}-", name_of(program));
        let mut lines = std::fs::read_dir(lines()).into_iter().flatten().flatten();
        let Some(own) = lines.find(|f| f.file_name().to_string_lossy().starts_with(&start)) else { return false };
        let pieces = std::fs::read_to_string(own.path().join(PIECES)).unwrap_or_default();

        if !pieces.lines().all(|piece| Path::new(piece).exists()) {
            return false;
        }

        needed.push(own.path());
    }

    needed.iter().all(|path| use_now(path))
}

/// Keeps a new program at its place, and throws away those that nobody ran for
/// the longest time. Gives the path it can be run from.
pub fn keep(built: PathBuf, place: PathBuf) -> PathBuf {
    // Another `run` may start the same program right now, so it appears there
    // all at once.
    let part = place.with_extension(own_name("part"));
    let moved = std::fs::create_dir_all(folder())
        .and_then(|_| std::fs::copy(&built, &part))
        .and_then(|_| std::fs::rename(&part, &place));
    if moved.is_err() {
        return built;
    }

    remove_old(&folder());
    Store::shared().tidy_sometimes();
    place
}

/// Where `rustc` writes the program `out`. On a Mac a program only says where
/// the files with its line numbers are: next to where it was linked. So that
/// is a folder that stays, and that no other program gets. Nobody removes it while it is held.
pub fn lines_beside(out: &Path, rust: &str) -> (PathBuf, Option<Held>) {
    let held = if cfg!(target_os = "macos") { lines_of(&Store::shared(), out, rust) } else { None };
    (held.as_ref().map_or_else(|| out.to_path_buf(), |held| held.folder.join("program")), held)
}

fn lines_of(store: &Store, out: &Path, rust: &str) -> Option<Held> {
    let all = store.folder.join("lines");
    let mut hasher = DefaultHasher::new();
    (std::path::absolute(out).unwrap_or_else(|_| out.to_path_buf()), rust).hash(&mut hasher);
    let own = format!("{}-{:016x}", name_of(out), hasher.finish());

    let _one_at_a_time = store.lock()?;
    // It can have the files of the same program, built before. Another command may build it now.
    let places = (0..TOGETHER).map(|n| if n == 0 { own.clone() } else { format!("{own}-{n}") });
    let held = places.into_iter().find_map(|name| Held::empty(all.join(name)))?;
    remove_old_lines(&all);
    Some(held)
}

fn remove_old_lines(all: &Path) {
    for old in old_ones(all).iter().filter(|old| is_free(old)) {
        let _ = std::fs::remove_dir_all(old);
    }
}

/// The same for a program that was compiled in pieces. Its line numbers are in these files, which
/// stay for the next builds, but not for ever.
pub fn lines_are_in(pieces: &[PathBuf], program: &Path) {
    if !cfg!(target_os = "macos") || pieces.is_empty() {
        return;
    }

    let own = lines().join(format!("{}-{PIECES}", name_of(program)));
    let all: String = pieces.iter().map(|piece| format!("{}\n", piece.display())).collect();
    let _ = std::fs::create_dir_all(&own).and_then(|_| std::fs::write(own.join(PIECES), all));

    remove_old_lines(&lines());
}

/// Moves a program that was made there to where it belongs.
pub fn put(made: &Path, out: &Path) -> std::io::Result<()> {
    if made == out {
        return Ok(());
    }

    let files = std::fs::read_dir(made.parent().unwrap_or(made)).into_iter().flatten().flatten().map(|f| f.path());
    files.filter(|f| f.extension().is_some_and(|e| e == "o")).for_each(|f| _ = with_own_names(&f));
    rename(made, out)?;
    Store::shared().tidy_sometimes();
    Ok(())
}

pub fn rename(made: &Path, out: &Path) -> std::io::Result<()> {
    if made == out {
        return Ok(());
    }

    if std::fs::rename(made, out).is_ok() {
        return Ok(());
    }

    // It is on another disk.
    std::fs::copy(made, out)?;
    std::fs::remove_file(made)
}

/// Inlining between the parts of a program renames `main` to `main.llvm.123` in
/// this file, and the linker names it `main` again. The name ends at a zero.
fn with_own_names(object: &Path) -> std::io::Result<()> {
    const ADDED: &[u8] = b".llvm.";
    let mut bytes = std::fs::read(object)?;
    let places: Vec<usize> = (0..bytes.len()).filter(|i| bytes[*i] == b'.' && bytes[*i..].starts_with(ADDED)).collect();

    if places.is_empty() {
        return Ok(());
    }

    places.into_iter().for_each(|i| bytes[i] = 0);
    std::fs::write(object, bytes)
}

/// What is in this folder, without the newest ones.
fn old_ones(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut all: Vec<_> = files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
    all.sort();
    let is_new = |written: &SystemTime| written.elapsed().is_ok_and(|age| age < NEW);
    let count = all.len().saturating_sub(MOST);
    all.into_iter().take(count).filter(|(written, _)| !is_new(written)).map(|(_, path)| path).collect()
}

/// Leaves only the newest files there.
pub fn remove_old(folder: &Path) {
    for old in old_ones(folder) {
        let _ = std::fs::remove_file(old);
    }
}

fn folder() -> PathBuf {
    cache().join("programs")
}
fn lines() -> PathBuf {
    cache().join("lines")
}
fn name_of(program: &Path) -> String {
    program.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn cache_key_changes_with_options_rustc_and_crates() {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("nozomi-kept-test-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rlib = dir.join("libfoo.rlib");
        std::fs::write(&rlib, b"rlib-v1").unwrap();

        let rust = "fn main() {}";
        let debug = Options::debug();
        let release = Options { flags: vec!["-Copt-level=3".into()], extra: "", place: 0 };
        let mut libs = Libraries::default();
        libs.crates.push(("foo".into(), rlib.clone()));

        let base = place_for(rust, &debug, "rustc 1.85.0 (aaaa)", &libs);
        // Different options.
        assert_ne!(base, place_for(rust, &release, "rustc 1.85.0 (aaaa)", &libs));
        // Different rustc version.
        assert_ne!(base, place_for(rust, &debug, "rustc 1.86.0 (bbbb)", &libs));
        // Different Rust code.
        assert_ne!(base, place_for("fn main() { println!(\"hi\"); }", &debug, "rustc 1.85.0 (aaaa)", &libs));
        // Changed crate file (different length / mtime).
        std::fs::write(&rlib, b"rlib-v2-longer").unwrap();
        assert_ne!(base, place_for(rust, &debug, "rustc 1.85.0 (aaaa)", &libs));
        // Added crate.
        let mut libs2 = libs.clone();
        libs2.crates.push(("bar".into(), dir.join("libbar.rlib")));
        assert_ne!(
            place_for(rust, &debug, "rustc 1.85.0 (aaaa)", &libs),
            place_for(rust, &debug, "rustc 1.85.0 (aaaa)", &libs2)
        );

        // same_file and copy_to.
        let copy = dir.join("copy");
        copy_to(&rlib, &copy).unwrap();
        assert!(same_file(&rlib, &copy));
        std::fs::write(&copy, b"tampered123456").unwrap();
        assert!(!same_file(&rlib, &copy));
        std::fs::remove_file(&copy).unwrap();
        assert!(!same_file(&rlib, &copy));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Each has a part of its own until the copy is whole.
    #[test]
    fn many_threads_can_copy_to_the_same_place() {
        let folder = crate::disk::for_test("copies");
        let (from, to) = (folder.join("from"), folder.join("to"));
        std::fs::write(&from, vec![7; 300_000]).unwrap();
        let copy = || (0..50).for_each(|_| copy_to(&from, &to).unwrap());
        std::thread::scope(|threads| (0..8).for_each(|_| _ = threads.spawn(copy)));
        assert!(same_file(&from, &to));
        assert_eq!(crate::disk::files_in(&folder).len(), 2);
    }

    #[test]
    fn nobody_removes_the_lines_of_a_program_that_is_built_now() {
        let store = crate::disk::tests::store("held-lines", 0);
        let all = store.folder.join("lines");
        let build = || lines_of(&store, Path::new("tea"), "fn main() {}").unwrap();
        let first = build();
        std::fs::write(first.folder.join("a.o"), "1").unwrap();
        let second = build();
        assert_ne!(first.folder, second.folder);

        for n in 0..MOST {
            std::fs::create_dir(all.join(format!("other-{n}"))).unwrap();
        }

        for held in [&first, &second] {
            crate::disk::tests::make_older(&held.folder.join("lock"), 900);
            crate::disk::tests::make_older(&held.folder, 900);
        }

        store.tidy();
        remove_old_lines(&all);
        assert!(first.folder.join("a.o").exists() && second.folder.exists());

        // Later it is like all others, and the next build of the program starts with an empty one.
        let folder = first.folder.clone();
        drop(first);
        assert!(folder.join("a.o").exists() && !folder.join("lock").exists());
        assert_eq!(build().folder, folder);
        assert!(!folder.join("a.o").exists());
        crate::disk::tests::make_older(&folder, 900);
        remove_old_lines(&all);
        assert!(!folder.exists() && second.folder.exists());
    }
}
