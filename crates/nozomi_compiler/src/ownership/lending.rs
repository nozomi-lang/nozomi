//! Which borrows a function returns, and which ones it keeps in something
//! that a borrowed parameter leads to.
//!
//! The steps of the function tell. The ones that work with pointers don't, such
//! as those of `std/core`, so a rule about their types does.

use super::{flow, graph};
use crate::ast::Span;
use crate::core::*;
use crate::link::{CORE_MAP, MUTEX};
use crate::lower::source_name;
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::collections::BTreeSet;

/// Fills in `Function::lending`, `DynType::keeps`, and `Program::lending_stored`.
pub fn find(p: &mut Program, library: &[Span]) {
    loop {
        find_in_all(p, library);

        if find_stored(p) {
            continue;
        }

        let numbers = numbers(p);
        let keeps = |d: &DynType| {
            let mut calls = d.impls.iter().flat_map(|i| &i.1);
            d.keeps.is_empty() && calls.any(|(f, _)| p.fns[numbers[f]].lending.kept.iter().any(|k| k.into == 0))
        };
        let found: Vec<usize> = (0..p.dyns.len()).filter(|&i| keeps(&p.dyns[i])).collect();

        if found.is_empty() {
            return;
        }

        for i in found {
            let field = |(ty, _): &(Ty, _)| Field { name: String::new(), ty: ty.clone(), boxed: false };
            p.dyns[i].keeps = p.dyns[i].impls.iter().map(field).collect();
            p.clear_type_caches();
        }
    }
}

/// Are there new ones in `Program::lending_stored`? A stored function can call another one.
fn find_stored(p: &mut Program) -> bool {
    let storing = p.fns.iter().filter(|f| p.storing_futures.contains(&f.name));
    let found: Vec<Ty> = storing.flat_map(|f| flow::lending_stored(&graph::build(p, f))).collect();
    let known = p.lending_stored.len();
    p.lending_stored.extend(found);
    p.lending_stored.len() > known
}

fn numbers(p: &Program) -> HashMap<String, usize> {
    p.fns.iter().enumerate().map(|(i, f)| (f.name.clone(), i)).collect()
}

fn find_in_all(p: &mut Program, library: &[Span]) {
    let mut open = Vec::new();

    for i in 0..p.fns.len() {
        if is_core(&p.fns[i], library) {
            let functions = p.fns[i].params.iter().enumerate().filter(|(_, (_, t))| matches!(t.strip(), Ty::Fn(..)));
            p.fns[i].lending.together = functions.map(|(i, _)| i).collect();
        }

        let f = &p.fns[i];
        let returns = p.holds(&f.ret);
        let can_keep = |t: &Ty| match t {
            Ty::RefMut(t) => p.holds(t),
            Ty::Ref(t) => p.holds(t) && leads_to_pointer(p, t, &mut HashSet::new()),
            t => has_behind(p, t),
        };

        if !returns && !f.params.iter().any(|(_, t)| can_keep(t) || calls_with_borrow(p, t) || gives_borrow(p, t)) {
            continue;
        }

        if is_core(f, library) {
            p.fns[i].lending = Lending { together: f.lending.together.clone(), ..of_core(p, f) };
        } else {
            open.push(i);
        }
    }

    // `entry` puts a copy of its `&key` into the Map, and `remove` only looks at it.
    let own = |f: &Function| f.generics.is_empty() && matches!(f.params.first(), Some((_, Ty::RefMut(_))));

    for i in 0..p.fns.len() {
        let f = &p.fns[i];

        if is_core(f, library) && own(f) && f.params[1..].iter().any(|(_, t)| holds_behind(p, t)) {
            let kept = flow::lending(&graph::build_open(p, f)).kept;
            p.fns[i].lending.kept.extend(kept.into_iter().filter(|k| k.inside));
        }

        let f = &p.fns[i];

        // In a Map of `&mut`, `remove` gives one back, and `get_mut` lends it.
        let is_map = matches!(f.params.first(), Some((_, t)) if matches!(t.strip(), Ty::Named(n, _) if n == CORE_MAP));

        if is_map && own(f) && has_mut(&f.ret) {
            let returned = flow::lending(&graph::build_open(p, f)).returned;

            if !returned.is_empty() {
                p.fns[i].lending.returned = returned;
            }
        }

        let f = &p.fns[i];

        if is_core(f, library) && f.params.iter().any(|(_, t)| calls_with_borrow(p, t)) {
            let found = flow::lending(&graph::build_open(p, f));
            let functions = f.params.iter().enumerate().filter(|(_, (_, t))| calls_with_borrow(p, t));
            let values = holding(p, f).into_iter().filter(|(i, _)| !matches!(f.params[*i].1.strip(), Ty::Fn(..)));
            let values: Vec<_> = values.flat_map(|(i, _)| [(i, false), (i, true)]).collect();
            let all = functions.flat_map(|(f, _)| values.iter().map(move |&(i, inside)| (f, i, inside)));
            let given = Some(all.chain(found.given.into_iter().flatten()).collect());
            let lending = &mut p.fns[i].lending;
            (lending.given, lending.brief) = (given, found.brief);
        }
    }

    for &i in &open {
        p.fns[i].lending = Lending { given: Some(BTreeSet::new()), ..Lending::default() };
    }

    let numbers = if p.dyns.is_empty() { HashMap::new() } else { numbers(p) };
    let alone = |p: &Program, f: &Function| match &f.body.kind {
        Kind::Dispatch(name, _) => of_any(p, &numbers, f, name),
        _ => flow::lending(&graph::build_open(p, f)),
    };
    // A function lends what the ones it calls lend.
    let (mut unknown, mut settled) = (BTreeSet::new(), BTreeSet::new());

    loop {
        let mut is_done = true;

        for &i in &open {
            let f = &p.fns[i];
            let mut found = alone(p, f);
            found.kept.extend(kept_behind_pointer(p, f));

            if f.params.iter().any(|(_, t)| matches!(t, Ty::RefMut(_)) && gives_borrow(p, t)) {
                found.together.extend(flow::together(&graph::build(p, f)));
            }

            if unknown.contains(&i) {
                found.returned.extend(anything(p, f));
            }

            if f.lending != found {
                p.fns[i].lending = found;
                is_done = false;
            }
        }

        if !is_done {
            continue;
        }

        // The rest comes from a Rust crate, or is never there.
        let is_unknown = |f: &Function| p.holds(&f.ret) && f.lending.returned.is_empty() && !anything(p, f).is_empty();
        let more: Vec<usize> = open.iter().copied().filter(|&i| is_unknown(&p.fns[i])).collect();

        if !more.is_empty() {
            unknown.extend(more);
            continue;
        }

        // Some only call one that wasn't known, and say more themselves now.
        let says = |i: &usize| !settled.contains(i) && !alone(p, &p.fns[*i]).returned.is_empty();
        let known: Vec<usize> = unknown.iter().copied().filter(says).collect();

        if known.is_empty() {
            break;
        }

        unknown.retain(|i| !known.contains(i));
        settled.extend(known);
    }
}

