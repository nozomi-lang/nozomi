//! The methods of a Map, a SortedMap and a Set that lend what is in it, or give it away.

use super::library::{collect, lazy, step};
use super::text_parts::{has_borrow_in, lent_list};
use super::*;
use crate::fix::Edit;

/// The elements of a list that this makes, or the ones of a Set.
fn element(t: &Ty) -> Option<&Ty> {
    match t.strip() {
        Ty::Vector(t) => Some(t),
        Ty::Named(_, of) => of.first(),
        _ => None,
    }
}

/// Is this a variable that has the value itself, and no borrow of it?
fn is_own(e: &Expr) -> bool {
    matches!(e.kind, Kind::Local(_)) && !matches!(e.ty, Ty::Ref(_) | Ty::RefMut(_))
}
/// Is this a value of its own that nothing uses after it?
fn is_given(e: &Expr) -> bool {
    !is_place(e) && !matches!(e.ty, Ty::Ref(_) | Ty::RefMut(_))
}

/// Does this change the variable, or move it?
fn changes(e: &mut Expr, name: &str) -> bool {
    let is_of = |place: &Expr| root(place) == Some(name);
    let mut found = match &e.kind {
        Kind::RefMut(place) | Kind::Move(place) => is_of(place),
        Kind::Block(stmts, _) => stmts.iter().any(|s| match s {
            Stmt::Assign(place, _) | Stmt::Update(place, ..) => is_of(place),
            _ => false,
        }),
        _ => false,
    };
    e.parts(&mut |x| found = found || changes(x, name));
    found
}
/// Is this the function of `.map .clone`, or of `.map fun (a, b) -> (a.clone, b)`?
fn only_copies(e: &Expr) -> bool {
    match &e.kind {
        Kind::Local(_) => true,
        Kind::Closure { body: x, .. } | Kind::Ref(x) | Kind::Deref(x) | Kind::Copy(x) | Kind::Move(x) => only_copies(x),
        Kind::Field(x, _) => only_copies(x),
        Kind::Tuple(xs) => xs.iter().all(only_copies),
        Kind::Std("clone" | "items.collect" | "items.borrowed" | "steps.map", xs) => xs.iter().all(only_copies),
        Kind::Call(name, xs) => source_name(name) == Some("clone") && xs.iter().all(only_copies),
        Kind::Block(stmts, Some(last)) => {
            stmts.iter().all(|s| matches!(s, Stmt::Let { value, else_: None, .. } if only_copies(value)))
                && only_copies(last)
        }
        _ => false,
    }
}
/// The Map, the SortedMap or the Set that `ages.keys` borrows from.
pub(super) fn lent_map(step: &Expr) -> Option<&Expr> {
    match &step.kind {
        Kind::Ref(map) => Some(map),
        Kind::Std("steps.keys" | "steps.values" | "steps.entries" | "steps.next", xs) | Kind::Call(_, xs) => {
            lent_map(xs.first()?)
        }
        _ => None,
    }
}

impl<'a> Lowerer<'a> {
    /// A loop over `ages.keys |> .map .clone` can change `ages`: it goes over a list of the
    /// copies then. The same goes for keys that are numbers.
    pub(super) fn list_copies(&self, stmt: &mut Stmt) {
        let Stmt::For { iter: Iter::Items(steps), body, .. } = stmt else { return };
        let Some(name) = lent_list(steps).and_then(root).map(String::from) else { return };

        // How far inside the first step is that has only copies.
        let (mut at, mut depth, mut found) = (&*steps, 0, None);

        while let Kind::Std(name, xs) = &at.kind {
            let is_copied = match *name {
                "steps.map" => only_copies(&xs[1]),
                "steps.keys" | "steps.values" | "steps.entries" => element(&at.ty).is_some_and(|t| self.is_copy(t)),
                _ => false,
            };

            if is_copied && element(&at.ty).is_some_and(|t| !has_borrow_in(t)) {
                found = Some(depth);
            }

            let Some(from) = xs.first() else { break };
            (at, depth) = (from, depth + 1);
        }

        let Some(depth) = found.filter(|_| changes(body, &name)) else { return };
        let mut first = steps;

        for _ in 0..depth {
            let Kind::Std(_, xs) = &mut first.kind else { unreachable!("a step") };
            first = &mut xs[0];
        }

        let (ty, span) = (first.ty.clone(), first.span.clone());
        let list = collect(std::mem::replace(first, unit(&span)));
        *first = ex(Kind::Std("items.owned", vec![list]), ty, &span);
    }

