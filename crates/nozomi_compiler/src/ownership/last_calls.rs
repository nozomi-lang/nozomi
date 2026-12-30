//! Finds the calls that a function makes of itself as its last step. Such a call needs no room
//! on the stack: the function starts again with the new arguments, as a loop does.
//!
//! It stays a call if that would end something too early: what an argument borrows, or a value
//! whose end somebody can see, such as a file or a lock.

use super::graph::{self, Act, Graph, Returned};
use super::{each_own, flow};
use crate::ast::Span;
use crate::core::*;
use nozomi_syntax::table::{HashMap, HashSet, New};

/// The types of the library whose end only gives memory back.
const MEMORY: [&str; 5] = ["Block", "Nozomi.Block", "Pool", "Nozomi.Pool", "Nozomi.Core.Entries"];

pub fn find(p: &mut Program, library: &[Span]) {
    for (i, found) in each_own(p, library, in_function) {
        p.fns[i].last_calls = found;
    }
}

/// The ones that are a loop for every type that a generic function is called with.
pub fn in_all(p: &Program) -> HashSet<Span> {
    let mut all: HashSet<Span> = p.fns.iter().flat_map(|f| f.last_calls.iter().cloned()).collect();

    if !all.is_empty() {
        for f in p.fns.iter() {
            each_last_call(f, &mut |e, _| {
                if !f.last_calls.contains(&e.span) {
                    all.remove(&e.span);
                }
            });
        }
    }

    all
}

/// The calls of `f` that become a loop, and the parameters that those change.
pub(crate) fn loops_of(f: &Function) -> (Vec<&Expr>, Vec<usize>) {
    let mut calls = Vec::new();
    let mut changed: Vec<bool> = vec![false; f.params.len()];

    if !f.last_calls.is_empty() {
        each_last_call(f, &mut |e, xs| {
            if f.last_calls.contains(&e.span) {
                calls.push(e);
                (0..xs.len()).for_each(|i| changed[i] |= !is_same(&xs[i], &f.params[i]));
            }
        });
    }

    (calls, (0..f.params.len()).filter(|i| changed[*i]).collect())
}

fn in_function(p: &Program, i: usize) -> HashSet<Span> {
    let f = &p.fns[i];
    let mut calls = HashSet::new();

    if f.is_async {
        return calls;
    }

    each_last_call(f, &mut |e, xs| {
        if f.params.iter().zip(xs).all(|(param, x)| is_same(x, param) || !is_fixed(p, &param.1, &mut Vec::new())) {
            calls.insert(e.span.clone());
        }
    });

    if calls.is_empty() {
        return calls;
    }

    // Most often, there is nothing in the way of any of them.
    if let Some(found) = that_can_loop(p, f, &calls) {
        return found;
    }

    calls.iter().filter_map(|call| that_can_loop(p, f, &HashSet::from_iter([call.clone()]))).flatten().collect()
}

/// Every call of itself with nothing to do after it.
fn each_last_call<'f>(f: &'f Function, found: &mut dyn FnMut(&'f Expr, &'f [Expr])) {
    let mut found = |e: &'f Expr| match &e.kind {
        Kind::Call(name, xs) if *name == f.name => found(e, xs),
        _ => {}
    };
    each_last(&f.body, f.ret == Ty::Unit, &mut found);
}

/// Every expression that gives the function its result, where `e` does.
fn each_last<'f>(e: &'f Expr, is_unit: bool, found: &mut dyn FnMut(&'f Expr)) {
    match &e.kind {
        Kind::Block(stmts, Some(last)) => {
            stmts.iter().for_each(|s| each_return(s, is_unit, found));
            each_last(last, is_unit, found);
        }
        Kind::Block(stmts, None) => {
            let Some((last, before)) = stmts.split_last() else { return };
            before.iter().for_each(|s| each_return(s, is_unit, found));

            match last {
                Stmt::Expr(x) if is_unit => each_last(x, is_unit, found),
                s => each_return(s, is_unit, found),
            }
        }
        Kind::If(_, then, other) => {
            each_last(then, is_unit, found);
            other.iter().for_each(|x| each_last(x, is_unit, found));
        }
        Kind::Match(_, arms) => arms.iter().for_each(|arm| each_last(&arm.body, is_unit, found)),
        Kind::Return(x) | Kind::And(_, x) | Kind::Or(_, x) => each_last(x, is_unit, found),
        _ => found(e),
    }
}

