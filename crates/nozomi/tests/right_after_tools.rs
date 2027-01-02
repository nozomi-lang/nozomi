//! Right programs, changed a little, and then what `nozomi fmt`, `nozomi fix`, a rename and each
//! edit that the editor offers make of them: `check` accepts it, and it prints the same.
//!
//! The programs of `USUAL` get the same few changes each time. With `NOZOMI_TOOLS_SEED` or
//! `NOZOMI_TOOLS_IN` it searches in all programs instead:
//! - `NOZOMI_TOOLS_SEED`: other changes, of programs that it picks
//! - `NOZOMI_TOOLS_PROGRAMS`: how many programs (default `60`)
//! - `NOZOMI_TOOLS_ROUNDS`: how often each is changed (default `3`)
//! - `NOZOMI_TOOLS_RENAMES`: how many names get another one in each round (default `12`)
//! - `NOZOMI_TOOLS_THREADS`: how many programs at the same time (default `4`)
//! - `NOZOMI_TOOLS_IN`: only programs with this in their path
//! - `NOZOMI_TOOLS_BUILD`: also builds the programs that `nozomi run` can't interpret
//! - `NOZOMI_TOOLS_TO`: a folder for the smallest program of each find

#[path = "../../nozomi_compiler/tests/common/mod.rs"]
mod common;
mod editor;

use common::changes::{changed, changes, Change};
use common::gen::shrink_source;
use common::layout;
use common::programs::{format_build_error, run_binary};
use common::{install_panic_hook, run_catching, run_catching_deep, setting, Rng};
use editor::{apply_text_edits, path_to_uri, LspClient};
use nozomi_compiler::build::{build, check, check_to_run};
use nozomi_compiler::disk::for_test;
use nozomi_compiler::eval::run_checked;
use nozomi_compiler::json::Json;
use nozomi_compiler::must_build::{must_build, uses_tasks};
use nozomi_compiler::world::Output;
use nozomi_syntax::format::format;
use nozomi_syntax::lexer::{lex, TokenKind};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const SHRINK_BUDGET: Duration = Duration::from_secs(20);

/// Records, enums, closures, traits, errors, constants, borrows and modules.
const USUAL: [&str; 12] = [
    "programs/changed_parts.nz",
    "programs/closures.nz",
    "programs/constants_in_place.nz",
    "programs/copies.nz",
    "programs/enums.nz",
    "programs/errors.nz",
    "programs/generics.nz",
    "programs/methods_of_two_traits.nz",
    "programs/ownership.nz",
    "programs/patterns_inside.nz",
    "modules/shapes/main.nz",
    "modules/shop/main.nz",
];

/// Programs with these are only checked: they print something else each time, or do something
/// outside.
const OUTSIDE: [&str; 17] = [
    "std.fs",
    "std.process",
    "std.net",
    "std.env",
    "std.time",
    "Time.now",
    "std.thread",
    "std.sync",
    "std.os",
    "stdin",
    "process",
    "read_line",
    "random",
    "http",
    "tokio",
    "Thread",
    "par",
];

#[derive(Debug, Clone, PartialEq)]
struct Fault {
    name: String,
    detail: String,
}

fn fault(name: impl Into<String>, detail: impl Into<String>) -> Fault {
    Fault { name: name.into(), detail: detail.into() }
}

struct Find {
    fault: Fault,
    count: usize,
    source: String,
}

#[derive(Default)]
struct Counts {
    programs: AtomicUsize,
    changed: AtomicUsize,
    formatted: AtomicUsize,
    fixed: AtomicUsize,
    edited_by_fix: AtomicUsize,
    offered: AtomicUsize,
    renamed: AtomicUsize,
    refused: AtomicUsize,
    compared: AtomicUsize,
}

fn add(count: &AtomicUsize) {
    count.fetch_add(1, Ordering::Relaxed);
}

/// A copy of a program, one file of which is changed.
struct Program {
    name: String,
    main: PathBuf,
    file: PathBuf,
    files: BTreeMap<PathBuf, String>,
    work: PathBuf,
    runs: bool,
}

