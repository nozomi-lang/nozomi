//! Our call in the place of one of another language: `a.contains b` for `strings.Contains(a, b)`.

use super::{has_parentheses, is_argument, Applies, Edit, Fix, Places};
use crate::ast::Span;
use crate::check::CheckError;
use nozomi_syntax::lexer::lex;

/// Before our call, and alone at each value that is given.
const OURS: &str = "(f)";

impl Fix {
    /// `ours` for all of `call`, with the first of the `values` for its `a`, and so on.
    pub fn ours(call: &Span, values: &[Span], ours: &str) -> Fix {
        let edit = |span: &Span, new: String| Edit { span: span.clone(), new, from: None, after: None };
        let values = values.iter().map(|value| edit(value, OURS.into()));
        let edits = [edit(call, format!("{OURS}{ours}"))].into_iter().chain(values).collect();
        Fix { applies: Applies::Machine, edits }
    }
}

pub(super) fn write(errors: &mut [CheckError], text: &str, places: &mut Places) {
    for fix in errors.iter_mut().filter_map(|e| e.fix.as_mut()) {
        let Some(ours) = fix.edits.first().and_then(|e| e.new.strip_prefix(OURS)) else { continue };
        let call = fix.edits[0].span.clone();
        let values: Vec<&str> = fix.edits[1..].iter().map(|e| &text[e.span.clone()]).collect();
        let new = with_values(ours, &values);
        let before = &text[..call.start];
        let is_in_brackets = before.ends_with('(') && text[call.end..].starts_with(')');

        // `print f(x)` has one value, and `print x.f y` two. A `|>` takes all that is beside it.
        let is_alone = is_in_brackets || !places.is_inside(call.start, call.end);
        let ends = text[call.end..].lines().next().is_none_or(|rest| rest.trim_matches([' ', ';', ')']).is_empty());
        let is_one = is_argument(&new) || new.starts_with('"') || is_alone && (ends || !new.contains("|>"));
        let new = if is_one { new } else { format!("({new})") };

        let is_wrapped = has_parentheses(&text[call.clone()]);
        fix.edits = vec![Edit { span: call.clone(), new, from: None, after: None }];

        if !is_wrapped {
            without_the_same(&mut fix.edits[0], &text[call]);
        }
    }
}

/// Puts the values in: in brackets where one is only a part of the call.
fn with_values(ours: &str, values: &[&str]) -> String {
    let mut new = String::new();
    let is_letter = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');

    for (at, c) in ours.char_indices() {
        let (before, after) = (ours[..at].chars().next_back(), &ours[at + 1..]);
        let value = "abc".find(c).filter(|_| !is_letter(before) && !is_letter(after.chars().next()));
        let Some(value) = value.and_then(|i| values.get(i)) else {
            new.push(c);
            continue;
        };

        let inside = if has_parentheses(value) { value[1..value.len() - 1].trim() } else { value };
        let is_receiver = after.starts_with('.') || after.starts_with('[');
        let inside = if is_receiver { inside.trim_start_matches('&') } else { inside };
        // In `#{a}`, in `[b]`, and behind a `=`.
        let is_free = before == Some('{') || before == Some('[') || ours[..at].ends_with("= ");
        let is_one = is_free || is_argument(inside) || lex(inside).tokens.len() == 1;
        new += &if is_one { inside.into() } else { format!("({inside})") };
    }

    new
}

/// Leaves out the words that are in both at the start and at the end, so that this edit and one in
/// a value can be made together.
fn without_the_same(edit: &mut Edit, old: &str) {
    let is_end = |text: &str, at: usize| {
        text.is_char_boundary(at) && (at == 0 || at == text.len() || text[at..].starts_with([' ', '.']))
    };
    let same = old.bytes().zip(edit.new.bytes()).take_while(|(a, b)| a == b).count();
    let same = (0..=same).rev().find(|&at| is_end(old, at) && is_end(&edit.new, at)).unwrap_or(0);
    let (old, new) = (&old[same..], &edit.new[same..]);
    let last = old.bytes().rev().zip(new.bytes().rev()).take_while(|(a, b)| a == b).count();
    let last = (0..=last).rev().find(|n| is_end(old, old.len() - n) && is_end(new, new.len() - n)).unwrap_or(0);

    edit.span = edit.span.start + same..edit.span.end - last;
    edit.new = new[..new.len() - last].to_string();
}
