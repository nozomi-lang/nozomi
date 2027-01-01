//! One mistake put into a program that is right: is the first error where the mistake is, how many
//! errors are there, and does `nozomi fix` give the program back?
//!
//! What `nozomi fix` gives may still be wrong or be written differently, but it never prints
//! something else. And `nozomi fmt` leaves the mistake where it is: the program has the same errors.
//! Some programs of the repository get one mistake of each kind. To search in more:
//! - `NOZOMI_MISTAKE_SEED`: other places for the mistakes, in programs that it picks
//! - `NOZOMI_MISTAKE_PROGRAMS`: how many programs (default `20`)
//! - `NOZOMI_MISTAKE_KIND`: only the kinds with this in their name
//! - `NOZOMI_MISTAKE_TO`: a folder for each program with its errors and what `nozomi fix` made

#[path = "../../nozomi_compiler/tests/common/mod.rs"]
mod common;

use common::changes::each_in;
use common::{install_panic_hook, run_catching, run_catching_deep, setting, Rng};
use nozomi_compiler::ast::{ExprKind, Stmt};
use nozomi_compiler::build::{check, check_to_run, BuildError};
use nozomi_compiler::disk::for_test;
use nozomi_compiler::eval::{run_checked, Output};
use nozomi_compiler::must_build::{must_build, uses_tasks};
use nozomi_syntax::format::{format, WITH_ARGUMENT};
use nozomi_syntax::lexer::{lex, Keyword, Punct, Token, TokenKind};
use nozomi_syntax::parser::parse_file;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(20);
const MOST_LINES: usize = 60;
const BROKEN: &str = "the interpreter is broken";

const KINDS: [&str; 19] = [
    "a letter in a name",
    "a missing (",
    "a missing )",
    "a ( too many",
    "a ) too many",
    "a missing fun",
    "a missing =",
    "a missing ->",
    "a line too far right",
    "a line too far left",
    "an argument too many",
    "an argument too few",
    "two swapped arguments",
    "a missing &",
    "a missing .clone",
    "a missing mut",
    "a missing arm",
    "a whole number for a float",
    "an Option as its value",
];
const MORE: [&str; 3] = ["a missing try", "a wrong field", "a () for the arguments"];

type Edit = (Range<usize>, String);

/// A right program and what the kinds of mistakes need of it.
struct Program<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    /// The function and the arguments of each call.
    calls: Vec<(Range<usize>, Vec<Range<usize>>)>,
    fields: Vec<String>,
}