/// What `check` says of a program, and what the program does.
#[derive(Debug, Clone, PartialEq)]
struct Does {
    warnings: Vec<String>,
    /// `None` if it isn't tried.
    prints: Option<String>,
}

type Files = BTreeMap<PathBuf, String>;

impl Program {
    fn with(&self, source: &str) -> Files {
        let mut files = self.files.clone();
        files.insert(self.file.clone(), source.into());
        files
    }

    fn place(&self, files: &Files) -> (String, String) {
        files.iter().for_each(|(path, text)| std::fs::write(path, text).unwrap());
        (self.main.to_string_lossy().into(), files[&self.main].clone())
    }

    /// `Err` with the errors in it if `check` refuses it.
    fn does(&self, files: &Files) -> Result<Does, String> {
        let (path, source) = self.place(files);
        let checked = run_catching("check".into(), LIMIT, move || check(&path, &source).map(|w| w.0));

        let warnings = match checked {
            Ok(Ok(Ok(warnings))) => warnings.iter().map(|w| format!("{}: {}", w.code, w.message)).collect(),
            Ok(Ok(Err(e))) => return Err(format_build_error(e)),
            Ok(Err((at, message))) => return Err(format!("panics at {at}: {message}")),
            Err(()) => return Err("never ends".into()),
        };

        Ok(Does { warnings, prints: if self.runs { self.prints(files) } else { None } })
    }

    fn prints(&self, files: &Files) -> Option<String> {
        let (path, source) = self.place(files);
        let run = run_catching_deep(1 << 30, "run".into(), LIMIT, move || {
            let run = check_to_run(&path, &source, false).ok()?;

            if run.uses_rust || run.changes_copy || must_build(&run.file) || uses_tasks(&run.file) {
                return None;
            }

            let (result, out) = run_checked(&run.file, vec![], Output::Capture(String::new()), run.facts);
            let Output::Capture(said) = out else { unreachable!() };
            Some(said + &result.err().map(|e| e.msg).unwrap_or_default())
        });

        match run {
            Ok(Ok(Some(said))) => Some(said),
            Ok(Ok(None)) if std::env::var("NOZOMI_TOOLS_BUILD").is_ok() => self.prints_built(files),
            Ok(Ok(None)) => None,
            Ok(Err((at, message))) => Some(format!("panics at {at}: {message}")),
            Err(()) => Some("never ends".into()),
        }
    }

    fn prints_built(&self, files: &Files) -> Option<String> {
        let ((path, source), work) = (self.place(files), self.work.join("build"));
        let bin = self.work.join("program");
        let _ = std::fs::remove_file(&bin);

        if let Err(e) = build(&path, &source, &work, &bin, false) {
            return Some(format!("does not build: {}", format_build_error(e)));
        }

        Some(match run_binary(&bin, &[], Duration::from_secs(20)) {
            Ok((code, out, err)) => format!("{code:?}\n{out}{}", err.lines().next().unwrap_or_default()),
            Err(e) => e,
        })
    }
}

/// `error: _ is used`
fn without_names(text: &str) -> String {
    let parts = text.split('`').enumerate();
    parts.map(|(i, part)| if i % 2 == 0 { part } else { "_" }).collect()
}

/// The first error, without its place.
fn kind_of(said: &str) -> String {
    let first = said.lines().next().unwrap_or_default();
    without_names(first.find("error[").map_or(first, |at| &first[at..]))
}

fn compared(tool: &str, before: &Does, after: Result<Does, String>, same: impl Fn(&str) -> String) -> Option<Fault> {
    let after = match after {
        Ok(after) => after,
        Err(e) => return Some(fault(format!("{tool}: {}", kind_of(&e)), e)),
    };
    // A name can decide that `nozomi run` builds a program instead.
    let (a, b) = before.prints.as_deref().zip(after.prints.as_deref())?;
    let (a, b) = (same(a), same(b));

    if a != b {
        let first = a.lines().chain(["(end)"]).zip(b.lines().chain(["(end)"])).find(|(a, b)| a != b);
        return Some(fault(format!("{tool}: prints something else"), format!("{first:?}")));
    }

    None
}