    pub(super) fn is_set(&self, t: &Ty) -> bool {
        matches!(t, Ty::Named(n, _) if self.t.set.as_ref() == Some(n))
    }

    /// Does this method of a Map, a SortedMap or a Set lend what is in it?
    pub(super) fn lends_entries(&self, of: &Ty, name: &str, args: &Args<'a>) -> bool {
        match name {
            "to_vector" if self.is_set(of) => args.is_empty(),
            "union" | "intersection" | "difference" if self.is_set(of) => args.len() == 1,
            "keys" | "values" | "to_vector" => args.is_empty() && self.entries_of(of).is_some(),
            "top" => args.len() == 1 && matches!(of, Ty::Map(..)),
            _ => false,
        }
    }

    pub(super) fn entries_method(&mut self, recv: Expr, name: &str, args: Args<'a>, span: &Span) -> Expr {
        let is_last = is_own(&recv) && self.last_steps.contains(span);

        if matches!(name, "union" | "intersection" | "difference") {
            let other = self.arg(&args[0].1, None);
            return self.set_of_both(recv, name, other, is_last, span);
        }

        if is_last {
            let given = self.take(recv);
            let call = |l: &mut Self, args| l.entries_method(given, name, args, span);
            return if name == "top" { self.count_first(args, span, call) } else { call(self, args) };
        }

        let entries = self.entries(recv, span);

        match name {
            "keys" => self.each_part(entries, 0, span),
            "values" => self.each_part(entries, 1, span),
            "top" => {
                let count = self.arg_as(&args[0].1, &Ty::Int("usize"));
                let ty = entries.ty.clone();
                let Some(pair) = element(&ty).cloned() else { unreachable!("pairs") };
                let items = self.items(entries, &pair).0;
                ex(Kind::Std("items.top_values", vec![items, count]), ty, span)
            }
            _ => entries,
        }
    }

    /// The items of a Set, or the entries of a map as pairs. They are borrows if it stays.
    pub(super) fn entries(&mut self, of: Expr, span: &Span) -> Expr {
        let t = of.ty.strip().clone();

        if let Ty::Map(k, v) = &t {
            let is_given = is_given(&of);
            let seen = |l: &Self, t: &Ty| if is_given || l.is_copy(t) { t.clone() } else { t.clone().by_ref() };
            let entry = Ty::Tuple(vec![seen(self, k), seen(self, v)]);
            let of = if is_given { of } else { self.borrow(of) };
            return step("steps.entries", vec![of], entry, span);
        }

        if !is_given(&of) {
            let items = self.own_items(of).expect("the library has an `iter` for it");
            let Ty::Vector(item) = items.ty.clone() else { unreachable!("a list") };
            return step("steps.entries", vec![lazy(items)], *item, span);
        }

        let Ty::Named(n, args) = &t else { unreachable!("a map or a Set") };
        let item = if self.is_set(&t) { args[0].clone() } else { Ty::Tuple(args.clone()) };
        let ty = vector(item);
        self.library_method(n, "given", vec![of], vec![t.clone()], &ty.clone(), ty, span)
    }

    /// The keys or the values of the entries.
    fn each_part(&mut self, entries: Expr, place: usize, span: &Span) -> Expr {
        let Some(Ty::Tuple(parts)) = element(&entries.ty) else { unreachable!("pairs") };
        let (item, pair) = (parts[place].clone(), Ty::Tuple(parts.clone()));
        let name = ["steps.keys", "steps.values"][place];
        step(name, vec![self.items(entries, &pair).0], item, span)
    }

