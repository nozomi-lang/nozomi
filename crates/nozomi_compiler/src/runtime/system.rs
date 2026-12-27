// What `Fs`, `Path`, `Env` and `Process` ask of the system. The interpreter and
// built programs share this file, so that both do the same.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Seek, Write};
use std::os::fd::AsRawFd;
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
    text_of(path, about(path, fs::read(path))?)
}
/// What a file has, without a copy.
fn text_of(path: &str, bytes: Vec<u8>) -> Answer<String> {
    if !super::is_utf8(&bytes) {
        return Err(format!("{path}: stream did not contain valid UTF-8"));
    }

    // SAFETY: it was checked right here.
    Ok(unsafe { String::from_utf8_unchecked(bytes) })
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

pub fn append(path: &str, text: &str) -> Answer<()> {
    append_bytes(path, text.as_bytes())
}
pub fn append_bytes(path: &str, bytes: &[u8]) -> Answer<()> {
    let file = fs::OpenOptions::new().append(true).create(true).open(path);
    about(path, file.and_then(|mut file| file.write_all(bytes)))
}

/// A new file. What it was given waits until there is enough of it for the system.
pub struct Writer {
    file: io::BufWriter<fs::File>,
    path: String,
}

pub fn create(path: &str) -> Answer<Writer> {
    let file = about(path, fs::File::create(path))?;
    Ok(Writer { file: io::BufWriter::with_capacity(1 << 16, file), path: path.into() })
}
impl Writer {
    pub fn write(&mut self, bytes: &[u8]) -> Answer<()> {
        about(&self.path, self.file.write_all(bytes))
    }
    pub fn flush(&mut self) -> Answer<()> {
        about(&self.path, self.file.flush())
    }
}

/// An open file, or the lines of it that start in a range.
pub struct Open {
    file: fs::File,
    path: String,
    /// What was read already, but not given yet.
    rest: Vec<u8>,
    /// How many bytes there are until the end of the range.
    left: u64,
}

/// The least that a part of a file has room for.
const PART: usize = 1 << 17;

pub fn open(path: &str, range: std::ops::Range<u64>) -> Answer<Open> {
    let file = about(path, fs::File::open(path))?;
    let mut open = Open { file, path: path.into(), rest: Vec::new(), left: range.end.saturating_sub(range.start) };

    // The first line starts after a line break, which may be the byte before the range.
    if range.start > 0 && open.left > 0 {
        about(path, open.file.seek(io::SeekFrom::Start(range.start - 1)))?;
        open.left += 1;
        open.skip_line()?;
    }

    Ok(open)
}
impl Open {
    fn skip_line(&mut self) -> Answer<()> {
        let mut bytes = Vec::with_capacity(PART);

        loop {
            bytes.clear();
            let count = self.fill(&mut bytes)?;
            let found = bytes.iter().position(|b| *b == b'\n');
            let end = found.map_or(count, |at| at + 1);
            self.left = self.left.saturating_sub(end as u64);

            if found.is_some() || count == 0 || self.left == 0 {
                self.rest.extend_from_slice(&bytes[end..]);
                return Ok(());
            }
        }
    }
    /// Where the last line of the range ends, if `bytes` has that.
    fn last_end(&self, bytes: &[u8]) -> Option<usize> {
        let last = usize::try_from(self.left).ok()? - 1;
        let after = bytes.get(last..)?.iter().position(|b| *b == b'\n')?;
        Some(last + after + 1)
    }
    /// Puts the next lines into the memory of `text`, all of them whole.
    pub fn read(&mut self, text: &mut String) -> Answer<()> {
        let mut bytes = std::mem::take(text).into_bytes();
        self.read_byte_lines(&mut bytes)?;
        *text = text_of(&self.path, bytes)?;
        Ok(())
    }
    /// The same, whatever the bytes are.
    pub fn read_byte_lines(&mut self, bytes: &mut Vec<u8>) -> Answer<()> {
        bytes.clear();

        if self.left == 0 {
            return Ok(());
        }

        bytes.append(&mut self.rest);
        bytes.reserve_exact(PART.saturating_sub(bytes.len()));

        let end = loop {
            if bytes.len() == bytes.capacity() {
                bytes.reserve(bytes.len());
            }

            let start = bytes.len();
            let count = self.fill(bytes)?;

            if let Some(end) = self.last_end(bytes) {
                break end;
            }

            match bytes[start..].iter().rposition(|b| *b == b'\n') {
                Some(at) => break start + at + 1,
                None if count == 0 => break start,
                None => {}
            }
        };

        self.left = self.left.saturating_sub(end as u64);
        self.rest.extend_from_slice(&bytes[end..]);
        bytes.truncate(end);
        Ok(())
    }
    /// Puts the next bytes into the memory of `bytes`.
    pub fn read_bytes(&mut self, bytes: &mut Vec<u8>) -> Answer<()> {
        bytes.clear();

        if self.left == 0 {
            return Ok(());
        }

        bytes.append(&mut self.rest);

        if bytes.is_empty() {
            bytes.reserve_exact(PART);
            self.fill(bytes)?;
        }

        if let Some(end) = self.last_end(bytes) {
            bytes.truncate(end);
            self.left = 0;
        } else {
            // One that is left waits for the end of the last line.
            self.left = self.left.saturating_sub(bytes.len() as u64).max(1);
        }

        Ok(())
    }
    /// Reads once, as much as `bytes` still has room for but not far beyond the range, and says
    /// how much it was. Rust's own `read` would need zeros there first, for each small file again.
    fn fill(&self, bytes: &mut Vec<u8>) -> Answer<usize> {
        let most = self.left.saturating_sub(bytes.len() as u64).saturating_add(1 << 12).min(1 << 30) as usize;
        let room = bytes.spare_capacity_mut();

        loop {
            // SAFETY: the system writes no more than there is room for.
            let count = unsafe { read_file(self.file.as_raw_fd(), room.as_mut_ptr().cast(), room.len().min(most)) };

            if let Ok(count) = usize::try_from(count) {
                // SAFETY: that many were written.
                unsafe { bytes.set_len(bytes.len() + count) };
                return Ok(count);
            }

            let why = io::Error::last_os_error();

            if why.kind() != io::ErrorKind::Interrupted {
                return about(&self.path, Err(why));
            }
        }
    }
}

unsafe extern "C" {
    #[link_name = "read"]
    fn read_file(file: i32, to: *mut std::ffi::c_void, size: usize) -> isize;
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
/// The size, what it is, whether the path itself is a link, and the time of the last change
/// in milliseconds since 1970.
pub fn metadata(path: &str) -> Answer<(u64, u8, bool, i64)> {
    let found = about(path, fs::metadata(path))?;
    let is_link = about(path, fs::symlink_metadata(path))?.is_symlink();
    let modified = found.mtime() * 1000 + found.mtime_nsec() / 1_000_000;
    Ok((found.len(), kind_of(found.file_type()), is_link, modified))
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
    remove_with(path, |path| fs::remove_dir(path))
}
/// `remove_dir_all` removes the links in a folder, and not what they point to.
pub fn remove_all(path: &str) -> Answer<()> {
    remove_with(path, |path| fs::remove_dir_all(path))
}
fn remove_with(path: &str, remove_folder: fn(&str) -> io::Result<()>) -> Answer<()> {
    // With a `/` at the end, the system would follow a link.
    let name = path.trim_end_matches('/');
    let is = |path: &str, what: fn(&fs::Metadata) -> bool| fs::symlink_metadata(path).is_ok_and(|m| what(&m));
    about(
        path,
        match path {
            _ if is(name, fs::Metadata::is_symlink) => fs::remove_file(name),
            _ if is(path, fs::Metadata::is_dir) => remove_folder(path),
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
