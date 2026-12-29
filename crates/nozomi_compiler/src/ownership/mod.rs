//! Nozomi's own ownership checker: no value is used after it was
//! moved, and nothing is changed, moved or gone while it is borrowed.
//!
//! `graph.rs` writes a function of the typed core down as small steps
//! (`Act`), with arrows to the steps that can come next. `flow.rs` follows the
//! arrows until it knows, for each step, what was moved before it and which
//! borrows are used after it, and reports each step that doesn't fit.
//!
//! `lending.rs` finds out what each function does with the borrows it is given.
//!
//! `fields.rs` lets a call borrow only a part of `self`.
//!
//! `threads.rs` finds values of Rust crates that have to stay on one thread.
//!
//! The checker finds what `rustc` finds in the generated code. `nozomi build` leaves
//! to `rustc` only what the signatures of a Rust crate don't say: whether a value uses
//! its borrows when it is dropped, or keeps one through a `&`.

mod fields;
mod flow;
pub(crate) mod graph;
mod lending;
mod rust_traits;
mod threads;

pub use lending::find as find_lending;

use crate::ast::Span;
use crate::check::CheckError;
use crate::core::{Expr, Function, Kind, Program, Ty};
use crate::fix::{Applies, Fix};
use nozomi_syntax::table::{HashSet, New};

fn is_own(f: &Function, library: &[Span]) -> bool {
    !library.iter().any(|l| l.contains(&f.span.start))
}

fn graphs<'a>(p: &'a Program, library: &'a [Span]) -> impl Iterator<Item = graph::Graph> + 'a {
    p.fns.iter().filter(|f| is_own(f, library)).map(|f| graph::build(p, f))
}

/// Does the program keep a `&mut` in a variable or a list, pass a `&mut &T`, or take what
/// `get_mut` gives out of its Option?
pub fn keeps_mut_borrow(p: &Program, library: &[Span]) -> bool {
    let is_twice = |t: &Ty| matches!(t, Ty::RefMut(t) if matches!(**t, Ty::Ref(_)));
    p.fns.iter().any(|f| f.params.iter().any(|(_, t)| is_twice(t)))
        || graphs(p, library)
            .any(|g| g.keeps_mut_borrow || g.locals.iter().any(|l| l.name.is_some() && stores_mut(&l.ty)))
        || takes_entry_out(p, library)
}

/// The interpreter knows the place of `x` in `if let Some x = ages.get_mut "ann"`, but
/// not that of `ages.get_mut "ann" |> .unwrap`.
fn takes_entry_out(p: &Program, library: &[Span]) -> bool {
    let of_library: HashSet<&str> = p.fns.iter().filter(|f| !is_own(f, library)).map(|f| f.name.as_str()).collect();
    let gives_place = |name: &str| name.ends_with(".get_mut") || name.ends_with(".last_mut");
    let is_get_mut = |name: &str| of_library.contains(name) && gives_place(name);

    if !of_library.iter().any(|name| is_get_mut(name)) {
        return false;
    }

    let mut takes_out = false;

    for f in p.fns.iter().filter(|f| is_own(f, library)) {
        each(&mut f.body.clone(), &mut |e| {
            takes_out |= match &e.kind {
                Kind::Std(..) => has_mut(&e.ty),
                Kind::If(..) | Kind::Match(..) => matches!(e.ty, Ty::RefMut(_)),
                Kind::Call(name, xs) if of_library.contains(name.as_str()) && !is_get_mut(name) => {
                    has_mut(&e.ty) || xs.iter().any(|x| has_mut(x.ty.strip()))
                }
                _ => false,
            }
        });
    }

    takes_out
}

fn each(e: &mut Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    e.parts(&mut |part| each(part, f));
}

/// Is there a `&mut` in a list or a named type? One in a tuple is no different from
/// one in a variable.
fn stores_mut(t: &Ty) -> bool {
    match t {
        Ty::Tuple(parts) => parts.iter().any(stores_mut),
        Ty::Ref(t) | Ty::RefMut(t) | Ty::Option(t) => stores_mut(t),
        t => has_mut(t),
    }
}

