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
//! `last_calls.rs` finds the calls that a function makes of itself as its last step.
//!
//! `stopping.rs` finds futures of Rust crates that a `within` can't stop.
//!
//! `handlers.rs` finds what a function can't wait for if a Rust crate awaits it.
//!
//! `threads.rs` finds values of Rust crates that have to stay on one thread.
//!
//! The checker finds what `rustc` finds in the generated code. `nozomi build` leaves
//! to `rustc` only what the signatures of a Rust crate don't say: whether a value uses
//! its borrows when it is dropped, or keeps one through a `&`.

mod fields;
mod flow;
pub(crate) mod graph;
mod handlers;
pub(crate) mod last_calls;
mod lending;
mod rust_traits;
pub mod stopping;
mod threads;

pub use handlers::{split as split_handlers, wait_in_listed};
pub use last_calls::find as find_last_calls;
pub use lending::{find as find_lending, says_by_types};

use crate::ast::Span;
use crate::check::CheckError;
use crate::core::{Closures, Expr, Function, Kind, Program, Ty};
use crate::fix::{Applies, Fix};
use crate::parallel;
use nozomi_syntax::table::{HashSet, New};

fn is_own(f: &Function, library: &[Span]) -> bool {
    !library.iter().any(|l| l.contains(&f.span.start))
}

fn graphs<'a>(p: &'a Program, library: &'a [Span]) -> impl Iterator<Item = graph::Graph> + 'a {
    p.fns.iter().filter(|f| is_own(f, library)).map(|f| graph::build(p, f))
}

/// Does the program keep a `&mut` in a variable or a list, pass a `&mut &T`, or take what
/// `get_mut` gives out of its Option? Or does a closure stay with a borrow whose name gets another
/// one? The interpreter would look at the name. And it gives a changed parameter back when its
/// function ends, which is too early for a `fun` or a lazy chain that still changes it.
pub fn keeps_mut_borrow(p: &Program, library: &[Span]) -> bool {
    let is_twice = |t: &Ty| matches!(t, Ty::RefMut(t) if matches!(**t, Ty::Ref(_)));
    p.fns.iter().any(|f| f.params.iter().any(|(_, t)| is_twice(t)))
        || graphs(p, library).any(|g| g.keeps_mut_borrow || stores_mut_in_name(&g) || flow::replaces_captured(&g))
        || p.fns.iter().any(|f| is_own(f, library) && gives_change(f))
        || takes_entry_out(p, library)
}

/// Does it give a `fun` or a lazy chain that has the `&mut` of a parameter?
fn gives_change(f: &Function) -> bool {
    let is_mut = |i: usize| matches!(f.params[i].1, Ty::RefMut(_));
    matches!(f.ret, Ty::Stored(_) | Ty::Lazy(_)) && f.lending.returned.iter().any(|r| is_mut(r.0))
}

