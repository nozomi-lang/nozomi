//! `assert (a == b)` is `assert a == b`.

use super::view::View;
use super::*;

pub(super) fn assert_parens(source: &str) -> String {
    let view = View::new(source);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    for arg in view.all(NodeKind::Arg).filter(|&a| view.is_asserted(a)) {
        let Some((start, end)) = view.span(arg) else { continue };
        let gap = if source[..start].ends_with("assert") { " " } else { "" };

        match redundant(&view, source, arg) {
            Some(inner) => edits.push((start, end, format!("{gap}{inner}"))),
            None if !gap.is_empty() => edits.push((start, start, gap.into())),
            None => {}
        }
    }

    apply_edits(source, edits)
}

/// What is inside the parentheses around all of `arg`, if it means the same
/// without them. Those that let it span lines stay.
fn redundant<'a>(view: &View, source: &'a str, arg: u32) -> Option<&'a str> {
    let [path] = view.kids(arg)[..] else { return None };
    let [parens] = view.kids(path)[..] else { return None };

    if !view.is(parens, NodeKind::Parens) || has_hole(view, parens) {
        return None;
    }

    let (start, end) = view.span(parens)?;
    let inner = source[start..end].strip_prefix('(')?.strip_suffix(')')?.trim();
    // What follows on the line could become part of what is inside.
    let rest = source[end..].lines().next().unwrap_or("").trim_start();
    let is_last = rest.is_empty() || rest.starts_with("//") || rest.starts_with([')', ']', '}', ',']);
    (is_last && !inner.contains('\n') && reads_alone(inner)).then_some(inner)
}

/// A `_` that the parentheses make a function of.
fn has_hole(view: &View, id: u32) -> bool {
    view.kids(id).into_iter().any(|c| {
        let is_group = matches!(view.node(c).kind, NodeKind::Parens | NodeKind::Tuple);
        view.token(c) == "_" || !is_group && has_hole(view, c)
    })
}

/// Is all of `inner` what `assert inner` asserts?
fn reads_alone(inner: &str) -> bool {
    let view = View::new(&format!("assert {inner}"));
    let is_whole = view.all(NodeKind::Arg).any(|a| view.is_asserted(a) && view.text(a) == inner);
    is_whole && view.errors() == 0
}
