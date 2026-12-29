//! Which program a module's file belongs to.

use crate::ast::Stmt;
use crate::link::snake;
pub use crate::packages::folders as package_folders;
use nozomi_syntax::table::{HashMap, New};
use std::path::{Path, PathBuf};

/// The main file of the program that `file` is a module of: the one whose
/// `mod` lines lead to it. `None` for a main file, and for a file on its own.
pub fn main_file(file: &Path) -> Option<PathBuf> {
    find(file, &HashMap::new(), &mut Vec::new())
}

/// The same, reading open unsaved files from `open` instead of disk.
pub fn main_file_with(file: &Path, open: &HashMap<PathBuf, String>) -> Option<PathBuf> {
    find(file, open, &mut Vec::new())
}

/// The `.nz` and `.nzi` files in a folder, and in those inside it.
pub fn source_files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut inside: Vec<PathBuf> =
        std::fs::read_dir(folder).into_iter().flatten().filter_map(|e| Some(e.ok()?.path())).collect();
    inside.sort();

    for path in inside {
        let name = path.file_name().unwrap_or_default().to_string_lossy();

        if path.is_dir() {
            let is_other = name.starts_with('.') || ["target", "node_modules"].contains(&&*name);

            if !is_other && !path.is_symlink() {
                found.extend(source_files(&path));
            }
        } else if name.ends_with(".nz") || name.ends_with(".nzi") {
            found.push(path);
        }
    }

    found
}

/// The files in a folder, and in those inside it, that have tests.
pub fn files_with_tests(folder: &Path) -> Vec<PathBuf> {
    let has_tests = |text: String| text.contains("#[test]") || crate::link::has_examples(&text);
    let files = source_files(folder).into_iter().filter(|f| std::fs::read_to_string(f).is_ok_and(has_tests));
    let mut found: Vec<PathBuf> = files.map(|f| f.with_extension("nz")).collect();
    found.dedup();
    found
}

fn find(file: &Path, open: &HashMap<PathBuf, String>, seen: &mut Vec<PathBuf>) -> Option<PathBuf> {
    if seen.iter().any(|s| s == file) {
        return None;
    }

    seen.push(file.to_path_buf());
    let folder = file.parent()?;
    // `order/pricing.nz` is a module of `order.nz`.
    let folder = if folder.as_os_str().is_empty() { Path::new(".") } else { folder };
    let name = folder
        .canonicalize()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_owned()))
        .or_else(|| folder.file_name().map(|n| n.to_owned()))?;
    let around = if folder.file_name().is_some() { folder.with_file_name(name) } else { folder.join("..").join(name) };
    let parent = around.with_extension("nz");

    if has_mod(&parent, file, open) {
        return find(&parent, open, seen);
    }

    // The files of a program's own modules are next to its main file.
    let mut mains: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(file.with_file_name(e.ok()?.file_name())))
        .collect();
    for path in open.keys() {
        if let Some(p_folder) = path.parent() {
            let p_folder = if p_folder.as_os_str().is_empty() { Path::new(".") } else { p_folder };

            if same_dir(p_folder, folder)
                && !mains.iter().any(|m| same_file(&m.to_string_lossy(), &path.to_string_lossy()))
            {
                mains.push(path.clone());
            }
        }
    }

    mains.sort();
    mains
        .into_iter()
        .filter(|m| !same_file(&m.to_string_lossy(), &file.to_string_lossy()) && has_mod(m, file, open))
        .find(|m| find(m, open, seen).is_none())
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a == b || a.canonicalize().ok().is_some_and(|ca| b.canonicalize().ok() == Some(ca))
}

fn read_text(file: &Path, open: &HashMap<PathBuf, String>) -> Option<String> {
    if let Some(text) = open.get(file) {
        return Some(text.clone());
    }

    let key = file.to_string_lossy();

    if let Some((_, text)) = open.iter().find(|(p, _)| same_file(&p.to_string_lossy(), &key)) {
        return Some(text.clone());
    }

    std::fs::read_to_string(file).ok()
}

/// Does this file have the `mod` line for `module`?
fn has_mod(file: &Path, module: &Path, open: &HashMap<PathBuf, String>) -> bool {
    if file.extension().is_none_or(|e| e != "nz") {
        return false;
    }

    let Some(text) = read_text(file, open) else { return false };
    let is_it =
        |s: &Stmt| matches!(s, Stmt::Mod { name, .. } if module.file_stem().is_some_and(|m| *m == *snake(name)));
    text.contains("mod ") && nozomi_syntax::parser::parse_file(&text).0.items.iter().any(is_it)
}

pub fn same_file(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }

    let place = |path: &str| {
        let p = Path::new(path);
        p.canonicalize().ok().or_else(|| {
            let parent = p.parent()?.canonicalize().ok()?;
            Some(parent.join(p.file_name()?))
        })
    };
    place(a).is_some_and(|a| place(b) == Some(a))
}
