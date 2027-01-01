//! Nothing of a program is lost without an error. Random changes cut a token out of a program,
//! double it, or put another one in its place. If the parser accepts what comes out, each of its
//! tokens has to count: nonsense in its place is an error, or gives another program.
//!
//! `NOZOMI_FUZZ_SEED=7` makes other changes, `NOZOMI_FUZZ_RUNS` more of them, and
//! `NOZOMI_LOST_IN` takes the programs from other folders, such as `tests/programs std`.

use nozomi_syntax::lexer::{hole_end, lex, TokenKind};
use nozomi_syntax::parser::parse_file;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// What the parser made of `source`, with the places. Nothing if it has an error.
fn read(source: &str) -> Option<String> {
    let (file, errors) = parse_file(source);
    let shown = format!("{:?}", file.items);
    // The compiler has an error for each `val` line that the parser can't read.
    (errors.is_empty() && !shown.contains("Decl { kind: \"val\"")).then_some(shown)
}

/// The attributes, which the compiler reads from the text.
fn attributes(shown: &str) -> Vec<Range<usize>> {
    let starts = ["kind: \"attribute\", span: ", "is_doc: false, span: "];
    let spans = starts.iter().flat_map(|start| shown.split(start).skip(1));
    let number = |s: &str| s.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok();
    spans.filter_map(|rest| rest.split_once("..").and_then(|(a, b)| Some(number(a)?..number(b)?))).collect()
}

/// The tokens of a program, and those in the holes of its texts.
fn tokens(source: &str) -> Vec<(Range<usize>, TokenKind)> {
    let mut found = Vec::new();

    for token in lex(source).tokens {
        let (start, text) = (token.range.start, &source[token.range.clone()]);
        found.push((token.range.clone(), token.kind));

        if token.kind != TokenKind::Literal || !text.starts_with('"') {
            continue;
        }

        let mut at = 0;

        while let Some(hole) = text[at..].find("#{").map(|hole| at + hole) {
            let is_hole = !text[..hole].ends_with('\\');
            let inside = hole + 2;
            at = if is_hole { hole_end(text.as_bytes(), inside) } else { inside };

            if is_hole && at > inside && text.is_char_boundary(at) {
                let within = tokens(&text[inside..at]).into_iter();
                found.extend(within.map(|(r, kind)| (r.start + start + inside..r.end + start + inside, kind)));
            }
        }
    }

    found
}

/// Something of the same length that has no meaning there, so that all other places stay.
fn nonsense(text: &str, kind: TokenKind) -> String {
    let all = |c: &str| c.repeat(text.len());

    match kind {
        TokenKind::Ident if text.starts_with(char::is_uppercase) => {
            if text == all("Z") {
                all("Y")
            } else {
                all("Z")
            }
        }
        TokenKind::Ident | TokenKind::Keyword(_) => {
            if text == all("z") {
                all("y")
            } else {
                all("z")
            }
        }
        TokenKind::Literal => {
            if text == all("7") {
                all("8")
            } else {
                all("7")
            }
        }
        TokenKind::Lifetime | TokenKind::Punct(_) => all("@"),
    }
}

/// Each token that could be something else, and nobody would know.
fn lost(source: &str) -> Vec<Range<usize>> {
    let Some(before) = read(source) else { return Vec::new() };
    let (mut all, kept) = (tokens(source), attributes(&before));
    all.retain(|(at, _)| !kept.iter().any(|one| one.start <= at.start && at.end <= one.end));

    all.retain(|(at, kind)| {
        let other = [&source[..at.start], &nonsense(&source[at.clone()], *kind), &source[at.end..]].concat();
        read(&other).as_ref() == Some(&before)
    });
    all.into_iter().map(|(at, _)| at).collect()
}

