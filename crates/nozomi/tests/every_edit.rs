//! Every edit that `nozomi fix` makes without asking, in the programs that test our errors.
//!
//! `nozomi fix` takes an edit back if its error stays. Here each edit stands for itself: it solves
//! its error, and it brings no new syntax error and no name that doesn't exist. What a name is can
//! only be seen once the whole file can be read, so all edits are also made together.

use nozomi_compiler::build::{check, BuildError};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::fix::{Applies, Edit};
use nozomi_compiler::link::Sources;
use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const FOLDERS: [&str; 5] = ["type-errors", "ownership-errors", "module-errors", "lints", "other-languages"];
/// Types of TypeScript, which nobody can translate without a question.
const STAYS: [&str; 1] = ["there is no type `number`"];
const MOST_ROUNDS: usize = 30;

type Edits = Vec<(Range<usize>, String)>;

/// An error, and the edits that need no decision, as far as they are in this file.
struct Problem {
    code: &'static str,
    message: String,
    edits: Edits,
}

impl Problem {
    /// Is this what a wrong edit leaves?
    fn is_broken(&self) -> bool {
        self.code == "syntax" || self.code.starts_with("unknown")
    }
}

fn edits_in(path: &str, sources: &Sources, edits: &[Edit]) -> Edits {
    let mut found = Vec::new();

    for e in edits {
        let (file, _, at) = sources.locate(&e.span);

        if file != path {
            return Vec::new();
        }

        found.push((at, e.new.clone()));
    }

    found.sort_by_key(|(at, _)| at.start);
    found
}

fn problems(path: &str, text: &str) -> Vec<Problem> {
    let (all, sources) = match check(path, text) {
        Ok(found) => found,
        Err(BuildError::Program(all, sources)) => (all, sources),
        Err(_) => return Vec::new(),
    };
    let problem = |e: CheckError| {
        let fix = e.fix.as_ref().filter(|fix| fix.applies == Applies::Machine);
        let edits = fix.map_or(Vec::new(), |fix| edits_in(path, &sources, &fix.edits));
        Problem { code: e.code, message: e.message, edits }
    };
    all.into_iter().map(problem).collect()
}

fn edited(text: &str, edits: &[(Range<usize>, String)]) -> String {
    let (mut new, mut done) = (String::new(), 0);

    for (at, with) in edits {
        new += &text[done..at.start];
        new += with;
        done = at.end;
    }

    new + &text[done..]
}

/// How many more of these there are than before, as lines of a report.
fn more_than(before: &[Problem], after: &[Problem]) -> Vec<String> {
    let count = |all: &[Problem], of: &str| all.iter().filter(|p| p.message == of).count();
    let broken: BTreeSet<&str> = after.iter().filter(|p| p.is_broken()).map(|p| p.message.as_str()).collect();
    let is_new = |of: &&str| count(after, of) > count(before, of) && !STAYS.contains(of);
    broken.into_iter().filter(is_new).map(String::from).collect()
}

/// Each edit alone. Gives how many there are.
fn one_by_one(path: &str, text: &str, finds: &mut Vec<String>) -> usize {
    let before = problems(path, text);
    let with_edits = before.iter().filter(|p| !p.edits.is_empty());

    for p in with_edits.clone() {
        let now = edited(text, &p.edits);
        let after = problems(path, &now);
        let count = |all: &[Problem]| all.iter().filter(|other| other.message == p.message).count();
        let mut wrong = more_than(&before, &after);

        if count(&after) >= count(&before) {
            wrong.push("it is still there".into());
        }

        if !wrong.is_empty() {
            finds.push(format!("{path}: {}\n  {}\n{}", p.message, wrong.join("\n  "), changed_lines(text, &now)));
        }
    }

    with_edits.count()
}

/// All edits at once, until there is none left.
fn together(path: &str, text: &str, finds: &mut Vec<String>) {
    let before = problems(path, text);
    let (mut now, mut left) = (text.to_string(), problems(path, text));

    for _ in 0..MOST_ROUNDS {
        let (mut edits, mut end) = (Vec::new(), 0);

        for p in &left {
            if p.edits.first().is_some_and(|(at, _)| at.start >= end) {
                end = p.edits.iter().map(|(at, _)| at.end + 1).max().unwrap_or(end);
                edits.extend(p.edits.iter().cloned());
            }
        }

        if edits.is_empty() {
            let wrong = more_than(&before, &left);
            if !wrong.is_empty() {
                finds.push(format!("{path}, all edits:\n  {}\n{}", wrong.join("\n  "), changed_lines(text, &now)));
            }
            return;
        }

        now = edited(&now, &edits);
        left = problems(path, &now);
    }

    finds.push(format!("{path}: the edits have no end\n{}", changed_lines(text, &now)));
}

fn changed_lines(before: &str, after: &str) -> String {
    let old: BTreeSet<&str> = before.lines().collect();
    after.lines().filter(|line| !old.contains(line)).map(|line| format!("    {line}\n")).collect()
}

fn programs() -> Vec<PathBuf> {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let read = |folder: &Path| std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()).collect::<Vec<_>>();
    let is_program = |path: &PathBuf| path.extension().is_some_and(|e| e != "expect" && e != "nzi");
    let mut all = Vec::new();

    for path in FOLDERS.iter().flat_map(|folder| read(&tests.join(folder))) {
        // A program of several modules has a folder of its own.
        all.extend(if path.is_dir() { read(&path) } else { vec![path] });
    }

    all.retain(|path| path.is_file() && is_program(path));
    all.sort();
    all
}

#[test]
fn every_edit_is_right() {
    let all = programs();
    let (next, edits, finds) = (AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(Vec::new()));
    let work = || {
        while let Some(path) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
            let text = std::fs::read_to_string(path).unwrap();
            // A `.go` is read as if somebody had pasted it.
            let name = path.with_extension("nz");
            let (name, mut found) = (name.to_str().unwrap(), Vec::new());
            edits.fetch_add(one_by_one(name, &text, &mut found), Ordering::Relaxed);
            together(name, &text, &mut found);
            finds.lock().unwrap().extend(found);
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..3 {
            std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(scope, work).unwrap();
        }
    });
    let finds = finds.into_inner().unwrap();
    assert!(finds.is_empty(), "{} of them:\n{}", finds.len(), finds.join("\n"));
    assert!(edits.into_inner() > 400);
}
