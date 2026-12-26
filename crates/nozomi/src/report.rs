//! How errors are shown: with the lines they are about, or as JSON.

use crate::{explain, line_and_column, paint};
use nozomi_compiler::build::BuildError;
use nozomi_compiler::check::CheckError;
use nozomi_compiler::fix::{Applies, Fix};
use nozomi_compiler::link::Sources;
use std::ops::Range;
use std::process::ExitCode;

/// Prints an error, in colours if a person reads it.
pub fn show(text: &str) {
    if paint::wanted() {
        eprint!("{}", paint::problem(text));
    } else {
        eprint!("{text}");
    }
}

/// `error: message`, then the line with the span underlined.
pub fn print_diagnostic(path: &str, source: &str, span: Range<usize>, message: &str) {
    show(&diagnostic(path, source, span, message));
}

/// The same for a place in any file of a program.
fn drawn_at(sources: &Sources, span: &Range<usize>, message: &str) -> String {
    let (path, source, span) = sources.locate(span);
    diagnostic(path, source, span, message)
}

fn diagnostic(path: &str, source: &str, span: Range<usize>, message: &str) -> String {
    let (line, column) = line_and_column(source, span.start);
    let text = source.lines().nth(line - 1).unwrap_or("");
    let width = source.get(span.start..span.end).and_then(|s| s.lines().next()).map_or(1, |s| s.chars().count().max(1));
    let gutter = line.to_string().len();
    let marks = " ".repeat(column - 1) + &"^".repeat(width);
    let edge = " ".repeat(gutter);
    format!("error: {message}\n{edge}--> {path}:{line}:{column}\n{edge} |\n{line} | {text}\n{edge} | {marks}\n")
}

/// What stopped a program in the interpreter, and the calls that led there.
pub fn stopped_at(sources: &Sources, e: &nozomi_compiler::eval::RtError) -> String {
    let mut text = drawn_at(sources, &e.span, &e.msg);

    for (name, span, count) in &e.calls {
        let times = if *count > 1 { format!(", {count} times") } else { String::new() };
        text.push_str(&format!("  in `{name}`, called at {}{times}\n", sources.place(span)));
    }

    match e.more_calls {
        0 => {}
        1 => text.push_str("  and one more call\n"),
        n => text.push_str(&format!("  and {n} more calls\n")),
    }

    text
}

pub fn build_failed(e: BuildError) -> ExitCode {
    match e {
        BuildError::Tool(m) | BuildError::Elsewhere(m) => eprintln!("error: {m}"),
        BuildError::Program(errors, sources) => {
            for e in &errors {
                print_error(&sources, e);
            }

            count(errors.len());
        }
    }

    ExitCode::FAILURE
}

pub fn count(n: usize) {
    eprintln!("{n} error{}", if n == 1 { "" } else { "s" });
}

pub fn warnings(sources: &Sources, all: &[CheckError]) {
    all.iter().for_each(|w| print_problem(sources, w, "warning"));

    if !all.is_empty() {
        eprintln!("{} warning{}", all.len(), if all.len() == 1 { "" } else { "s" });
    }
}

/// A type error: `error[code]`, the line with
/// its label, notes that point at other lines, a help line, and the
/// `nozomi explain` pointer.
pub fn print_error(sources: &Sources, e: &CheckError) {
    print_problem(sources, e, "error");
}

pub fn drawn_error(sources: &Sources, e: &CheckError) -> String {
    drawn(sources, e, "error").0
}

fn print_problem(sources: &Sources, e: &CheckError, level: &str) {
    let (text, gutter) = drawn(sources, e, level);
    let machine = e.fix.as_ref().is_some_and(|f| f.applies == Applies::Machine);
    let apply = if machine { "`nozomi fix` to apply this, or " } else { "" };
    show(&format!("{text}{:gutter$} = run {apply}`nozomi explain {}` to learn more\n", "", e.code));
    explain::remember(e.code, &text);
}