fn after_fmt(program: &Program, before: &Does, source: &str, comments: &[String]) -> Option<Fault> {
    let text = source.to_string();
    let once = match run_catching("fmt".into(), LIMIT, move || format(&text)) {
        Ok(Ok(once)) => once,
        Ok(Err((at, message))) => return Some(fault(format!("fmt: panics at {at}"), message)),
        Err(()) => return Some(fault("fmt: never ends", "")),
    };

    if let Some(lost) = comments.iter().find(|c| source.contains(*c) && once.matches(*c).count() != 1) {
        return Some(fault("fmt: loses a comment", format!("{lost}\n{once}")));
    }

    let twice = format(&once);

    if twice != once {
        return Some(fault("fmt: isn't done at once", format!("{once}\n--- again\n{twice}")));
    }

    let after = program.does(&program.with(&once));
    // `(&text).clone` is `text.clone` then, and `in &mut rows` is `mut row in rows`, which the
    // lints know.
    let is_expected = |w: &String| w.starts_with("needless-clone") || w.starts_with("unused-mut");
    let is_known = |w: &&String| before.warnings.contains(w) || is_expected(w);
    let new = after.as_ref().ok().and_then(|a| a.warnings.iter().find(|w| !is_known(w)).cloned());
    let found = compared("fmt", before, after, |s| s.to_string());
    let found = found.or_else(|| new.map(|new| fault("fmt: another warning", new)));

    found.map(|f| Fault { detail: format!("{}\n--- formatted\n{once}", f.detail), ..f })
}

/// The files after `nozomi fix`, and what it said.
fn fix(program: &Program, files: &Files) -> Result<(Files, String), Fault> {
    let (path, _) = program.place(files);
    let command = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(["fix", "--allow-dirty", &path]).output().unwrap();
    let said = String::from_utf8_lossy(&command.stdout).into_owned() + &String::from_utf8_lossy(&command.stderr);

    if said.contains("panicked at") {
        return Err(fault("fix: panics", said));
    }

    Ok((files.keys().map(|p| (p.clone(), std::fs::read_to_string(p).unwrap())).collect(), said))
}

fn after_fix(program: &Program, before: &Does, source: &str, counts: &Counts) -> Option<Fault> {
    let files = program.with(source);
    let (fixed, said) = match fix(program, &files) {
        Ok(both) => both,
        Err(fault) => return Some(fault),
    };

    if said.contains("fixed ") {
        add(&counts.edited_by_fix);
    }

    let text = &fixed[&program.file];
    let comment = |line: &str| line.trim_start().strip_prefix("// ").map(String::from);
    let lost = source.lines().filter_map(comment).find(|c| !text.contains(c.as_str()));

    if let Some(lost) = lost {
        return Some(fault("fix: loses a comment", format!("{lost}\n{said}\n{text}")));
    }

    let mut found = compared("fix", before, program.does(&fixed), |s| s.to_string());

    if found.is_none() {
        let again = fix(program, &fixed).ok()?;

        if again.0 != fixed {
            found = Some(fault("fix: isn't done at once", format!("{}\n--- again\n{}", said, again.0[&program.file])));
        }
    }

    found.map(|f| Fault { detail: format!("{}\n{said}\n--- fixed\n{text}", f.detail), ..f })
}

/// The names in the code of a file, also in the `#{…}` of a text.
fn names(source: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();

    for token in lex(source).tokens {
        match token.kind {
            TokenKind::Ident => found.push(token.range),
            TokenKind::Literal => {
                let text = &source[token.range.clone()];

                for (at, _) in text.match_indices("#{") {
                    let inside = &text[at + 2..];
                    let first = inside.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default();
                    let start = token.range.start + at + 2;
                    let is_name = first.starts_with(|c: char| c.is_alphabetic() || c == '_');
                    found.extend(is_name.then_some(start..start + first.len()));
                }
            }
            _ => {}
        }
    }

    found
}