/// The same for each `return` in a statement.
fn each_return<'f>(s: &'f Stmt, is_unit: bool, found: &mut dyn FnMut(&'f Expr)) {
    match s {
        Stmt::Let { value, else_, .. } => {
            returns_in(value, is_unit, found);
            else_.iter().for_each(|x| returns_in(x, is_unit, found));
        }
        Stmt::For { body, .. } | Stmt::While(_, body) | Stmt::Expr(body) => returns_in(body, is_unit, found),
        Stmt::Assign(..) | Stmt::Update(..) => {}
    }
}

fn returns_in<'f>(e: &'f Expr, is_unit: bool, found: &mut dyn FnMut(&'f Expr)) {
    match &e.kind {
        Kind::Return(x) => each_last(x, is_unit, found),
        Kind::Block(stmts, last) => {
            stmts.iter().for_each(|s| each_return(s, is_unit, found));
            last.iter().for_each(|x| returns_in(x, is_unit, found));
        }
        Kind::If(_, then, other) => {
            returns_in(then, is_unit, found);
            other.iter().for_each(|x| returns_in(x, is_unit, found));
        }
        Kind::Match(_, arms) => arms.iter().for_each(|arm| returns_in(&arm.body, is_unit, found)),
        _ => {}
    }
}

/// Does the parameter only get what it already has?
fn is_same(x: &Expr, (name, ty): &(String, Ty)) -> bool {
    fn is_param(x: &Expr, name: &str) -> bool {
        match &x.kind {
            Kind::Local(n) => n == name,
            Kind::Move(x) | Kind::Ref(x) | Kind::RefMut(x) | Kind::Deref(x) => is_param(x, name),
            Kind::Copy(x) => is_plain(&x.ty) && is_param(x, name),
            _ => false,
        }
    }
    x.ty == *ty && is_param(x, name)
}

fn is_plain(t: &Ty) -> bool {
    matches!(t, Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Lanes(..) | Ty::Ref(_) | Ty::Fn(..))
}

