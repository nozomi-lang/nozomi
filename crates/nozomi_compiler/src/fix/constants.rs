//! A constant that a program changes gets a value with a name.

use super::{Applies, Fix};
use crate::ast::{ExprKind, FnDef, Span, Stmt};
use crate::check::CheckError;
use crate::link::{stmt_span, Sources};
use nozomi_syntax::parser::parse_file;

/// Before the new name of a constant that needs a `let` first.
const NAMED: &str = "(let)";

impl Fix {
    /// The `let mut names` of `new` on the line before, and `names` for this `NAMES`.
    pub fn name_constant(used: &Span, new: &str) -> Option<Fix> {
        Fix::replace(Applies::Machine, used.clone(), format!("{NAMED}{new}"))
    }
}

pub fn write(errors: &mut [CheckError], sources: &Sources) {
    let text = sources.whole();

    for error in errors {
        let new = error.fix.as_ref().and_then(|f| f.edits[0].new.strip_prefix(NAMED));
        let Some(new) = new.map(String::from) else { continue };
        let name = words(&new).last().unwrap_or_default();
        let used = error.span.clone();
        let (_, file, at) = sources.locate(&used);
        let offset = used.start - at.start;

        error.fix = only_place(file, at, name).and_then(|line| {
            let indent = &file[line.clone()];
            let first = format!("{new} = {}\n{indent}", &text[used.clone()]);
            let mut fix = Fix::insert(Applies::Machine, offset + line.end, first)?;
            fix.edits.extend(Fix::replace(Applies::Machine, used, name)?.edits);
            Some(fix)
        });
    }
}

/// The start of the line that the `let` comes before. There is only one if the function uses the
/// constant once, and not in a part that can run again or not at all.
fn only_place(file: &str, used: Span, name: &str) -> Option<Span> {
    let has = |span: &Span| span.start <= used.start && used.end <= span.end;
    let items = parse_file(file).0.items;
    let function = items.iter().flat_map(functions).find(|f| has(&f.body.span));

    let (spans, whole) = match function {
        Some(f) => match &f.body.kind {
            ExprKind::Block(stmts) => (once_run(stmts), f.body.span.clone()),
            _ => (vec![f.body.span.clone()], f.body.span.clone()),
        },
        None => (once_run(&items), 0..file.len()),
    };

    let start = spans.into_iter().find(has)?.start;
    let line = file[..start].rfind('\n').map_or(0, |i| i + 1)..start;
    let before = &file[start..used.start];
    let is_part = before.contains(['\n', '|']) || before.contains("->") || words(before).any(is_branch);

    let constant = words(&file[used.clone()]).last()?;
    let uses = words(&file[whole.clone()]).filter(|w| *w == constant).count();
    let own = file[whole.clone()].matches(&format!("const {constant} ")).count();
    let is_free = words(&file[whole]).all(|w| w != name);

    (file[line.clone()].trim().is_empty() && !is_part && uses - own == 1 && is_free).then_some(line)
}

fn functions(item: &Stmt) -> Vec<&FnDef> {
    match item {
        Stmt::Fns { fns, .. } => fns.iter().collect(),
        Stmt::Impl(i) => i.items.iter().flat_map(functions).collect(),
        _ => Vec::new(),
    }
}

/// Where the parts are that run once, from top to bottom.
fn once_run(stmts: &[Stmt]) -> Vec<Span> {
    let part = |stmt: &Stmt| match stmt {
        Stmt::While { .. } | Stmt::Const { .. } => None,
        Stmt::For { body, span, .. } => Some(span.start..body.span.start),
        _ if crate::eval::is_item(stmt) => None,
        _ => Some(stmt_span(stmt)),
    };
    stmts.iter().filter_map(part).collect()
}

fn is_branch(word: &str) -> bool {
    matches!(word, "then" | "else" | "fun" | "function" | "and" | "or")
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty())
}