fn has_mut(t: &Ty) -> bool {
    match t {
        Ty::RefMut(_) => true,
        Ty::Option(t) | Ty::Vector(t) | Ty::Ref(t) => has_mut(t),
        Ty::Map(a, b) | Ty::Result(a, b) => has_mut(a) || has_mut(b),
        Ty::Tuple(ts) | Ty::Named(_, ts) => ts.iter().any(has_mut),
        _ => false,
    }
}

/// The copies that a move could replace.
pub fn warnings(p: &Program, library: &[Span]) -> Vec<CheckError> {
    graphs(p, library).flat_map(|g| flow::needless_clones(&g)).collect()
}

/// The errors in the functions that aren't part of the library. A function
/// that needs it gets calls that borrow less.
pub fn check(p: &mut Program, library: &[Span]) -> Vec<CheckError> {
    let is_listed = |f: &Function| matches!(f.own_fields, crate::core::OwnFields::Listed(..));
    let mut methods = None;

    if p.fns.iter().any(|f| is_listed(f) && is_own(f, library)) {
        let errors = methods.insert(fields::Methods::find(p, library)).check_listed(p);

        if !errors.is_empty() {
            return errors;
        }
    }

    let mut found: Vec<Vec<CheckError>> = (0..p.fns.len()).map(|i| errors_in(p, i, library)).collect();
    let mut tried = HashSet::new();

    loop {
        let conflicts: Vec<usize> = (0..found.len()).filter(|i| has_conflict(&found[*i]) && tried.insert(*i)).collect();

        if conflicts.is_empty() {
            break;
        }

        let methods = methods.get_or_insert_with(|| fields::Methods::find(p, library));
        methods.split_calls(p, &conflicts, false);
        find_lending(p, library);
        conflicts.iter().for_each(|&i| found[i] = errors_in(p, i, library));

        for i in found.len()..p.fns.len() {
            found.push(errors_in(p, i, library));
        }
    }

    if let Some(methods) = &mut methods {
        suggest_fields(p, library, methods, &mut found);
    }

    let mut errors: Vec<CheckError> = found.into_iter().flatten().chain(rust_traits::check(p)).collect();
    errors.sort_by_key(|e| (e.span.start, e.span.end));
    // A generic function is here once for each type.
    errors.dedup_by(|a, b| a.span == b.span && a.code == b.code);
    errors
}

fn errors_in(p: &mut Program, i: usize, library: &[Span]) -> Vec<CheckError> {
    if !is_own(&p.fns[i], library) {
        return Vec::new();
    }

    let g = graph::build(p, &p.fns[i]);
    let (errors, closures) = flow::errors(&g);
    p.fns[i].closures = closures;
    [errors, g.errors].concat()
}

fn has_conflict(errors: &[CheckError]) -> bool {
    errors.iter().any(|e| e.code == "borrow-conflict")
}

/// A `val` line that lists fields would help: say which.
fn suggest_fields(p: &mut Program, library: &[Span], methods: &mut fields::Methods, found: &mut [Vec<CheckError>]) {
    let conflicts: Vec<usize> = (0..found.len()).filter(|i| has_conflict(&found[*i])).collect();
    let mut lines = Vec::new();

    for &i in &conflicts {
        for e in &found[i] {
            let at: Vec<&Span> = e.notes.iter().map(|n| &n.0).chain([&e.span]).collect();
            lines.push(methods.listed_at(p, i, &at));
        }
    }

    if lines.iter().all(Option::is_none) {
        return;
    }

    methods.split_calls(p, &conflicts, true);
    find_lending(p, library);
    let mut lines = lines.into_iter();

    for i in conflicts {
        let left = errors_in(p, i, library);

        for e in &mut found[i] {
            let Some((name, line, fields)) = lines.next().flatten() else { continue };

            if left.iter().any(|l| l.span == e.span && l.code == e.code) {
                continue;
            }

            let fields = fields.join(", ");
            e.help = Some(format!("`{name}` uses only `{fields}`: its `val` line can say `self {{ {fields} }}`"));
            e.fix = Fix::insert(Applies::Maybe, line.end, format!(" {{ {fields} }}"));
        }
    }
}