/// A new name for this one: a short one, a long one, one of the program or one of the library.
fn new_name(rng: &mut Rng, source: &str, old: &str) -> String {
    let is_type = old.starts_with(char::is_uppercase);
    let others = names(source).into_iter().map(|at| &source[at]);
    let others: Vec<&str> = others.filter(|n| n.starts_with(char::is_uppercase) == is_type && *n != old).collect();

    let (fresh, known) = match is_type {
        true => (["Z", "Zq", "ARatherLongNameForWhatThisIs"], ["Order", "String", "Vector", "Some", "Map", "T"]),
        false => (["z", "zq_", "a_rather_long_name_for_what_this_is"], ["print", "len", "map", "x", "it", "value"]),
    };

    match rng.below(10) {
        0..=5 => format!("{}{}", rng.pick(&fresh), 1000 + rng.below(9000)),
        6..=8 if !others.is_empty() => rng.pick(&others).to_string(),
        _ => rng.pick(&known).to_string(),
    }
}

/// Does neither the program nor the library have it?
fn is_fresh(new: &str, source: &str) -> bool {
    !source.contains(new)
        && new.starts_with(['z', 'Z', 'a', 'A'])
        && new.len() > 4
        && new[new.len() - 4..].bytes().all(|b| b.is_ascii_digit())
}

