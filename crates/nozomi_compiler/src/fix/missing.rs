//! The fields and functions that someone has yet to write.

use super::{Applies, CheckError, Edit, Fix};
use crate::ast::Span;

/// Before the names of the fields, one in each line.
const FIELDS: &str = "({)";

/// Before the functions, one in each line.
const FUNCTIONS: &str = "(=)=";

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

        if let Some(names) = edit.new.strip_prefix(FIELDS) {
            let edits = fields(names, edit.from.take(), &edit.span, text);
            error.fix = edits.map(|edits| Fix { applies: Applies::Maybe, edits });
        } else if let Some(heads) = edit.new.strip_prefix(FUNCTIONS) {
            (edit.span, edit.new) = functions(heads, &edit.span, text);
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
