//! Which programs `nozomi run` builds first, because the interpreter can't
//! run them. It copies and shares values freely, so it can't tell when one
//! dies, or point into the middle of one.

use crate::ast::*;
use crate::check::{impl_args, refs_expr, refs_fn, refs_stmt, INTS};
use crate::eval::type_last_name;
use crate::rust_crates::Crates;
use nozomi_syntax::table::{HashSet, New};

const ONLY_BUILT: &[&str] =
    &["from_mut", "from_ref", "hash", "eight_bytes", "part_of", "trailing_zeros", "c_start", "c_start_mut", "c_list"];

/// Can `nozomi run` interpret this program without `nozomi build`?
pub fn can_interpret(file: &File, crates: &Crates) -> bool {
    #[cfg(test)]
    ASKED.set(ASKED.get() + 1);

    !crates.is_used()
        && crates.libraries.crates.is_empty()
        && !must_build(file)
        && !uses_tasks(file)
        && !uses_parallel_or_await(file)
}

fn uses_parallel_or_await(file: &File) -> bool {
    let is_library = |span: &Span| file.library.iter().any(|r| r.contains(&span.start));
    file.items.iter().filter(|item| !is_library(&crate::link::stmt_span(item))).any(stmt_has_par_or_await)
}

fn stmt_has_par_or_await(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::For { par, iter, body, .. } => *par || expr_has_par_or_await(iter) || expr_has_par_or_await(body),
        Stmt::Let { value, else_, .. } => {
            expr_has_par_or_await(value) || else_.as_ref().is_some_and(expr_has_par_or_await)
        }
        Stmt::Fns { fns, .. } => fns.iter().any(|f| f.is_async || expr_has_par_or_await(&f.body)),
        Stmt::Impl(d) => d.items.iter().any(stmt_has_par_or_await),
        Stmt::Trait(d) => d.items.iter().any(stmt_has_par_or_await),
        Stmt::Const { value, .. } => expr_has_par_or_await(value),
        Stmt::Assign { target, value, .. } => expr_has_par_or_await(target) || expr_has_par_or_await(value),
        Stmt::While { cond, body, .. } => expr_has_par_or_await(cond) || expr_has_par_or_await(body),
        Stmt::Return { value, guard, .. } => {
            value.as_ref().is_some_and(expr_has_par_or_await) || guard.as_ref().is_some_and(expr_has_par_or_await)
        }
        Stmt::Fail { value, guard, .. } => {
            expr_has_par_or_await(value) || guard.as_ref().is_some_and(expr_has_par_or_await)
        }
        Stmt::Continue { guard, .. } | Stmt::Break { guard, .. } => guard.as_ref().is_some_and(expr_has_par_or_await),
        Stmt::Expr(e) => expr_has_par_or_await(e),
        _ => false,
    }
}

