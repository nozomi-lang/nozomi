//! A program with a wrong type in one function also shows the wrong borrows in the others. None of
//! them may be gone once the type is right.

use nozomi_compiler::ast::{FnDef, Stmt};
use nozomi_compiler::build::{analyze, check, BuildError};
use nozomi_compiler::check::{check_file_typed, CheckError};
use nozomi_compiler::link::{link_with_core, Core, Sources};
use nozomi_compiler::rust_crates::CratesFor;
use nozomi_syntax::parser::parse_file;
use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

/// Code, message, and where it starts in the file.
type Shown = (String, String, String, usize);

fn shown<'a>(errors: impl IntoIterator<Item = &'a CheckError>, sources: &Sources) -> BTreeSet<Shown> {
    let one = |e: &CheckError| {
        let (path, _, at) = sources.locate(&e.span);
        // The type in it is from whoever calls the function, and that can be the one that is wrong.
        let message = if e.code == "endless-type" { e.message.split(':').next().unwrap() } else { &e.message };
        (e.code.to_string(), message.to_string(), path.to_string(), at.start)
    };
    errors.into_iter().map(one).collect()
}

fn errors(path: &str, source: &str) -> Option<BTreeSet<Shown>> {
    match check(path, source) {
        Ok(_) => Some(BTreeSet::new()),
        Err(BuildError::Program(errors, sources)) => Some(shown(&errors, &sources)),
        Err(_) => None,
    }
}

/// The wrong types alone, which other functions can have too now.
fn wrong_types(path: &str, source: &str) -> BTreeSet<Shown> {
    let linked = link_with_core(path, source, false, None, CratesFor::Run, Core::All);
    shown(&check_file_typed(&linked.file).0, &linked.sources)
}

