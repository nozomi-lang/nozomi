//! How errors look as text: with the lines they are about.

use crate::check::CheckError;
use crate::eval::RtError;
use crate::fix::{Applies, Fix};
use crate::link::Sources;
use std::ops::Range;

/// Turn a byte offset into a 1-based line and 1-based column (by characters,
/// not bytes).
pub fn line_and_column(source: &str, offset: usize) -> (usize, usize) {
    let mut line = 1;
    let mut column = 1;

    for (i, ch) in source.char_indices() {
        if i >= offset {
            break;
        }

        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }

    (line, column)
}

/// As `diagnostic`, for a place in any file of a program.
fn drawn_at(sources: &Sources, span: &Range<usize>, message: &str) -> String {
    let (path, source, span) = sources.locate(span);
    diagnostic(path, source, span, message)
}

/// `error: message`, then the line with the span underlined.
pub fn diagnostic(path: &str, source: &str, span: Range<usize>, message: &str) -> String {
    let (line, column) = line_and_column(source, span.start);
    let text = source.lines().nth(line - 1).unwrap_or("");
    let width = source.get(span.start..span.end).and_then(|s| s.lines().next()).map_or(1, |s| s.chars().count().max(1));
    let gutter = line.to_string().len();
    let marks = " ".repeat(column - 1) + &"^".repeat(width);
    let edge = " ".repeat(gutter);
    format!("error: {message}\n{edge}--> {path}:{line}:{column}\n{edge} |\n{line} | {text}\n{edge} | {marks}\n")
}

/// What stopped a program in the interpreter, and the calls that led there.
pub fn stopped_at(sources: &Sources, e: &RtError) -> String {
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

/// A type error or a warning: `error[code]`, the line with
/// its label, notes that point at other lines, a help line, and the
/// `nozomi explain` pointer.
pub fn message(sources: &Sources, e: &CheckError, level: &str) -> String {
    let (text, gutter) = draw(sources, e, level);
    // There is no file to fix for `nozomi eval`.
    let is_file = sources.locate(&e.span).0 != crate::link::EVAL;
    let machine = is_file && e.fix.as_ref().is_some_and(|f| f.applies == Applies::Machine);
    let apply = if machine { "`nozomi fix` to apply this, or " } else { "" };
    format!("{text}{:gutter$} = run {apply}`nozomi explain {}` to learn more\n", "", e.code)
}

/// The same without the pointer.
pub fn drawn(sources: &Sources, e: &CheckError, level: &str) -> String {
    draw(sources, e, level).0
}

/// The problem in the user's own code, and how wide the line numbers are.
fn draw(sources: &Sources, e: &CheckError, level: &str) -> (String, usize) {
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