impl<'a> Program<'a> {
    fn new(text: &'a str) -> Program<'a> {
        let items = parse_file(text).0.items;
        let (mut calls, mut fields) = (Vec::new(), Vec::new());

        for item in &items {
            each_in(item, &mut |e| {
                if let ExprKind::Call(f, args) = &e.kind {
                    calls.push((f.span.clone(), args.iter().map(|a| a.value.span.clone()).collect()));
                }
            });

            if let Stmt::Struct(def) = item {
                fields.extend(def.fields.iter().map(|f| f.0.clone()));
            }
        }

        fields.sort();
        fields.dedup();
        Program { text, tokens: lex(text).tokens, calls, fields }
    }

    fn of(&self, i: usize) -> &str {
        self.tokens.get(i).map_or("", |t| t.text(self.text))
    }

    fn is(&self, i: usize, punct: Punct) -> bool {
        self.tokens.get(i).is_some_and(|t| t.kind == TokenKind::Punct(punct))
    }

    /// Without the space behind it.
    fn without(&self, i: usize) -> Edit {
        let at = &self.tokens[i].range;
        let spaces = self.text[at.end..].bytes().take_while(|b| *b == b' ').count();
        (at.start..at.end + spaces, String::new())
    }

    /// Everywhere that this mistake can be made.
    fn places(&self, kind: &str, rng: &mut Rng) -> Vec<Edit> {
        let tokens = 0..self.tokens.len();
        let all = |has: &dyn Fn(usize) -> bool| tokens.clone().filter(|i| has(*i)).collect::<Vec<_>>();
        let gone = |has: &dyn Fn(usize) -> bool| all(has).into_iter().map(|i| self.without(i)).collect::<Vec<_>>();
        let keyword = |word| move |i: usize| self.tokens[i].kind == TokenKind::Keyword(word);

        match kind {
            "a letter in a name" => self.names().into_iter().filter_map(|at| self.misspelt(at, rng)).collect(),
            "a missing (" => gone(&|i| self.is(i, Punct::LParen) && !self.is(i + 1, Punct::RParen)),
            "a missing )" => {
                let ends = all(&|i| i > 0 && self.is(i, Punct::RParen) && !self.is(i - 1, Punct::LParen));
                ends.into_iter().map(|i| (self.tokens[i].range.clone(), String::new())).collect()
            }
            "a ( too many" | "a ) too many" => {
                let punct = if kind == "a ( too many" { Punct::LParen } else { Punct::RParen };
                let at = |i: usize| self.tokens[i].range.end;
                all(&|i| self.is(i, punct)).into_iter().map(|i| (at(i)..at(i), punct.text().into())).collect()
            }
            "a missing fun" => gone(&keyword(Keyword::Fun)),
            "a missing =" => gone(&|i| self.is(i, Punct::Assign)),
            "a missing ->" => gone(&|i| self.is(i, Punct::Arrow)),
            "a line too far right" => self.lines().map(|(at, _)| (at..at, "  ".into())).collect(),
            "a line too far left" => {
                self.lines().filter(|(_, deep)| *deep >= 2).map(|(at, _)| (at..at + 2, String::new())).collect()
            }
            "an argument too many" => {
                // Two values given to `print` are both meant.
                let calls = self.calls_in_a_line().filter(|(f, _)| !self.text[f.clone()].ends_with("print"));
                let ends = calls.filter_map(|(_, args)| args.last().cloned());
                ends.map(|at| (at.end..at.end, format!(" {}", &self.text[at]))).collect()
            }
            "an argument too few" => {
                let calls = self.calls_in_a_line().filter(|(_, args)| args.len() > 1);
                let last = calls.map(|(_, args)| args[args.len() - 2].end..args[args.len() - 1].end);
                // One with a name mostly has a default, so the program is right without it.
                let needed = last.filter(|at| !self.text[at.clone()].trim_start().starts_with('~'));
                needed.map(|at| (at, String::new())).collect()
            }
            "a () for the arguments" => {
                // `xs.max` and `a.unwrap` mostly need nothing, and the formatter can't know that
                // `Shape.width` is a method that is used as a function.
                let keeps = |f: &Range<usize>| {
                    let (of, name) = self.text[f.clone()].rsplit_once('.').unwrap_or(("", &self.text[f.clone()]));
                    let is_type = of.starts_with(char::is_uppercase) && !of.contains(['.', ' ']);
                    let is_known = || WITH_ARGUMENT.split_whitespace().any(|known| known == name);
                    // The name of `let made () = fun n -> n` is a call already.
                    let is_called = self.text.contains(&format!("let {name} ()"));
                    !["print", "max", "min", "unwrap"].contains(&name) && !is_called && (!is_type || is_known())
                };
                let calls = self.calls_in_a_line().filter(|(f, _)| keeps(f));
                calls.map(|(f, args)| (f.end..args[args.len() - 1].end, "()".into())).collect()
            }
            "two swapped arguments" => {
                let two = self.calls_in_a_line().flat_map(|(_, args)| args.windows(2));
                let two = two.map(|two| (&self.text[two[0].clone()], &two[0], &two[1]));
                let new = |a: &str, b: &Range<usize>, sep| format!("{}{sep}{a}", &self.text[b.clone()]);
                two.filter(|(a, _, b)| *a != &self.text[(*b).clone()])
                    .map(|(a, at, b)| (at.start..b.end, new(a, b, &self.text[at.end..b.start])))
                    .collect()
            }
            "a missing &" => {
                let is_value =
                    |i: usize| self.tokens[i].range.end == self.tokens.get(i + 1).map_or(0, |t| t.range.start);
                gone(&|i| self.is(i, Punct::Amp) && is_value(i) && self.of(i + 1) != "mut")
            }
            "a missing .clone" => self.without_method(&["clone"]),
            "a missing mut" => gone(&|i| self.of(i) == "mut" && !(i > 0 && self.is(i - 1, Punct::Amp))),
            "a missing arm" => self.arms(),
            "a whole number for a float" => {
                let literals = all(&|i| self.tokens[i].kind == TokenKind::Literal && self.of(i).ends_with(".0"));
                let ends = literals.into_iter().map(|i| self.tokens[i].range.end);
                let points = ends.map(|end| (end - 2..end, String::new()));
                points.chain(self.without_method(&["as_f64", "to_f64"])).collect()
            }
            "an Option as its value" => self.without_method(&["unwrap", "unwrap_or", "expect"]),
            "a missing try" => gone(&|i| self.of(i) == "try"),
            "a wrong field" => {
                let is_field = |i: usize| self.is(i - 1, Punct::Dot) && self.fields.iter().any(|f| f == self.of(i));
                let used = all(&|i| i > 0 && is_field(i));
                let others = |i: usize| self.fields.iter().filter(move |f| *f != self.of(i)).collect::<Vec<_>>();
                let used = used.into_iter().filter(|i| !others(*i).is_empty());
                used.map(|i| (self.tokens[i].range.clone(), rng.pick(&others(i)).to_string())).collect()
            }
            _ => panic!("there is no `{kind}`"),
        }
    }

    /// Where the lines with code start behind their spaces, and how many spaces those are.
    fn lines(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let mut line = 0;
        let firsts = self.tokens.iter().filter(move |t| std::mem::replace(&mut line, t.line) != t.line);
        firsts.map(|t| {
            let start = self.text[..t.range.start].rfind('\n').map_or(0, |n| n + 1);
            (start, t.range.start - start)
        })
    }

    fn calls_in_a_line(&self) -> impl Iterator<Item = &(Range<usize>, Vec<Range<usize>>)> {
        self.calls.iter().filter(|(f, args)| {
            let (Some(first), Some(last)) = (args.first(), args.last()) else { return false };
            f.end < first.start && first.start < last.end && !self.text[f.start..last.end].contains('\n')
        })
    }

    /// The uses of names, also in the `#{…}` of a text.
    fn names(&self) -> Vec<Range<usize>> {
        let mut found = Vec::new();

        for (i, token) in self.tokens.iter().enumerate() {
            let is_new = i > 0
                && ["let", "mut", "rec", "and", "fun", "struct", "enum", "trait", "type", "for", "const"]
                    .contains(&self.of(i - 1));

            match token.kind {
                TokenKind::Ident if !is_new && !self.is(i + 1, Punct::Assign) && !self.is(i + 1, Punct::Colon) => {
                    found.push(token.range.clone());
                }
                TokenKind::Literal => {
                    let text = token.text(self.text);

                    for (at, _) in text.match_indices("#{") {
                        let inside = &text[at + 2..];
                        let len = inside.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(0);
                        let start = token.range.start + at + 2;
                        found.push(start..start + len);
                    }
                }
                _ => {}
            }
        }

        found.retain(|at| at.len() > 2 && self.text[at.clone()].is_ascii());
        found
    }

    /// The name with a letter that is wrong, missing, doubled or in the wrong place.
    fn misspelt(&self, at: Range<usize>, rng: &mut Rng) -> Option<Edit> {
        let name = &self.text[at.clone()];
        let i = 1 + rng.below(name.len() - 1);
        let mut letters: Vec<char> = name.chars().collect();

        match rng.below(4) {
            0 => letters[i] = (b'a' + rng.below(26) as u8) as char,
            1 => _ = letters.remove(i),
            2 => letters.insert(i, letters[i]),
            _ => letters.swap(i, i.max(2) - 1),
        }

        let new: String = letters.into_iter().collect();
        (!self.text.contains(&new) && !new.contains('\n')).then_some((at, new))
    }

    /// `x` for `x.unwrap` and for `x.unwrap_or 0`
    fn without_method(&self, names: &[&str]) -> Vec<Edit> {
        let used = (1..self.tokens.len()).filter(|i| self.is(i - 1, Punct::Dot) && names.contains(&self.of(*i)));

        let edits = used.filter_map(|i| {
            let at = self.tokens[i - 1].range.start..self.tokens[i].range.end;
            let call = self.calls.iter().find(|(f, _)| f.end == at.end);
            let end = call.and_then(|(_, args)| args.last()).map_or(at.end, |last| last.end);
            (!self.text[at.start..end].contains('\n')).then_some((at.start..end, String::new()))
        });
        edits.collect()
    }

    /// The arms of a `match` that are one line, but not the only one.
    fn arms(&self) -> Vec<Edit> {
        let lines: Vec<(usize, usize)> = self.lines().collect();
        let is_arm = |i: usize| lines.get(i).is_some_and(|(at, deep)| self.text[at + deep..].starts_with("| "));
        let deep = |i: usize| lines.get(i).map_or(0, |line| line.1);
        let has_arrow = |line: &str| line.contains("->") && !line.trim_end().ends_with("->");
        let line = |i: usize| self.text[lines[i].0..].split_inclusive('\n').next().unwrap_or_default();

        let arms = (0..lines.len()).filter(|i| {
            let is_only = !(is_arm(i + 1) && deep(i + 1) == deep(*i) || *i > 0 && is_arm(i - 1));
            is_arm(*i) && !is_only && has_arrow(line(*i)) && deep(i + 1) <= deep(*i)
        });
        arms.map(|i| (lines[i].0..lines[i].0 + line(i).len(), String::new())).collect()
    }
}

/// The lines of a text at these places, from 0.
fn lines_of(text: &str, at: &Range<usize>) -> Range<usize> {
    let line = |at: usize| text[..at.min(text.len())].matches('\n').count();
    line(at.start)..line(at.end) + 1
}

fn has_word(line: &str, word: &str) -> bool {
    line.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == word)
}

