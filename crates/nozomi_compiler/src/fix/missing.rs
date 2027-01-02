//! The fields and functions that someone has yet to write.

use super::{Applies, CheckError, Edit, Fix};
use crate::ast::Span;
use nozomi_syntax::lexer::{lex, Punct, TokenKind};

/// Before the names of the fields, one in each line.
const FIELDS: &str = "({)";

/// Before the functions, one in each line.
const FUNCTIONS: &str = "(=)=";

/// In the place of the `..` of a pattern.
const REST: &str = "(..)";

/// Before a trait for the `deriving` of the type that is declared here.
const DERIVE: &str = "(deriving)";

/// Before a variant for the enum that is declared here.
const VARIANT: &str = "(|)";

/// Lets the type that is declared at `at` derive a trait.
pub fn add_derive(tr: &str, at: usize) -> Option<Fix> {
    Fix::insert(Applies::Maybe, at, format!("{DERIVE}{tr}"))
}

/// Adds a variant to the enum that is declared at `at`.
pub fn add_variant(variant: &str, at: usize) -> Option<Fix> {
    Fix::insert(Applies::Maybe, at, format!("{VARIANT}{variant}"))
}

/// Adds `..` to the pattern at `whole`, which ends with a `}`.
pub fn add_rest(whole: &Span) -> Option<Fix> {
    Fix::replace(Applies::Machine, whole.clone(), REST)
}

/// Above the first line of a type.
const MOST_ATTRIBUTES: usize = 8;

/// Adds the fields to the value at `whole`, in which `last` is the last value.
pub fn add_fields(names: &[&str], last: Option<Span>, whole: &Span) -> Option<Fix> {
    let new = format!("{FIELDS}{}", names.join("\n"));
    let edit = Edit { span: whole.clone(), new, from: last, after: None };
    Some(Fix { applies: Applies::Maybe, edits: vec![edit] })
}

/// Adds the functions, such as `area &self`, to the `impl` at `whole`.
pub fn add_functions(heads: &[String], whole: &Span) -> Option<Fix> {
    Fix::replace(Applies::Maybe, whole.clone(), format!("{FUNCTIONS}{}", heads.join("\n")))
}

pub(super) fn write(errors: &mut [CheckError], text: &str) {
    for error in errors {
        let Some(fix) = &mut error.fix else { continue };
        let [edit] = &mut fix.edits[..] else { continue };

        if edit.new == REST {
            let edits = rest(&edit.span, text);
            error.fix = edits.map(|edits| Fix { applies: Applies::Machine, edits });
        } else if let Some(names) = edit.new.strip_prefix(FIELDS) {
            let edits = fields(names, edit.from.take(), &edit.span, text);
            error.fix = edits.map(|edits| Fix { applies: Applies::Maybe, edits });
        } else if let Some(heads) = edit.new.strip_prefix(FUNCTIONS) {
            (edit.span, edit.new) = functions(heads, &edit.span, text);
        } else if let Some(tr) = edit.new.strip_prefix(DERIVE) {
            error.fix = derive(tr, edit.span.start, text);
        } else if let Some(new) = edit.new.strip_prefix(VARIANT) {
            error.fix = variant(new, edit.span.start, text);
        }
    }
}

fn fields(names: &str, last: Option<Span>, whole: &Span, text: &str) -> Option<Vec<Edit>> {
    let edit = |span, new| Edit { span, new, from: None, after: None };
    let close = whole.start + text[whole.clone()].strip_suffix('}')?.len();

    let Some(last) = last else {
        let open = whole.start + text[whole.start..close].rfind('{')? + 1;
        let is_empty = text[open..close].trim().is_empty();
        let new: Vec<String> = names.lines().map(|name| format!("{name}: ???")).collect();
        return is_empty.then(|| vec![edit(open..close, format!(" {} ", new.join(", ")))]);
    };

    let behind = &text[last.end..close];
    let comma = behind.trim_start().starts_with(',').then(|| last.end + behind.find(',').unwrap_or(0) + 1);

    if !behind.contains('\n') {
        let new: String = names.lines().map(|name| format!(", {name}: ???")).collect();
        let new = if comma.is_some() { new.trim_start_matches(',').into() } else { new };
        let at = comma.unwrap_or(last.end);
        return Some(vec![edit(at..at, new)]);
    }

    let line = text[..last.start].rfind('\n').map_or(0, |i| i + 1);
    let new = names.lines().map(|name| format!("\n{}{name}: ???,", indent(&text[line..]))).collect();
    let at = after_comment(text, comma.unwrap_or(last.end));
    let comma = comma.is_none().then(|| edit(last.end..last.end, ",".into()));
    Some(comma.into_iter().chain([edit(at..at, new)]).collect())
}

