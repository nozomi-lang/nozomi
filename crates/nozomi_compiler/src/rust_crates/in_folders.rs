//! Did anything change in the crates of a program that are in folders? Cargo knows it by the times
//! of the files that `rustc` read, and by each `Cargo.toml`. So does this, and it takes no time. To
//! ask Cargo takes longer than all the rest of a check.

use super::cargo::{cargo_home, variables};
use crate::json::{parse, Json};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Is all that `seen` wrote to this file still so?
pub fn are_same(file: &Path) -> bool {
    let text = fs::read_to_string(file).unwrap_or_default();
    let is_same = |line: &str| line.splitn(3, ' ').last().is_some_and(|path| about(Path::new(path)) == line);
    text.split_once('\n').is_some_and(|(first, files)| first == variables() && files.lines().all(is_same))
}

/// What the crates in folders were made from, for `are_same`. `metadata` and `build` are what Cargo
/// said, which started at `start` to build them for the project in `own`. `None` if only Cargo can
/// tell whether it has to build them again.
pub fn seen(metadata: &str, build: &str, own: &Path, start: SystemTime) -> Option<String> {
    let own = own.canonicalize().ok()?;
    let metadata = parse(metadata)?;
    let mut folders = HashMap::new();

    for package in metadata.get("packages")?.items().iter().filter(|p| p.has("source").is_none()) {
        let folder = Path::new(package.get("manifest_path")?.str()?).parent()?;
        let mut kinds = package.get("targets")?.items().iter().filter_map(|t| t.get("kind")).flat_map(Json::items);

        // A build script can look at anything.
        if kinds.any(|kind| kind.str() == Some("custom-build")) {
            return None;
        }

        folders.insert(package.get("id")?.str()?, folder);
    }

    // The workspace of a crate can be in any folder above it, and settings of Cargo too. A new
    // `build.rs` counts without a word in `Cargo.toml`.
    let above: HashSet<&Path> = folders.values().chain([&&*own]).flat_map(|folder| folder.ancestors()).collect();
    let names = ["Cargo.toml", "build.rs", ".cargo/config.toml", ".cargo/config"];
    let mut files: Vec<PathBuf> = above.iter().flat_map(|folder| names.map(|name| folder.join(name))).collect();
    files.extend(cargo_home().into_iter().flat_map(|home| ["config.toml", "config"].map(|name| home.join(name))));
    folders.retain(|_, folder| !folder.starts_with(&own));
    let mut libraries = Vec::new();

    for made in build.lines().filter_map(parse) {
        if made.get("package_id").and_then(Json::str).is_some_and(|id| folders.contains_key(id)) {
            let mut all = made.get("filenames")?.items().iter().filter_map(Json::str).map(PathBuf::from);
            let library = all.find(|file| file.extension().is_some_and(|end| end != "rmeta"))?;
            files.extend(read_for(&library)?);
            libraries.push(library);
        }
    }

    // Something that was written in the meantime, Cargo may have seen or not.
    files.retain(|file| !file.starts_with(&own));

    if files.iter().any(|file| file.metadata().and_then(|m| m.modified()).is_ok_and(|time| time >= start)) {
        return None;
    }

    let lines: String = files.iter().chain(&libraries).map(|file| about(file) + "\n").collect();
    Some(format!("{}\n{lines}", variables()))
}

/// What `seen` wrote to this file, or each file of the crates if that says nothing. `folders` are
/// those that `package.toml` names. What Cargo said about the project in `own` has those that they use.
pub fn files(seen: &Path, own: &Path, folders: Vec<PathBuf>) -> BTreeSet<PathBuf> {
    let text = fs::read_to_string(seen).unwrap_or_default();
    let known = text.lines().skip(1).filter_map(|line| line.splitn(3, ' ').nth(2)).map(PathBuf::from);
    let is_library = |file: &Path| file.extension().is_some_and(|end| LIBRARIES.iter().any(|l| *l == end));
    let known: BTreeSet<PathBuf> = known.filter(|file| file.is_file() && !is_library(file)).collect();

    if !known.is_empty() {
        return known;
    }

    let own = own.canonicalize().unwrap_or_default();
    let metadata = fs::read_to_string(own.join("metadata.json")).ok().and_then(|text| parse(&text));
    let packages = metadata.as_ref().and_then(|all| all.get("packages")).map(Json::items).unwrap_or_default();
    let local = packages.iter().filter(|package| package.has("source").is_none());
    let local = local.filter_map(|p| Some(Path::new(p.get("manifest_path")?.str()?).parent()?.to_path_buf()));
    let mut all = BTreeSet::new();
    folders.into_iter().chain(local.filter(|folder| !folder.starts_with(&own))).for_each(|f| add_files(&f, &mut all));
    all
}

const LIBRARIES: [&str; 6] = ["rlib", "rmeta", "a", "so", "dylib", "dll"];

/// Not what Cargo or Git keep there.
fn add_files(folder: &Path, all: &mut BTreeSet<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (name, path) = (entry.file_name(), entry.path());
        let is_kept = name == "target" || name.to_string_lossy().starts_with('.');

        match entry.file_type() {
            Ok(kind) if kind.is_dir() && !is_kept => add_files(&path, all),
            Ok(kind) if kind.is_file() && !is_kept => _ = all.insert(path),
            _ => {}
        }
    }
}

/// The files that `rustc` read for a library. It lists them beside it.
fn read_for(library: &Path) -> Option<Vec<PathBuf>> {
    let name = library.file_stem()?.to_str()?;
    let list = library.with_file_name(format!("{}.d", name.strip_prefix("lib").unwrap_or(name)));
    let list = fs::read_to_string(list).ok()?;
    // Cargo sets those with its name itself.
    let is_other = |line: &str| line.strip_prefix("# env-dep:").is_some_and(|name| !name.starts_with("CARGO_"));

    if list.lines().any(is_other) {
        return None;
    }

    let files = list.lines().filter_map(|line| line.strip_suffix(':'));
    let files: Vec<PathBuf> = files.map(|file| PathBuf::from(file.replace("\\ ", " "))).collect();
    (!files.is_empty() && files.iter().all(|file| file.is_absolute())).then_some(files)
}

/// When a file was written, its length and its path.
fn about(file: &Path) -> String {
    let about = file.metadata().and_then(|m| Ok((m.modified()?, m.len())));
    let time = |time: SystemTime| time.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let (time, length) = about.map_or((0, 0), |(written, length)| (time(written), length));
    format!("{time} {length} {}", file.display())
}