/// Does Rust want the borrows in it to last exactly as long as those that the first call gave?
/// Another value has others.
fn is_fixed(p: &Program, t: &Ty, seen: &mut Vec<Ty>) -> bool {
    match t {
        Ty::RefMut(t) => p.holds(t),
        Ty::Stored(f) => matches!(&**f, Ty::Fn(ps, ret) if p.holds(ret) || ps.iter().any(|t| p.holds(t))),
        Ty::Fn(..) | Ty::Future(_) | Ty::Tasks(_) | Ty::Lazy(_) => true,
        Ty::Vector(t) | Ty::Option(t) | Ty::Ref(t) => is_fixed(p, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => is_fixed(p, a, seen) || is_fixed(p, b, seen),
        Ty::Tuple(ts) => ts.iter().any(|t| is_fixed(p, t, seen)),
        Ty::Named(..) if !p.kept_in(t).is_empty() => true,
        Ty::Named(n, _) if n.starts_with("Rust.") => p.holds(t),
        Ty::Named(..) if !seen.contains(t) => {
            seen.push(t.clone());
            p.fields(t).iter().any(|f| is_fixed(p, &f.ty, seen))
        }
        _ => false,
    }
}

/// Those of `calls` that can be a loop, or nothing if one of them would let an argument borrow
/// what is gone. It asks what would be wrong if the function returned the arguments.
fn that_can_loop(p: &Program, f: &Function, calls: &HashSet<Span>) -> Option<HashSet<Span>> {
    let mut trial = f.clone();
    return_arguments(&mut trial.body, &f.name, calls);
    let graph = graph::build_returned(p, &trial);

    if !graph.errors.is_empty() || !flow::errors(&graph).0.is_empty() {
        return None;
    }

    let mut can = calls.clone();
    let mut seen = HashMap::new();
    let mut is_seen = |l: usize| {
        let local = &graph.locals[l];
        let owns = local.function.owns || local.function.moves.is_some();
        owns || *seen.entry(local.ty.clone()).or_insert_with(|| has_visible_end(p, &local.ty, &mut Vec::new()))
    };
    let seen: HashSet<usize> = (0..graph.locals.len()).filter(|l| is_seen(*l)).collect();

    if seen.is_empty() {
        return Some(can);
    }

    let moved = surely_moved(&graph);

    for Returned { call, at, left, made } in graph.returned.iter().filter(|r| calls.contains(&r.call)) {
        let is_left = |l: &usize| seen.contains(l) && !moved[*at].as_ref().is_some_and(|moved| moved.contains(l));

        if left.iter().any(is_left) || made.clone().any(|l| seen.contains(&l)) {
            can.remove(call);
        }
    }

    Some(can)
}

fn return_arguments(e: &mut Expr, name: &str, calls: &HashSet<Span>) {
    if calls.contains(&e.span) && matches!(&e.kind, Kind::Call(to, _) if to == name) {
        let Kind::Call(_, mut xs) = std::mem::replace(&mut e.kind, Kind::Unit) else { unreachable!("just seen") };

        if graph::is_early(&xs) {
            xs.rotate_left(1);
        }

        let ty = Ty::Tuple(xs.iter().map(|x| x.ty.clone()).collect());
        e.kind = Kind::Return(Box::new(Expr { kind: Kind::Tuple(xs), ty, span: e.span.clone() }));
        return;
    }

    e.parts(&mut |x| return_arguments(x, name, calls));
}

/// Can somebody see when a value of this type ends?
fn has_visible_end(p: &Program, t: &Ty, seen: &mut Vec<Ty>) -> bool {
    match t {
        Ty::Stored(_) | Ty::Future(_) | Ty::Tasks(_) | Ty::Lazy(_) | Ty::Param(_) => true,
        Ty::Vector(t) | Ty::Option(t) => has_visible_end(p, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => has_visible_end(p, a, seen) || has_visible_end(p, b, seen),
        Ty::Tuple(ts) => ts.iter().any(|t| has_visible_end(p, t, seen)),
        Ty::Named(n, _) if n.starts_with("Rust.") => true,
        Ty::Named(..) if p.dyns.iter().any(|d| d.ty == *t) => true,
        Ty::Named(n, _) if !seen.contains(t) => {
            seen.push(t.clone());
            let drop = p.types.get(t).and_then(|t| p.fns.get(t.drop.as_ref()?));
            let only_frees = drop.is_some_and(|f| f.written.is_none()) && MEMORY.contains(&n.as_str());
            drop.is_some() && !only_frees || p.fields(t).iter().any(|f| has_visible_end(p, &f.ty, seen))
        }
        _ => false,
    }
}

/// The variables that were moved before each step, whichever way led there. Nothing for a step
/// that is never reached.
fn surely_moved(graph: &Graph) -> Vec<Option<HashSet<usize>>> {
    let nodes = &graph.bodies.last().expect("the function's own body").nodes;
    let mut before: Vec<Option<HashSet<usize>>> = vec![None; nodes.len()];
    before[0] = Some(HashSet::new());
    let mut work = vec![0];

    while let Some(i) = work.pop() {
        let mut moved = before[i].clone().expect("only reached steps are in `work`");

        match &nodes[i].act {
            Act::Move(place) if place.path.is_empty() && !nodes[i].is_inside => drop(moved.insert(place.local)),
            Act::Write(place) if place.path.is_empty() => drop(moved.remove(&place.local)),
            Act::Start(local) => drop(moved.remove(local)),
            _ => {}
        }

        for &next in &nodes[i].next {
            let is_new = match &mut before[next] {
                Some(old) => {
                    let count = old.len();
                    old.retain(|l| moved.contains(l));
                    old.len() < count
                }
                empty => {
                    *empty = Some(moved.clone());
                    true
                }
            };

            if is_new {
                work.push(next);
            }
        }
    }

    before
}