fn rest(whole: &Span, text: &str) -> Option<Vec<Edit>> {
    let insert = |at, new: String| Edit { span: at..at, new, from: None, after: None };
    let tokens = lex(&text[whole.clone()]).tokens;
    let [.., last, close] = &tokens[..] else { return None };
    let end = whole.start + last.range.end;
    let behind = &text[end..whole.start + close.range.start];

    match last.kind {
        _ if close.kind != TokenKind::Punct(Punct::RBrace) => return None,
        TokenKind::Punct(Punct::LBrace) if behind.trim().is_empty() => {
            return Some(vec![Edit { span: end..end + behind.len(), new: " .. ".into(), from: None, after: None }]);
        }
        TokenKind::Punct(Punct::LBrace) => return Some(vec![insert(end, " ..".into())]),
        _ => {}
    }

    let has_comma = last.kind == TokenKind::Punct(Punct::Comma);
    let line = text[..end].rfind('\n').map_or(0, |i| i + 1);

    // One field in each line.
    if behind.contains('\n') && line > whole.start {
        let new = insert(after_comment(text, end), format!("\n{}..", indent(&text[line..])));
        let comma = (!has_comma).then(|| insert(end, ",".into()));
        return Some(comma.into_iter().chain([new]).collect());
    }

    Some(vec![insert(end, if has_comma { " .." } else { ", .." }.into())])
}

/// Behind the first line of `struct Point` or `enum Suit deriving Clone`.
fn derive(tr: &str, at: usize, text: &str) -> Option<Fix> {
    let is_head = |line: &str| line.starts_with("struct ") || line.starts_with("enum ");
    let starts = std::iter::once(at).chain(text[at..].match_indices('\n').map(|(i, _)| at + i + 1));
    let start = starts.take(MOST_ATTRIBUTES).find(|&i| is_head(&text[i..]))?;
    let line = text[start..].lines().next()?;
    let head = line.find("//").map_or(line, |comment| &line[..comment]).trim_end();
    let word = if head.contains(" deriving ") { "," } else { " deriving" };
    let is_plain = !head.contains(['=', '{']);
    is_plain.then(|| Fix::insert(Applies::Maybe, start + head.len(), format!("{word} {tr}"))).flatten()
}

/// Below the last variant, which is the last thing of an enum.
fn variant(new: &str, at: usize, text: &str) -> Option<Fix> {
    let is_next = |line: &str| !line.starts_with([' ', '\n', '\r', '|']);
    let starts = text[at..].match_indices('\n').map(|(i, _)| at + i + 1);
    let head = text[at..].lines().take(MOST_ATTRIBUTES).position(|line| line.starts_with("enum "))?;
    let end = starts.skip(head).find(|&i| is_next(&text[i..])).unwrap_or(text.len());

    // With `thiserror`, each variant also has a text.
    if text[at..end].contains("#[error(") {
        return None;
    }

    let last = at + lex(&text[at..end]).tokens.last()?.range.end;
    let line = text[at..last].match_indices('\n').map(|(i, _)| at + i + 1);
    let line = line.filter(|&i| text[i..].trim_start_matches(' ').starts_with('|')).next_back()?;
    Fix::insert(Applies::Maybe, after_comment(text, last), format!("\n{}| {new}", indent(&text[line..])))
}

fn functions(heads: &str, whole: &Span, text: &str) -> (Span, String) {
    let written = text[whole.clone()].trim_end();
    let line = text[..whole.start].rfind('\n').map_or(0, |i| i + 1);
    let items = written.lines().skip(1).find(|line| !line.trim().is_empty());
    let indent = items.map_or_else(|| format!("{}  ", indent(&text[line..])), |line| indent(line).into());
    let at = after_comment(text, whole.start + written.len());
    (at..at, heads.lines().map(|head| format!("\n{indent}let {head} = ???")).collect())
}

/// The end of the line if nothing but a comment comes before it.
fn after_comment(text: &str, at: usize) -> usize {
    let rest = text[at..].lines().next().unwrap_or_default();

    if rest.trim_start().starts_with("//") {
        at + rest.len()
    } else {
        at
    }
}

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches(' ').len()]
}
