//! Kinds of text that are a `String` in Nozomi, in the brackets of another type.
use crate::lent::Found;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

pub fn parent(path: &Path) -> Found<&Path> {
    path.parent().map_or(Found::Nothing, Found::One)
}
pub fn last(path: &Path) -> Found<&OsStr> {
    path.file_name().map_or(Found::Nothing, Found::One)
}
pub fn kept_last(path: &Path) -> Found<OsString> {
    path.file_name().map_or(Found::Nothing, |name| Found::One(name.into()))
}
/// Each with the number of its parts.
pub fn sized(paths: &[PathBuf]) -> Found<Vec<(PathBuf, usize)>> {
    Found::One(paths.iter().map(|p| (p.clone(), p.components().count())).collect())
}
pub fn joined(found: Found<PathBuf>, name: &str) -> Found<PathBuf> {
    match found {
        Found::One(path) => Found::One(path.join(name)),
        Found::Nothing => Found::Nothing,
    }
}