fn expr_has_par_or_await(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Await(_) => true,
        ExprKind::Field(a, m) => m.starts_with("par_sort") || expr_has_par_or_await(a),
        ExprKind::Call(f, args) => expr_has_par_or_await(f) || args.iter().any(|a| expr_has_par_or_await(&a.value)),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => expr_has_par_or_await(a) || expr_has_par_or_await(b),
        ExprKind::Range { start, end, .. } => expr_has_par_or_await(start) || expr_has_par_or_await(end),
        ExprKind::Unary(_, a) | ExprKind::Dyn(a) | ExprKind::Move(a) | ExprKind::Unsafe(a) => expr_has_par_or_await(a),
        ExprKind::Ref { expr, .. } => expr_has_par_or_await(expr),
        ExprKind::Try { expr, label } => {
            expr_has_par_or_await(expr)
                || match label {
                    Some(TryLabel::Context(c)) => expr_has_par_or_await(c),
                    Some(TryLabel::Variant { payload: Some(p), .. }) => expr_has_par_or_await(p),
                    _ => false,
                }
        }
        ExprKind::Tuple(items) | ExprKind::Array(items) => items.iter().any(expr_has_par_or_await),
        ExprKind::Struct { fields, .. } => fields.iter().any(|(_, v)| expr_has_par_or_await(v)),
        ExprKind::RecordUpdate { base, fields } => {
            expr_has_par_or_await(base) || fields.iter().any(|(_, v)| expr_has_par_or_await(v))
        }
        ExprKind::Closure { body, .. } => expr_has_par_or_await(body),
        ExprKind::Function(arms) => {
            arms.iter().any(|a| expr_has_par_or_await(&a.body) || a.guard.as_ref().is_some_and(expr_has_par_or_await))
        }
        ExprKind::If { cond, then, else_ } => {
            expr_has_par_or_await(cond)
                || expr_has_par_or_await(then)
                || else_.as_ref().is_some_and(|e| expr_has_par_or_await(e))
        }
        ExprKind::IfLet { value, then, else_, .. } => {
            expr_has_par_or_await(value)
                || expr_has_par_or_await(then)
                || else_.as_ref().is_some_and(|e| expr_has_par_or_await(e))
        }
        ExprKind::Match { scrutinee, arms } => {
            expr_has_par_or_await(scrutinee)
                || arms
                    .iter()
                    .any(|a| expr_has_par_or_await(&a.body) || a.guard.as_ref().is_some_and(expr_has_par_or_await))
        }
        ExprKind::Block(stmts) => stmts.iter().any(stmt_has_par_or_await),
        ExprKind::Str(parts) | ExprKind::Tagged { parts, .. } => parts.iter().any(|p| match p {
            StrPart::Hole { expr, .. } => expr_has_par_or_await(expr),
            StrPart::Text(_) => false,
        }),
        _ => false,
    }
}

pub fn must_build(file: &File) -> bool {
    let is_library = |span: &Span| file.library.iter().any(|r| r.contains(&span.start));
    // The types whose values the interpreter shares instead of copying.
    let mut lends: HashSet<&str> = HashSet::new();
    let mut shared: HashSet<&str> = ["Vector", "Map", "String"].into_iter().collect();

    for item in &file.items {
        if let Stmt::Struct(s) = item {
            if !s.deriving.iter().any(|d| d == "Copy") {
                shared.insert(&s.name);
            }
        }
    }

    // A method of the library that gives a `&mut` to a value of the program. The
    // interpreter has the place that `get_mut` and `last_mut` give.
    let library_fns = file.items.iter().filter_map(|item| match item {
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

    if file.items.iter().filter(|i| !is_library(&crate::link::stmt_span(i))).any(uses_one) {
        return true;
    }

    if file.items.iter().any(|item| matches!(item, Stmt::Fns { fns, .. } if fns.iter().any(|f| f.is_c))) {
        return true;
    }

    if file.items.iter().any(asks_type_parameter) {
        return true;
    }

    // `nozomi test` starts it once for each input that it tries.
    if file.items.iter().any(|item| matches!(item, Stmt::Fns { fns, .. } if fns.iter().any(|f| f.name == "Test.check")))
    {
        return true;
    }

    file.items.iter().any(|item| match item {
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

fn methods(items: &[Stmt]) -> impl Iterator<Item = (&FnDef, bool)> {
    items
        .iter()
        .filter_map(|i| if let Stmt::Fns { fns, .. } = i { Some(fns) } else { None })
        .flatten()
        .map(|f| (f, true))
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

#[cfg(test)]
thread_local! {
    static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// It looks at the whole program, so only an error may ask.
#[cfg(test)]
#[test]
fn only_an_error_asks_if_a_program_can_run() {
    let asked = |source: &str| {
        ASKED.set(0);
        _ = crate::build::check("asks.nz", source);
        ASKED.get()
    };
    let changes = "  let mut f = fun (x: u32) -> x + 1\n  f = fun x -> x + 2\n";
    let main = "let main () =\n  let add = fun (x: u32) -> x + 1\n  print (add 1)\n";

    assert_eq!(asked(main), 0);
    assert_eq!(asked(&format!("{main}{changes}  print (f 1)\n")), 1);
}
