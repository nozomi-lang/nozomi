//! What of a program needs more than the engine has.

use crate::ast::*;
use crate::check::{refs_fn, refs_stmt};

/// `nozomi test` starts a test with `Test.check` once for each input that it tries, and stops one
/// that takes too long. So that is a program of its own.
pub(crate) fn tries_inputs(file: &File) -> bool {
    file.items.iter().any(|item| matches!(item, Stmt::Fns { fns, .. } if fns.iter().any(|f| f.name == "Test.check")))
}

fn methods(items: &[Stmt]) -> impl Iterator<Item = (&FnDef, bool)> {
    items
        .iter()
        .filter_map(|i| if let Stmt::Fns { fns, .. } = i { Some(fns) } else { None })
        .flatten()
        .map(|f| (f, true))
}

/// Does the program need what runs tasks? Only the parts of the library that it
/// reaches count: `Time.now` needs nothing of the kind, and `Time.sleep` does.
pub fn uses_tasks(file: &File) -> bool {
    let (mut names, mut members) = (Vec::new(), Vec::new());
    let mut functions: Vec<(&FnDef, bool)> = Vec::new();

    for item in &file.items {
        match item {
            Stmt::Fns { fns, .. } => functions.extend(fns.iter().map(|f| (f, false))),
            Stmt::Impl(d) => functions.extend(methods(&d.items)),
            Stmt::Trait(d) => functions.extend(methods(&d.items)),
            item => refs_stmt(item, &mut names, &mut members),
        }
    }

    let is_library = |f: &FnDef| file.library.iter().any(|r| r.contains(&f.span.start));
    let is_runtime = |m: &String| ["waiters_", "core_", "net_", "running_"].iter().any(|start| m.starts_with(start));
    let is_own_task = file.items.iter().any(|item| match item {
        Stmt::Struct(s) => s.name == "Task",
        Stmt::Enum(e) => e.name == "Task",
        _ => false,
    });
    let (mut used, mut left): (Vec<_>, Vec<_>) = functions.into_iter().partition(|(f, _)| !is_library(f));

    while !used.is_empty() {
        for (f, _) in &used {
            let before = members.len();
            refs_fn(f, &mut names, &mut members);

            if f.is_async || is_library(f) && members[before..].iter().any(is_runtime) {
                return true;
            }
        }

        if !is_own_task && names.iter().any(|n| n == "Task") {
            return true;
        }

        (used, left) = left.into_iter().partition(|(f, is_method)| {
            let mentioned = if *is_method { &members } else { &names };
            mentioned.contains(&f.name)
        });
    }

    false
}
