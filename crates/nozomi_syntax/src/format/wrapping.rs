//! `a.wrapping_add b` is `a +% b`. That is only so for integers, which the
//! formatter can't know, so the checker asks for this as a fix.

use std::ops::Range;

use super::view::View;
use super::*;

/// The call of `wrapping_add`, `wrapping_sub` or `wrapping_mul` whose name ends
/// at `name_end`, written with its operator: what to replace, and with what.
/// A call in a hole of a string isn't found.
pub fn wrapping_operator(source: &str, name_end: usize) -> Option<(Range<usize>, String)> {
    let view = View::new(source);
    let (member, operator) = view.all(NodeKind::Member).find_map(|member| {
        let kids = view.kids(member);
        let (&dot, &name) = (kids.first()?, kids.get(1)?);

        let operator = match view.token(name) {
            "wrapping_add" => "+%",
            "wrapping_sub" => "-%",
            "wrapping_mul" => "*%",
            _ => return None,
        };

        (view.token(dot) == "." && view.node(name).range.end == name_end).then_some((member, operator))
    })?;
    let path = view.parent(member).filter(|&p| view.is(p, NodeKind::Path))?;
    let receiver_end = view.node(view.kids(member)[0]).range.start;
    let start = view.span(path)?.0;

    if start >= receiver_end {
        return None;
    }

    // `a.wrapping_add(b)` or `a.wrapping_add b`.
    let in_parens = view.kids(member).into_iter().find(|&c| view.is(c, NodeKind::Arg));

    let (argument, end) = match in_parens {
        Some(arg) => {
            let kids = view.kids(arg);
            let [_, inner, close] = kids[..] else { return None };
            (inner, view.node(close).range.end)
        }
        None => {
            let after: Vec<u32> = view.after(path).into_iter().take_while(|&c| view.is(c, NodeKind::Arg)).collect();
            let [arg] = after[..] else { return None };
            (arg, view.span(arg)?.1)
        }
    };

    let (from, to) = view.span(argument)?;
    let is_comment = |t: &str| t.contains("//") || t.contains("/*");

    if is_comment(&source[receiver_end..from]) || (to < end && is_comment(&source[to..end])) {
        return None;
    }

    let mut argument_text = source[from..to].to_string();
    let parts = view.kids(argument);

    if in_parens.is_some() && !(parts.len() == 1 && view.is(parts[0], NodeKind::Path)) {
        argument_text = format!("({argument_text})");
    }

    let receiver = source[start..receiver_end].trim_end();
    let mut new = format!("{receiver} {operator} {argument_text}");

    if !stands_alone(source, start, end) {
        new = format!("({new})");
    }

    Some((start..end, new))
}

/// Is nothing around this part of the line that would take one side of an
/// operator? Parentheses that aren't needed do no harm.
fn stands_alone(source: &str, start: usize, end: usize) -> bool {
    let line = source[..start].rfind('\n').map_or(0, |i| i + 1);
    let before = source[line..start].trim_end();

    let is_start = if before.is_empty() {
        !source[..line].trim_end().ends_with(['+', '-', '*', '/', '%', '<', '&', '|', '^'])
    } else {
        let is_compared = ["==", "!=", "<=", ">="].iter().any(|op| before.ends_with(op));
        before.ends_with(['(', '[', ',', '{']) || before.ends_with("->") || (before.ends_with('=') && !is_compared)
    };

    let after = source[end..].split('\n').next().unwrap_or("").trim_start();
    let is_end = after.is_empty() || after.starts_with([')', ']', ',', '}']) || after.starts_with("//");
    is_start && is_end
}