fn functions(source: &str) -> Vec<Range<usize>> {
    fn all(items: &[Stmt], found: &mut Vec<Range<usize>>) {
        let body = |f: &FnDef| f.body.span.clone();

        for item in items {
            match item {
                Stmt::Fns { fns, .. } => found.extend(fns.iter().filter(|f| f.span != f.body.span).map(body)),
                Stmt::Impl(i) => all(&i.items, found),
                Stmt::Trait(t) => all(&t.items, found),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    all(&parse_file(source).0.items, &mut found);
    found
}

/// The program with a wrong type in this body, and how much longer it is. The rest of the body stays
/// with `keeps`.
fn broken(source: &str, body: &Range<usize>, keeps: bool) -> (String, isize) {
    let line = source[..body.start].rfind('\n').map_or(0, |at| at + 1);
    let indent = &source[line..body.start];
    let old = &source[body.clone()];
    let mut text = source.to_string();

    if !keeps {
        text.replace_range(body.clone(), "(1u32 + \"x\")");
    } else if indent.trim().is_empty() {
        text.insert_str(body.start, &format!("let wrong_one: String = 1u32\n{indent}"));
    } else {
        text.replace_range(body.clone(), &format!("if 1u32 == \"x\" then ({old}) else ({old})"));
    }

    let more = text.len() as isize - source.len() as isize;
    (text, more)
}

#[derive(Default)]
struct Found {
    programs: usize,
    /// How many errors and warnings are in other functions than the wrong one, and how many of them
    /// are there beside it.
    wanted: [usize; 2],
    shown: [usize; 2],
    wrong: Vec<String>,
}

fn try_program(path: &Path, found: &Mutex<Found>) {
    let name = path.to_string_lossy().into_owned();
    let Ok(source) = std::fs::read_to_string(path) else { return };
    let Some(right) = errors(&name, &source) else { return };
    let none = nozomi_syntax::table::New::new();
    let whole = analyze(&name, &source, &none);
    let warned = shown(&whole.warnings, &whole.sources);

    for (body, keeps) in functions(&source).into_iter().flat_map(|body| [(body.clone(), true), (body, false)]) {
        let (text, more) = broken(&source, &body, keeps);

        if !parse_file(&text).1.is_empty() {
            continue;
        }

        let end = body.end.saturating_add_signed(more);
        let line = text[..body.start].rfind('\n').map_or(0, |at| at + 1);
        // Only what is in this file and outside the function, at the place it had before.
        let others = |all: BTreeSet<Shown>| -> BTreeSet<Shown> {
            let is_other = |e: &Shown| e.2 == name && !(line..end).contains(&e.3);
            let moved = |mut e: Shown| {
                if e.3 >= end {
                    e.3 = e.3.saturating_add_signed(-more);
                }
                e
            };
            all.into_iter().filter(is_other).map(moved).collect()
        };
        let before = |all: &BTreeSet<Shown>| -> BTreeSet<Shown> {
            all.iter().filter(|e| e.2 == name && !(line..body.end).contains(&e.3)).cloned().collect()
        };
        // What only the old body used is unused now.
        let is_kept = |e: &Shown| (keeps || !e.0.starts_with("unused-")) && e.0 != "syntax";
        let Some(now) = errors(&name, &text) else { continue };
        let now = now.difference(&wrong_types(&name, &text)).cloned().collect();
        let edited = analyze(&name, &text, &none);
        let mut pairs = vec![(before(&right), others(now))];

        // A program with errors has no warnings.
        if right.is_empty() {
            pairs.push((before(&warned), others(shown(&edited.warnings, &edited.sources))));
        }

        // Nothing calls what only the old body has called, which is a mistake for some functions.
        if !keeps {
            let mut without = source.clone();
            without.replace_range(body.clone(), "???");
            let more = without.len() as isize - source.len() as isize;
            let found = errors(&name, &without).unwrap_or_default().into_iter().map(|mut e| {
                e.3 = if e.3 >= body.end { e.3.saturating_add_signed(-more) } else { e.3 };
                e
            });
            pairs[0].0.extend(found);
        }

        let mut found = found.lock().unwrap();
        found.programs += 1;

        for (i, (right, now)) in pairs.iter().enumerate() {
            found.wanted[i] += if keeps { right.len() } else { 0 };
            found.shown[i] += if keeps { now.intersection(right).count() } else { 0 };

            for e in now.difference(right).filter(|e| is_kept(e)) {
                let at = source[..e.3.min(source.len())].matches('\n').count() + 1;
                let of = source[..body.start].matches('\n').count() + 1;
                found.wrong.push(format!(
                    "{name}:{at}: {}[{}]: {} (broken: line {of})",
                    ["error", "warning"][i],
                    e.0,
                    e.1
                ));
            }
        }
    }
}

fn programs(folder: &str) -> Vec<PathBuf> {
    let folder = format!("{}/../../tests/{folder}", env!("CARGO_MANIFEST_DIR"));
    let entries = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());
    let mut all: Vec<PathBuf> = entries.filter(|p| p.extension().is_some_and(|e| e == "nz")).collect();
    all.sort();
    all
}

/// Each so many programs of these folders.
fn try_all(folders: &[(&str, usize)]) {
    let of = |(folder, every): &(&str, usize)| programs(folder).into_iter().step_by(*every).collect::<Vec<_>>();
    let all: Vec<PathBuf> = folders.iter().flat_map(of).collect();
    let (found, next) = (Mutex::new(Found::default()), AtomicUsize::new(0));
    let work = || {
        while let Some(path) = all.get(next.fetch_add(1, Relaxed)) {
            try_program(path, &found);
        }
    };

    std::thread::scope(|scope| {
        for _ in 0..3 {
            std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(scope, work).unwrap();
        }
    });

    let Found { programs, wanted, shown, wrong } = found.into_inner().unwrap();
    println!("{programs} programs, errors {} of {}, warnings {} of {}", shown[0], wanted[0], shown[1], wanted[1]);
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    assert!(shown[0] > 0 && shown[1] > 0, "nothing was shown");
}

#[test]
fn nothing_beside_a_wrong_type_is_wrong() {
    try_all(&[("ownership-errors", 60), ("lints", 12), ("programs", 250), ("type-errors", 250)]);
}

/// It takes some minutes: `cargo test --test beside_wrong_types -- --ignored --nocapture`.
#[test]
#[ignore]
fn nothing_beside_a_wrong_type_is_wrong_in_any_program() {
    try_all(
        &["ownership-errors", "lints", "programs", "type-errors", "build-errors", "other-languages"].map(|f| (f, 1)),
    );
}
