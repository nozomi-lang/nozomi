//! Holds the parser against an older one. It says a lot about the lines of other languages, and a
//! right program must never be taken for one of them. Such a mistake is easy to make and hard to
//! see: a test that changes a program at random can't tell a wrong change from a wrong parser.
//!
//! `cargo test -p nozomi_compiler --test older_parser -- --ignored --nocapture`
//!
//! `NOZOMI_BEFORE=<commit>` names another parser to compare with, and `NOZOMI_FUZZ_SEED=7` makes
//! other changes.

mod common;

use common::layout::{change, meaning, names, programs, renamed, OTHER_WORDS};
use common::{setting, Rng};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

/// The last commit whose parser reads few lines of other languages.
const BEFORE: &str = "cdbbed3318f3844660088160e9427ee9de7ac2d8";

/// Answers each text with what it means: a length and the text, both ways.
const READER: &str = r#"
use std::io::{Read, Write};

fn main() {
    let (mut from, mut to) = (std::io::stdin().lock(), std::io::stdout().lock());
    let mut size = [0; 8];

    while from.read_exact(&mut size).is_ok() {
        let mut text = vec![0; u64::from_le_bytes(size) as usize];
        from.read_exact(&mut text).unwrap();
        let (file, errors) = nozomi_syntax::parser::parse_file(std::str::from_utf8(&text).unwrap());
        let answer = if errors.is_empty() { format!("{:?}", file.items) } else { String::new() };
        to.write_all(&(answer.len() as u64).to_le_bytes()).unwrap();
        to.write_all(answer.as_bytes()).unwrap();
        to.flush().unwrap();
    }
}
"#;

/// Builds a program with the parser of `commit`.
fn reader_of(root: &Path, commit: &str) -> PathBuf {
    let folder = root.join("target/older-parser").join(commit);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("reader/src")).unwrap();
    let archive = folder.join("parser.tar");
    let run = |command: &mut Command| assert!(command.status().unwrap().success(), "{command:?}");

    run(Command::new("git").current_dir(root).arg("archive").arg("-o").arg(&archive).args([
        commit,
        "crates/nozomi_syntax",
        "Cargo.toml",
    ]));
    run(Command::new("tar").arg("-xf").arg(&archive).arg("-C").arg(&folder));

    let manifest = std::fs::read_to_string(folder.join("Cargo.toml")).unwrap();
    let members = manifest.lines().find(|line| line.starts_with("members")).unwrap();
    let manifest = manifest.replace(members, "members = [\"crates/nozomi_syntax\", \"reader\"]");
    std::fs::write(folder.join("Cargo.toml"), manifest).unwrap();
    std::fs::write(folder.join("reader/src/main.rs"), READER).unwrap();
    std::fs::write(
        folder.join("reader/Cargo.toml"),
        "[package]\nname = \"reader\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
         [dependencies]\nnozomi_syntax = { path = \"../crates/nozomi_syntax\" }\n",
    )
    .unwrap();

    run(Command::new(env!("CARGO"))
        .args(["build", "--offline", "-p", "reader"])
        .current_dir(&folder)
        .env("CARGO_TARGET_DIR", folder.join("target")));
    folder.join("target/debug/reader").with_extension(std::env::consts::EXE_EXTENSION)
}

struct Older(Child, ChildStdin, ChildStdout);

impl Older {
    fn start(reader: &Path) -> Older {
        let mut child = Command::new(reader).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (to, from) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        Older(child, to, from)
    }

    fn meaning(&mut self, text: &str) -> Option<String> {
        self.1.write_all(&(text.len() as u64).to_le_bytes()).unwrap();
        self.1.write_all(text.as_bytes()).unwrap();
        let mut size = [0; 8];
        self.2.read_exact(&mut size).unwrap();
        let mut answer = vec![0; u64::from_le_bytes(size) as usize];
        self.2.read_exact(&mut answer).unwrap();
        (!answer.is_empty()).then(|| common::layout::without_places(std::str::from_utf8(&answer).unwrap()))
    }
}

