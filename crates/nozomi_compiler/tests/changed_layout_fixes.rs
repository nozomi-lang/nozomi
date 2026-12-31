//! Every fix that an error or a warning offers, in programs written in another way: with other
//! spaces, lines, brackets and comments it makes the same of the program.

mod common;

use common::layout::{changed, meaning};
use common::{setting, Rng};
use nozomi_compiler::build::{check, BuildError};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::link::Sources;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

fn programs() -> Vec<PathBuf> {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let in_folder = |folder: &str| std::fs::read_dir(tests.join(folder)).unwrap().map(|f| f.unwrap().path());
    let mut files: Vec<_> = ["type-errors", "ownership-errors", "lints"].into_iter().flat_map(in_folder).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "nz"));
    files.sort();
    files
}

fn problems_of(path: &str, text: &str) -> Option<(Vec<CheckError>, Sources)> {
    match check(path, text) {
        Ok((found, sources)) | Err(BuildError::Program(found, sources)) => Some((found, sources)),
        Err(_) => None,
    }
}

/// The program after this fix, if it only changes this file.
fn fixed(path: &str, text: &str, problem: &CheckError, sources: &Sources) -> Option<String> {
    let mut text = text.to_string();
    let edits = &problem.fix.as_ref()?.edits;

    for edit in edits.iter().rev() {
        let (file, _, at) = sources.locate(&edit.span);
        (file == path).then(|| text.replace_range(at, &edit.new))?;
    }

    (!edits.is_empty()).then_some(text)
}

/// What each fix makes of the program, with what it is for.
fn all_fixed(path: &str, text: &str) -> Option<Vec<(String, String)>> {
    let (problems, sources) = problems_of(path, text)?;
    let fixes = problems.iter().map(|p| {
        let name = format!("{}: {}", p.code, p.message);
        Some((name, fixed(path, text, p, &sources)?))
    });
    Some(fixes.flatten().collect())
}

/// The tree with each block that is one value as that value: `let x =` can have it on the next line.
fn without_lone_blocks(tree: &str) -> String {
    const BLOCK: &str = "Expr { kind: Block([Expr(";
    let mut out = tree.to_string();
    let mut from = 0;

    while let Some(start) = out[from..].find(BLOCK).map(|at| from + at) {
        let inside = start + BLOCK.len();
        let (mut depth, mut in_text, mut escaped) = (1, false, false);

        let close = out[inside..].find(|c: char| {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_text = !in_text,
                '(' if !in_text => depth += 1,
                ')' if !in_text => depth -= 1,
                _ => {}
            }

            depth == 0
        });

        let end = close.map(|n| inside + n).filter(|end| out[*end..].starts_with(")]), span:  }"));
        let Some(end) = end else {
            from = inside;
            continue;
        };
        out = format!("{}{}{}", &out[..start], &out[inside..end], &out[end + ")]), span:  }".len()..]);
        from = start;
    }

    out
}

/// The first fix that makes something else of `text` than of `source`.
fn problem(path: &str, wanted: &[(String, String)], text: &str) -> Option<(&'static str, String)> {
    let found = std::panic::catch_unwind(|| all_fixed(path, text));
    let Ok(found) = found else { return Some(("panics", String::new())) };
    let found = found?;

    for (name, right) in wanted {
        let Some(right) = meaning(right) else { continue };
        let all: Vec<_> = found.iter().filter(|(n, _)| n == name).map(|(_, text)| (meaning(text), text)).collect();

        // Where it is written over several lines, there may be no fix.
        if all.len() < wanted.iter().filter(|(n, _)| n == name).count() {
            continue;
        }

        // `(text).bytes |> .clone` is as good as `text.bytes.clone`.
        let is_shorter = |text: &str| meaning(&text.replace(" |> .clone", ".clone")).as_ref() == Some(&right);
        let is_plain =
            |m: &Option<String>| m.as_ref().is_some_and(|m| without_lone_blocks(m) == without_lone_blocks(&right));

        if !all.iter().any(|(m, text)| is_plain(m) || is_shorter(text)) {
            let kind = if all.iter().any(|(m, _)| m.is_none()) { "doesn't parse" } else { "means something else" };
            let now = all[0].0.clone().unwrap_or_default();
            let at = right.bytes().zip(now.bytes()).take_while(|(a, b)| a == b).count();
            let part = |text: &str| text.chars().skip(at.saturating_sub(60)).take(160).collect::<String>();
            return Some((kind, format!("{name}\n{}\n{}\n{}", all[0].1, part(&right), part(&now))));
        }
    }

    None
}

#[test]
fn fixes_are_right_in_another_layout() {
    let seed = setting("NOZOMI_FUZZ_SEED").unwrap_or(1);
    let rounds = setting("NOZOMI_FUZZ_BATCHES").unwrap_or(1);
    let tries = setting("NOZOMI_FUZZ_CHANGES").unwrap_or(40) as usize;
    let files = programs();
    let (next, wrong) = (AtomicUsize::new(0), Mutex::new(BTreeMap::<String, String>::new()));
    let tried = AtomicUsize::new(0);

    std::thread::scope(|s| {
        for _ in 0..6 {
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn_scoped(s, || loop {
                    let at = next.fetch_add(1, Relaxed);
                    let Some(file) = files.get(at % files.len()).filter(|_| at < files.len() * rounds as usize) else {
                        break;
                    };
                    let path = file.to_str().unwrap();
                    let source = std::fs::read_to_string(file).unwrap();
                    let right = all_fixed(path, &source).unwrap_or_default();

                    if right.is_empty() {
                        continue;
                    }

                    let name = file.file_name().unwrap().to_string_lossy();
                    let of = |kind, text: &str, more| format!("=== {kind} ({name})\n{text}\n--- fixed\n{more}");

                    if let Some((what, text)) =
                        right.iter().find(|(_, text)| meaning(&source).is_some() && meaning(text).is_none())
                    {
                        wrong.lock().unwrap().insert(name.to_string(), of("doesn't parse as it is", what, text));
                    }

                    tried.fetch_add(right.len(), Relaxed);
                    let with =
                        |tries| changed(&mut Rng::for_program(seed, &source, at / files.len()), &source, tries).0;

                    if problem(path, &right, &with(tries)).is_some() {
                        // The first of the changes that breaks something.
                        let all = (1..=tries).map(with);
                        let (text, (kind, more)) =
                            all.filter_map(|t| problem(path, &right, &t).map(|p| (t, p))).next().unwrap();
                        wrong.lock().unwrap().insert(format!("{name} {at}"), of(kind, &text, &more));
                    }
                })
                .unwrap();
        }
    });

    let wrong = wrong.into_inner().unwrap();
    println!("{} files, {} fixes", files.len(), tried.into_inner());
    let all: Vec<_> = wrong.into_values().collect();
    assert!(all.is_empty(), "{} wrong:\n{}", all.len(), all.join("\n"));
}
