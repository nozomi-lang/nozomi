//! The programs that `nozomi run` had to build, kept so that an unchanged one
//! starts at once.

use crate::disk::{use_now, Store};
use crate::rust_crates::{cache, Libraries};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How many programs stay, and on a Mac the lines of how many. `disk` has the limit in bytes.
const MOST: usize = 100;
/// What is newer always stays: many programs may be built at the same time.
const NEW: Duration = Duration::from_secs(60);
/// The file that says where the lines of a program are that was compiled in pieces.
const PIECES: &str = "pieces";

/// Where the program for this Rust code is, or will be, once this `rustc` made it.
pub fn place(rust: &str, rustc_version: &str, libraries: &Libraries) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    (rust, rustc_version, &libraries.folders, &libraries.native, &libraries.package).hash(&mut hasher);

    for (name, file) in &libraries.crates {
        // Cargo writes a crate again when anything in it changed.
        let written = file.metadata().and_then(|m| m.modified()).ok();
        (name, file, written).hash(&mut hasher);
    }

    folder().join(format!("{:016x}", hasher.finish()))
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
    let part = place.with_extension(std::process::id().to_string());
    let moved = std::fs::create_dir_all(folder())
        .and_then(|_| std::fs::copy(&built, &part))
        .and_then(|_| std::fs::rename(&part, &place));
    if moved.is_err() {
        return built;
    }

    for old in old_ones(&folder()) {
        let _ = std::fs::remove_file(old);
    }

    Store::shared().tidy();
    place
}

/// Where `rustc` writes the program `out`. On a Mac a program only says where
/// the files with its line numbers are: next to where it was linked. So that
/// is a folder that stays, and that no other program gets.
pub fn lines_beside(out: &Path, rust: &str) -> PathBuf {
    if !cfg!(target_os = "macos") {
        return out.to_path_buf();
    }

    let mut hasher = DefaultHasher::new();
    (std::path::absolute(out).unwrap_or_else(|_| out.to_path_buf()), rust).hash(&mut hasher);
    let own = lines().join(format!("{}-{:016x}", name_of(out), hasher.finish()));

    // The files of the same program, built before.
    let _ = std::fs::remove_dir_all(&own);

    if std::fs::create_dir_all(&own).is_err() {
        return out.to_path_buf();
    }

    for old in old_ones(&lines()) {
        let _ = std::fs::remove_dir_all(old);
    }

    own.join("program")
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

    for old in old_ones(&lines()) {
        let _ = std::fs::remove_dir_all(old);
    }
}

/// Moves a program that was made there to where it belongs.
pub fn put(made: &Path, out: &Path) -> std::io::Result<()> {
    if made == out {
        return Ok(());
    }

    let files = std::fs::read_dir(made.parent().unwrap_or(made)).into_iter().flatten().flatten().map(|f| f.path());
    files.filter(|f| f.extension().is_some_and(|e| e == "o")).for_each(|f| _ = with_own_names(&f));
    rename(made, out)?;
    Store::shared().tidy();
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

fn folder() -> PathBuf {
    cache().join("programs")
}
fn lines() -> PathBuf {
    cache().join("lines")
}
fn name_of(program: &Path) -> String {
    program.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
