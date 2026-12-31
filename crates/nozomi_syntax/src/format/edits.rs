//! What the passes share.

use super::*;
use std::ops::Range;

/// Apply `(start, end, replacement)` edits left to right; an edit that
/// starts before the previous replacement ended is skipped so the pass
/// never panics. Two words that had something between them, as in `fail(why)`,
/// keep a space.
pub(super) fn apply_edits(source: &str, mut edits: Vec<(usize, usize, impl AsRef<str>)>) -> String {
    if edits.is_empty() {
        return source.to_string();
    }

    // Sort by the range only: the replacement type need not be Ord.
    edits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut out = String::with_capacity(source.len() + 16);
    let mut cursor = 0;
    let rust = rust_attributes(source);

    for (start, end, replacement) in edits {
        if start < cursor || rust.iter().any(|a| a.start <= start && end <= a.end) {
            continue;
        }

        push_apart(&mut out, &source[cursor..start], joined(source, cursor));
        push_apart(&mut out, replacement.as_ref(), joined(source, start));
        cursor = end;
    }

    push_apart(&mut out, &source[cursor..], joined(source, cursor));
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Is this in the middle of a word?
fn joined(source: &str, at: usize) -> bool {
    source[..at].ends_with(is_word) && source[at..].starts_with(is_word)
}

fn push_apart(out: &mut String, text: &str, is_joined: bool) {
    if !is_joined && out.ends_with(is_word) && text.starts_with(is_word) {
        out.push(' ');
    }

    out.push_str(text);
}

/// Attributes such as `#[arg(value_parser = path::parse)]`. What is in them is Rust,
/// so it stays as it is.
fn rust_attributes(source: &str) -> Vec<Range<usize>> {
    let mut all = Vec::new();

    if !source.contains("#[") {
        return all;
    }

    let tokens = lex(source).tokens;
    let text = |t: &Token| &source[t.range.clone()];
    let mut left = tokens.iter().peekable();

    while let Some(hash) = left.next() {
        if text(hash) != "#" || !left.peek().is_some_and(|t| text(t) == "[") {
            continue;
        }

        let mut depth = 0;

        for token in left.by_ref() {
            match text(token) {
                "[" => depth += 1,
                "]" => depth -= 1,
                _ => {}
            }

            if depth == 0 {
                all.push(hash.range.start..token.range.end);
                break;
            }
        }
    }

    all
}

/// The parent node id of `node` (a fresh walk; both removal passes use it).
pub(super) fn parent_of_node(tree: &crate::tree::Tree, node: u32) -> u32 {
    let mut stack: Vec<(u32, u32)> = vec![(tree.root, u32::MAX)];

    while let Some((id, parent)) = stack.pop() {
        if id == node && parent != u32::MAX {
            return parent;
        }

        for &c in tree.child_ids(id) {
            stack.push((c, id));
        }
    }

    u32::MAX
}

/// Keep one edit per (start, end) range.
pub(super) fn dedupe_by_range<T>(mut edits: Vec<(usize, usize, T)>) -> Vec<(usize, usize, T)> {
    edits.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    edits
}
