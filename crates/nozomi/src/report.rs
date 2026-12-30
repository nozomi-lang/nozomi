//! How errors are shown: with the lines they are about, or as JSON.

use crate::{explain, paint};
use nozomi_compiler::build::BuildError;
use nozomi_compiler::check::CheckError;
use nozomi_compiler::link::Sources;
use nozomi_compiler::report::{diagnostic, drawn, message};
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

pub fn print_diagnostic(path: &str, source: &str, span: Range<usize>, message: &str) {
    show(&diagnostic(path, source, span, message));
}

pub fn build_failed(e: BuildError) -> ExitCode {
    match e {
        BuildError::Tool(m) | BuildError::Elsewhere(m) => eprintln!("error: {m}"),
        BuildError::Program(errors, sources) => {
            problems(&sources, &errors, "error");
            count(errors.len());
        }
    }

    ExitCode::FAILURE
}

pub fn count(n: usize) {
    eprintln!("{n} error{}", if n == 1 { "" } else { "s" });
}

pub fn warnings(sources: &Sources, all: &[CheckError]) {
    problems(sources, all, "warning");

    if !all.is_empty() {
        eprintln!("{} warning{}", all.len(), if all.len() == 1 { "" } else { "s" });
    }
}

pub fn problems(sources: &Sources, all: &[CheckError], level: &str) {
    all.iter().for_each(|e| show(&message(sources, e, level)));

    if let Some(last) = all.last() {
        explain::remember(last.code, &drawn(sources, last, level));
    }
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
    let (path, _, at) = sources.locate(span);
    let ((line, column), (end_line, end_column)) =
        (sources.position(span.start), sources.position(span.start + at.len()));
    let (start, end) = (at.start, at.end);
    format!(
        "\"file\":{},\"line\":{line},\"column\":{column},\"end_line\":{end_line},\"end_column\":{end_column},\"start\":{start},\"end\":{end}",
        quoted(path)
    )
}

pub fn quoted(text: &str) -> String {
    nozomi_compiler::json::quoted(text)
}