/// The problem in the user's own code, and how wide the line numbers are.
fn drawn(sources: &Sources, e: &CheckError, level: &str) -> (String, usize) {
    let mut out = String::new();
    macro_rules! line { ($($part:tt)*) => { out.push_str(&(format!($($part)*) + "\n")) } }
    let (path, source, span) = sources.locate(&e.span);
    let mut e = CheckError { span, ..e.clone() };
    // A note about another file can't be drawn under this one's lines.
    let mut elsewhere = Vec::new();
    e.notes.retain_mut(|(s, note)| {
        let (other, _, at) = sources.locate(s);

        if other != path {
            elsewhere.push(format!("{}: {note}", sources.place(s)));
            return false;
        }

        *s = at;
        true
    });
    let (line, column) = line_and_column(source, e.span.start);
    let mut lines: Vec<usize> = vec![line];

    for (s, _) in &e.notes {
        lines.push(line_and_column(source, s.start).0);
    }

    let gutter = lines.iter().max().unwrap().to_string().len();
    line!("{level}[{}]: {}", e.code, e.message);
    line!("{:gutter$}--> {path}:{line}:{column}", "");
    line!("{:gutter$} |", "");
    let mut marks: Vec<(Range<usize>, char, String)> =
        e.notes.iter().map(|(s, m)| (s.clone(), '-', m.clone())).collect();
    marks.push((e.span.clone(), '^', e.label.clone().unwrap_or_default()));
    marks.sort_by_key(|m| m.0.start);
    let mut last_line = 0;

    for (span, ch, label) in &marks {
        let (l, c) = line_and_column(source, span.start);

        if last_line != 0 && l > last_line + 1 {
            line!("...");
        }

        if l != last_line {
            line!("{l:>gutter$} | {}", source.lines().nth(l - 1).unwrap_or(""));
        }

        last_line = l;
        let width = source[span.start.min(source.len())..span.end.min(source.len())]
            .lines()
            .next()
            .map(|s| s.chars().count())
            .unwrap_or(1)
            .max(1);
        let label = if label.is_empty() { String::new() } else { format!(" {label}") };
        line!("{:gutter$} | {}{}{label}", "", " ".repeat(c - 1), ch.to_string().repeat(width));
    }

    line!("{:gutter$} |", "");

    for n in &elsewhere {
        line!("{:gutter$} = note: {n}", "");
    }

    if let Some(h) = &e.help {
        line!("{:gutter$} = help: {h}", "");
    }

    if let Some((line, old, new)) = e.fix.as_ref().and_then(|f| changed_line(sources, f)) {
        line!("{:gutter$} |", "");
        line!("{line:>gutter$} - {old}");
        line!("{line:>gutter$} + {new}");
        line!("{:gutter$} |", "");
    }

    (out, gutter)
}

/// The line that a fix changes, before and after. Only a fix of one line has
/// one.
fn changed_line(sources: &Sources, fix: &Fix) -> Option<(usize, String, String)> {
    let first = fix.edits.first()?;
    let (path, source, at) = sources.locate(&first.span);
    let start = source[..at.start].rfind('\n').map_or(0, |i| i + 1);
    let end = source[at.start..].find('\n').map_or(source.len(), |i| at.start + i);
    let mut new = source[start..end].to_string();

    for e in fix.edits.iter().rev() {
        let (other, _, span) = sources.locate(&e.span);

        if other != path || span.start < start || span.end > end || e.new.contains('\n') {
            return None;
        }

        new.replace_range(span.start - start..span.end - start, &e.new);
    }

    Some((line_and_column(source, start).0, source[start..end].to_string(), new))
}

/// The error or warning as one line of JSON. Lines and columns count from 1, and `start`
/// and `end` are bytes in the file.
pub fn json(sources: &Sources, e: &CheckError, level: &str) -> String {
    let mut fields = vec![format!("\"code\":{}", quoted(e.code)), format!("\"message\":{}", quoted(&e.message))];
    fields.push(format!("\"level\":{}", quoted(level)));
    fields.push(place(sources, &e.span));
    fields.extend(e.label.as_ref().map(|l| format!("\"label\":{}", quoted(l))));
    let notes = e.notes.iter().map(|(span, n)| format!("{{\"message\":{},{}}}", quoted(n), place(sources, span)));
    fields.push(format!("\"notes\":[{}]", notes.collect::<Vec<_>>().join(",")));
    fields.extend(e.help.as_ref().map(|h| format!("\"help\":{}", quoted(h))));

    if let Some(fix) = &e.fix {
        let edits = fix.edits.iter().map(|e| format!("{{{},\"new\":{}}}", place(sources, &e.span), quoted(&e.new)));
        let edits = edits.collect::<Vec<_>>().join(",");
        fields.push(format!("\"fix\":{{\"applies\":{},\"edits\":[{edits}]}}", quoted(fix.applies.name())));
    }

    format!("{{{}}}", fields.join(","))
}

fn place(sources: &Sources, span: &Range<usize>) -> String {
    let (path, source, at) = sources.locate(span);
    let ((line, column), (end_line, end_column)) = (line_and_column(source, at.start), line_and_column(source, at.end));
    let (start, end) = (at.start, at.end);
    format!(
        "\"file\":{},\"line\":{line},\"column\":{column},\"end_line\":{end_line},\"end_column\":{end_column},\"start\":{start},\"end\":{end}",
        quoted(path)
    )
}

pub fn quoted(text: &str) -> String {
    nozomi_compiler::json::quoted(text)
}
