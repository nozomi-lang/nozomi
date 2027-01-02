//! `nozomi run --check-unsafe`: run a program in Miri, which knows what every
//! byte of memory is and stops at the first wrong use of it.

use crate::ast::Span;
use crate::build::{build, build_tests_in, write_rust, BuildError, Built, CRATE};
use crate::check::CheckError;
use crate::json::Json;
use crate::rust::in_source;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const INSTALL: &str =
    "`--check-unsafe` needs Miri, a tool of Rust. With `rustup`, from https://rustup.rs, this installs it:

  rustup toolchain install nightly --component miri,rust-src";

const THREADS_LEFT: &str = "the main thread terminated without waiting for all remaining threads";

/// The exit code of the program, or what it did wrong.
pub fn run(path: &str, source: &str, args: &[String], work: &Path) -> Result<i32, BuildError> {
    let toolchain = toolchain()?;
    let program = Checked::new(build(path, source, work, &work.join("program"), false)?, toolchain, work)?;

    match program.run(args, Stdio::inherit(), &mut |line| eprintln!("{line}"))? {
        (_, Some(e)) => Err(BuildError::Program(vec![e], program.built.sources)),
        (code, None) => Ok(code),
    }
}

/// The tests of a program, to run in Miri.
pub fn tests(path: &str, source: &str, work: &Path) -> Result<Checked, BuildError> {
    let toolchain = toolchain()?;
    Checked::new(build_tests_in(path, source, work)?, toolchain, work)
}

/// A program that Miri can run.
pub struct Checked {
    pub built: Built,
    toolchain: String,
    library: String,
    main: PathBuf,
}

impl Checked {
    fn new(built: Built, toolchain: String, work: &Path) -> Result<Checked, BuildError> {
        if built.uses_crates {
            return Err(BuildError::Tool("`--check-unsafe` can't check a program that uses Rust crates".into()));
        }

        if built.uses_c {
            return Err(BuildError::Tool(
                "`--check-unsafe` can't look into C, and this program has an `extern` block".into(),
            ));
        }

        // A program that was built before is only copied.
        write_rust(&built.rust, "", work)?;
        Ok(Checked { built, library: library(&toolchain)?, toolchain, main: work.join("main.rs") })
    }

    /// The exit code, and what the program did wrong. `say` gets each line of
    /// its error output.
    pub fn run(
        &self,
        args: &[String],
        out: Stdio,
        say: &mut dyn FnMut(&str),
    ) -> Result<(i32, Option<CheckError>), BuildError> {
        let failed = |e: std::io::Error| BuildError::Tool(format!("cannot run Miri: {e}"));
        let mut miri = Command::new("rustup")
            .args(["run", &self.toolchain, "miri", "--edition=2024", "--error-format=json"])
            .args(["--crate-name", CRATE, "--sysroot", &self.library])
            // Files, the time and the environment are the real ones. With one core,
            // `par for` would start no threads.
            .args(["-Zmiri-disable-isolation", "-Zmiri-tree-borrows", "-Zmiri-num-cpus=4"])
            .arg(&self.main)
            .arg("--")
            .args(args)
            .stdout(out)
            .stderr(Stdio::piped())
            .spawn()
            .map_err(failed)?;
        let mut found = None;
        let mut is_done = false;

        for line in BufReader::new(miri.stderr.take().expect("it is piped")).lines() {
            let line = line.map_err(failed)?;
            // What the program itself prints can stand before it on the line.
            let at = line.find("{\"$message_type\"").unwrap_or(line.len());

            match crate::json::parse(&line[at..]) {
                // The threads of `par for` wait for more work until the program ends.
                Some(d) if d.get("message").and_then(Json::str).is_some_and(|m| m.starts_with(THREADS_LEFT)) => {
                    is_done = found.is_none();
                }
                Some(d) if found.is_none() && !is_done => found = problem(&self.built, &d),
                // After the error, Miri shows the memory it is about.
                None if found.is_none() && !is_done => say(&line),
                _ => {}
            }
        }

        let status = miri.wait().map_err(failed)?;
        Ok((if is_done { 0 } else { status.code().unwrap_or(1) }, found))
    }
}

/// The Rust toolchain that has Miri. Only `rustup` has one: Nozomi's own Rust
/// can't run it, so this comes before a download of that.
fn toolchain() -> Result<String, BuildError> {
    let missing = || BuildError::Tool(INSTALL.into());
    let list = Command::new("rustup").args(["toolchain", "list"]).output().map_err(|_| missing())?;
    let list = String::from_utf8_lossy(&list.stdout).into_owned();
    let has_miri = |name: &&str| {
        let found = Command::new("rustup").args(["which", "--toolchain", name, "miri"]).output();
        found.is_ok_and(|o| o.status.success())
    };
    let names = list.lines().filter_map(|l| l.split_whitespace().next()).filter(|n| n.starts_with("nightly"));
    names.into_iter().find(has_miri).map(str::to_string).ok_or_else(missing)
}

