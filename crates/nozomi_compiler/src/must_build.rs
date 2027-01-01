//! Which programs `nozomi run` builds first, because the interpreter can't
//! run them. It copies and shares values freely, so it can't tell when one
//! dies, or point into the middle of one.

use crate::ast::*;
use crate::check::{impl_args, refs_expr, refs_fn, refs_stmt, INTS};
use crate::eval::type_last_name;
use nozomi_syntax::table::{HashSet, New};

const ONLY_BUILT: &[&str] =
    &["from_mut", "from_ref", "hash", "part_of", "trailing_zeros", "c_start", "c_start_mut", "c_list"];

pub fn must_build(file: &File) -> bool {
    must_build_without(file, &[])
}

/// The same without the items in these parts of the library, which the interpreter leaves out.
pub(crate) fn must_build_without(file: &File, left_out: &[Span]) -> bool {
    let is_there = |item: &&Stmt| {
        let start = crate::link::stmt_span(item).start;
        !left_out.iter().any(|part| part.contains(&start))
    };
    let items: Vec<&Stmt> = file.items.iter().filter(is_there).collect();
    let is_library = |span: &Span| file.library.iter().any(|r| r.contains(&span.start));
    // The types whose values the interpreter shares instead of copying.
    let mut lends: HashSet<&str> = HashSet::new();
    let mut shared: HashSet<&str> = ["Vector", "Map", "String"].into_iter().collect();

    for item in &items {
        if let Stmt::Struct(s) = item {
            if !s.deriving.iter().any(|d| d == "Copy") {
                shared.insert(&s.name);
            }
        }
    }

    // A method of the library that gives a `&mut` to a value of the program. The
    // interpreter has the place that `get_mut` and `last_mut` give.
    let library_fns = items.iter().copied().filter_map(|item| match item {
        Stmt::Impl(d) if is_library(&d.span) => Some(&d.items),
        _ => None,
    });

    for item in library_fns.flatten() {
        let Stmt::Fns { fns, .. } = item else { continue };
        lends.extend(
            fns.iter()
                .filter(|f| {
                    !matches!(f.name.as_str(), "get_mut" | "last_mut")
                        && f.ret.as_ref().is_some_and(|t| lends_a_copy(t, &shared))
                })
                .map(|f| f.name.as_str()),
        );
    }

    let uses_one = |item: &Stmt| {
        let (mut names, mut members) = (Vec::new(), Vec::new());
        refs_stmt(item, &mut names, &mut members);
        members.iter().any(|m| lends.contains(m.as_str()))
    };

    if items.iter().copied().filter(|i| !is_library(&crate::link::stmt_span(i))).any(uses_one) {
        return true;
    }

    if items.iter().copied().any(|item| matches!(item, Stmt::Fns { fns, .. } if fns.iter().any(|f| f.is_c))) {
        return true;
    }

    if items.iter().copied().any(asks_type_parameter) {
        return true;
    }

    // `nozomi test` starts it once for each input that it tries.
    if items
        .iter()
        .copied()
        .any(|item| matches!(item, Stmt::Fns { fns, .. } if fns.iter().any(|f| f.name == "Test.check")))
    {
        return true;
    }

    items.iter().copied().any(|item| match item {
        Stmt::Impl(d) if !is_library(&d.span) => {
            // The interpreter doesn't call these when it copies, compares or
            // drops a value that holds one of this type.
            let tr = d.trait_name.as_ref().and_then(type_last_name).unwrap_or_default();
            let is_called_inside = matches!(tr.as_str(), "Drop" | "Clone" | "Eq" | "Ord");
            // It gives a method to a value by its kind, and a number doesn't
            // know its size.
            let of = type_last_name(&d.ty).unwrap_or_default();
            let is_for_simple =
                INTS.contains(&of.as_str()) || matches!(of.as_str(), "f32" | "f64" | "bool" | "char" | "Result");
            is_called_inside || is_for_simple || d.items.iter().any(|i| is_beyond(i, &shared))
        }
        Stmt::Fns { fns, .. } if fns.first().is_some_and(|f| is_library(&f.span)) => false,
        item => is_beyond(item, &shared),
    })
}

/// Neither of the two engines can run an own `drop` yet.
pub(crate) fn has_own_drop(file: &File) -> bool {
    let is_library = |span: &Span| file.library.iter().any(|r| r.contains(&span.start));
    let is_drop = |tr: &Type| type_last_name(tr).is_some_and(|name| name == "Drop");
    file.items.iter().any(|item| match item {
        Stmt::Impl(d) => !is_library(&d.span) && d.trait_name.as_ref().is_some_and(is_drop),
        _ => false,
    })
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

/// `T.default`: the interpreter doesn't know which type `T` is.
fn asks_type_parameter(item: &Stmt) -> bool {
    let of_impl: Vec<String> = if let Stmt::Impl(i) = item { impl_args(i).collect() } else { vec![] };

    let fns = match item {
        Stmt::Fns { fns, .. } => vec![fns],
        Stmt::Impl(ImplDef { items, .. }) | Stmt::Trait(TraitDef { items, .. }) => {
            items.iter().filter_map(|i| if let Stmt::Fns { fns, .. } = i { Some(fns) } else { None }).collect()
        }
        _ => vec![],
    };

    fns.into_iter().flatten().filter(|f| !(f.generics.is_empty() && of_impl.is_empty())).any(|f| {
        let (mut names, mut members) = (Vec::new(), Vec::new());
        refs_expr(&f.body, &mut names, &mut members);
        names.iter().any(|n| f.generics.contains(n) || of_impl.contains(n))
    })
}

fn is_beyond(item: &Stmt, shared: &HashSet<&str>) -> bool {
    let Stmt::Fns { fns, .. } = item else { return false };
    let (mut names, mut members) = (Vec::new(), Vec::new());
    refs_stmt(item, &mut names, &mut members);
    let is_raw = names.iter().any(|n| n == "Ptr" || n == "Intrinsics");
    is_raw && members.iter().any(|m| ONLY_BUILT.contains(&m.as_str()))
        || fns.iter().any(|f| f.ret.as_ref().is_some_and(|t| lends_a_copy(t, shared)))
}

/// Is this a `&mut` to something that the interpreter copies?
fn lends_a_copy(t: &Type, shared: &HashSet<&str>) -> bool {
    match t {
        Type::Option(t) => lends_a_copy(t, shared),
        Type::Ref { mutable: true, inner } => match &**inner {
            Type::Path { segments, .. } => !shared.contains(segments.join(".").as_str()),
            Type::Slice(_) | Type::Array { .. } => false,
            _ => true,
        },
        _ => false,
    }
}