fn stores_mut_in_name(g: &graph::Graph) -> bool {
    g.locals.iter().any(|l| l.name.is_some() && stores_mut(&l.ty))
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
pub fn warnings(p: &mut Program, library: &[Span]) -> Vec<CheckError> {
    let clones = |p: &Program, i: usize| match has_clone(&p.fns[i].body) {
        true => flow::needless_clones(&graph::build(p, &p.fns[i])),
        false => Vec::new(),
    };
    each_own(p, library, clones).into_iter().flat_map(|f| f.1).collect()
}

fn has_clone(e: &Expr) -> bool {
    let mut is_there = matches!(&e.kind, Kind::Std(name, _) if *name == "clone");
    e.parts_ref(&mut |part| is_there = is_there || has_clone(part));
    is_there
}

/// The errors in the functions that aren't part of the library. A function
/// that needs it gets calls that borrow less.
pub fn check(p: &mut Program, library: &[Span]) -> Vec<CheckError> {
    let is_listed = |f: &Function| matches!(f.own_fields, crate::core::OwnFields::Listed(..));
    let mut methods = None;
    handlers::find(p);

    if p.fns.iter().any(|f| is_listed(f) && is_own(f, library)) {
        let errors = methods.insert(fields::Methods::find(p, library)).check_listed(p);

        if !errors.is_empty() {
            return errors;
        }
    }

    let mut found: Vec<Vec<CheckError>> = vec![Vec::new(); p.fns.len()];

    for (i, seen) in each_own(p, library, look_at) {
        found[i] = keep(p, i, seen);
    }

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

    let mut errors: Vec<CheckError> = found.into_iter().flatten().collect();
    errors.extend(rust_traits::check(p));
    errors.extend(stopping::check(p));
    errors.extend(handlers::check(p, library));
    errors.sort_by_key(|e| (e.span.start, e.span.end));
    // A generic function is here once for each type.
    errors.dedup_by(|a, b| a.span == b.span && a.code == b.code);
    find_readers(p, &mut errors);
    errors
}

/// Which values go to parameters that a borrow would be enough for? For the others, the function
/// says why.
pub fn find_readers(p: &Program, errors: &mut [CheckError]) {
    for e in errors {
        let Some(given) = e.given_to.as_mut() else { continue };
        let needed = p.needed.get(&(given.function.clone(), given.param));
        e.notes.extend(needed.into_iter().flatten().cloned());

        if matches!(e.code, "missing-mut-borrow" | "not-mutable") {
            continue;
        }

        let Some(f) = p.fns.get(&given.function) else { continue };
        given.reads = graph::only_reads(p, f, given.param).map(|name| (f.span.clone(), name));
    }
}

fn errors_in(p: &mut Program, i: usize, library: &[Span]) -> Vec<CheckError> {
    if !is_own(&p.fns[i], library) {
        return Vec::new();
    }

    let seen = look_at(p, i);
    keep(p, i, seen)
}

type Seen = (Vec<CheckError>, Closures);

/// The errors in a function, and its closures.
fn look_at(p: &Program, i: usize) -> Seen {
    let errors_of = |g| errors_of(p, g);
    let seen = errors_of(graph::build(p, &p.fns[i]));

    // The copy of a text that Rust lends ends too early, so there can't be one.
    if seen.0.iter().any(|e| e.code == "borrow-outlives-value") {
        let other = graph::build_lent_by_rust(p, &p.fns[i]).map(errors_of);

        if let Some(other) = other.filter(|o| o.0.is_empty()) {
            return other;
        }
    }

    seen
}

fn errors_of(p: &Program, g: graph::Graph) -> Seen {
    let (mut errors, closures) = flow::errors(&g);
    errors.extend(g.errors);

    if !g.errors_in_threads.is_empty() {
        let in_threads = crate::rust::called_in_threads(p);
        let is_called = |(name, i, e)| in_threads.contains(&(name, i)).then_some(e);
        errors.extend(g.errors_in_threads.into_iter().filter_map(is_called));
    }

    (errors, closures)
}

fn keep(p: &mut Program, i: usize, (errors, closures): Seen) -> Vec<CheckError> {
    p.fns[i].closures = closures;
    errors
}

/// What `work` finds in each function that isn't part of the library, with its number.
fn each_own<T: Send + 'static>(p: &mut Program, library: &[Span], work: fn(&Program, usize) -> T) -> Vec<(usize, T)> {
    let own: Vec<usize> = (0..p.fns.len()).filter(|i| is_own(&p.fns[*i], library)).collect();
    let count = own.len();
    let ((back, ..), found) =
        parallel::each((std::mem::take(p), own, work), count, |(p, own, work), i| (own[i], work(p, own[i])));
    *p = back;
    found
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

#[cfg(test)]
mod tests {
    use crate::build::{check, BuildError};

    /// Many functions, so that several threads look at them, and each with what `wrong` says.
    fn program(wrong: impl Fn(usize) -> &'static str) -> String {
        let function = |i| format!("let f{i} (names: Vector<String>) : usize =\n{}\n\n", wrong(i));
        let calls = |i| format!("  print (f{i} [\"a\"])\n");
        (0..500).map(function).collect::<String>() + "let main () =\n" + &(0..500).map(calls).collect::<String>()
    }

    #[test]
    fn errors_and_warnings_have_the_same_order_every_time() {
        const MOVED: &str = "  let all = names\n  print all.len\n  names.len";
        const CHANGED: &str = "  let mut all = names\n  let first = &all[0]\n  all.push \"b\"\n  first.len";
        const CLONED: &str = "  let all = names.clone\n  all.len";
        const FINE: &str = "  names.len";
        let wrong = program(|i| [MOVED, FINE, CHANGED, CLONED][i * 7 % 4]);
        let warned = program(|i| [CLONED, FINE][i % 2]);

        for _ in 0..10 {
            let Err(BuildError::Program(errors, _)) = check("main.nz", &wrong) else { panic!("it has mistakes") };
            let expected =
                (0..500).filter_map(|i| [Some("use-after-move"), None, Some("borrow-conflict"), None][i * 7 % 4]);
            assert_eq!(errors.iter().map(|e| e.code).collect::<Vec<_>>(), expected.collect::<Vec<_>>());
            assert!(errors.is_sorted_by_key(|e| e.span.start));

            let Ok((warnings, _)) = check("main.nz", &warned) else { panic!("it has no mistakes") };
            assert!(warnings.iter().all(|e| e.code == "needless-clone") && warnings.is_sorted_by_key(|e| e.span.start));
            assert_eq!(warnings.len(), 250);
        }
    }
}
