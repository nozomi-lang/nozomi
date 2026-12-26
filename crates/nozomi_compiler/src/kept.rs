//! The programs that `nozomi run` had to build, kept so that an unchanged one
//! starts at once.

use crate::rust_crates::{cache, Libraries};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How many programs stay. Each takes about a megabyte.
const MOST: usize = 100;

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

/// Notes that a program is used now, and says whether it is there.
pub fn is_there(program: &Path) -> bool {
    let Ok(file) = std::fs::File::open(program) else { return false };
    let _ = file.set_modified(SystemTime::now());
    true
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

    let files = std::fs::read_dir(folder()).into_iter().flatten().flatten();
    let mut all: Vec<_> = files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
    all.sort();

    for (_, old) in all.iter().take(all.len().saturating_sub(MOST)) {
        let _ = std::fs::remove_file(old);
    }

    place
}

fn folder() -> PathBuf {
    cache().join("programs")
}
