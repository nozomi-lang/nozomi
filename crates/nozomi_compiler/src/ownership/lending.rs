//! Which borrows a function returns, and which ones it keeps in something
//! that a borrowed parameter leads to.
//!
//! The steps of the function tell. The ones that work with pointers don't, such
//! as those of `std/core`, so a rule about their types does.

use super::{flow, graph};
use crate::ast::Span;
use crate::core::*;
use crate::link::{CORE_MAP, MUTEX};
use crate::lower::{source_name, TAKES_AGAIN};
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
            t => has_behind(p, t) || graph::has_channel(p, t),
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
    let with_types = |p: &Program, f: &Function, is_unknown: bool| {
        let mut found = alone(p, f);
        found.kept.extend(kept_behind_pointer(p, f));

        // To Rust, a chain has all types in it that the function is called with.
        if matches!(f.ret, Ty::Lazy(_)) {
            let chains = f.params.iter().enumerate().filter(|(_, (_, t))| matches!(t, Ty::Lazy(_)));
            found.returned.extend(chains.map(|(i, _)| (i, true)));
        }

        if f.params.iter().any(|(_, t)| matches!(t, Ty::RefMut(_)) && gives_borrow(p, t)) {
            found.together.extend(flow::together(&graph::build(p, f)));
        }

        if is_unknown {
            found.returned.extend(anything(p, f));
        }

        found
    };
    // A function lends what the ones it calls lend. So after the first time, only the callers of
    // one that lends something else now can change.
    let callers = callers(p, &open);
    let mut again: BTreeSet<usize> = open.iter().copied().collect();
    let (mut unknown, mut settled) = (BTreeSet::new(), BTreeSet::new());

    loop {
        let mut is_done = true;

        for &i in &open {
            let is_needed = again.remove(&i);

            if !is_needed && TAKES_AGAIN && !cfg!(debug_assertions) {
                continue;
            }

            let f = &p.fns[i];
            let found = with_types(p, f, unknown.contains(&i));

            if f.lending != found {
                debug_assert!(is_needed, "`{}` lends something else, and nothing that it calls does", f.name);
                p.fns[i].lending = found;
                again.extend(callers.get(&i).into_iter().flatten());
                is_done = false;
            }
        }

        if !is_done {
            continue;
        }

        // The rest comes from where the steps don't say it, or is never there.
        let is_unknown = |f: &Function| {
            let says_nothing = p.holds(&f.ret) && f.lending.returned.is_empty();
            let can_be_there = || !f.generics.is_empty() || brings_unseen(p, &f.body, library);
            says_nothing && can_be_there() && !anything(p, f).is_empty()
        };
        let more: Vec<usize> = open.iter().copied().filter(|&i| is_unknown(&p.fns[i])).collect();

        if !more.is_empty() {
            again.extend(&more);
            unknown.extend(more);
            continue;
        }

        // Some only call one that wasn't known, and say more themselves now.
        let says = |i: &usize| !settled.contains(i) && !alone(p, &p.fns[*i]).returned.is_empty();
        let known: Vec<usize> = unknown.iter().copied().filter(says).collect();

        if known.is_empty() {
            break;
        }

        again.extend(&known);
        unknown.retain(|i| !known.contains(i));
        settled.extend(known);
    }
}

/// For each of these functions, the ones of them that call it.
fn callers(p: &Program, open: &[usize]) -> HashMap<usize, Vec<usize>> {
    let numbers: HashMap<&str, usize> = open.iter().map(|&i| (p.fns[i].name.as_str(), i)).collect();
    let mut callers: HashMap<usize, Vec<usize>> = HashMap::new();

    for &i in open {
        let f = &p.fns[i];
        let mut called = Vec::new();

        // Any method of any type: a `dyn` doesn't say more.
        if let Kind::Dispatch(..) = &f.body.kind {
            called.extend(p.dyns.iter().flat_map(|d| &d.impls).flat_map(|i| &i.1).map(|(name, _)| name.as_str()));
        }

        add_calls(&f.body, &mut called);

        for of in called.iter().filter_map(|name| numbers.get(name)) {
            callers.entry(*of).or_default().push(i);
        }
    }

    callers
}

