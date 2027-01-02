//! `nozomi fix`: makes the edits that need no decision, and takes back one that
//! doesn't solve its problem: errors first, then warnings.
//! Then it formats the file. With the main file of a program, that goes for its
//! modules too. A file with changes that no commit has is only changed if it is named.

use crate::report::build_failed;
use nozomi_compiler::ast::Span;
use nozomi_compiler::build::{check, BuildError};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::fix::{Applies, Edit};
use nozomi_compiler::git::git_here;
use nozomi_compiler::link::Sources;
use nozomi_compiler::lint::PEDANTIC;
use nozomi_compiler::program::{main_file, same_file};
use nozomi_compiler::report::{line_and_column, shows_edit};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::{Command, ExitCode};

pub fn command(args: &[String]) -> ExitCode {
    let (mut is_dirty_fine, mut paths) = (false, Vec::new());
    let mut after_dashes = false;

    for arg in args {
        if after_dashes {
            paths.push(arg.clone());
        } else if arg == "--" {
            after_dashes = true;
        } else if arg == "--allow-dirty" {
            is_dirty_fine = true;
        } else if arg.starts_with('-') {
            return crate::unknown_option("fix", arg, crate::FIX_OPTIONS);
        } else {
            paths.push(arg.clone());
        }
    }

    // Who names a file means that one.
    let named = paths.len();

    if paths.is_empty() {
        match crate::project::main_file("fix") {
            Ok(path) => paths.push(path),
            Err(failure) => return failure,
        }
    }

    let mut programs = Vec::new();

    for path in paths {
        match std::fs::read_to_string(&path) {
            Ok(source) => programs.push((modules(&path, &source), path)),
            Err(err) => {
                eprintln!("{path}: {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    if !is_dirty_fine && is_refused(&programs, named > 0) {
        return ExitCode::FAILURE;
    }

    // `main.nz` goes through its `shop.nz`, also if that is named too.
    let is_module = |path: &str| programs.iter().any(|(modules, _)| modules.iter().any(|m| same_file(m, path)));
    let programs: Vec<_> = programs.iter().filter(|(_, path)| !is_module(path)).collect();
    let good = programs.iter().filter(|(modules, path)| fix_program(path, modules)).count();

    match good == programs.len() {
        true => ExitCode::SUCCESS,
        false => ExitCode::FAILURE,
    }
}

/// Is there a file that no commit has as it is, and that nobody named? Says what to do then.
fn is_refused(programs: &[(Vec<String>, String)], are_named: bool) -> bool {
    let named: Vec<&String> = programs.iter().map(|(_, path)| path).filter(|_| are_named).collect();
    let mains = programs.iter().map(|(_, path)| path);
    let mut others: Vec<&String> = Vec::new();

    for file in mains.chain(programs.iter().flat_map(|(modules, _)| modules)) {
        if !named.iter().chain(&others).any(|known| same_file(known, file)) && is_dirty(file) {
            others.push(file);
        }
    }

    let Some(path) = others.first() else { return false };

    let why = match has_commit(path) {
        true => "has changes that aren't committed",
        false => "isn't committed yet, so there would be no way back",
    };

    if are_named {
        let files: Vec<String> = named.iter().chain(&others).map(|file| as_word(file)).collect();
        eprintln!("error: `{path}` {why}");
        eprintln!("commit it, or name each file that may change: `nozomi fix {}`", files.join(" "));
    } else if has_commit(path) {
        eprintln!("error: `{path}` {why}: commit them, or add `--allow-dirty`");
    } else {
        eprintln!("error: `{path}` {why}");
        eprintln!("type `git add -A && git commit -m start`, and then `nozomi fix` again");
        eprintln!("`nozomi fix --allow-dirty` changes it without that");
    }

    true
}

/// A path as it is written in a command.
fn as_word(path: &str) -> String {
    let is_plain = path.chars().all(|c| c.is_alphanumeric() || "/._-+,:@%".contains(c));

    if is_plain {
        path.to_string()
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

/// Fixes a program, and says what is left. Is it right then?
fn fix_program(path: &str, modules: &[String]) -> bool {
    // An error in one file can hide those in another.
    for _ in 0..=modules.len() + 1 {
        let mut count = 0;

        for file in std::iter::once(path).chain(modules.iter().map(String::as_str)) {
            match fix_file(file, file == path) {
                Ok(solved) => count += solved,
                Err(err) => {
                    eprintln!("{file}: {err}");
                    return false;
                }
            }
        }

        if count == 0 {
            break;
        }
    }

    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("{path}: {err}");
            return false;
        }
    };

    match check(path, &text) {
        Ok((warnings, sources)) => {
            let shown: Vec<_> = warnings.into_iter().filter(|w| !PEDANTIC.contains(&w.code)).collect();
            crate::report::warnings(&sources, &shown);
            say_what_is_left(&sources, &shown);
            true
        }
        Err(BuildError::Program(errors, sources)) => {
            crate::report::problems(&sources, &errors, "error");
            crate::report::count(errors.len());
            say_what_is_left(&sources, &errors);
            false
        }
        Err(e) => {
            _ = build_failed(e);
            false
        }
    }
}

/// How many of the edits above nobody has made, and why.
fn say_what_is_left(sources: &Sources, all: &[CheckError]) {
    let shown = all.iter().filter(|e| shows_edit(sources, e)).filter_map(|e| e.fix.as_ref());
    let (tried, guessed): (Vec<_>, Vec<_>) = shown.partition(|fix| fix.applies == Applies::Machine);
    let (tried, guessed) = (tried.len(), guessed.len());
    const GUESS: &str = "only you know if that is what you want";
    const TRIED: &str = "alone that doesn't solve the problem";
    let why = match (guessed, tried) {
        (0, 0) => return,
        (_, 0) => GUESS.to_string(),
        (0, _) => TRIED.to_string(),
        _ => format!("for {guessed} {GUESS}, and for {tried} {TRIED}"),
    };
    let count = match guessed + tried {
        1 => "1 edit shown above wasn't made".to_string(),
        n => format!("{n} edits shown above weren't made"),
    };
    eprintln!("{count}: {why}");
}

/// The files of the modules and their interfaces, if this is the main file of a program.
fn modules(path: &str, source: &str) -> Vec<String> {
    let result = check(path, source);
    let Some((_, sources)) = problems(&result) else { return Vec::new() };
    let is_module = |file: &str| {
        let is_ours = file.ends_with(".nz") || file.ends_with(".nzi");
        is_ours && main_file(Path::new(file)).is_some_and(|main| same_file(&main.to_string_lossy(), path))
    };
    sources.files().map(|f| f.0.to_string()).filter(|file| is_module(file)).collect()
}

/// Writes the fixes in one file, and says how many problems they solve. A
/// module without one stays as it is.
fn fix_file(path: &str, is_main: bool) -> std::io::Result<usize> {
    let source = std::fs::read_to_string(path)?;
    let (fixed, solved) = fix(path, &source, |text| check(path, text));

    for line in &solved {
        println!("fixed {line}");
    }

    if solved.is_empty() && !is_main {
        return Ok(0);
    }

    let formatted = nozomi_syntax::format::format(&fixed);
    let result = check(path, &formatted);
    let is_broken = matches!(&result, Err(e) if errors(e).iter().any(|e| e.code == "syntax"));
    // `text.split()` of Python would be the function `text.split` without its `()`.
    let is_unit = |e: &CheckError| e.fix.is_none() && fixed.get(e.span.clone()) == Some("()");
    let hides_error = || matches!(check(path, &fixed), Err(e) if errors(&e).iter().any(is_unit));
    let text = if is_broken || (formatted != fixed && hides_error()) { &fixed } else { &formatted };

    if *text != source {
        std::fs::write(path, text)?;
    }

    Ok(solved.len())
}

/// The text with the fixes made, and a line about each problem they solve.
///
/// To check the program after each fix would take long if there are thousands. So all are made at
/// once, and if one of them doesn't solve its problem, only the first half, until it is found.
fn fix(path: &str, source: &str, mut check: impl FnMut(&str) -> Checked) -> (String, Vec<String>) {
    let (mut text, mut solved) = (source.to_string(), Vec::new());
    let mut refused = HashSet::new();
    let mut result = check(&text);
    let mut most = usize::MAX;

    while let Some((all, sources)) = problems(&result) {
        let made = make(path, &text, all, sources, &refused, most);
        let count = made.of.len();

        if count == 0 {
            break;
        }

        let after = check(&made.text);
        let left = problems(&after).map(|p| p.0).unwrap_or_default();
        let unread = |all: &[CheckError]| all.iter().filter(|e| e.code == "syntax").count();
        let is_worse = after.is_err() && (result.is_ok() || unread(left) > unread(all));
        let (known, still) = (counted(all.iter().map(name)), counted(left.iter().map(name)));
        let is_gone = |(of, made): (&Name, &usize)| still.get(of).unwrap_or(&0) + made <= known[of];
        // `x.clone.clone` has the same warning again with one copy less.
        let is_less = after.is_ok() && left.len() <= all.len();
        let is_copy = |of: &Name| is_less && of.0 == "needless-clone";
        // `user.name().clone()` has the same error again, for the second `()`.
        let is_shorter = made.text.len() < text.len() && left.len() <= all.len();
        let is_call = |of: &Name| is_shorter && of.1.contains(CANT_BE_CALLED);
        let is_solved = !is_worse
            && counted(made.of.iter().cloned())
                .iter()
                .all(|(of, made)| is_copy(of) || is_call(of) || is_gone((of, made)));

        if is_solved && !matches!(after, Err(BuildError::Tool(_))) {
            let level = if result.is_ok() { "warning" } else { "error" };
            solved.extend(made.solved.iter().map(|(place, what)| format!("{path}:{place}: {level}{what}")));
            most = most.saturating_mul(2);
            (text, result) = (made.text, after);
        } else if count > 1 {
            most = count / 2;
        } else {
            refused.extend(made.of);
        }
    }

    (text, solved)
}

/// What `check` says of a `()` after something that isn't a function.
const CANT_BE_CALLED: &str = "can't be called";

/// The code and the message, with its notes: the same message can be about another part of the text.
type Name = (&'static str, String);

fn name(e: &CheckError) -> Name {
    (e.code, e.message.clone() + &e.notes.iter().map(|n| &*n.1).collect::<String>())
}

fn counted(names: impl Iterator<Item = Name>) -> HashMap<Name, usize> {
    let mut counts = HashMap::new();
    names.for_each(|name| *counts.entry(name).or_default() += 1);
    counts
}

/// Several fixes, made at once.
#[derive(Default)]
struct Made {
    text: String,
    of: Vec<Name>,
    /// Where each problem was when those before it were solved, and what it was.
    solved: Vec<(String, String)>,
}

/// Makes the first fixes that need no decision, as long as each one is after the one before it.
fn make(path: &str, source: &str, all: &[CheckError], sources: &Sources, refused: &HashSet<Name>, most: usize) -> Made {
    let mut made = Made::default();
    // How much of the source is in the new text, and how many lines come before that.
    let (mut done, mut lines) = (0, 0);

    for e in all {
        let Some(fix) = e.fix.as_ref().filter(|f| f.applies == Applies::Machine) else { continue };
        let name = name(e);

        if refused.contains(&name) {
            continue;
        }

        let Some(edits) = edits_in(path, sources, &fix.edits) else { continue };
        let (file, _, at) = sources.locate(&e.span);

        let (line, column) = if made.of.is_empty() {
            line_and_column(source, at.start)
        } else {
            let is_after = Path::new(file) == Path::new(path)
                && at.start >= done
                && edits.iter().all(|(span, _)| span.start > done);

            if made.of.len() == most || !is_after {
                break;
            }

            let before = &source[done..at.start];
            let line = made.text.rfind('\n').map_or(0, |i| i + 1);
            let column = match before.rfind('\n') {
                Some(i) => before[i + 1..].chars().count(),
                None => made.text[line..].chars().count() + before.chars().count(),
            };
            (lines + before.matches('\n').count() + 1, column + 1)
        };

        made.solved.push((format!("{line}:{column}"), format!("[{}]: {}", e.code, e.message)));
        made.of.push(name);
        let start = made.text.len();

        for (span, new) in edits {
            made.text += &source[done..span.start];
            made.text += new;
            done = span.end;
        }

        lines += made.text[start..].matches('\n').count();
    }

    made.text += &source[done..];
    made
}

/// The edits in the order of the text, or `None` if one is in another file.
fn edits_in<'e>(path: &str, sources: &Sources, edits: &'e [Edit]) -> Option<Vec<(Span, &'e str)>> {
    let mut found = Vec::new();

    for e in edits {
        let (file, _, at) = sources.locate(&e.span);
        found.extend((Path::new(file) == Path::new(path)).then_some((at, e.new.as_str())));
    }

    found.sort_by_key(|(at, _)| at.start);
    let is_apart = found.windows(2).all(|two| two[0].0.end <= two[1].0.start);
    (found.len() == edits.len() && !found.is_empty() && is_apart).then_some(found)
}

type Checked = Result<(Vec<CheckError>, Sources), BuildError>;

/// The errors, or the warnings if there are none.
fn problems(result: &Checked) -> Option<(&[CheckError], &Sources)> {
    match result {
        Ok((all, sources)) | Err(BuildError::Program(all, sources)) => Some((all, sources)),
        Err(BuildError::Tool(_) | BuildError::Elsewhere(_)) => None,
    }
}

fn errors(e: &BuildError) -> &[CheckError] {
    match e {
        BuildError::Program(errors, _) => errors,
        BuildError::Tool(_) | BuildError::Elsewhere(_) => &[],
    }
}

/// Is this file in a repository, and not as its last commit has it? Outside Git, nothing is known.
/// `git status` says it too, but can start a program that the repository names.
fn is_dirty(path: &str) -> bool {
    let Some(name) = Path::new(path).file_name().and_then(|name| name.to_str()) else { return false };
    let committed = git_beside(path).args(["cat-file", "blob", &format!("HEAD:./{name}")]).output();

    match committed {
        Ok(out) if out.status.success() => {
            // Git can write other line ends into the file than it keeps.
            let lines = |text: &[u8]| String::from_utf8_lossy(text).replace("\r\n", "\n");
            std::fs::read(path).is_ok_and(|now| lines(&now) != lines(&out.stdout))
        }
        Ok(_) => {
            // 0: it is ignored. 1: it isn't. Anything else: there is no repository.
            let ignored = git_beside(path).args(["check-ignore", "--quiet", "--", name]).output();
            ignored.is_ok_and(|out| out.status.code() == Some(1))
        }
        Err(_) => false,
    }
}

/// Has the repository of this file any commit?
fn has_commit(path: &str) -> bool {
    let git = git_beside(path).args(["rev-parse", "--verify", "--quiet", "HEAD"]).output();
    git.is_ok_and(|out| out.status.success())
}

fn git_beside(path: &str) -> Command {
    let folder = Path::new(path).parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut git = git_here();
    git.arg("-C").arg(folder);
    git
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 300 warnings, and the fix for the last one doesn't solve it.
    #[test]
    fn many_fixes_need_few_checks() {
        let lines: String = (0..299).map(|i| format!("  print &name // {i}\n")).collect();
        let source = format!("let main () =\n  let name = \"ann\"\n{lines}  let mut last = 1i64\n  print last\n");
        let mut checks = 0;
        let (fixed, solved) = fix("main.nz", &source, |text| {
            checks += 1;
            check("main.nz", if text.contains("mut last") { text } else { &source })
        });
        assert_eq!(fixed, source.replace("print &name", "print name"));
        assert_eq!(solved.len(), 299);
        assert!(solved[41].starts_with("main.nz:44:9: warning[needless-borrow]: "), "{}", solved[41]);
        assert!((10..40).contains(&checks), "{checks}");
    }

    #[test]
    fn a_place_is_the_one_after_the_fixes_before_it() {
        let source = "\
let all (a: &String) (b: &String) (c: bool) (d: &String) = print \"#{a}#{b}#{c}#{d}\"

let main () =
  let name = \"é\"
  let is_new = true
  all &name &name (is_new == true) &name
  all &name \"é\" is_new &name
";
        let (fixed, solved) = fix("main.nz", source, |text| check("main.nz", text));
        // One at a time, as it was before.
        let mut text = source.to_string();
        let mut one_by_one = Vec::new();

        while let Ok((all, sources)) = check("main.nz", &text) {
            let made = make("main.nz", &text, &all, &sources, &HashSet::new(), 1);
            let Some((place, what)) = made.solved.into_iter().next() else { break };
            one_by_one.push(format!("main.nz:{place}: warning{what}"));
            text = made.text;
        }

        assert_eq!((&fixed, solved.len()), (&text, 6));
        assert_eq!(solved, one_by_one);
    }
}
