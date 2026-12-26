//! What people read explains itself: no message, hint, page of `nozomi explain`
//! or comment has the number of a design decision, such as `(D24)`, which only
//! the people who wrote it down could look up.

use std::path::{Path, PathBuf};

/// The files in a folder, and in those inside it, that end with one of these.
/// What Cargo builds is left out.
fn files(folder: &Path, endings: &[&str], found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();

        if path.is_dir() && !path.ends_with("target") {
            files(&path, endings, found);
        } else if endings.iter().any(|e| path.to_string_lossy().ends_with(e)) {
            found.push(path);
        }
    }
}

/// `D24`, but not `ID24`, `D2x` or `D1234`.
fn has_number(text: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric()).any(|word| {
        let digits = word.strip_prefix('D').unwrap_or_default();
        (1..=3).contains(&digits.len()) && digits.chars().all(|c| c.is_ascii_digit())
    })
}

/// The part of a line that can end up on a screen.
fn shown<'a>(path: &Path, line: &'a str) -> &'a str {
    let start = line.trim_start();

    match path.extension().and_then(|e| e.to_str()) {
        // Everything but comments.
        Some("rs") if start.starts_with("//") => "",
        Some("rs") => line.split(" // ").next().unwrap(),
        // An editor shows the doc comments.
        Some("nz") if !start.starts_with("///") => "",
        _ => line,
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Fails if `part` gives a number for any line of these files.
fn check(all: &[PathBuf], part: impl for<'a> Fn(&Path, &'a str) -> &'a str) {
    let mut found = Vec::new();

    for path in all {
        let text = std::fs::read_to_string(path).unwrap();
        let lines = text.lines().enumerate().filter(|(_, line)| has_number(part(path, line)));
        found.extend(lines.map(|(n, line)| format!("{}:{}: {}", path.display(), n + 1, line.trim())));
    }

    assert!(found.is_empty(), "say the reason, not the number of a decision:\n{}", found.join("\n"));
}

#[test]
fn no_message_has_the_number_of_a_decision() {
    assert!(has_number("no default type (D24)") && !has_number("ID24 D2x D1234 D"));
    let root = root();
    let mut all = Vec::new();

    for folder in ["crates/nozomi/src", "crates/nozomi_compiler/src", "crates/nozomi_syntax/src"] {
        files(&root.join(folder), &[".rs"], &mut all);
    }

    for folder in ["crates/nozomi/explain", "skills", "std"] {
        files(&root.join(folder), &[".md", ".nz", ".nzi"], &mut all);
    }

    check(&all, shown);
}

#[test]
fn no_comment_has_the_number_of_a_decision() {
    let mut all = Vec::new();

    for folder in ["crates", "std", "tests", "examples", "skills"] {
        files(&root().join(folder), &[".rs", ".nz", ".nzi"], &mut all);
    }

    // This file has numbers as examples.
    all.retain(|path| !path.ends_with("tests/messages.rs"));
    check(&all, |_, line| line.find("//").map_or("", |i| &line[i..]));
}
