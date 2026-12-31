//! One line on the terminal for a person who waits for Rust crates. It comes when the work takes
//! longer than a second, changes in its place, and goes away at the end.

use crate::json::{parse, Json};
use std::io::{BufRead, BufReader, IsTerminal, Read, Write};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Another command has the folder where the crates are built.
pub const WAITING: &str = "waiting for another command that builds Rust crates";

const PATIENCE: Duration = Duration::from_secs(1);
/// Between two steps of the same work is less than this.
const PAUSE: Duration = Duration::from_millis(500);
/// How many characters fit in a small terminal.
const WIDTH: usize = 79;

/// What the line says, as long as this is there.
pub struct Line(Option<Shown>);

struct Shown {
    text: Arc<(Mutex<State>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct State {
    text: String,
    is_over: bool,
}

/// When the work began that several lines tell about, and when the last one of them ended.
static WORK: Mutex<Option<(Instant, Instant)>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Line {
    pub fn new(text: &str) -> Line {
        let is_dumb = std::env::var_os("TERM").is_some_and(|term| term == "dumb");

        if is_dumb || !std::io::stderr().is_terminal() {
            return Line(None);
        }

        let now = Instant::now();
        let began = lock(&WORK).filter(|(_, ended)| now < *ended + PAUSE).map_or(now, |(began, _)| began);
        let state = State { text: text.to_string(), is_over: false };
        let text = Arc::new((Mutex::new(state), Condvar::new()));
        let same = text.clone();
        let thread = std::thread::Builder::new().spawn(move || show(&same, began + PATIENCE)).ok();
        *lock(&WORK) = Some((began, now));
        Line(Some(Shown { text, thread }))
    }

    pub fn say(&self, text: String) {
        let Some(shown) = &self.0 else { return };
        lock(&shown.text.0).text = text;
        shown.text.1.notify_all();
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let Some(shown) = &mut self.0 else { return };
        lock(&shown.text.0).is_over = true;
        shown.text.1.notify_all();
        _ = shown.thread.take().map(JoinHandle::join);

        if let Some((_, ended)) = &mut *lock(&WORK) {
            *ended = Instant::now();
        }
    }
}

fn show((state, changed): &(Mutex<State>, Condvar), from: Instant) {
    let mut now = lock(state);

    while !now.is_over && Instant::now() < from {
        let left = from.saturating_duration_since(Instant::now());
        now = changed.wait_timeout(now, left).unwrap_or_else(PoisonError::into_inner).0;
    }

    let mut last = String::new();

    while !now.is_over {
        if now.text != last {
            last.clone_from(&now.text);
            _ = write!(std::io::stderr(), "\r\x1b[K{}", in_width(&last));
        }

        now = changed.wait(now).unwrap_or_else(PoisonError::into_inner);
    }

    if !last.is_empty() {
        _ = write!(std::io::stderr(), "\r\x1b[K");
    }
}

fn in_width(text: &str) -> String {
    match text.char_indices().nth(WIDTH - 1) {
        Some((end, _)) if text[end..].chars().count() > 1 => format!("{}…", &text[..end]),
        _ => text.to_string(),
    }
}

/// What Cargo said so far.
#[derive(Default)]
struct Cargo {
    /// The packages that it has begun to build, and not finished.
    open: Vec<String>,
    done: usize,
    other: Option<String>,
}

impl Cargo {
    /// A line for people: `   Compiling serde v1.0.228`.
    fn hear(&mut self, line: &str) {
        let mut words = line.split_whitespace();
        self.other = None;

        match (words.next(), words.next()) {
            (Some("Compiling"), Some(name)) => self.open.push(name.to_string()),
            (Some("Downloading" | "Downloaded"), Some(name)) if !name.starts_with(|c: char| c.is_ascii_digit()) => {
                self.other = Some(format!("downloading the Rust crates: {name}"));
            }
            (Some("Downloading"), Some(_)) => self.other = Some("downloading the Rust crates".into()),
            // It also waits for the folder of downloads, but only for a moment.
            (Some("Blocking"), _) if line.contains("build directory") => self.other = Some(WAITING.into()),
            _ => {}
        }
    }

    /// One for programs: a library, macros, a build script or its result.
    fn read(&mut self, line: &str) {
        let Some(message) = parse(line) else { return };
        let is_new = message.get("fresh").is_some_and(|fresh| !Json::is_true(fresh));

        if !is_new || message.get("reason").and_then(Json::str) != Some("compiler-artifact") {
            return;
        }

        let kinds = message.get("target").and_then(|t| t.get("kind")).map(Json::items).unwrap_or_default();
        let is_script = kinds.iter().any(|kind| kind.str() == Some("custom-build"));
        let id = message.get("package_id").and_then(Json::str).unwrap_or_default();
        let is_it = |name: &String| name_of(id) == name.as_str();

        if let Some(at) = self.open.iter().position(is_it).filter(|_| !is_script) {
            self.open.remove(at);
            self.done += 1;
        }
    }

    fn text(&self) -> String {
        if let Some(other) = &self.other {
            return other.clone();
        }

        let count = if self.done == 0 { String::new() } else { format!(" ({} done)", self.done) };
        let start = format!("building the Rust crates{count}");
        // The first ones wait for the longest time.
        if self.open.is_empty() {
            start
        } else {
            format!("{start}: {}", self.open.join(", "))
        }
    }
}

/// `serde` in `registry+https://…#serde@1.0.228`, and `tool` in `path+file:///home/tool#1.0.0`.
fn name_of(id: &str) -> &str {
    let (place, last) = id.rsplit_once('#').unwrap_or((id, ""));

    match last.split_once('@') {
        Some((name, _)) => name,
        None => place.rsplit('/').next().unwrap_or(place),
    }
}

/// `Command::output`, and the line says what Cargo does.
pub fn output_of(cargo: &mut Command, line: &Line) -> std::io::Result<Output> {
    if line.0.is_none() {
        return cargo.output();
    }

    let mut child = cargo.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let said = Mutex::new(Cargo::default());
    let hear = |text: &str, how: fn(&mut Cargo, &str)| {
        let mut said = lock(&said);
        how(&mut said, text);
        line.say(said.text());
    };
    let (stdout, stderr) = std::thread::scope(|threads| {
        let stderr = threads.spawn(|| read(err, &|text| hear(text, Cargo::hear)));
        (read(out, &|text| hear(text, Cargo::read)), stderr.join().unwrap_or_default())
    });
    Ok(Output { status: child.wait()?, stdout, stderr })
}

fn read(from: Option<impl Read>, hear: &dyn Fn(&str)) -> Vec<u8> {
    let (mut all, Some(from)) = (Vec::new(), from) else { return Vec::new() };
    let mut from = BufReader::new(from);

    loop {
        let start = all.len();

        match from.read_until(b'\n', &mut all) {
            Ok(0) | Err(_) => return all,
            Ok(_) => hear(&String::from_utf8_lossy(&all[start..])),
        }
    }
}

#[test]
fn the_line_says_which_crates_cargo_builds() {
    let mut cargo = Cargo::default();
    let built = |id: &str, kind: &str| {
        format!(r#"{{"reason":"compiler-artifact","package_id":"{id}","target":{{"kind":["{kind}"]}},"fresh":false}}"#)
    };
    cargo.hear("    Blocking waiting for file lock on package cache\n");
    assert_eq!(cargo.text(), "building the Rust crates");
    cargo.hear(" Downloading crates ...\n");
    cargo.hear("  Downloaded serde v1.0.228\n");
    assert_eq!(cargo.text(), "downloading the Rust crates: serde");
    cargo.hear("   Compiling libsqlite3-sys v0.35.0\n");
    cargo.hear("   Compiling serde v1.0.228\n");
    cargo.hear("   Compiling tool v1.0.0 (/home/tool)\n");
    assert_eq!(cargo.text(), "building the Rust crates: libsqlite3-sys, serde, tool");
    cargo.read(&built("registry+https://github.com/rust-lang/crates.io-index#libsqlite3-sys@0.35.0", "custom-build"));
    cargo.read(&built("registry+https://github.com/rust-lang/crates.io-index#serde@1.0.228", "lib"));
    cargo.read(&built("path+file:///home/tool#1.0.0", "lib"));
    assert_eq!(cargo.text(), "building the Rust crates (2 done): libsqlite3-sys");
    cargo.hear("    Blocking waiting for file lock on build directory\n");
    assert_eq!(cargo.text(), WAITING);
}

#[test]
fn a_long_line_is_cut() {
    let long = "ä".repeat(WIDTH);
    assert_eq!(in_width(&long), long);
    assert_eq!(in_width(&format!("{long}ä")), format!("{}…", "ä".repeat(WIDTH - 1)));
}