/// The lines that show the same mistake: what it was made of is used there.
fn is_caused(kind: &str, program: &str, wrong: &str, edit: &Edit, line: usize) -> bool {
    let lines: Vec<&str> = wrong.lines().collect();
    let own = lines_of(wrong, &(edit.0.start..edit.0.start + edit.1.len()));
    let shown = lines.get(line).copied().unwrap_or_default();
    let changed = lines[own.start.min(lines.len() - 1)];
    let deep = |line: &str| line.len() - line.trim_start().len();
    let last_word =
        |text: &str| text.rsplit(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("").to_string();

    match kind {
        // Its neighbours are the lines that it doesn't fit to.
        "a line too far right" | "a line too far left" => {
            let is_code = |line: &&&str| !line.trim().is_empty();
            let before = lines[..own.start].iter().rposition(|line| is_code(&line));
            let after = lines[own.end..].iter().position(|line| is_code(&line)).map(|n| n + own.end);
            before == Some(line) || after == Some(line)
        }
        "a missing arm" => {
            let arm = program[edit.0.clone()].len() - program[edit.0.clone()].trim_start().len();
            let head = lines[..own.start]
                .iter()
                .rposition(|line| deep(line) <= arm && (has_word(line, "match") || has_word(line, "function")));
            head == Some(line)
        }
        "a missing mut" => {
            let name = wrong[edit.0.start..].split(|c: char| !c.is_alphanumeric() && c != '_').next();
            name.is_some_and(|name| has_word(shown, name))
        }
        "a missing .clone" => has_word(shown, &last_word(&program[..edit.0.start])),
        // The function is called there, or the parameter is used.
        "a missing &" if changed.contains("let ") => {
            let is_part = |c: char| c.is_alphanumeric() || c == '_';
            let function = changed.split(|c| !is_part(c)).skip_while(|word| *word != "let").nth(1);
            let parameter = program[..edit.0.start].rsplit(|c| !is_part(c)).find(|word| !word.is_empty());
            let own = wrong[edit.0.start..].split(|c| !is_part(c)).next();
            let mut names = [function, parameter, own].into_iter().flatten();
            names.any(|name| !name.is_empty() && has_word(shown, name))
        }
        _ => {
            // A name that has another type now.
            let name = changed.trim_start().strip_prefix("let ").map(|rest| rest.trim_start_matches("mut "));
            let name = name.and_then(|rest| rest.split(|c: char| !c.is_alphanumeric() && c != '_').next());
            line > own.start && name.is_some_and(|name| !name.is_empty() && has_word(shown, name))
        }
    }
}

#[derive(Default, Clone)]
struct Row {
    count: usize,
    on_line: usize,
    caused: usize,
    alone: usize,
    errors: usize,
    /// The edit that the first error shows gives the program back.
    shown: usize,
    /// `nozomi fix` gives the program back, or one that prints the same.
    back: usize,
    same: usize,
    /// It is accepted, but prints something else.
    other: usize,
    /// So does this one, but the mistake is what makes it another program: `nozomi fix` only made
    /// it one that can run.
    as_written: usize,
    accepted: usize,
}

fn printed(path: &Path, text: &str) -> Option<String> {
    let (path, text) = (path.to_string_lossy().into_owned(), text.to_string());
    let run = run_catching_deep(1 << 29, "run".into(), LIMIT, move || {
        let run = check_to_run(&path, &text, false).ok()?;

        if run.uses_rust || run.changes_copy || must_build(&run.file) || uses_tasks(&run.file) {
            return None;
        }

        let (result, out) = run_checked(&run.file, vec![], Output::Capture(String::new()), run.facts);
        let Output::Capture(said) = out else { unreachable!() };
        Some(said + &result.err().map(|e| e.msg).unwrap_or_default())
    });

    match run {
        Ok(Ok(said)) => said,
        Ok(Err((at, message))) => Some(format!("{BROKEN} at {at}: {message}")),
        Err(()) => Some(format!("{BROKEN}: never ends")),
    }
}

/// The program after `nozomi fix`, and if it is right then.
fn fixed(path: &Path, text: &str) -> (bool, String, String) {
    std::fs::write(path, text).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(["fix", "--allow-dirty"]).arg(path).output().unwrap();
    let said = String::from_utf8_lossy(&run.stderr).into_owned();
    assert!(!said.contains("panicked at"), "{said}\n{text}");
    (run.status.success(), std::fs::read_to_string(path).unwrap(), said)
}

struct Shown {
    line: usize,
    count: usize,
    /// The program with the edit of the first error.
    edited: Option<String>,
    said: String,
    /// The same without the lines and the helps.
    messages: Vec<String>,
}

/// The errors of a program, `None` if it has none.
fn errors_of(path: &Path, text: &str) -> Option<Shown> {
    let (path, text) = (path.to_string_lossy().into_owned(), text.to_string());
    let source = text.clone();

    let checked = run_catching("check".into(), LIMIT, move || match check(&path, &text) {
        Ok(_) => None,
        Err(BuildError::Program(errors, sources)) => {
            let (_, _, at) = sources.locate(&errors[0].span);
            let line = lines_of(&text, &(at.start..at.start)).start;
            let mut said = String::new();
            let mut messages: Vec<String> = errors.iter().map(|e| format!("{}: {}", e.code, e.message)).collect();
            messages.sort();
            let mut edited = errors[0].fix.as_ref().map(|_| text.clone());

            for error in &errors {
                let (_, _, at) = sources.locate(&error.span);
                let line = lines_of(&text, &(at.start..at.start)).start + 1;
                said += &format!("{line}: {} [{}]\n", error.message, error.help.as_deref().unwrap_or_default());
            }

            for edit in errors[0].fix.iter().flat_map(|fix| fix.edits.iter().rev()) {
                let (_, _, at) = sources.locate(&edit.span);
                let text = edited.as_mut().unwrap();

                if text.get(at.clone()).is_some() {
                    text.replace_range(at, &edit.new);
                }
            }

            Some(Shown { line, count: errors.len(), edited, said, messages })
        }
        Err(BuildError::Tool(e) | BuildError::Elsewhere(e)) => panic!("{e}"),
    });

    checked.unwrap_or_else(|()| panic!("never ends:\n{source}")).unwrap_or_else(|e| panic!("{e:?}:\n{source}"))
}

/// The programs of one file that aren't long.
fn programs() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let mut all = Vec::new();

    for folder in ["tests/programs", "examples"] {
        let files = std::fs::read_dir(root.join(folder)).unwrap().map(|f| f.unwrap().path());
        let is_short = |f: &PathBuf| std::fs::read_to_string(f).is_ok_and(|text| text.lines().count() <= MOST_LINES);
        all.extend(files.filter(|f| f.extension().is_some_and(|e| e == "nz")).filter(is_short));
    }

    all.sort();
    all
}