fn object(all: Vec<(&str, Json)>) -> Json {
    Json::Object(all.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// Opens all files, and asks about the one that is changed.
fn ask(
    client: &mut LspClient,
    program: &Program,
    files: &Files,
    what: &str,
    about: Vec<(&str, Json)>,
) -> Result<Json, String> {
    program.place(files);
    client.pending_diags.clear();

    for (path, text) in files {
        let document = object(vec![
            ("uri", Json::Str(path_to_uri(path))),
            ("languageId", Json::Str("nozomi".into())),
            ("version", Json::Int(client.next_id())),
            ("text", Json::Str(text.clone())),
        ]);
        client.notify("textDocument/didOpen", object(vec![("textDocument", document)]))?;
    }

    let document = object(vec![("uri", Json::Str(path_to_uri(&program.file)))]);
    let params = object([("textDocument", document)].into_iter().chain(about).collect());
    client.call(&format!("textDocument/{what}"), params, LIMIT)
}

fn with_changes(files: &Files, changes: &Json) -> Result<Files, String> {
    let mut after = files.clone();

    for (path, text) in &mut after {
        if let Some(edits) = changes.get(&path_to_uri(path)) {
            *text = apply_text_edits(text, edits.items())?;
        }
    }

    Ok(after)
}

fn position(line: usize, character: usize) -> Json {
    object(vec![("line", Json::Int(line as i64)), ("character", Json::Int(character as i64))])
}

/// The files with the name at this place changed, or why it can't be.
fn rename(
    client: &mut LspClient,
    program: &Program,
    files: &Files,
    at: usize,
    new: &str,
) -> Result<Result<Files, String>, Fault> {
    let broken = |e: String| fault(format!("rename: {}", without_names(&e)), e);
    let source = &files[&program.file];
    let line = source[..at].matches('\n').count();
    let start = source[..at].rfind('\n').map_or(0, |n| n + 1);
    let column = source[start..at].encode_utf16().count();
    let about = vec![("position", position(line, column)), ("newName", Json::Str(new.into()))];
    let reply = ask(client, program, files, "rename", about).map_err(broken)?;

    if let Some(e) = reply.get("error") {
        return Ok(Err(e.get("message").and_then(Json::str).unwrap_or_default().into()));
    }

    let Some(changes) = reply.get("result").and_then(|r| r.get("changes")) else {
        return Ok(Err("there is nothing to change".into()));
    };

    with_changes(files, changes).map(Ok).map_err(broken)
}

/// Each edit that the editor offers for a warning, made alone.
fn after_actions(
    client: &mut LspClient,
    program: &Program,
    before: &Does,
    source: &str,
    counts: &Counts,
) -> Option<Fault> {
    let broken = |e: String| fault(format!("action: {}", without_names(&e)), e);
    let files = program.with(source);
    let everything = object(vec![("start", position(0, 0)), ("end", position(source.lines().count(), 0))]);
    let context = object(vec![("diagnostics", Json::Array(Vec::new()))]);
    let about = vec![("range", everything), ("context", context)];

    let reply = match ask(client, program, &files, "codeAction", about) {
        Ok(reply) => reply,
        Err(e) => return Some(broken(e)),
    };
    let mut tried = BTreeSet::new();

    for action in reply.get("result").map(Json::items).unwrap_or_default() {
        let title = action.get("title").and_then(Json::str).unwrap_or_default();
        let Some(changes) = action.get("edit").and_then(|edit| edit.get("changes")) else {
            return Some(fault("action: has no changes", title));
        };
        let after = match with_changes(&files, changes) {
            Ok(after) => after,
            Err(e) => return Some(broken(e)),
        };

        // The title has the names of the warning, so the same one is about the same thing.
        if !tried.insert(title) {
            continue;
        }

        add(&counts.offered);
        let name = format!("action: {}", without_names(title));

        if let Some(found) = compared(&name, before, program.does(&after), |s| s.to_string()) {
            return Some(Fault { detail: format!("{}\n--- after\n{}", found.detail, after[&program.file]), ..found });
        }
    }

    None
}

fn replaced(text: &str, old: &str, new: &str) -> String {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let (mut out, mut rest) = (String::new(), text);

    while let Some(at) = rest.find(old) {
        let before = if at == 0 { out.chars().next_back() } else { rest[..at].chars().next_back() };
        let after = rest[at + old.len()..].chars().next();
        let is_whole = !before.is_some_and(is_part) && !after.is_some_and(is_part);
        out += &rest[..at];
        out += if is_whole { new } else { old };
        rest = &rest[at + old.len()..];
    }

    out + rest
}

enum Renamed {
    Right(Files),
    Refused(String),
    Wrong(Fault),
}

fn after_rename(
    client: &mut LspClient,
    program: &Program,
    before: &Does,
    source: &str,
    at: Range<usize>,
    new: &str,
) -> Renamed {
    let (files, old) = (program.with(source), &source[at.clone()]);
    let after = match rename(client, program, &files, at.start, new) {
        Ok(Ok(after)) => after,
        Ok(Err(why)) if is_fresh(new, source) && why.contains("` can't be called `") => {
            let kind = without_names(&why);
            let name = format!("rename: refuses a new name: {}", kind.split(" (/").next().unwrap());
            return Renamed::Wrong(fault(name, format!("{old} to {new}\n{why}")));
        }
        Ok(Err(why)) => return Renamed::Refused(why),
        Err(fault) => return Renamed::Wrong(fault),
    };

    if after == files && old != new {
        return Renamed::Wrong(fault("rename: changes nothing", format!("{old} to {new}")));
    }

    // `Debug` prints the names of types and fields, and some are filled up to a column.
    let same = |said: &str| replaced(said, old, new).replace(' ', "");
    let does = program.does(&after);
    // A second `n` of another type is a warning, and a second one of another name isn't.
    let warnings = |d: &Does| d.warnings.iter().filter(|w| !w.starts_with("shadow-type-change")).count();
    let (count, known) = (does.as_ref().map_or(0, warnings), warnings(before));
    let mut found = compared("rename", before, does, same);

    if found.is_none() && is_fresh(new, source) && count != known {
        found = Some(fault("rename: other warnings", format!("{known} before, {count} after")));
    }

    match found {
        Some(f) => {
            let shown: String = after.values().map(|t| format!("---\n{t}")).collect();
            Renamed::Wrong(Fault { detail: format!("{old} to {new}\n{}\n{shown}", f.detail), ..f })
        }
        None => Renamed::Right(after),
    }
}

/// More to fix than what a right program has: copies, brackets and borrows that do nothing.
fn loosened(program: &Program, source: &str, rng: &mut Rng, tries: usize) -> String {
    let mut text = source.to_string();
    let mut own = 0;

    for _ in 0..tries {
        let all = names(&text);

        if all.is_empty() {
            break;
        }

        let at = rng.pick(&all).clone();
        let name = &text[at.clone()];
        let is_twice = text[..at.start].ends_with("mut ") || text[at.end..].starts_with(".clone") || name == "clone";
        let new = match rng.below(8) {
            0 | 1 | 4 | 5 if is_twice => continue,
            0 | 1 => format!("{name}.clone"),
            2 => format!("({name})"),
            3 => format!("(&{name})"),
            4 => format!("({name}.clone)"),
            5 => format!("mut {name}"),
            6 => format!("&{name}"),
            _ => {
                let line = text[..at.start].rfind('\n').map_or(0, |n| n + 1);
                let indent: String = text[line..].chars().take_while(|c| *c == ' ').collect();
                own += 1;
                let with = format!("{}{indent}let spare_{own} = {own}\n{}", &text[..line], &text[line..]);

                if !indent.is_empty() && program.does_check(&with) {
                    text = with;
                }

                continue;
            }
        };
        let with = format!("{}{new}{}", &text[..at.start], &text[at.end..]);

        if program.does_check(&with) {
            text = with;
        }
    }

    text
}

impl Program {
    fn does_check(&self, source: &str) -> bool {
        let (path, source) = self.place(&self.with(source));
        matches!(run_catching("check".into(), LIMIT, move || check(&path, &source).is_ok()), Ok(Ok(true)))
    }
}

struct Search<'a> {
    program: &'a Program,
    counts: &'a Counts,
    finds: &'a Mutex<BTreeMap<String, Find>>,
    refusals: &'a Mutex<BTreeMap<String, (usize, String)>>,
}

impl Search<'_> {
    fn found(&self, fault: Fault, source: &str, mut again: impl FnMut(&Does, &str) -> Option<Fault>) {
        let is_new = {
            let mut finds = self.finds.lock().unwrap();
            finds.get_mut(&fault.name).map(|find| find.count += 1).is_none()
        };

        if !is_new {
            return;
        }

        let is_main = self.program.file == self.program.main;
        let small = shrink_source(source.to_string(), SHRINK_BUDGET, is_main, |s| {
            let Ok(before) = self.program.does(&self.program.with(s)) else { return false };
            again(&before, s).is_some_and(|f| f.name == fault.name)
        });
        let before = self.program.does(&self.program.with(&small));
        let last = before.ok().and_then(|before| again(&before, &small)).unwrap_or(fault);
        let small = format!("// {}\n{small}", self.program.name);
        eprintln!("=== {}\n{}\n--- of\n{small}", last.name, last.detail);
        let find = Find { fault: last.clone(), count: 1, source: small };
        self.finds.lock().unwrap().entry(last.name).or_insert(find);
    }

    fn round(&self, client: &mut LspClient, source: &str, rng: &mut Rng, renames: usize) -> Option<String> {
        let program = self.program;
        let mut text = source.to_string();
        let mut all = changes(&text);
        let mut group: Vec<Change> = Vec::new();

        // A few of the changes that `check` accepts.
        for _ in 0..24 {
            if all.is_empty() || group.len() == 6 {
                break;
            }

            let change = all.swap_remove(rng.below(all.len()));
            let is_apart = group.iter().all(|g| g.is_apart(&change));

            if is_apart && program.does_check(&changed(source, group.iter().chain([&change]))) {
                group.push(change);
            }
        }

        text = if group.is_empty() { text } else { changed(source, &group) };
        text = loosened(program, &text, rng, 24);
        let before = program.does(&program.with(&text)).ok()?;
        add(&self.counts.changed);

        let (wide, comments) = layout::changed(rng, &text, 40);
        add(&self.counts.formatted);

        match program.does(&program.with(&wide)) {
            Ok(before) => {
                if let Some(fault) = after_fmt(program, &before, &wide, &comments) {
                    self.found(fault, &wide, |before, s| after_fmt(program, before, s, &comments));
                }
            }
            // What is new in an attribute can be wrong.
            Err(e) if wide.contains("#[") || e.contains("there is no attribute") => {}
            Err(e) => self.found(fault(format!("layout: {}", kind_of(&e)), e), &wide, |_, _| None),
        }

        add(&self.counts.fixed);

        if let Some(fault) = after_fix(program, &before, &text, self.counts) {
            self.found(fault, &text, |before, s| after_fix(program, before, s, self.counts));
        }

        if let Some(fault) = after_actions(client, program, &before, &text, self.counts) {
            self.found(fault, &text, |before, s| after_actions(client, program, before, s, self.counts));
        }

        let mut next = None;

        for _ in 0..renames {
            let all = names(&text);
            let at = rng.pick(&all).clone();
            let new = new_name(rng, &text, &text[at.clone()]);
            self.counts.compared.fetch_add(before.prints.is_some() as usize, Ordering::Relaxed);

            match after_rename(client, program, &before, &text, at.clone(), &new) {
                Renamed::Right(files) => {
                    add(&self.counts.renamed);
                    next = Some(files);
                }
                Renamed::Refused(why) => {
                    add(&self.counts.refused);
                    let kind = format!(
                        "{} name: {}",
                        if is_fresh(&new, &text) { "fresh" } else { "known" },
                        without_names(&why)
                    );
                    let kind = kind.split(" (/").next().unwrap().to_string();
                    let line = text[..at.start].matches('\n').count();
                    let shown = format!("{}: {why}\n      {}", program.name, text.lines().nth(line).unwrap());
                    self.refusals.lock().unwrap().entry(kind).or_insert((0, shown)).0 += 1;
                }
                Renamed::Wrong(fault) => {
                    let old = text[at].to_string();
                    self.found(fault, &text, |before, s| {
                        let places: Vec<_> = names(s).into_iter().filter(|at| s[at.clone()] == old).take(6).collect();
                        places.into_iter().find_map(|at| match after_rename(client, program, before, s, at, &new) {
                            Renamed::Wrong(fault) => Some(fault),
                            _ => None,
                        })
                    });
                }
            }
        }

        // Only this file goes on, with the others as they were.
        let next = next.map(|files| files[&program.file].clone()).filter(|text| program.does_check(text));
        next.or(Some(text))
    }
}

