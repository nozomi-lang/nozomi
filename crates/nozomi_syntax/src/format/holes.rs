//! `"#{f(x)}"` is `"#{f x}"`: the code in a text has the same form as elsewhere.

use super::calls_with_parens::{call_parens_with, Known};
use super::view::View;
use super::*;
use crate::lexer::hole_end;
use crate::parser::split_spec;

pub(super) fn holes(source: &str) -> String {
    let view = View::new(source);
    let mut known = None;
    let mut edits = Vec::new();

    for token in view.all(NodeKind::Token) {
        let range = view.node(token).range.clone();
        let is_text = source[range.clone()].starts_with('"') && source[range.clone()].contains("#{");

        if !is_text || view.parent(token).is_some_and(|p| view.is(p, NodeKind::Attribute)) {
            continue;
        }

        for hole in holes_of(source, range) {
            let (code, _) = split_spec(&source[hole.clone()]);

            if let Some(new) = formatted(code, || known.get_or_insert_with(|| Known::of(source))) {
                edits.push((hole.start, hole.start + code.len(), new));
            }
        }
    }

    apply_edits(source, edits)
}

/// The holes in the text at `text`, without their `#{` and `}`.
fn holes_of(source: &str, text: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
    let bytes = &source.as_bytes()[..text.end - 1];
    let mut holes = Vec::new();
    let mut at = text.start + 1;

    while at < bytes.len() {
        if bytes[at] == b'\\' {
            at += 2;
        } else if bytes[at..].starts_with(b"#{") {
            let end = hole_end(bytes, at + 2);

            if end < bytes.len() {
                holes.push(at + 2..end);
            }

            at = end + 1;
        } else {
            at += 1;
        }
    }

    holes
}

/// The code of a hole in its one form, if it has another one now.
fn formatted<'a>(code: &str, known: impl FnOnce() -> &'a mut Known) -> Option<String> {
    let is_simple = code.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'));

    if is_simple || code.contains('\n') {
        return None;
    }

    let before = "let hole = ";
    let alone = format!("{before}{}\n", code.trim());

    if !crate::parse(&alone).errors.is_empty() {
        return None;
    }

    let new = format(&call_parens_with(&alone, known()));
    let new = new.strip_prefix(before)?.strip_suffix('\n')?;
    let is_one_hole = !new.contains(['\n']) && split_spec(new).1.is_none() && hole_end(new.as_bytes(), 0) == new.len();
    (is_one_hole && new != code).then(|| new.to_string())
}
