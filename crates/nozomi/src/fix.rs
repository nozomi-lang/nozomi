//! `nozomi fix`: makes the edits that need no decision, one at a time, and
//! takes back one that doesn't solve its problem: errors first, then warnings.
//! Then it formats the file. With the main file of a program, that goes for its
//! modules too.

use crate::report::build_failed;
use nozomi_compiler::build::{check, BuildError};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::fix::Applies;
use nozomi_compiler::link::Sources;
use nozomi_compiler::lint::PEDANTIC;
use nozomi_compiler::program::{main_file, same_file};
use nozomi_compiler::report::line_and_column;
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

    if paths.is_empty() {
        match crate::project::main_file("fix") {
            Ok(path) => paths.push(path),
            Err(failure) => return failure,
        }
    }

    let [path] = paths.as_slice() else {
        eprintln!("usage: nozomi fix [file.nz] [--allow-dirty]");
        return ExitCode::FAILURE;
    };

    let source = match std::fs::read_to_string(path) {
        Ok(source) => source,
        Err(err) => {
            eprintln!("{path}: {err}");
            return ExitCode::FAILURE;
        }
    };

    let mut files = vec![path.to_string()];
    files.extend(modules(path, &source));

    if !is_dirty_fine {
        if let Some(path) = files.iter().find(|f| is_dirty(f)) {
            eprintln!("error: `{path}` has changes that aren't committed: commit them, or add `--allow-dirty`");
            return ExitCode::FAILURE;
        }
    }

    // An error in one file can hide those in another.
    for _ in 0..=files.len() {
        let mut count = 0;

        for file in &files {
            match fix_file(file, *file == *path) {
                Ok(solved) => count += solved,
                Err(err) => {
                    eprintln!("{file}: {err}");
                    return ExitCode::FAILURE;
                }
            }
        }

        if count == 0 {
            break;
        }
    }

    let text = std::fs::read_to_string(path).unwrap_or(source);

    match check(path, &text) {
        Ok((warnings, sources)) => {
            let shown: Vec<_> = warnings.into_iter().filter(|w| !PEDANTIC.contains(&w.code)).collect();
            crate::report::warnings(&sources, &shown);
            ExitCode::SUCCESS
        }
        Err(e) => build_failed(e),
    }
}

/// The files of the modules, if this is the main file of a program.
fn modules(path: &str, source: &str) -> Vec<String> {
    let result = check(path, source);
    let Some((_, sources)) = problems(&result) else { return Vec::new() };
    let is_module = |file: &str| {
        file.ends_with(".nz") && main_file(Path::new(file)).is_some_and(|main| same_file(&main.to_string_lossy(), path))
    };
    sources.files().map(|f| f.0.to_string()).filter(|file| is_module(file)).collect()
}

/// Writes the fixes in one file, and says how many problems they solve. A
/// module without one stays as it is.
fn fix_file(path: &str, is_main: bool) -> std::io::Result<usize> {
    let source = std::fs::read_to_string(path)?;
    let (fixed, solved) = fix(path, &source);

    for line in &solved {
        println!("fixed {line}");
    }

    if solved.is_empty() && !is_main {
        return Ok(0);
    }

    let formatted = nozomi_syntax::format::format(&fixed);
    let result = check(path, &formatted);
    let is_broken = matches!(&result, Err(e) if errors(e).iter().any(|e| e.code == "syntax"));
    let text = if is_broken { &fixed } else { &formatted };

    if *text != source {
        std::fs::write(path, text)?;
    }

    Ok(solved.len())
}

/// The text with the fixes made, and a line about each problem they solve.
fn fix(path: &str, source: &str) -> (String, Vec<String>) {
    let (mut text, mut solved) = (source.to_string(), Vec::new());
    let mut refused: Vec<(&'static str, String)> = Vec::new();
    let mut result = check(path, &text);

    while let Some((all, sources)) = problems(&result) {
        // The same message can be about another part of the text.
        let name = |e: &CheckError| (e.code, e.message.clone() + &e.notes.iter().map(|n| &*n.1).collect::<String>());
        let next = all.iter().find_map(|e| {
            let edits = e.fix.as_ref().filter(|f| f.applies == Applies::Machine && !refused.contains(&name(e)))?;
            Some((e, edited(path, &text, sources, &edits.edits)?))
        });
        let Some((e, new)) = next else { break };
        let count = |all: &[CheckError]| all.iter().filter(|o| name(o) == name(e)).count();
        let after = check(path, &new);
        let left = problems(&after).map(|p| p.0).unwrap_or_default();
        let unread = |all: &[CheckError]| all.iter().filter(|e| e.code == "syntax").count();
        let is_worse = after.is_err() && (result.is_ok() || unread(left) > unread(all));
        let is_solved = count(left) < count(all) && !is_worse;

        if !is_solved || matches!(after, Err(BuildError::Tool(_))) {
            refused.push(name(e));
            continue;
        }

        let (_, _, at) = sources.locate(&e.span);
        let (line, column) = line_and_column(&text, at.start);
        let level = if result.is_ok() { "warning" } else { "error" };
        solved.push(format!("{path}:{line}:{column}: {level}[{}]: {}", e.code, e.message));
        (text, result) = (new, after);
    }

    (text, solved)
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

/// `None` if an edit is in another file.
fn edited(path: &str, text: &str, sources: &Sources, edits: &[nozomi_compiler::fix::Edit]) -> Option<String> {
    let mut text = text.to_string();

    for e in edits.iter().rev() {
        let (file, _, at) = sources.locate(&e.span);

        if Path::new(file) != Path::new(path) {
            return None;
        }

        text.replace_range(at, &e.new);
    }

    Some(text)
}

/// Does Git know of changes in this file? Outside Git, nothing is known.
fn is_dirty(path: &str) -> bool {
    let path = Path::new(path);
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let Some(name) = path.file_name() else { return false };
    let git = Command::new("git").arg("-C").arg(folder).args(["status", "--porcelain", "--"]).arg(name).output();
    git.is_ok_and(|out| out.status.success() && !out.stdout.is_empty())
}
