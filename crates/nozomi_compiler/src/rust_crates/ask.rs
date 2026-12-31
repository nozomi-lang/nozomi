//! Asks `rustc` about a crate what `rustdoc` leaves out. Each question is a line of Rust.

use super::cargo::side_by_side;
use crate::json::{parse, Json};
use std::path::Path;
use std::process::Command;

/// Has what a program does with the crate nothing wrong, the mistake that was asked for, or
/// another one?
#[derive(Clone, Copy, PartialEq)]
pub enum Answer {
    Fine,
    Mistake,
    Unknown,
}

/// Each `rustc` gets so many lines. For fewer, its start would take longest.
const FEW: usize = 100;

/// One answer for each line, where `code` is the mistake. `rustc` knows where the crate is.
pub fn ask(
    lines: &[String],
    code: &str,
    name: &str,
    rustc: &(dyn Fn() -> Command + Sync),
    work: &Path,
) -> Option<Vec<Answer>> {
    let parts: Vec<_> = lines.chunks(FEW).enumerate().collect();
    let answers = side_by_side(&parts, |(n, lines)| ask_one(lines, code, &format!("{name}{n}"), rustc, work));
    Some(answers.into_iter().collect::<Option<Vec<_>>>()?.concat())
}

fn ask_one(lines: &[String], code: &str, name: &str, rustc: &dyn Fn() -> Command, work: &Path) -> Option<Vec<Answer>> {
    let mut all = vec![Answer::Fine; lines.len()];

    // A name that `rustc` can't find hides the other mistakes.
    loop {
        let is_open = |i: usize| all[i] != Answer::Unknown;
        let open: Vec<&str> = lines.iter().enumerate().map(|(i, l)| if is_open(i) { l.as_str() } else { "" }).collect();

        if open.iter().all(|l| l.is_empty()) {
            return Some(all);
        }

        let found = mistakes(&open, code, name, rustc, work)?;
        all.iter_mut().filter(|a| **a == Answer::Mistake).for_each(|a| *a = Answer::Fine);
        found.iter().for_each(|&(line, answer)| all[line] = answer);

        if !found.iter().any(|f| f.1 == Answer::Unknown) {
            return Some(all);
        }
    }
}

fn mistakes(
    lines: &[&str],
    code: &str,
    name: &str,
    rustc: &dyn Fn() -> Command,
    work: &Path,
) -> Option<Vec<(usize, Answer)>> {
    let file = work.join(format!("{name}.rs"));
    std::fs::write(&file, lines.join("\n")).ok()?;
    let mut rustc = rustc();
    rustc.args(["--edition=2024", "--error-format=json", "--crate-type=lib", "--crate-name", name]);
    let out = rustc.args(["--emit=metadata", "--cap-lints=allow", "--out-dir"]).arg(work).arg(&file).output().ok()?;
    let mut found = Vec::new();

    for message in String::from_utf8_lossy(&out.stderr).lines().filter_map(parse) {
        let own = message.has("code").and_then(|c| c.get("code")).and_then(Json::str);
        let spans = message.get("spans").map(Json::items).unwrap_or_default();
        let main = spans.iter().find(|s| s.get("is_primary").is_some_and(Json::is_true));
        let line = main.and_then(|s| s.get("line_start")).and_then(Json::usize).filter(|l| *l <= lines.len());

        match (own, line) {
            (Some(own), Some(line)) if own == code => found.push((line - 1, Answer::Mistake)),
            (Some(_), Some(line)) => found.push((line - 1, Answer::Unknown)),
            // The crate itself can't be used, so nothing is known.
            (Some(_), None) => return None,
            // How many mistakes there were.
            (None, _) => continue,
        };
    }

    // Another mistake in the same line matters more.
    found.sort_by_key(|f| f.1 == Answer::Unknown);
    (out.status.success() || !found.is_empty()).then_some(found)
}