/// A method of a `dyn` can do what the method of any of its types does.
fn of_any(p: &Program, numbers: &HashMap<String, usize>, f: &Function, method: &str) -> Lending {
    let mut all = Lending { given: Some(BTreeSet::new()), ..Lending::default() };
    let Some(d) = p.dyns.iter().find(|d| d.ty == *f.params[0].1.strip()) else { return all };
    // If the type doesn't say that there are borrows in the value, they can't
    // last longer than the borrow of the value.
    let inside = |i, inside| inside && (i != 0 || p.holds(&d.ty));

    for (m, call) in d.impls.iter().flat_map(|i| d.methods.iter().zip(&i.1)).filter(|(m, _)| m.name == method) {
        let of = &p.fns[numbers[&call.0]].lending;
        all.returned.extend(of.returned.iter().map(|r| (r.0, inside(r.0, r.1))));
        all.kept.extend(of.kept.iter().map(|k| Kept { inside: inside(k.from, k.inside), ..*k }));
        all.brief.extend(&of.brief);
        all.together.extend(&of.together);

        match (&mut all.given, &of.given) {
            (Some(all), Some(of)) => all.extend(of.iter().map(|g| (g.0, g.1, inside(g.1, g.2)))),
            _ if m.params.iter().any(|t| calls_with_borrow(p, t)) => all.given = None,
            _ => {}
        }
    }

    all
}

/// Every borrow that a function could return.
fn anything(p: &Program, f: &Function) -> Vec<(usize, bool)> {
    let is_method = matches!(f.params.first(), Some((n, Ty::Ref(_) | Ty::RefMut(_))) if source_name(n) == Some("self"));
    holding(p, f).into_iter().filter(|(i, _)| *i == 0 || !is_method).collect()
}

/// Is it a function that is called with borrows?
fn calls_with_borrow(p: &Program, t: &Ty) -> bool {
    matches!(t.strip(), Ty::Fn(params, _) if params.iter().any(|t| p.holds(t)))
}
/// Is it a function that gives borrows?
fn gives_borrow(p: &Program, t: &Ty) -> bool {
    matches!(t.strip(), Ty::Fn(_, ret) if p.holds(ret))
}

/// Is it a borrow of a value with borrows?
fn holds_behind(p: &Program, t: &Ty) -> bool {
    matches!(t, Ty::Ref(t) if p.holds(t))
}