impl Drop for Older {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The error for a text that the older parser reads, and its line.
fn refused(text: &str) -> String {
    let (_, errors) = nozomi_syntax::parser::parse_file(text);
    let Some(error) = errors.first() else { return "means something else".into() };
    let start = text[..error.range.start].rfind('\n').map_or(0, |at| at + 1);
    let line: String = text[start..].lines().next().unwrap_or("").trim().chars().take(160).collect();
    format!("{}\n    {line}", error.message)
}

#[test]
#[ignore = "builds an older parser"]
fn right_programs_are_read_as_before() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let reader = reader_of(&root, &std::env::var("NOZOMI_BEFORE").unwrap_or(BEFORE.into()));
    let seed = setting("NOZOMI_FUZZ_SEED").unwrap_or(1);
    let mut files = programs(&["std", "tests", "examples", "benches", "packages", "comparisons", "crates"]);
    // What the older parser passed over in these is an error now.
    files.retain(|file| {
        !std::fs::read_to_string(file.with_extension("expect")).is_ok_and(|text| text.contains("error[syntax]"))
    });
    let (next, right, tried) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let wrong = Mutex::new(BTreeMap::<String, PathBuf>::new());

    let one = |older: &mut Older, file: &PathBuf| {
        let source = std::fs::read_to_string(file).unwrap();
        let Some(before) = older.meaning(&source) else { return };
        let mut is_same = |text: &str, before: &str, now: &Option<String>| {
            if older.meaning(text).is_none_or(|m| m != before) {
                return None;
            }

            tried.fetch_add(1, Relaxed);
            let is_same = meaning(text) == *now;

            if !is_same {
                wrong.lock().unwrap().insert(refused(text), file.clone());
            }

            Some(is_same)
        };

        let now = meaning(&source);
        right.fetch_add(1, Relaxed);

        if is_same(&source, &before, &now) == Some(false) || now.is_none() {
            wrong.lock().unwrap().insert(refused(&source), file.clone());
            return;
        }

        // Each line goes on in the one before it, where the older parser reads the same then.
        let (mut text, mut at) = (source.clone(), 0);

        while let Some(end) = text[at..].find('\n').map(|n| at + n) {
            let next = text.len() - text[end..].trim_start().len();
            let joined = format!("{} {}", &text[..end], &text[next..]);
            let stays = next < text.len() && is_same(&joined, &before, &now) == Some(true);
            (text, at) = if stays { (joined, end) } else { (text, next) };
        }

        let mut rng = Rng::for_program(seed, &source, 0);
        let mut text = source.clone();

        for i in 0..60 {
            if let Some(new) = change(&mut rng, &text, &format!("c{i}c")).filter(|new| *new != text) {
                if is_same(&new, &before, &now) == Some(true) {
                    text = new;
                }
            }
        }

        let names = names(&source);

        for _ in 0..names.len().min(20) {
            let (name, word) = (*rng.pick(&names), *rng.pick(OTHER_WORDS));
            let plain = renamed(&source, name, "zzq");
            let new = renamed(&source, name, word);

            if source.contains(word) {
                continue;
            }

            // The older parser can have a meaning for the word as well.
            let (Some(was), Some(now)) = (older.meaning(&plain), meaning(&plain)) else { continue };
            let reads = older.meaning(&new).is_some_and(|m| renamed(&m, word, "zzq") == was);
            tried.fetch_add(usize::from(reads), Relaxed);

            if reads && meaning(&new).is_none_or(|m| renamed(&m, word, "zzq") != now) {
                wrong.lock().unwrap().insert(refused(&new), file.clone());
            }
        }
    };

    std::thread::scope(|s| {
        for _ in 0..4 {
            let work = || {
                let mut older = Older::start(&reader);

                while let Some(file) = files.get(next.fetch_add(1, Relaxed)) {
                    one(&mut older, file);
                }
            };
            std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, work).unwrap();
        }
    });

    println!("{} of {} files are right, read in {} ways", right.into_inner(), files.len(), tried.into_inner());
    let wrong: Vec<_> = wrong.into_inner().unwrap().into_iter().collect();
    let shown = wrong.iter().map(|(what, file)| format!("{}: {what}", file.display())).collect::<Vec<_>>();
    assert!(wrong.is_empty(), "{} are read in another way now:\n{}", wrong.len(), shown.join("\n"));
}