/// A program, or one file of a program in a folder.
struct Unit {
    main: PathBuf,
    file: PathBuf,
    folder: Option<PathBuf>,
}

fn programs() -> Vec<Unit> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let only = std::env::var("NOZOMI_TOOLS_IN").unwrap_or_default();
    let inside = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().map(|f| f.unwrap().path());
    let is_nozomi = |f: &PathBuf| f.extension().is_some_and(|e| e == "nz");
    let mut all = Vec::new();

    for folder in ["tests/programs", "tests/native", "tests/rust-crates", "examples"] {
        let files = inside(root.join(folder)).filter(is_nozomi);
        all.extend(files.map(|file| Unit { main: file.clone(), file, folder: None }));
    }

    for folder in inside(root.join("tests/modules")).chain(inside(root.join("examples"))) {
        let main = ["main.nz", "src/main.nz"].map(|main| folder.join(main)).into_iter().find(|main| main.exists());

        if let Some(main) = main {
            let files = files_in(&folder).into_iter().filter(is_nozomi);
            all.extend(files.map(|file| Unit { main: main.clone(), file, folder: Some(folder.clone()) }));
        }
    }

    all.retain(|u| u.file.to_string_lossy().contains(&only));
    all.sort_by(|a, b| a.file.cmp(&b.file));
    all
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    let is_own = |f: &PathBuf| !f.ends_with("target") && !f.ends_with(".nozomi");
    let all = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).filter(is_own);
    all.flat_map(|f| if f.is_dir() { files_in(&f) } else { vec![f] }).collect()
}

