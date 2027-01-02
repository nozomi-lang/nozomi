//! Small random edits, like those made while typing, in the programs of
//! `tests/`: the parser, the checker and the formatter must not panic.
//!
//! Each edit runs on a thread named after the program, the edit and the seed,
//! so that even a stack overflow says which one it was. Set
//! `NOZOMI_EDIT_SHOW=tests/programs/x.nz:17` to print and check only that one,
//! `NOZOMI_EDIT_SEED` for other edits and `NOZOMI_EDITS` for more of them.

mod common;

use common::{install_panic_hook, run_or_abort, setting, Rng};
use nozomi_compiler::build;
use nozomi_syntax::{format::format, lexer::lex};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

const SEED: u64 = 1;
const EDITS: usize = 3000;

const TYPED: &str = "()[]{}<>|=-+*/:.,'\"#~?!&_\\ \n0azAé🙂";

/// `source` with one mistake in it.
fn edit(rng: &mut Rng, source: &str) -> String {
    let chars: Vec<(usize, usize)> = source.char_indices().map(|(i, c)| (i, i + c.len_utf8())).collect();
    let tokens: Vec<(usize, usize)> = lex(source).tokens.iter().map(|t| (t.range.start, t.range.end)).collect();
    let parts = if rng.below(2) == 0 && !tokens.is_empty() { &tokens } else { &chars };

    if parts.is_empty() {
        return source.to_string();
    }

    let at = rng.below(parts.len());
    let (start, end) = parts[at];
    let mut text = source.to_string();

    match rng.below(6) {
        0 => text.replace_range(start..end, ""),
        1 => {
            let new = if rng.below(2) == 0 {
                let typed: Vec<char> = TYPED.chars().collect();
                typed[rng.below(typed.len())].to_string()
            } else {
                let (from, to) = parts[rng.below(parts.len())];
                source[from..to].to_string()
            };

            text.insert_str(start, &new);
        }
        2 => text.insert_str(end, &source[start..end]),
        3 => {
            if let Some(&(next, after)) = parts.get(at + 1) {
                let swapped = [&source[next..after], &source[end..next], &source[start..end]].concat();
                text.replace_range(start..after, &swapped);
            }
        }
        4 => text.truncate(start),
        _ => {
            let breaks: Vec<usize> = source.match_indices('\n').map(|m| m.0).collect();

            if !breaks.is_empty() {
                let line = breaks[rng.below(breaks.len())];
                let indent = source[line + 1..].len() - source[line + 1..].trim_start_matches(' ').len();
                text.replace_range(line..line + 1 + indent, " ");
            }
        }
    }

    text
}

fn check(path: &Path, text: &str) {
    format(text);

    // Reading what a Rust crate has takes Cargo, and seconds. Some only have it in another file.
    if text.contains("use Rust.") || path.components().any(|part| part.as_os_str() == "popular-crates") {
        nozomi_syntax::parser::parse_file(text);
        return;
    }

    let path = path.to_string_lossy();

    if nozomi_syntax::parser::parse_file(text).1.is_empty() {
        // What `nozomi check` does.
        let _ = build::check(&path, text);
    } else {
        // `nozomi lsp` also checks what doesn't parse.
        build::analyze(&path, text, &Default::default());
    }
}

/// Where and why `check` panicked, if it did.
fn run(name: String, path: PathBuf, text: String) -> Option<(String, String)> {
    // Long, because `cargo` waits while another program builds crates.
    run_or_abort(name, Duration::from_secs(120), move || check(&path, &text))
}

fn programs(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();

        if path.is_dir() {
            programs(&path, found);
        } else if path.extension().is_some_and(|e| e == "nz") {
            found.push(path);
        }
    }
}

#[test]
fn random_edits_never_panic() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut paths = Vec::new();
    programs(&root.join("tests"), &mut paths);
    paths.sort();
    let seed = setting("NOZOMI_EDIT_SEED").unwrap_or(SEED);
    let edits = setting("NOZOMI_EDITS").map_or(EDITS, |n| n as usize);
    let show = std::env::var("NOZOMI_EDIT_SHOW").ok();
    install_panic_hook();

    let next = AtomicUsize::new(0);
    // The shortest text that panics at each place.
    let failures: Mutex<BTreeMap<String, (usize, String)>> = Mutex::default();
    let work = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some(path) = paths.get(i) else { break };
        let program = path.strip_prefix(&root).unwrap().to_string_lossy();
        let source = std::fs::read_to_string(path).unwrap();

        for n in 0..edits.div_ceil(paths.len()) {
            let which = format!("{program}:{n}");
            let text = edit(&mut Rng::for_program(seed, &program, n), &source);

            if show.as_ref().is_some_and(|s| *s != which) {
                continue;
            }

            if show.is_some() {
                eprintln!("{text}");
            }

            let name = format!("edit {which} with seed {seed}");

            if let Some((at, why)) = run(name.clone(), path.clone(), text.clone()) {
                let report = format!("{name}\n{why}\n--- the program\n{text}");
                let mut failures = failures.lock().unwrap();

                if failures.get(&at).is_none_or(|f| text.len() < f.0) {
                    failures.insert(at, (text.len(), report));
                }
            }
        }
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| (0..threads).for_each(|_| drop(s.spawn(work))));
    let _ = std::panic::take_hook();

    let failures = failures.into_inner().unwrap();
    let reports: Vec<&str> = failures.values().map(|f| f.1.as_str()).collect();
    assert!(reports.is_empty(), "panics in {} places:\n\n{}", reports.len(), reports.join("\n\n"));
}