fn add_calls<'p>(e: &'p Expr, all: &mut Vec<&'p str>) {
    if let Kind::Call(name, _) = &e.kind {
        all.push(name);
    }

    e.parts_ref(&mut |x| add_calls(x, all));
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

/// Does this get a borrow from something that doesn't say where it is from? A crate can do that,
/// and so can the library's core, which works with pointers.
fn brings_unseen(p: &Program, e: &Expr, library: &[Span]) -> bool {
    let is_unseen = match &e.kind {
        Kind::Rust(f, xs) => {
            let says = |i: usize| xs.get(i).is_some_and(|x| p.holds(&x.ty));
            p.holds(&e.ty) && !f.lends.iter().any(|l| says(l.0))
        }
        Kind::Call(name, _) => {
            let says_nothing = |f: &Function| is_core(f, library) && f.lending.returned.is_empty();
            p.holds(&e.ty) && p.fns.get(name).is_none_or(says_nothing)
        }
        Kind::CallValue(..) | Kind::Await(_) | Kind::Scope(..) => p.holds(&e.ty),
        Kind::Std(name, _) => name.starts_with("ptr."),
        Kind::InRust { .. } | Kind::C(_) | Kind::Dispatch(..) => true,
        _ => false,
    };
    let mut found = is_unseen;
    e.parts_ref(&mut |x| found = found || brings_unseen(p, x, library));
    found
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

/// Does a `t` have a value in it that `points` or is of a Rust crate, however deep?
fn leads_to_pointer(p: &Program, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
    match t {
        Ty::Vector(t) | Ty::Option(t) | Ty::Ref(t) | Ty::RefMut(t) => leads_to_pointer(p, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => leads_to_pointer(p, a, seen) || leads_to_pointer(p, b, seen),
        Ty::Tuple(ts) => ts.iter().any(|t| leads_to_pointer(p, t, seen)),
        Ty::Named(n, _) if n.starts_with("Rust.") => true,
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
    all.map(|(from, (_, t))| Kept { into: 0, behind: false, from, inside: !matches!(t, Ty::Ref(_)), through: true })
        .collect()
}

/// The parameters with a borrow, and whether it is inside a value.
fn holding(p: &Program, f: &Function) -> Vec<(usize, bool)> {
    let all = f.params.iter().enumerate().filter(|(_, (_, t))| p.holds(t));
    all.map(|(i, (_, t))| (i, !matches!(t, Ty::Ref(_) | Ty::RefMut(_)))).collect()
}

pub fn is_core(f: &Function, library: &[Span]) -> bool {
    library.iter().any(|l| l.contains(&f.span.start))
        && says_by_types(&f.generics, f.params.first().map(|p| &p.1), &f.ret)
}

/// Do the types of a function of the library say what it lends?
pub fn says_by_types(generics: &[(String, Vec<String>)], first: Option<&Ty>, ret: &Ty) -> bool {
    let of = |t: &Ty| match t.strip() {
        Ty::Named(n, _) => n.starts_with("Nozomi.Core.") || crate::link::BLOCK.contains(&n.as_str()),
        Ty::Map(..) => true,
        _ => false,
    };
    !generics.is_empty() || of(ret) || first.is_some_and(of)
}

/// The body of such a function reads memory through a pointer, so its types have to say what
/// its result borrows. `rustc` believes that.
fn of_core(p: &Program, f: &Function) -> Lending {
    let mut lending = Lending::default();
    let first = f.params.first().map(|(_, t)| t);

    if p.holds(&f.ret) {
        let gives_kept = |of| p.holds(of) && !f.writes_borrow && !has_own_borrow(p, &f.ret, &types_inside(p, of));
        lending.returned = match first {
            // `remove` gives a value back, and `at_mut` lends it.
            Some(Ty::RefMut(of)) => [(0, gives_kept(of) && !has_mut(&f.ret))].into(),
            // `clone` makes a new value, and `get` lends one. `split` lends parts of a text.
            Some(Ty::Ref(of)) => [(0, gives_kept(of) && !matches!(f.ret, Ty::Ref(_) | Ty::Option(_)))].into(),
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
            lending.kept.insert(Kept { into: 0, behind: false, from, inside, through: true });
        }
    }

    lending
}

/// Is there a type in this one with a `&` of its own, as the `item: &T` of a `Seen<T>`? Those in
/// `kept` have come from the first argument with all that they hold.
fn has_own_borrow(p: &Program, t: &Ty, kept: &HashSet<Ty>) -> bool {
    let each = |t: &Ty| has_own_borrow(p, t, kept);

    match t {
        t if kept.contains(t) => false,
        Ty::Vector(t) | Ty::Option(t) => each(t),
        Ty::Map(a, b) | Ty::Result(a, b) => each(a) || each(b),
        Ty::Tuple(ts) => ts.iter().any(each),
        Ty::Named(_, args) => args.iter().any(each) || lends_beside(p, t, args, &mut HashSet::new()),
        _ => false,
    }
}
/// Is there a borrow in this type that isn't in one of the `args`?
fn lends_beside(p: &Program, t: &Ty, args: &[Ty], seen: &mut HashSet<Ty>) -> bool {
    let mut each = |t: &Ty| lends_beside(p, t, args, seen);

    match t {
        t if args.contains(t) => false,
        Ty::Ref(_) | Ty::RefMut(_) => true,
        Ty::Vector(t) | Ty::Option(t) => each(t),
        Ty::Map(a, b) | Ty::Result(a, b) => each(a) || each(b),
        Ty::Tuple(ts) => ts.iter().any(each),
        Ty::Named(..) if seen.insert(t.clone()) => p.fields(t).iter().any(|f| lends_beside(p, &f.ty, args, seen)),
        _ => false,
    }
}
/// What a `t` has for its type parameters, and all that is in there.
fn types_inside(p: &Program, t: &Ty) -> HashSet<Ty> {
    let mut found = HashSet::new();
    let mut work = arguments(t);

    while let Some(t) = work.pop() {
        if found.insert(t.clone()) {
            work.extend(arguments(&t));
            work.extend(p.fields(&t).iter().map(|f| f.ty.clone()));
        }
    }

    found
}
fn arguments(t: &Ty) -> Vec<Ty> {
    match t {
        Ty::Vector(t) | Ty::Option(t) | Ty::Ref(t) | Ty::RefMut(t) => vec![(**t).clone()],
        Ty::Map(a, b) | Ty::Result(a, b) => vec![(**a).clone(), (**b).clone()],
        Ty::Tuple(ts) | Ty::Named(_, ts) => ts.clone(),
        _ => vec![],
    }
}

fn has_mut(t: &Ty) -> bool {
    match t {
        Ty::RefMut(_) => true,
        Ty::Option(t) => has_mut(t),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::of_core;
    use crate::core::Ty;
    use crate::lower::has_borrow;
    use nozomi_syntax::ast::{FnDef, Receiver, Stmt, Type};

    /// Each shape that a function of the library can have. This one has no pointers, so what
    /// its functions lend is known from their bodies too.
    const SHELF: &str = r#"
struct Label deriving Clone
  word: &String

struct Seen<T>
  item: &T
  at: usize

struct Shelf<K, T>
  keys: Vector<K>
  items: Vector<T>
  last: T?

impl<K, T> Shelf<K, T>
  let whole &self : &T = &self.items[0]
  let maybe &self : &T? = self.items.first
  let pair &self : (usize, &T) = (1, &self.items[0])
  let both &self : (&K, &T) = (&self.keys[0], &self.items[0])
  let deep &self : (usize, (&K, &T)?)? = Some (1, Some (&self.keys[0], &self.items[0]))
  let list &self : Vector<&T> = [&self.items[0]]
  let seen &self : Seen<T> = Seen { item: &self.items[0], at: 0 }
  let unwritten &self = Seen { item: &self.items[0], at: 0 }
  let unwritten_pair &self = (1usize, Seen { item: &self.items[0], at: 0 })
  let result &self : Result<&T, String> = Ok &self.items[0]
  let changed &mut self : &T = &self.items[0]
  let changed_pair &mut self : (usize, &T) = (1, &self.items[0])
  let changed_maybe &mut self : &T? = self.items.first
  let lent &mut self : &mut T = &mut self.items[0]
  let lent_pair &mut self : (usize, &mut T) = (1, &mut self.items[0])
  let taken &mut self : T? = self.items.pop
  let taken_pair &mut self : (usize, T?) = (1, self.items.pop)
  let taken_last &mut self = self.last.take
  let taken_key &mut self : K? = self.keys.pop
  let of_other &self (other: &K) : (&T, usize) = (&self.items[0], self.keys.len)
"#;

    const NAMES: &str = "whole maybe pair both deep list seen unwritten unwritten_pair result changed changed_pair \
        changed_maybe lent lent_pair taken taken_pair taken_last taken_key";

    fn main(key: &str, item: &str) -> String {
        let calls: String = NAMES.split_whitespace().map(|name| format!("  _ = shelf.{name}\n")).collect();
        format!(
            r#"
let main () =
  let text = "a".upper
  let key = {key}
  let mut shelf = Shelf {{ keys: [{key}], items: [{item}], last: None }}
  _ = shelf.of_other key
{calls}"#
        )
    }

    #[test]
    fn the_rule_for_the_library_never_misses_a_borrow() {
        let kept = [
            ("&text", "&text"),
            // Is a `&String` in a result a key, or is an item lent?
            ("&text", "text.clone"),
            ("(1u32, &text)", "text.clone"),
            ("[&text]", "[&text]"),
            // Its `&` came along with it.
            ("Label { word: &text }", "Label { word: &text }"),
            ("Label { word: &text }", "text.clone"),
        ];

        for (key, item) in kept {
            let source = format!("{SHELF}{}", main(key, item));
            let translated = crate::build::with_notes("main.nz", &source);
            let program = translated.unwrap_or_else(|_| panic!("the program is right")).program;
            let is_own = |t: &Ty| matches!(t.strip(), Ty::Named(n, _) if n == "Shelf");
            let own = program.fns.iter().filter(|f| f.params.first().is_some_and(|(_, t)| is_own(t)));
            let mut count = 0;

            for f in own.filter(|f| !f.lending.returned.is_empty()) {
                let (found, rule) = (&f.lending.returned, of_core(&program, f).returned);
                let is_known = |&(from, inside): &(usize, bool)| {
                    rule.contains(&(from, false)) || inside && rule.contains(&(from, true))
                };
                assert!(found.iter().all(is_known), "{} for {key}, {item}: {found:?}, not {rule:?}", f.name);
                // What comes out as it was kept needs only what is inside it.
                let is_moved = f.name.contains("taken");
                assert!(!is_moved || !rule.contains(&(0, false)), "{} for {key}, {item}: {rule:?}", f.name);
                count += 1;
            }

            assert!(count >= 14, "only {count} functions lend something");
        }
    }

    /// `of_core` says that a `&` in a result borrows from the first argument, and `rustc` believes
    /// it. So this reads each function of the files that have pointers.
    #[test]
    fn what_the_library_lends_is_in_its_first_argument() {
        let mut others = Vec::new();
        let mut count = 0;

        for (path, text) in crate::link::embedded_std_files() {
            if !path.ends_with(".nz") || !text.contains("unsafe") {
                continue;
            }

            for f in functions(text) {
                let Some(ret) = f.ret.as_ref().filter(|ret| has_borrow(ret)) else { continue };
                assert!(matches!(f.receiver, Some(Receiver::Ref | Receiver::RefMut)), "{path}: {}", f.name);
                let lent = lent_types(ret);
                let is_lent = |t: &Type| lent_types(t).iter().any(|t| lent.contains(t));

                if f.params.iter().filter_map(|p| p.ty.as_ref()).any(is_lent) {
                    others.push(f.name);
                }

                count += 1;
            }
        }

        assert!(count >= 17, "only {count} functions");
        // The parts of a text are never parts of the separator.
        assert_eq!(others, ["split"], "does the result borrow from an argument after the first?");
    }
    fn functions(text: &str) -> Vec<FnDef> {
        let (file, errors) = nozomi_syntax::parser::parse_file(text);
        assert!(errors.is_empty());
        let mut items = file.items;
        let mut out = Vec::new();

        while let Some(item) = items.pop() {
            match item {
                Stmt::Fns { fns, .. } => out.extend(fns),
                Stmt::Impl(i) => items.extend(i.items),
                _ => {}
            }
        }

        out
    }
    /// The first name after each `&`.
    fn lent_types(t: &Type) -> Vec<String> {
        let shown = crate::print::ty(t).replace("&mut ", "&");
        let name = |t: &str| t.chars().take_while(|c| c.is_alphanumeric()).collect();
        shown.split('&').skip(1).map(name).collect()
    }
}
