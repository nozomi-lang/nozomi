//! `nozomi fmt` on the programs of the repository, written in another way: it parses, means the
//! same, keeps every comment, and has nothing more to do the second time.

mod common;

use common::gen::shrink_source;
use common::layout::{changed, meaning, names, needless_space, programs, renamed, wider, OTHER_WORDS};
use common::{setting, Rng};
use nozomi_syntax::format::format;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

const FOLDERS: &[&str] = &["std", "tests", "examples", "benches", "packages"];

/// What is wrong with the formatted text, and more about it.
fn problem(source: &str, comments: &[String]) -> Option<(&'static str, String)> {
    let before = meaning(source)?;
    let Ok(once) = std::panic::catch_unwind(|| format(source)) else { return Some(("panics", String::new())) };
    let Some(after) = meaning(&once) else { return Some(("doesn't parse any more", once)) };

    if let Some(lost) = comments.iter().find(|c| source.contains(*c) && once.matches(*c).count() != 1) {
        return Some(("loses a comment", format!("{lost}\n{once}")));
    }

    if before != after {
        let at = before.bytes().zip(after.bytes()).take_while(|(a, b)| a == b).count();
        let part = |text: &str| text.chars().skip(at.saturating_sub(60)).take(160).collect::<String>();
        return Some(("means something else", format!("{}\n{}\n{once}", part(&before), part(&after))));
    }

    if let Some(line) = needless_space(&once) {
        return Some(("keeps a space", format!("{line}\n---\n{once}")));
    }

    let twice = format(&once);
    (once != twice).then(|| ("isn't done at once", format!("{once}\n--- again\n{twice}")))
}

#[test]
fn programs_with_another_layout_are_formatted_right() {
    let seeds = setting("NOZOMI_FUZZ_SEED").map_or(vec![1, 4], |seed| vec![seed]);
    let rounds = setting("NOZOMI_FUZZ_BATCHES").unwrap_or(1);
    let tries = setting("NOZOMI_FUZZ_CHANGES").unwrap_or(60) as usize;
    let files = programs(FOLDERS);
    let (next, wrong) = (AtomicUsize::new(0), Mutex::new(BTreeMap::<String, String>::new()));
    let kept = AtomicUsize::new(0);

    std::thread::scope(|s| {
        for _ in 0..6 {
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn_scoped(s, || loop {
                    let at = next.fetch_add(1, Relaxed);
                    let round = at / files.len();

                    if round >= rounds as usize * seeds.len() {
                        break;
                    }

                    let file = &files[at % files.len()];
                    let source = std::fs::read_to_string(file).unwrap();
                    let name = file.file_name().unwrap().to_string_lossy();
                    let mut rng = Rng::for_program(seeds[round % seeds.len()], &source, round / seeds.len());
                    let (text, comments) = changed(&mut rng, &source, tries);
                    kept.fetch_add(comments.len(), Relaxed);
                    let Some((kind, _)) = problem(&text, &comments) else { continue };
                    // The layout is what is wrong, if the program itself is right.
                    if problem(&source, &[]).is_some_and(|p| p.0 == kind) {
                        continue;
                    }
                    let short = shrink_source(text, Duration::from_secs(4), false, |t| {
                        problem(t, &comments).is_some_and(|p| p.0 == kind)
                    });
                    let more = problem(&short, &comments).unwrap().1;
                    wrong
                        .lock()
                        .unwrap()
                        .insert(short.clone(), format!("=== {kind} ({name})\n{short}\n--- formatted\n{more}"));
                })
                .unwrap();
        }
    });

    let wrong = wrong.into_inner().unwrap();
    println!("{} files, {} comments", files.len(), kept.into_inner());
    let all: Vec<_> = wrong.into_values().collect();
    assert!(all.is_empty(), "{} wrong:\n{}", all.len(), all.join("\n"));
}

/// What starts a line or a type in another language can be a name here.
#[test]
fn words_of_other_languages_are_names() {
    let mut rng = Rng(setting("NOZOMI_FUZZ_SEED").unwrap_or(1));
    let (mut wrong, mut tried) = (Vec::new(), 0);

    for file in programs(FOLDERS) {
        let source = std::fs::read_to_string(&file).unwrap();
        let names = names(&source);

        for _ in 0..3.min(names.len()) {
            let (name, word) = (*rng.pick(&names), *rng.pick(OTHER_WORDS));
            // In a text, `\nword` is a line end and a word.
            let read = |text: &str| meaning(text).map(|m| m.replace("\\n", "\\n "));
            let plain = read(&renamed(&source, name, "zzq"));

            if source.contains(word) || plain.is_none() {
                continue;
            }

            tried += 1;

            if read(&renamed(&source, name, word)).map(|m| renamed(&m, word, "zzq")) != plain {
                wrong.push(format!("{}: `{name}` as `{word}`", file.display()));
            }
        }
    }

    println!("{tried} names");
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// However many spaces are between two words, there is one way to write the line.
#[test]
fn more_space_changes_nothing() {
    let mut rng = Rng(setting("NOZOMI_FUZZ_SEED").unwrap_or(1));
    let mut wrong = Vec::new();

    for file in programs(FOLDERS) {
        let source = std::fs::read_to_string(&file).unwrap();
        let text = wider(&mut rng, &source);
        let (before, after) = (format(&source), format(&text));

        if before != after {
            let lines = before.lines().zip(after.lines()).find(|(a, b)| a != b);
            wrong.push(format!("{}: {lines:?}", file.display()));
        }
    }

    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}