impl Unit {
    /// The program in a folder of its own.
    fn copied(&self, work: PathBuf) -> Program {
        let from = self.folder.clone().unwrap_or_else(|| self.file.parent().unwrap().into());
        let to = |file: &Path| work.join("all").join(file.strip_prefix(&from).unwrap());
        let all = if self.folder.is_some() { files_in(&from) } else { vec![self.file.clone()] };
        let mut files = Files::new();

        for file in all {
            std::fs::create_dir_all(to(&file).parent().unwrap()).unwrap();
            std::fs::copy(&file, to(&file)).unwrap();

            if file.extension().is_some_and(|e| e == "nz" || e == "nzi") {
                files.insert(to(&file), std::fs::read_to_string(&file).unwrap());
            }
        }

        // The crates it uses, whose paths begin at the program.
        if let (None, Ok(package)) = (&self.folder, std::fs::read_to_string(from.join("package.toml"))) {
            let package = package.replace("path = \"", &format!("path = \"{}/", from.display()));
            std::fs::write(work.join("all/package.toml"), package).unwrap();
        }

        let has_args = self.main.with_extension("args").exists();
        let is_outside = OUTSIDE.iter().any(|word| files.values().any(|t| t.contains(word)));
        let name = self.file.iter().rev().take(3).collect::<Vec<_>>();
        let name = name.iter().rev().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("/");
        Program { name, main: to(&self.main), file: to(&self.file), files, work, runs: !is_outside && !has_args }
    }
}