    /// `a.union b`, which lends from both Sets, or moves the items out of them.
    fn set_of_both(&mut self, a: Expr, name: &str, b: Expr, is_last: bool, span: &Span) -> Expr {
        let set = self.t.set.clone().expect("there is a Set");
        let of = |item: Ty| Ty::Named(set.clone(), vec![item]);

        // Both are gone after the function that ends with this.
        let (a, b) = match (is_last, name) {
            (true, "union") if is_own(&b) => (self.take(a), self.take(b)),
            (true, "intersection" | "difference") => (self.take(a), b),
            _ => (a, b),
        };
        let (Some(x), Some(y)) = (element(&a.ty).cloned(), element(&b.ty).cloned()) else { return unit(span) };
        let gives = is_given(&a) && (name != "union" || is_given(&b));

        if !gives && name == "union" && [&a, &b].iter().any(|x| matches!(x.kind, Kind::Move(_))) {
            let e =
                self.error("type-mismatch", span, "one of these Sets gives its items away, and the other lends them");
            e.help = Some("write `move` for both, or for none of them".into());
            return a;
        }

        if x == y && !gives {
            let ty = of(if self.is_copy(&x) { x.clone() } else { x.clone().by_ref() });
            let (a, b, actual) = (self.borrow(a), self.borrow(b), vec![of(x.clone()), of(x)]);
            return self.library_method(&set, name, vec![a, b], actual, &ty.clone(), ty, span);
        }

        // `names.union text.words.to_set`: a Set of texts and one of borrows.
        let (a, b) = match x == y {
            true => (a, b),
            false => (self.set_of_borrows(a, &set, span), self.set_of_borrows(b, &set, span)),
        };
        let (ty, actual) = (a.ty.clone(), vec![a.ty.clone(), a.ty.clone()]);

        if name == "union" {
            let items = self.entries(b, span);
            let items = self.same_borrows(items, &vector(element(&ty).cloned().unwrap_or(Ty::Unit)));
            let actual = vec![ty.clone(), items.ty.clone()];
            return self.library_method(&set, "with_all", vec![a, items], actual, &ty.clone(), ty, span);
        }

        let b = self.borrow(b);
        let b = self.same_borrows(b, &ty.clone().by_ref());
        let is_there = ex(Kind::Bool(name == "intersection"), Ty::Bool, span);
        let actual = actual.into_iter().chain([Ty::Bool]).collect();
        self.library_method(&set, "kept_if", vec![a, b, is_there], actual, &ty.clone(), ty, span)
    }

    /// The items of a Set as borrows, in a Set of their own.
    fn set_of_borrows(&mut self, x: Expr, set: &str, span: &Span) -> Expr {
        let has_borrows = element(&x.ty).is_some_and(|t| self.is_copy(t));

        if has_borrows && is_given(&x) {
            return x;
        }

        let x = self.borrow(x);
        let items = self.entries(x, span);
        let item = element(&items.ty).cloned().unwrap_or(Ty::Unit);
        let (ty, actual) = (Ty::Named(set.into(), vec![item]), vec![items.ty.clone()]);
        self.library_method(set, "from", vec![items], actual, &ty.clone(), ty, span)
    }

    /// How to keep what `a.union b` lends: give both Sets away, or copy the items.
    pub(super) fn copy_of_both(&self, e: &Expr) -> Option<(String, Option<Fix>)> {
        let Kind::Call(called, xs) = &e.kind else { return None };
        let name = ["union", "intersection", "difference"].into_iter().find(|n| source_name(called) == Some(n))?;
        let (Kind::Ref(a), Kind::Ref(b)) = (&xs.first()?.kind, &xs.get(1)?.kind) else { return None };

        if !self.is_set(&e.ty) || a.span.start != e.span.start {
            return None;
        }

        let copy = " |> .map .clone |> .to_set";
        let written = "`.map .clone |> .to_set`";
        let sets = if name == "union" { vec![a, b] } else { vec![a] };
        let names: Vec<&str> = [a, b].iter().filter_map(|x| source_name(root(x)?)).collect();
        let [first, second] = names[..] else {
            return Some((format!("copy the items with {written}"), Fix::after(&e.span, copy)));
        };
        let given = match name {
            "union" => format!("`(move {first}).union (move {second})`"),
            _ => format!("`(move {first}).{name} {second}`"),
        };

        let mut later = Vec::new();
        let is_once = self.cx.body.is_some_and(|body| check::names_after(body, &e.span, &mut later));
        let is_replaced = |x: &Expr| matches!(&x.kind, Kind::Local(n) if self.assigned.as_ref() == Some(n));
        let is_last = |x: &Expr| {
            let name = root(x).and_then(source_name);
            is_own(x) && is_once && (is_replaced(x) || !later.iter().any(|n| Some(n.as_str()) == name))
        };

        if first != second && sets.iter().all(|x| is_last(x)) {
            let edits = sets.iter().zip([first, second]).map(|(x, name)| Edit {
                span: x.span.clone(),
                new: format!("(move {name})"),
                from: None,
                after: None,
            });
            let fix = Fix { applies: Applies::Machine, edits: edits.collect() };
            return Some((
                format!("write {given}, which gives the items away, or copy them with {written}"),
                Some(fix),
            ));
        }

        let mut help = format!("copy the items with {written}");

        if sets.iter().all(|x| is_own(x)) {
            let gives = if name == "union" { "neither Set is" } else { "the Set isn't" };
            help += &format!(". If {gives} used again, {given} gives them away without copies");
        }

        Some((help, Fix::after(&e.span, copy)))
    }
}