/// One or two changes of the kind that a slip makes, or a wrong edit.
fn changed(source: &str, other: &str, rng: &mut Rng) -> String {
    let mut text = source.to_string();

    for _ in 0..1 + rng.below(2) {
        let all = tokens(&text);

        if all.is_empty() {
            break;
        }

        let at = all[rng.below(all.len())].0.clone();
        let more = tokens(other);
        let token = |from: &[(Range<usize>, TokenKind)], of: &str, n: usize| of[from[n].0.clone()].to_string();
        let old = text[at.clone()].to_string();

        match rng.below(5) {
            0 => text.replace_range(at, ""),
            1 => text.insert_str(at.end, &format!(" {old}")),
            2 if !more.is_empty() => {
                text.insert_str(at.end, &format!(" {}", token(&more, other, rng.below(more.len()))))
            }
            3 if !more.is_empty() => text.replace_range(at, &token(&more, other, rng.below(more.len()))),
            _ => {
                let next = all.iter().map(|(r, _)| r).find(|r| r.start >= at.end).cloned();
                let Some(next) = next else { continue };
                let new = text[next.clone()].to_string();
                text.replace_range(next, &old);
                text.replace_range(at, &new);
            }
        }
    }

    text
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

/// The parts of a file that start in its first column.
fn items(source: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();

    for line in source.lines() {
        match found.last_mut() {
            Some(last) if line.starts_with([' ', '}', ')', ']', '|']) || line.is_empty() => *last += line,
            _ => found.push(line.into()),
        }

        found.last_mut().unwrap().push('\n');
    }

    found
}

/// What stands around a lost token, for the table.
fn place(source: &str, at: &Range<usize>) -> (String, String) {
    let start = source[..at.start].rfind('\n').map_or(0, |end| end + 1);
    let line = source[start..].lines().next().unwrap_or_default().trim().to_string();
    (source[at.clone()].chars().take(20).collect(), line.chars().take(110).collect())
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[test]
fn no_token_is_lost() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let folders = setting("NOZOMI_LOST_IN").unwrap_or("crates/nozomi_syntax/tests/fixtures tests/modules".into());
    let seed: u64 = setting("NOZOMI_FUZZ_SEED").map_or(1, |n| n.parse().unwrap());
    let runs: usize = setting("NOZOMI_FUZZ_RUNS").map_or(20_000, |n| n.parse().unwrap());
    let mut files = Vec::new();
    folders.split(' ').for_each(|folder| files_in(&root.join(folder), &mut files));

    let mut all: Vec<String> = files.iter().flat_map(|f| items(&std::fs::read_to_string(f).unwrap())).collect();
    all.retain(|item| item.len() < 700 && !item.trim().is_empty());
    all.sort();
    all.dedup();

    let found: Mutex<BTreeMap<String, (usize, String)>> = Mutex::default();
    let accepted = Mutex::new(0);
    let note = |text: &str| {
        let lost = lost(text);
        *accepted.lock().unwrap() += usize::from(read(text).is_some());

        for at in lost {
            let (token, line) = place(text, &at);
            let mut found = found.lock().unwrap();
            let entry = found.entry(token).or_insert((0, line));
            entry.0 += 1;
        }
    };

    std::thread::scope(|scope| {
        for thread in 0..3 {
            let (all, note) = (&all, &note);
            scope.spawn(move || {
                let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (thread as u64 + 1) << 40 | 1);
                all.iter().skip(thread).step_by(3).for_each(|item| note(item));

                for _ in 0..runs / 3 {
                    let (item, other) = (&all[rng.below(all.len())], &all[rng.below(all.len())]);
                    note(&changed(item, other, &mut rng));
                }
            });
        }
    });

    let found = found.into_inner().unwrap();
    println!("{} parts of programs, {} accepted after a change", all.len(), accepted.into_inner().unwrap());
    let table: Vec<String> = found.iter().map(|(token, (n, line))| format!("{n:5} `{token}` in: {line}")).collect();
    assert!(table.is_empty(), "lost:\n{}", table.join("\n"));
}
