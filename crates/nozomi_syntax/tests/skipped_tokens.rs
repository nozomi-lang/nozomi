//! The parser says something about each word that it has no use for. One more or one less in a
//! right program is an error, or gives another program.
//!
//! `NOZOMI_SKIPPED_IN` has other folders to take programs from, such as `tests/programs std`.

use nozomi_syntax::lexer::{lex, TokenKind};
use nozomi_syntax::parser::parse_file;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const MORE: [&str; 52] = [
    "mut", "const", "async", "unsafe", "rec", "move", "let", "if", "then", "else", "with", "in", "try", "await",
    "return", "default", "x", "T", "_", "1", "\"a\"", "*", "+", "-", "!", "?", ":", "::", ",", ".", "=", "==", "<",
    ">", "->", "=>", "|", "|>", "~", "#", "@", ";", "as", "(", "()", "<>", "<T>", "[]", "{}", "...", "??", "mut mut",
];

/// How often each change is tried between the same two kinds of words.
const TRIES: usize = 12;

/// What `source` means, without its places. `None` if it's wrong.
fn meaning(source: &str) -> Option<String> {
    let (file, errors) = parse_file(source);

    if !errors.is_empty() {
        return None;
    }

    let shown = format!("{:?}", file.items);
    let mut out = String::with_capacity(shown.len());
    let mut rest = shown.as_str();

    while let Some(at) = rest.find("..") {
        out.push_str(rest[..at].trim_end_matches(|c: char| c.is_ascii_digit()));
        rest = rest[at + 2..].trim_start_matches(|c: char| c.is_ascii_digit());
    }

    Some(out + rest)
}

fn files_in(folder: &Path, found: &mut Vec<PathBuf>) {
    for file in std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()) {
        if file.is_dir() && !file.ends_with("target") && !file.ends_with(".nozomi") {
            files_in(&file, found);
        } else if file.extension().is_some_and(|e| e == "nz" || e == "nzi") {
            found.push(file);
        }
    }
}

/// The items of a file, each alone.
fn items(source: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();

    for line in source.lines() {
        let goes_on = line.starts_with([' ', '}', ')', ']', '|']) || line.is_empty();

        match found.last_mut() {
            Some(last) if goes_on || last.lines().last().is_some_and(|l| l.starts_with('#')) => *last += line,
            _ => found.push(line.into()),
        }

        found.last_mut().unwrap().push('\n');
    }

    found
}

/// The words of an item: their places and kinds. What is in an attribute is read later.
fn words(source: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut depth = 0;
    let mut found: Vec<(std::ops::Range<usize>, String)> = Vec::new();

    for t in lex(source).tokens {
        let text = &source[t.range.clone()];

        if depth > 0 || text == "[" && found.last().is_some_and(|(_, last)| last == "#") {
            depth += i32::from(text == "[") - i32::from(text == "]");
            continue;
        }

        let kind = match t.kind {
            TokenKind::Ident if text.starts_with(char::is_uppercase) => "Name",
            TokenKind::Ident if text != "_" => "name",
            TokenKind::Literal if text.starts_with('0') => "0",
            TokenKind::Literal => "1",
            TokenKind::Lifetime => "'a",
            _ => text,
        };
        found.push((t.range, kind.into()));
    }

    found
}

/// Is `word` one that can stand or not stand there?
fn is_free(word: &str, before: &str, after: &str) -> bool {
    let ends = |s: &str| matches!(s, ")" | "]" | "}" | ">");

    match word {
        _ if before == "'a" => true,
        // `[a, b, ]`
        "," => ends(after) && !matches!(before, "," | "(" | "[" | "{" | "<"),
        // `1_`
        "_" => matches!(before, "0" | "1"),
        // `-0`, and `0..n`
        "-" => after == "0",
        "0" => before == "[",
        // `| .Some x` and `| Some x`
        "." => after == "Name",
        // `let _ = f x` and `_ = f x`
        "let" => after == "_",
        // `*const u8` and `*u8`
        "const" => before == "*",
        // `(())`
        "()" => before == "(" && after == ")",
        // `link` says that there are no lifetimes.
        "'a" => true,
        // `let show &order = …`
        "&" => true,
        _ => false,
    }
}

#[test]
fn no_word_is_passed_over() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let folders = std::env::var("NOZOMI_SKIPPED_IN");
    let folders = folders.as_deref().unwrap_or("crates/nozomi_syntax/tests/fixtures tests/modules");
    let mut files = Vec::new();
    folders.split(' ').for_each(|folder| files_in(&root.join(folder), &mut files));

    let mut all: Vec<String> = files.iter().flat_map(|f| items(&std::fs::read_to_string(f).unwrap())).collect();
    all.retain(|item| item.len() < 1200);
    all.sort();
    all.dedup();

    let next = AtomicUsize::new(0);
    let tried: Mutex<HashMap<String, usize>> = Mutex::default();
    let found: Mutex<BTreeMap<String, String>> = Mutex::default();

    let search = |source: &str| {
        let Some(right) = meaning(source) else { return };
        let words = words(source);

        let try_it = |change: String, changed: String| {
            let count = *tried.lock().unwrap().entry(change.clone()).and_modify(|n| *n += 1).or_insert(1);

            if count <= TRIES && meaning(&changed).is_some_and(|m| m == right) {
                found.lock().unwrap().entry(change).or_insert(changed);
            }
        };

        for (i, (at, kind)) in words.iter().enumerate() {
            let before = if i == 0 { "the start" } else { &words[i - 1].1 };
            let after = words.get(i + 1).map_or("the end", |w| &w.1);

            for more in MORE.into_iter().filter(|more| !is_free(more, before, kind)) {
                let changed = format!("{}{more} {}", &source[..at.start], &source[at.start..]);
                try_it(format!("`{more}` more between {before} and {kind}"), changed);
            }

            if !is_free(kind, before, after) {
                let changed = format!("{}{}", &source[..at.start], &source[at.end..]);
                try_it(format!("`{kind}` less between {before} and {after}"), changed);
            }
        }
    };

    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some(source) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    search(source);
                }
            });
        }
    });

    let found = found.into_inner().unwrap();
    let shown: String = found.iter().map(|(change, example)| format!("{change}:\n{example}\n")).collect();
    assert!(found.is_empty(), "{} words are passed over:\n{shown}", found.len());
}