struct Tried {
    kind: &'static str,
    row: Row,
    report: String,
    /// What `nozomi fmt` changed about the errors.
    hidden: Option<String>,
}

/// The errors before and after `nozomi fmt`, if they aren't the same. One in the syntax can be about the layout.
fn hidden_by_fmt(path: &Path, wrong: &str, shown: &Shown) -> Option<String> {
    let formatted = format(wrong);
    let after = errors_of(path, &formatted).map(|shown| shown.messages);
    let is_syntax = shown.messages.iter().any(|m| m.starts_with("syntax"));
    let is_same = if is_syntax { after.is_some() } else { after.as_ref() == Some(&shown.messages) };
    let lines = |all: &[String]| all.iter().map(|m| format!("  {m}\n")).collect::<String>();
    let (before, after) = (lines(&shown.messages), lines(&after.unwrap_or_default()));
    (!is_same).then(|| format!("before:\n{before}after:\n{after}--- wrong\n{wrong}--- formatted\n{formatted}"))
}

/// One mistake of this kind in the program.
fn try_kind(program: &Program, said: &str, kind: &'static str, path: &Path, rng: &mut Rng) -> Option<Tried> {
    let mut places = program.places(kind, rng);
    let mut row = Row::default();
    let mut accepted = String::new();

    while !places.is_empty() {
        let edit = places.swap_remove(rng.below(places.len()));
        let mut wrong = program.text.to_string();
        wrong.replace_range(edit.0.clone(), &edit.1);
        let line = |at: usize, text: &str| text.lines().nth(at).unwrap_or_default().to_string();
        let right = line(lines_of(program.text, &edit.0).start, program.text);
        let own = lines_of(&wrong, &(edit.0.start..edit.0.start + edit.1.len()));

        let Some(shown) = errors_of(path, &wrong) else {
            row.accepted += 1;
            let does = if printed(path, &wrong).as_deref() == Some(said) { "the same" } else { "something else" };
            accepted += &format!("## {kind} | accepted | prints {does}\n- {right}\n+ {}\n\n", line(own.start, &wrong));

            if row.accepted == 5 {
                break;
            }

            continue;
        };

        let hidden = hidden_by_fmt(path, &wrong, &shown);
        let on_line = own.contains(&shown.line);
        let caused = on_line || is_caused(kind, program.text, &wrong, &edit, shown.line);
        let is_shown = shown.edited.is_some_and(|text| text == program.text || format(&text) == program.text);
        let (is_right, after, _) = fixed(path, &wrong);
        let is_back = after == program.text;
        let after_said = if is_right && !is_back { printed(path, &after) } else { None };
        let is_other = after_said.as_ref().is_some_and(|after| after != said);

        row.count = 1;
        row.on_line = on_line.into();
        row.caused = caused.into();
        row.alone = (shown.count == 1).into();
        row.errors = shown.count;
        row.shown = is_shown.into();
        row.back = is_back.into();
        row.same = (is_right && !is_back && !is_other).into();
        row.other = (is_other && kind != "a wrong field").into();
        row.as_written = (is_other && kind == "a wrong field").into();

        let place = if on_line {
            "line"
        } else if caused {
            "caused"
        } else {
            "elsewhere"
        };
        let end = if is_back {
            "back"
        } else if row.as_written > 0 {
            "as written"
        } else if is_other {
            "OTHER"
        } else if is_right {
            "same"
        } else {
            "wrong"
        };
        let shows = if is_shown { "shown" } else { "" };
        let mut report = format!(
            "## {kind} | {place} | {} errors | {shows} | {end}\n- {right}\n+ {}\n{}",
            shown.count,
            line(own.start, &wrong),
            shown.said
        );

        if end == "OTHER" || end == "same" {
            report += &format!("--- fixed\n{after}");
        }

        report += &format!("--- wrong\n{wrong}\n");
        let hidden = hidden.map(|h| format!("## {kind}\n- {right}\n+ {}\n{h}", line(own.start, &wrong)));
        return Some(Tried { kind, row, report: accepted + &report, hidden });
    }

    (row.accepted > 0).then_some(Tried { kind, row, report: accepted, hidden: None })
}