/// Does a `t` keep things behind a pointer or in a `Mutex`, where a shared borrow can
/// change them?
fn points(p: &Program, t: &Ty) -> bool {
    let is_shared = |t: &Ty| matches!(t, Ty::Ptr(..)) || matches!(t, Ty::Named(n, _) if MUTEX.contains(&n.as_str()));
    let kind = p.types.get(t).map(|d| &d.kind);
    matches!(kind, Some(TypeKind::Struct(fields)) if fields.iter().any(|f| is_shared(&f.ty) && p.holds(&f.ty)))
}

/// Does a `t` have a value in it that `points`, however deep?
fn leads_to_pointer(p: &Program, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
    match t {
        Ty::Vector(t) | Ty::Option(t) | Ty::Ref(t) | Ty::RefMut(t) => leads_to_pointer(p, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => leads_to_pointer(p, a, seen) || leads_to_pointer(p, b, seen),
        Ty::Tuple(ts) => ts.iter().any(|t| leads_to_pointer(p, t, seen)),
        Ty::Named(..) if seen.insert(t.clone()) => {
            points(p, t) || p.fields(t).iter().any(|f| leads_to_pointer(p, &f.ty, seen))
        }
        _ => false,
    }
}

/// `jobs.try_send job` keeps the job, though it only borrows the channel.
fn kept_behind_pointer(p: &Program, f: &Function) -> Vec<Kept> {
    let Some((this, Ty::Ref(of))) = f.params.first() else { return Vec::new() };
    let Ty::Named(_, stored) = &**of else { return Vec::new() };

    if source_name(this) != Some("self") || !points(p, of) {
        return Vec::new();
    }

    let is_kept = |t: &Ty| p.holds(t) && stored.contains(t);
    let all = f.params.iter().enumerate().skip(1).filter(|(_, (_, t))| is_kept(t));
    all.map(|(from, (_, t))| Kept { into: 0, behind: false, from, inside: !matches!(t, Ty::Ref(_)) }).collect()
}

/// The parameters with a borrow, and whether it is inside a value.
fn holding(p: &Program, f: &Function) -> Vec<(usize, bool)> {
    let all = f.params.iter().enumerate().filter(|(_, (_, t))| p.holds(t));
    all.map(|(i, (_, t))| (i, !matches!(t, Ty::Ref(_) | Ty::RefMut(_)))).collect()
}

pub fn is_core(f: &Function, library: &[Span]) -> bool {
    if !library.iter().any(|l| l.contains(&f.span.start)) {
        return false;
    }

    let of = |t: &Ty| match t.strip() {
        Ty::Named(n, _) => n.starts_with("Nozomi.Core.") || crate::link::BLOCK.contains(&n.as_str()),
        Ty::Map(..) => true,
        _ => false,
    };
    !f.generics.is_empty() || of(&f.ret) || f.params.first().is_some_and(|(_, t)| of(t))
}

fn of_core(p: &Program, f: &Function) -> Lending {
    let mut lending = Lending::default();
    let first = f.params.first().map(|(_, t)| t);

    if p.holds(&f.ret) {
        lending.returned = match first {
            // `remove` gives a value back, and `at_mut` lends it.
            Some(Ty::RefMut(of)) => [(0, p.holds(of) && !has_mut(&f.ret))].into(),
            // `clone` makes a new value, and `get` lends one. `split` lends parts of a text.
            Some(Ty::Ref(of)) => [(0, p.holds(of) && !matches!(f.ret, Ty::Ref(_) | Ty::Option(_)))].into(),
            // Functions come next.
            _ => holding(p, f).into_iter().filter(|(i, _)| !matches!(f.params[*i].1.strip(), Ty::Fn(..))).collect(),
        };
        let functions = f.params.iter().enumerate().filter(|(_, (_, t))| gives_borrow(p, t));
        lending.returned.extend(functions.map(|(i, _)| (i, true)));
    }

    let Some(Ty::RefMut(of)) = first.filter(|_| f.generics.is_empty()) else { return lending };
    let Ty::Named(_, stored) = &**of else { return lending };

    for (from, (_, t)) in f.params.iter().enumerate().skip(1) {
        // `insert` keeps a key that is a borrow. `remove` only looks at one.
        let is_kept = !matches!(t, Ty::Ref(_)) || stored.contains(t) || gives_borrow(p, t);

        if p.holds(of) && p.holds(t) && is_kept {
            let is_borrow = matches!(t, Ty::Ref(_)) || matches!(t, Ty::RefMut(_)) && stored.contains(t);
            let inside = !is_borrow || gives_borrow(p, t);
            lending.kept.insert(Kept { into: 0, behind: false, from, inside });
        }
    }

    lending
}

fn has_mut(t: &Ty) -> bool {
    match t {
        Ty::RefMut(_) => true,
        Ty::Option(t) => has_mut(t),
        _ => false,
    }
}