#[test]
fn programs_are_still_right_after_the_tools() {
    install_panic_hook();
    let number = |name, or: usize| setting(name).map_or(or, |n| n as usize);
    let searches = ["SEED", "IN"].iter().any(|name| std::env::var(format!("NOZOMI_TOOLS_{name}")).is_ok());
    let seed = setting("NOZOMI_TOOLS_SEED").unwrap_or(1);
    let rounds = number("NOZOMI_TOOLS_ROUNDS", if searches { 3 } else { 1 });
    let renames = number("NOZOMI_TOOLS_RENAMES", if searches { 12 } else { 6 });
    let work = for_test(&format!("right-after-tools-{seed}-{}", std::process::id()));
    let mut all = programs();
    let mut rng = Rng::from_seed(seed);

    if searches {
        (1..all.len()).rev().for_each(|i| all.swap(i, rng.below(i + 1)));
        all.truncate(number("NOZOMI_TOOLS_PROGRAMS", 60));
    } else {
        all.retain(|u| USUAL.iter().any(|name| u.file.ends_with(name)));
        assert_eq!(all.len(), USUAL.len());
    }

    let (next, counts, finds, refusals) = (AtomicUsize::new(0), Counts::default(), Mutex::default(), Mutex::default());
    let started = Instant::now();

    std::thread::scope(|s| {
        for t in 0..number("NOZOMI_TOOLS_THREADS", 4) {
            let (all, work, next, counts, finds, refusals) = (&all, &work, &next, &counts, &finds, &refusals);
            s.spawn(move || {
                let mut client = LspClient::start(&work.join(format!("std-{t}")));
                client.initialize().unwrap();

                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(unit) = all.get(i) else { break };
                    let program = unit.copied(work.join(i.to_string()));
                    let mut source = std::fs::read_to_string(&unit.file).unwrap();
                    let is_right = program.does_check(&source);

                    if !is_right {
                        assert!(searches, "{} is wrong", program.name);
                        eprintln!("{} is left out", program.name);
                        continue;
                    }

                    add(&counts.programs);
                    let mut rng = Rng::for_program(seed, &program.name, 0);
                    let search = Search { program: &program, counts, finds, refusals };

                    for _ in 0..rounds {
                        source = search.round(&mut client, &source, &mut rng, renames).unwrap_or(source);
                    }

                    let _ = std::fs::remove_dir_all(&program.work);
                }
            });
        }
    });

    let n = |count: &AtomicUsize| count.load(Ordering::Relaxed);
    eprintln!(
        "{} programs, {} changed ones, {} formatted, {} fixed ({} with something to fix), {} edits of the \
         editor, {} renamed, {} refused, {} renames compared by what they print, in {} s",
        n(&counts.programs),
        n(&counts.changed),
        n(&counts.formatted),
        n(&counts.fixed),
        n(&counts.edited_by_fix),
        n(&counts.offered),
        n(&counts.renamed),
        n(&counts.refused),
        n(&counts.compared),
        started.elapsed().as_secs(),
    );

    for (kind, (count, first)) in refusals.into_inner().unwrap() {
        eprintln!("{count:4} refused  {kind}\n    {first}");
    }

    let finds: BTreeMap<String, Find> = finds.into_inner().unwrap();

    for (i, find) in finds.values().enumerate() {
        eprintln!("{:4} times  {}", find.count, find.fault.name);

        if let Ok(to) = std::env::var("NOZOMI_TOOLS_TO") {
            let detail: String = find.fault.detail.lines().map(|l| format!("// {l}\n")).collect();
            std::fs::create_dir_all(&to).unwrap();
            let text = format!("// {}\n{}\n{detail}", find.fault.name, find.source);
            std::fs::write(Path::new(&to).join(format!("{seed}-{i}.nz")), text).unwrap();
        }
    }

    assert!(finds.is_empty(), "{} kinds of faults", finds.len());
}