/// Rust's own library, compiled for Miri. The first time, this makes it.
fn library(toolchain: &str) -> Result<String, BuildError> {
    let made = Command::new("rustup")
        .args(["run", toolchain, "cargo-miri", "miri", "setup", "--print-sysroot"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| BuildError::Tool(format!("cannot run Miri: {e}")))?;
    if !made.status.success() {
        let text = String::from_utf8_lossy(&made.stderr);
        return Err(BuildError::Tool(format!("cannot prepare Miri:\n{text}\n{INSTALL}")));
    }

    Ok(String::from_utf8_lossy(&made.stdout).trim().to_string())
}

/// Miri's words for a mistake, and ours.
const MISTAKES: &[(&str, &str)] = &[
    ("Data race", "two threads use this memory at the same time, and one of them writes to it"),
    ("uninitialized", "this reads memory that nothing was written to"),
    ("null pointer", "this pointer is null"),
    ("dangling", "this uses memory that was already freed"),
    ("has been freed", "this uses memory that was already freed"),
    ("deallocat", "this memory can't be freed here"),
    ("in-bounds", "this pointer is outside its memory"),
    ("out-of-bounds", "this pointer is outside its memory"),
    ("alignment", "this pointer isn't aligned for its type"),
    ("forbidden", "this pointer isn't valid any more: something else borrowed or changed the same place"),
    ("invalid value", "these bytes aren't a value of this type"),
];

/// The error in one of Miri's messages, if it is about the program.
fn problem(built: &Built, message: &Json) -> Option<CheckError> {
    if message.get("level")?.str()? != "error" {
        return None;
    }

    let text = message.get("message")?.str()?;

    let (code, ours) = if let Some(what) = text.strip_prefix("Undefined Behavior: ") {
        let ours = MISTAKES.iter().find(|(theirs, _)| what.contains(theirs)).map(|m| m.1);
        ("undefined-behaviour", ours.unwrap_or("this breaks a rule of `unsafe` code").to_string())
    } else if text.starts_with("memory leaked") {
        ("memory-leak", "this memory is never freed".to_string())
    } else if let Some(what) = text.strip_prefix("unsupported operation: ") {
        ("unsupported", format!("`--check-unsafe` can't run this: {what}"))
    } else if text.starts_with("abnormal termination") || text.starts_with("aborting due to") {
        // The program stopped itself, and has said why.
        return None;
    } else {
        return Some(CheckError::new("backend", &(0..0), format!("Miri failed: {text}")));
    };

    let mut frames = places(built, message);
    // The mistake is often deep in the library, and its cause outside.
    let is_own = |s: &Span| !built.library.iter().any(|r| r.contains(&s.start));

    if frames.iter().any(is_own) {
        frames.retain(is_own);
    }

    frames.dedup();
    let mut frames = frames.into_iter();
    let span = frames.next().unwrap_or(0..0);
    let notes = frames.take(3).map(|s| (s, "called from here".to_string())).collect();
    Some(CheckError {
        notes,
        help: Some(format!("Miri says: {}", text.trim_end_matches(", allocated here:"))),
        ..CheckError::new(code, &span, ours)
    })
}

/// Where it happened, and the calls that led there. Miri writes them as text:
/// `at lines_0_0.rs:62:22: 62:39`, or `at part_3.rs:62:22: 62:39` in the library.
fn places(built: &Built, message: &Json) -> Vec<Span> {
    let files = built.rust.files();
    let offset = |file: &str, line: &str, column: &str| {
        let text = files.iter().flat_map(|f| f.texts()).find(|(name, _)| *name == file)?.1;
        let before = line.trim().parse::<usize>().ok()?.checked_sub(1)?;
        let start = text.split_inclusive('\n').take(before).map(str::len).sum::<usize>();
        let column = column.trim().parse::<usize>().ok()?.checked_sub(1)?;
        let rest = &text[start..];
        in_source(&files, file, start + rest.char_indices().nth(column).map_or(rest.len(), |c| c.0))
    };
    let children = message.get("children").map(|c| c.items()).unwrap_or_default();
    let lines = children.iter().filter_map(|c| c.get("message")?.str()).flat_map(str::lines);
    lines
        .filter_map(|l| {
            let parts: Vec<&str> = l.trim().strip_prefix("at ")?.rsplitn(5, ':').collect();
            let [end_column, end_line, column, line, path] = parts[..] else { return None };
            let file = path.rsplit('/').next()?;
            built.rust.nozomi_span(&(offset(file, line, column)?..offset(file, end_line, end_column)?))
        })
        .collect()
}