#[test]
fn a_mistake_is_found_where_it_is_and_taken_out() {
    install_panic_hook();
    let is_search = std::env::var("NOZOMI_MISTAKE_SEED").is_ok();
    let seed = setting("NOZOMI_MISTAKE_SEED").unwrap_or(1);
    let count = setting("NOZOMI_MISTAKE_PROGRAMS").unwrap_or(20) as usize;
    let only = std::env::var("NOZOMI_MISTAKE_KIND").unwrap_or_default();
    let kinds: Vec<&'static str> = KINDS.into_iter().chain(MORE).filter(|kind| kind.contains(&only)).collect();
    let work = for_test("one-mistake");
    let mut all = programs();
    let mut rng = Rng::from_seed(seed);
    (1..all.len()).rev().for_each(|i| all.swap(i, rng.below(i + 1)));

    let (next, used) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let rows: Mutex<BTreeMap<&str, Row>> = Mutex::default();
    let reports: Mutex<Vec<String>> = Mutex::default();
    let hidden: Mutex<Vec<String>> = Mutex::default();

    std::thread::scope(|s| {
        for thread in 0..4 {
            let path = work.join(format!("program{thread}.nz"));
            let (all, kinds, next, used) = (&all, &kinds, &next, &used);
            let (rows, reports, hidden) = (&rows, &reports, &hidden);

            s.spawn(move || {
                while let Some(file) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if used.load(Ordering::Relaxed) >= count {
                        break;
                    }

                    let source = std::fs::read_to_string(file).unwrap();
                    let (is_right, text, _) = fixed(&path, &source);
                    // The same each time, and without the network.
                    let Some(said) = is_right.then(|| printed(&path, &text)).flatten() else { continue };

                    if printed(&path, &text).as_ref() != Some(&said) || used.fetch_add(1, Ordering::Relaxed) >= count {
                        continue;
                    }

                    let program = Program::new(&text);
                    let name = file.file_name().unwrap().to_string_lossy();

                    for (n, kind) in kinds.iter().enumerate() {
                        let mut rng = Rng::for_program(seed, &name, n);
                        let Some(tried) = try_kind(&program, &said, kind, &path, &mut rng) else { continue };
                        hidden.lock().unwrap().extend(tried.hidden.map(|h| format!("// {name}\n{h}")));
                        let mut rows = rows.lock().unwrap();
                        let row = rows.entry(tried.kind).or_default();
                        row.count += tried.row.count;
                        row.on_line += tried.row.on_line;
                        row.caused += tried.row.caused;
                        row.alone += tried.row.alone;
                        row.errors += tried.row.errors;
                        row.shown += tried.row.shown;
                        row.back += tried.row.back;
                        row.same += tried.row.same;
                        row.other += tried.row.other;
                        row.as_written += tried.row.as_written;
                        row.accepted += tried.row.accepted;

                        if !tried.report.is_empty() {
                            reports.lock().unwrap().push(format!("// {name}\n{}", tried.report));
                        }
                    }
                }
            });
        }
    });

    let rows = rows.into_inner().unwrap();
    let mut sum = Row::default();
    eprintln!(
        "{:28} tried  on its line  or caused  one error  errors  edit shown  fixed  same  as written  other  accepted",
        ""
    );

    let show = |kind: &str, row: &Row| {
        let part = |n: usize| 100 * n / row.count.max(1);
        let errors = row.errors as f64 / row.count.max(1) as f64;
        eprintln!(
            "{kind:28} {:5} {:11}% {:9}% {:9}% {errors:7.1} {:10}% {:5}% {:4}% {:11} {:6} {:9}",
            row.count,
            part(row.on_line),
            part(row.caused),
            part(row.alone),
            part(row.shown),
            part(row.back),
            part(row.same),
            row.as_written,
            row.other,
            row.accepted
        );
    };

    for kind in &kinds {
        let Some(row) = rows.get(kind) else { continue };
        show(kind, row);
        sum.count += row.count;
        sum.on_line += row.on_line;
        sum.caused += row.caused;
        sum.alone += row.alone;
        sum.errors += row.errors;
        sum.shown += row.shown;
        sum.back += row.back;
        sum.same += row.same;
        sum.other += row.other;
        sum.as_written += row.as_written;
        sum.accepted += row.accepted;
    }

    show("all", &sum);
    let reports = reports.into_inner().unwrap();

    if let Ok(to) = std::env::var("NOZOMI_MISTAKE_TO") {
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(Path::new(&to).join(format!("{seed}.txt")), reports.join("\n")).unwrap();
    }

    let hidden = hidden.into_inner().unwrap();

    if let Ok(to) = std::env::var("NOZOMI_MISTAKE_TO") {
        std::fs::write(Path::new(&to).join(format!("{seed}.fmt.txt")), hidden.join("\n")).unwrap();
    }

    assert!(hidden.is_empty(), "`nozomi fmt` changed the errors of {} programs:\n{}", hidden.len(), hidden[0]);
    let others: Vec<&String> = reports.iter().filter(|r| r.contains("| OTHER\n")).collect();
    assert!(others.is_empty(), "`nozomi fix` changed what a program does:\n{}", others[0]);
    assert!(is_search || sum.count > 100, "only {} mistakes", sum.count);
}
