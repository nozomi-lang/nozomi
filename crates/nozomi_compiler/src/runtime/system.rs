// What `Fs`, `Path`, `Env` and `Process` ask of the system. The interpreter and
// built programs share this file, so that both do the same.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// What went wrong, for a person.
type Answer<T> = Result<T, String>;

/// Says which path it is about.
fn about<T>(path: &str, result: io::Result<T>) -> Answer<T> {
    let path = if path.is_empty() { "an empty path" } else { path };
    result.map_err(|e| format!("{path}: {e}"))
}
fn about_both<T>(from: &str, to: &str, result: io::Result<T>) -> Answer<T> {
    about(&format!("{from} to {to}"), result)
}
/// Text that isn't UTF-8 is an error: changing it would name something else.
fn as_text(name: OsString) -> Answer<String> {
    name.into_string().map_err(|name| format!("{name:?} isn't valid UTF-8"))
}

// ---- files

pub fn read(path: &str) -> Answer<String> {
    about(path, fs::read_to_string(path))
}
pub fn write(path: &str, text: &str) -> Answer<()> {
    about(path, fs::write(path, text))
}
pub fn read_bytes(path: &str) -> Answer<Vec<u8>> {
    about(path, fs::read(path))
}
pub fn write_bytes(path: &str, bytes: &[u8]) -> Answer<()> {
    about(path, fs::write(path, bytes))
}

const OTHER: u8 = 0;
const FILE: u8 = 1;
const FOLDER: u8 = 2;
const LINK: u8 = 3;
const NOTHING: u8 = 4;

fn kind_of(of: fs::FileType) -> u8 {
    match of {
        _ if of.is_file() => FILE,
        _ if of.is_dir() => FOLDER,
        _ if of.is_symlink() => LINK,
        _ => OTHER,
    }
}
/// What is there. For a link, what it points to.
pub fn kind(path: &str) -> u8 {
    fs::metadata(path).map_or(NOTHING, |found| kind_of(found.file_type()))
}
/// Each name, and what it is. A link is a link.
pub fn read_dir(path: &str) -> Answer<Vec<(String, u8)>> {
    let mut entries = Vec::new();

    for entry in about(path, fs::read_dir(path))? {
        let entry = about(path, entry)?;
        let kind = kind_of(about(path, entry.file_type())?);
        entries.push((as_text(entry.file_name()).map_err(|why| format!("{path}: the name {why}"))?, kind));
    }

    Ok(entries)
}
pub fn mkdir_all(path: &str) -> Answer<()> {
    about(path, fs::create_dir_all(path))
}
/// `remove_dir` refuses a folder with something in it.
pub fn remove(path: &str) -> Answer<()> {
    // With a `/` at the end, the system would follow a link.
    let name = path.trim_end_matches('/');
    let is = |path: &str, what: fn(&fs::Metadata) -> bool| fs::symlink_metadata(path).is_ok_and(|m| what(&m));
    about(
        path,
        match path {
            _ if is(name, fs::Metadata::is_symlink) => fs::remove_file(name),
            _ if is(path, fs::Metadata::is_dir) => fs::remove_dir(path),
            _ => fs::remove_file(path),
        },
    )
}
pub fn rename(from: &str, to: &str) -> Answer<()> {
    about_both(from, to, fs::rename(from, to))
}
/// Copying a file onto itself would leave it empty.
pub fn copy(from: &str, to: &str) -> Answer<()> {
    let place = |path| fs::metadata(path).map(|m| (m.dev(), m.ino()));

    if place(from).is_ok_and(|a| place(to).is_ok_and(|b| a == b)) {
        return Err(format!("{from} to {to}: this is the same file"));
    }

    about_both(from, to, fs::copy(from, to).map(|_| ()))
}
fn path_as_text(path: PathBuf) -> Answer<String> {
    as_text(path.into_os_string()).map_err(|why| format!("the path {why}"))
}
pub fn canonicalize(path: &str) -> Answer<String> {
    path_as_text(about(path, fs::canonicalize(path))?)
}

// ---- the environment

pub fn var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}
pub fn vars() -> Vec<(String, String)> {
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}
pub fn current_dir() -> Answer<String> {
    path_as_text(about("the current folder", std::env::current_dir())?)
}
pub fn set_current_dir(path: &str) -> Answer<()> {
    about(path, std::env::set_current_dir(path))
}

// ---- other programs

/// The code or the signal it ended with, its output and its errors.
pub type Ended = (Option<i32>, Option<i32>, String, String);

pub fn run<'a>(
    program: &str,
    args: impl Iterator<Item = &'a str>,
    dir: &str,
    vars: impl Iterator<Item = (&'a str, &'a str)>,
    input: &str,
) -> Answer<Ended> {
    // The system says only "not found", for the program and the folder alike.
    if !about(dir, fs::metadata(dir))?.is_dir() {
        return Err(format!("{dir}: this isn't a folder"));
    }

    let mut command = Command::new(program);
    command.args(args).current_dir(dir).stdout(Stdio::piped()).stderr(Stdio::piped());
    command.stdin(if input.is_empty() { Stdio::null() } else { Stdio::piped() });

    for (name, value) in vars {
        if name.is_empty() || name.contains('=') {
            return Err(format!("`{name}` can't be the name of a variable"));
        }

        command.env(name, value);
    }

    let failed = |e: io::Error| format!("cannot run `{program}`: {e}");
    let mut child = command.spawn().map_err(failed)?;
    let stdin = child.stdin.take();
    // It may print a lot before it has read everything.
    let out = std::thread::scope(|threads| {
        if let Some(mut stdin) = stdin {
            // It is fine if the program doesn't read all of it.
            threads.spawn(move || drop(stdin.write_all(input.as_bytes())));
        }

        child.wait_with_output()
    });
    let out = out.map_err(failed)?;
    let text = |bytes: Vec<u8>| {
        String::from_utf8(bytes).map_err(|_| format!("`{program}` printed something that isn't valid UTF-8"))
    };
    Ok((out.status.code(), out.status.signal(), text(out.stdout)?, text(out.stderr)?))
}
