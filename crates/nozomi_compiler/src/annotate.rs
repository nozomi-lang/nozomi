//! `nozomi types`: a program with every type written out.

use crate::check::open_types::{Open, Place};
use crate::fix::{has_parentheses, is_argument};
use crate::link::Sources;
use crate::program::same_file;
use nozomi_syntax::lexer::{lex, Punct, TokenKind};
use std::ops::Range;

/// The text of the file at `path`, with the types that it leaves open.
pub fn annotate(path: &str, source: &str, sources: &Sources, open: &[(Open, String)]) -> String {
    let mut edits: Vec<Edit> = Vec::new();
    let mut ends: Vec<Edit> = Vec::new();

    for (o, ty) in open {
        let (file, _, at) = sources.locate(&o.span);

        if !same_file(file, path) {
            continue;
        }

        let file_start = o.span.start - at.start;
        let before = |value: usize| header_end(source, at.start, value - file_start);
        edits.extend(match o.place {
            Place::Name => name(source, at, ty),
            Place::Parameter => parameter(source, at, ty),
            Place::Label => label(source, at, ty),
            Place::Generics => generics(source, at, &ty, &o.generics),
            Place::Constant(value) => before(value).map(|end| (end..end, format!(": {ty}"))),
            Place::Result(body) => before(body).map(|end| (end..end, format!(" : {ty}"))),
            Place::Behind(steps) => {
                let (at, mut open, mut close) = behind(source, at, steps);

                if open.starts_with('&') {
                    open.insert(0, '(');
                    close.push(')');
                }

                ends.push((at.end..at.end, close));
                Some((at.start..at.start, open))
            }
        });
    }

    edits.extend(ends);
    edits.sort_by_key(|(at, _)| (at.start, at.end));
    let (mut all, mut done) = (String::new(), 0);

    for (at, new) in edits {
        all.push_str(&source[done..at.start]);
        all.push_str(&new);
        done = at.end;
    }

    all.push_str(&source[done..]);
    nozomi_syntax::format::format(&all)
}

/// What a program would write around an argument to look inside a pointer of Rust, and where:
/// `&*x`, `&*(*x)` for two of them, and `&mut *x` for a `&mut x`.
pub fn behind(source: &str, at: Range<usize>, steps: usize) -> (Range<usize>, String, String) {
    let stars = format!("{}*", "*(".repeat(steps - 1));
    let close = ")".repeat(steps - 1);
    let is_whole = has_parentheses(&source[at.clone()]);
    let inside = if is_whole { at.start + 1..at.end - 1 } else { at.clone() };
    let after = |sign: &&str| source[inside.clone()].strip_prefix(*sign).is_some_and(is_argument);

    match ["&mut ", "&"].into_iter().find(after) {
        Some(sign) => (inside.start + sign.len()..inside.end, stars, close),
        None if is_argument(&source[at.clone()]) => (at, format!("&{stars}"), close),
        None => (at, format!("&{stars}("), format!("){close}")),
    }
}

/// A part of the text, and what to write there.
pub type Edit = (Range<usize>, String);

fn has_type(source: &str, name_end: usize) -> bool {
    source[name_end..].trim_start().starts_with(':')
}

/// `let name` becomes `let name: T`, and `let (.One a | .Two a)` gets it behind the parentheses.
pub fn name(source: &str, at: Range<usize>, ty: &str) -> Option<Edit> {
    let after = source[at.end..].trim_start_matches(|c: char| c == ')' || c.is_whitespace());
    let inside = source[at.end..source.len() - after.len()].trim_end();
    let end = at.end + inside.len();
    (!has_type(source, end)).then(|| (end..end, format!(": {ty}")))
}

/// `name` or `&name` becomes `(name: T)`.
pub fn parameter(source: &str, at: Range<usize>, ty: &str) -> Option<Edit> {
    let before = before_borrow(&source[..at.start]);

    if !without_spaces(before).ends_with('(') {
        return Some((before.len()..at.end, format!("({}: {ty})", &source[at])));
    }

    // In `let add n : u32 =` it is the type of the result.
    (!has_type(source, at.end)).then(|| (at.end..at.end, format!(": {ty}")))
}

/// Leaves out the `&` or `&mut` at the end.
fn before_borrow(text: &str) -> &str {
    let end = text.trim_end();
    let end = end.strip_suffix("mut").map_or(end, str::trim_end);
    end.strip_suffix('&').unwrap_or(text)
}

/// Leaves out the spaces and `/* … */` at the end.
fn without_spaces(text: &str) -> &str {
    let text = text.trim_end();

    match text.strip_suffix("*/").and_then(|comment| comment.rfind("/*")) {
        Some(start) => without_spaces(&text[..start]),
        None => text,
    }
}

/// `~name` and `~(name = 1)` become `~(name: T)` and `~(name: T = 1)`.
pub fn label(source: &str, at: Range<usize>, ty: &str) -> Option<Edit> {
    let written = &source[at.clone()];
    let name = written.trim_start_matches(|c: char| c == '(' || c == '~' || c.is_whitespace());
    let start = at.end - name.len();
    let end = start + name.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(name.len());

    if start == end || written.contains('(') && has_type(source, end) {
        None
    } else if written.contains('(') {
        Some((end..end, format!(": {ty}")))
    } else {
        Some((start..end, format!("({}: {ty})", &source[start..end])))
    }
}

/// `name` becomes `name<A>`. The interface may have the bounds: `<T: Ord>`.
pub fn generics(source: &str, at: Range<usize>, new: &str, known: &str) -> Option<Edit> {
    let tokens = lex(&source[at.clone()]).tokens;
    let end = at.start + tokens.iter().find(|t| t.kind == TokenKind::Ident)?.range.end;
    let is_written = source[end..].starts_with('<');
    let all: Vec<&str> = [known, new].into_iter().filter(|t| !t.is_empty()).collect();

    match (is_written, new.is_empty(), all.is_empty()) {
        (true, false, _) => Some((end + 1..end + 1, format!("{new}, "))),
        (false, _, false) => Some((end..end, format!("<{}>", all.join(", ")))),
        _ => None,
    }
}

/// Where the type goes in `let name … = value`, if it has none.
pub fn header_end(source: &str, start: usize, value: usize) -> Option<usize> {
    let tokens = lex(&source[start..value]).tokens;
    let equals = tokens.iter().rposition(|t| t.kind == TokenKind::Punct(Punct::Assign))?;
    let mut depth = 0;

    for t in &tokens[..equals] {
        match t.kind {
            TokenKind::Punct(Punct::LParen | Punct::Lt) => depth += 1,
            TokenKind::Punct(Punct::RParen | Punct::Gt) => depth -= 1,
            TokenKind::Punct(Punct::Colon) if depth == 0 => return None,
            _ => {}
        }
    }

    Some(start + tokens.get(equals.checked_sub(1)?)?.range.end)
}
