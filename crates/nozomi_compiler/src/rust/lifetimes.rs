//! How long the borrows in the types of functions last. Nozomi has no word for it:
//! `ownership/lending.rs` finds out what the functions do.
//!
//! A parameter can have four lifetimes, and `'r` is that of the result:
//!
//! ```text
//! sink: &'p0 mut Sink<'in0, 'mu0, 'at0>
//! ```

use super::Printer;
use crate::core::*;
use crate::dyn_traits::is_dyn;
use std::collections::BTreeSet;

/// How long the borrows in a value last.
#[derive(Clone, Copy)]
pub(super) struct Lifetimes<'s> {
    pub here: &'s str,
    /// A `&mut` in it that leads to more borrows, as in `out: &mut Vector<&String>`,
    pub lent: &'s str,
    /// and those borrows. Rust wants to know exactly how long they last, so the rest
    /// can't be counted as one with them.
    pub behind: &'s str,
    /// The ones that a `&` leads to, if they may last longer than it. See `has_inner`.
    pub inner: Option<&'s str>,
}

impl Lifetimes<'_> {
    pub fn all(lifetime: &str) -> Lifetimes<'_> {
        Lifetimes { here: lifetime, lent: lifetime, behind: lifetime, inner: None }
    }
    /// The ones of a type that has them all, or all but the first.
    pub fn args(&self, has_here: bool) -> String {
        let here = if has_here { format!("{}, ", self.here) } else { String::new() };
        format!("<{here}{}, {}>", self.lent, self.behind)
    }
}

/// The names in the type of a parameter.
struct Names {
    itself: String,
    here: String,
    lent: String,
    behind: String,
}

impl Printer<'_> {
    /// The lifetimes that the definition of a type has, and uses in its fields.
    pub(super) fn lifetimes_of(&self, t: &Ty) -> (String, Lifetimes<'static>) {
        let all = Lifetimes { here: "'a", lent: "'m", behind: "'b", inner: None };

        match self.with_behind.get(t) {
            Some(has_here) => (all.args(*has_here), all),
            None if self.program.holds(t) => ("<'a>".into(), Lifetimes::all("'a")),
            None => (String::new(), Lifetimes::all("'a")),
        }
    }

    fn names(&self, f: &Function, i: usize) -> Names {
        // `sinks.push sink` and `sink.out = all`: what a `&mut` leads to lasts exactly as
        // long in the one as in the other.
        let into = |inside| self.joined(f, i, inside).map(|into| format!("'at{into}"));
        let is_mut = matches!(f.params[i].1, Ty::RefMut(_));
        // The items of a chain with more steps have exactly the type of the first items.
        let is_given_on = matches!((&f.params[i].1, &f.ret), (Ty::Lazy(_), Ty::Lazy(_)));
        let here = if is_given_on { Some("'r".into()) } else { into(false).filter(|_| is_mut) };
        let mut names = Names {
            itself: format!("'p{i}"),
            here: here.unwrap_or(format!("'in{i}")),
            lent: format!("'mu{i}"),
            behind: into(true).unwrap_or(format!("'at{i}")),
        };

        if let Some(first) = self.first_like(f, i) {
            let mut same = self.names(f, first);
            let same = self.exact(&f.params[first].1, &mut same).cloned();

            if let (Some(own), Some(same)) = (self.exact(&f.params[i].1, &mut names), same) {
                *own = same;
            }
        }

        names
    }

    /// The name of what Rust can't shorten in a parameter: what a `&mut` leads to, or what goes
    /// through a `Channel`.
    fn exact<'n>(&self, t: &Ty, names: &'n mut Names) -> Option<&'n mut String> {
        match t {
            t if param_has_behind(self.program, t) => Some(&mut names.behind),
            Ty::RefMut(of) if self.program.holds(of) => Some(&mut names.here),
            t if is_pinned(self.program, t.strip()) => Some(&mut names.here),
            _ => None,
        }
    }
    /// `(x: &mut Vector<&String>) (y: &mut Vector<&String>)`, and it returns one of the two: then
    /// both have the same name for that. Gives the first one, if this is another.
    fn first_like(&self, f: &Function, i: usize) -> Option<usize> {
        let mut none = Names { itself: String::new(), here: String::new(), lent: String::new(), behind: String::new() };
        let returned = |i: usize| f.lending.returned.iter().any(|r| r.0 == i);

        if !returned(i) || self.exact(&f.ret, &mut none).is_none() || self.exact(&f.params[i].1, &mut none).is_none() {
            return None;
        }

        let mut before = (0..i).filter(|&i| returned(i));
        before.find(|&i| self.exact(&f.params[i].1, &mut none).is_some())
    }

    /// Does only what is beside a `&mut`, or what one leads to, go into the other value, as in
    /// `holder.text = pair.first.text`?
    fn is_beside(&self, f: &Function, k: &Kept) -> bool {
        let from = &f.params[k.from].1;
        k.inside && !k.through && !matches!(from, Ty::Ref(_)) && param_has_behind(self.program, from)
    }
    /// Whose name for what a `&mut` leads to does this parameter have, if it goes into that one?
    fn joined(&self, f: &Function, i: usize, inside: bool) -> Option<usize> {
        let into = |i: usize, inside| {
            let mut kept = f.lending.kept.iter().filter(|k| (k.from, k.inside, k.behind) == (i, inside, false));
            let is_in = |k: &&Kept| param_has_behind(self.program, &f.params[k.into].1) && !self.is_beside(f, k);
            kept.find(is_in).map(|k| k.into)
        };
        let mut all = vec![into(i, inside)?];

        while let Some(next) = into(all[all.len() - 1], true) {
            // Two lists that swap an item: one of the names is for all of them.
            if let Some(start) = all.iter().position(|&i| i == next) {
                return all[start..].iter().min().copied();
            }

            all.push(next);
        }

        all.last().copied()
    }

    /// Rust can't shorten a `&mut dyn Log` that is in another value. So what such a parameter goes
    /// into may not last shorter: `'r: 'in0`.
    fn not_shorter(&self, f: &Function) -> Vec<(String, String)> {
        let is_mut_dyn = |t: &Ty| matches!(t, Ty::RefMut(of) if matches!(&**of, Ty::Named(n, _) if is_dyn(n)));
        let mut all = Vec::new();

        for (i, (_, t, ..)) in f.params.iter().enumerate() {
            if !self.is_named(f, i, true) || !has_any_part(self.program, t.strip(), &is_mut_dyn, &mut Vec::new()) {
                continue;
            }

            let own = |i: usize| {
                let names = self.names(f, i);
                if param_has_behind(self.program, &f.params[i].1) {
                    names.lent
                } else {
                    names.here
                }
            };

            if f.lending.returned.contains(&(i, true)) && !is_borrow(&f.ret) {
                all.push((if self.gives_behind(f) { "'m" } else { "'r" }.to_string(), own(i)));
            }

            let kept = f.lending.kept.iter().filter(|k| (k.from, k.inside, k.behind) == (i, true, false));
            all.extend(kept.map(|k| (own(k.into), own(i))));
        }

        all
    }
    /// Rust can't shorten what is in a `Channel<&String>` either. Who gives one back, or puts it
    /// into a list, says that both last exactly as long.
    fn just_as_long(&self, f: &Function) -> Vec<(String, String)> {
        let is_fixed = |of: &Ty| matches!(of, Ty::Tasks(_)) || is_pinned(self.program, of);
        let mut all = Vec::new();

        for (i, (_, t, ..)) in f.params.iter().enumerate() {
            if !self.is_named(f, i, true) {
                continue;
            }

            let here = self.names(f, i).here;

            // `[channel, other]` with two of a `&Channel<&String>`: what they lead to is `'inner`.
            if leads_to(t, &is_fixed) {
                let is_returned = self.has_inner(f) && f.lending.returned.iter().any(|r| r.0 == i);
                all.extend(is_returned.then(|| ("'inner".into(), self.far(f, i).unwrap_or(here))));
                continue;
            }

            if matches!(t, Ty::Ref(_)) || !is_pinned(self.program, t.strip()) {
                continue;
            }

            if f.lending.returned.contains(&(i, true)) && is_pinned(self.program, &f.ret) {
                all.push(("'r".into(), here.clone()));
            }

            let kept = f.lending.kept.iter().filter(|k| (k.from, k.inside, k.behind) == (i, true, false));
            let gets_it =
                |into: &Ty| matches!(into, Ty::RefMut(of) if has_part(self.program, of, t.strip(), &mut Vec::new()));
            let kept = kept.filter(|k| k.into != i && gets_it(&f.params[k.into].1));
            all.extend(kept.map(|k| (self.names(f, k.into).here, here.clone())));
        }

        all
    }

    /// The names that a function declares, and what lasts at least as long as what.
    pub(super) fn lifetimes(&self, f: &Function) -> Vec<String> {
        let lending = &f.lending;
        let (gives_behind, has_inner) = (self.gives_behind(f), self.has_inner(f));
        let mut all: Vec<String> = Vec::new();

        for i in 0..f.params.len() {
            let names = self.names(f, i);
            let has_behind = param_has_behind(self.program, &f.params[i].1);
            let has_own_behind = names.behind == format!("'at{i}");

            for inside in [false, true].into_iter().filter(|&inside| self.is_named(f, i, inside)) {
                let (mut here, mut lent, mut behind) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());

                for g in lending.given.iter().flatten() {
                    if g.0 != i && self.is_given(f, *g, i, inside) && self.is_named(f, g.0, true) {
                        here.insert(self.lent_to(f, g.0).filter(|_| !inside).unwrap_or(format!("'in{}", g.0)));
                    }
                }

                for k in lending.kept.iter().filter(|k| (k.from, k.inside) == (i, inside)) {
                    let into = self.names(f, k.into);

                    let into_behind = param_has_behind(self.program, &f.params[k.into].1);
                    let is_beside = self.is_beside(f, k) && has_own_behind;

                    let into = match (k.behind, into_behind && !is_beside) {
                        (true, _) => vec![if into_behind { into.behind } else { into.here }],
                        (false, true) => vec![into.here, into.lent],
                        (false, false) => vec![into.here],
                    };

                    here.extend(into.iter().cloned());

                    if is_beside {
                        behind.extend(into);
                    } else if k.through || !k.behind {
                        lent.extend(into);
                    }
                }

                let is_returned = lending.returned.contains(&(i, inside));

                if is_returned || inside && lending.returned.contains(&(i, false)) {
                    let is_lent = gives_behind && !inside && matches!(f.params[i].1, Ty::RefMut(_));

                    let is_pinned = matches!(&f.params[i].1, Ty::Ref(of) if is_pinned(self.program, of));

                    if is_lent || gives_behind && !inside && is_pinned {
                        here.insert("'m".into());
                    }

                    if !is_lent || self.returned_mut(f) > 1 {
                        here.insert("'r".into());
                    }

                    lent.insert(if gives_behind { "'m" } else { "'r" }.into());
                }

                let list = |all: &BTreeSet<String>| all.iter().cloned().collect::<Vec<_>>().join(" + ");

                let lent_to = self.lent_to(f, i).filter(|_| inside);

                if let Some(lent) = self.lent_back(f, i).filter(|_| inside) {
                    let is_given_again = lending.given.iter().flatten().any(|g| (g.0, g.1) == (i, i));
                    let again = lent_to.iter().filter(|_| is_given_again).cloned();
                    all.push(format!("{lent}: {}", list(&here.iter().cloned().chain(again).collect())));
                    here.insert(lent);
                }

                if has_inner && inside && (is_returned || lending.returned.contains(&(i, false))) {
                    match self.far(f, i) {
                        Some(far) => all.push(format!("{far}: 'inner + {}", names.here)),
                        None => _ = here.insert("'inner".into()),
                    }
                }

                let name = if inside { &names.here } else { &names.itself };

                if !inside || *name == format!("'in{i}") {
                    all.push(format!("{name}: {}", list(&here.iter().cloned().chain(lent_to.clone()).collect())));
                }

                all.extend(lent_to);

                if let Some(out) = self.given_back(f, i).filter(|_| inside) {
                    // `all.fold first f` calls `f` with what it gave back.
                    if lending.given.iter().flatten().any(|g| (g.0, g.1) == (i, i)) {
                        here.insert(names.here.clone());
                    }

                    all.push(format!("{out}: {}", list(&here)));
                }

                if inside && has_behind {
                    all.push(format!("{}: {}", names.lent, list(&lent)));

                    if has_own_behind {
                        behind.extend(is_returned.then(|| "'r".into()));
                        all.push(format!("{}: {}", names.behind, list(&behind)));
                    }
                }
            }
        }

        if self.program.holds(&f.ret) {
            all.push("'r".into());
        }

        if has_inner {
            all.push("'inner: 'r".into());
        }

        if gives_behind {
            all.push("'m".into());
        }

        for (name, bound) in [self.not_shorter(f), self.just_as_long(f)].concat() {
            for one in all.iter_mut().filter(|one| one.split(':').next() == Some(&name)) {
                let before = one.split_once(": ").map_or("", |(_, bounds)| bounds);
                *one = [format!("{name}: {bound}"), before.into()].join(if before.is_empty() { "" } else { " + " });
            }
        }

        all
    }
    /// How long the result of a parameter lasts that is a function. What it is called with may
    /// last shorter: `fun _ -> &people[0]`.
    fn given_back(&self, f: &Function, i: usize) -> Option<String> {
        let Ty::Fn(params, ret) = f.params[i].1.strip() else { return None };
        (self.any_holds(params) && self.program.holds(ret)).then(|| format!("'out{i}"))
    }
    /// How long a borrow lasts that a parameter gives, if there are more borrows behind it. Those
    /// can last longer: `fun i -> values.get i`.
    fn lent_back(&self, f: &Function, i: usize) -> Option<String> {
        let Ty::Fn(_, ret) = f.params[i].1.strip() else { return None };
        (is_borrow(ret) && self.program.holds(without_borrow(ret))).then(|| format!("'of{i}"))
    }
    /// Does this function in a parameter get that borrow? With a list, it gets what is in it too.
    fn is_given(&self, f: &Function, given: (usize, usize, bool), i: usize, inside: bool) -> bool {
        given.1 == i && (given.2 == inside || inside && self.lent_to(f, given.0).is_some())
    }
    /// How long the borrows last that a function in a parameter gets, if there are more borrows
    /// behind them: `(f: &Vector<&String> -> &Vector<&String>)`. Those can last longer.
    fn lent_to(&self, f: &Function, i: usize) -> Option<String> {
        let Ty::Fn(params, ret) = f.params[i].1.strip() else { return None };
        let mut with_borrows = params.iter().filter(|t| self.program.holds(t));
        let is_lent = |t: &Ty| matches!(t, Ty::Ref(of) if !matches!(**of, Ty::Fn(..)) && !has_behind(self.program, t));
        let leads_on = params.iter().any(|t| matches!(t, Ty::Ref(of) if self.program.holds(of)));
        let is_plain = !matches!(f.ret, Ty::Lazy(_)) && self.program.holds(ret);
        (is_plain && leads_on && with_borrows.all(is_lent)).then(|| format!("'arg{i}"))
    }
    /// Does it return a value with a `&mut` that leads to more borrows?
    fn gives_behind(&self, f: &Function) -> bool {
        !is_borrow(&f.ret) && has_behind(self.program, &f.ret)
    }
    /// Is this parameter an Option of a `&Vector<&String>`, or another value with one in it?
    fn is_deep(&self, f: &Function, i: usize) -> bool {
        let t = &f.params[i].1;
        !matches!(t, Ty::Ref(_)) && leads_on(self.program, t) && !has_behind(self.program, t)
    }
    /// The name for what such a borrow leads to, if that can be a part of the result.
    fn far(&self, f: &Function, i: usize) -> Option<String> {
        let is_returned = f.lending.returned.iter().any(|r| r.0 == i);
        (is_returned && self.is_deep(f, i) && self.has_inner(f)).then(|| format!("'far{i}"))
    }
    /// Does it return a `(&Vector<&String>, u8)`, or a `&Vector<&String>` of two parameters? Who
    /// gets one may keep an item of the Vector longer than the `&Vector`.
    fn has_inner(&self, f: &Function) -> bool {
        let from: BTreeSet<usize> = f.lending.returned.iter().map(|r| r.0).collect();
        let is_apart = !is_borrow(&f.ret) || from.len() > 1 || from.iter().any(|&i| self.is_deep(f, i));
        is_apart && leads_on(self.program, &f.ret) && !has_behind(self.program, &f.ret)
    }
    /// How many `&mut` parameters may it return?
    fn returned_mut(&self, f: &Function) -> usize {
        let all = f.lending.returned.iter().filter(|r| !r.1);
        all.filter(|r| matches!(f.params[r.0].1, Ty::RefMut(_))).count()
    }

    /// The type of a parameter, with names for the lifetimes that matter.
    pub(super) fn param_type(&self, f: &Function, i: usize, t: &Ty) -> String {
        if matches!(t.strip(), Ty::Fn(..)) {
            return self.function_type(f, i, t);
        }

        let names = self.names(f, i);
        let none = || "'_".to_string();
        let itself = if self.is_named(f, i, false) { names.itself } else { none() };
        let is_named = self.is_named(f, i, true);
        let here = if is_named || names.here != format!("'in{i}") { names.here } else { none() };
        let (lent, behind) = if is_named { (names.lent, names.behind) } else { (none(), none()) };
        let outer = if let Ty::Option(_) = t { &here } else { &itself };
        let far = self.far(f, i);
        let inside = Lifetimes { here: &here, lent: &lent, behind: &behind, inner: far.as_deref() };
        let is_apart = far.is_some() || self.is_exact_option(t);
        let text = if is_apart { self.ty_with(t, inside) } else { self.lasting(t, outer, inside) };
        let is_copied = self.program.copied_chains.contains(&(f.name.clone(), Some(i)));
        if is_copied {
            text + " + Clone"
        } else {
            text
        }
    }

    /// An Option of a `&mut Vector<&String>`, or of a `&Channel<&String>`? The borrow in it has a name of
    /// its own, as in a struct.
    fn is_exact_option(&self, t: &Ty) -> bool {
        let Ty::Option(of) = t else { return false };

        match &**of {
            Ty::RefMut(of) => self.program.holds(of),
            Ty::Ref(of) => is_pinned(self.program, of),
            of => self.is_exact_option(of),
        }
    }

    pub(super) fn returned(&self, f: &Function) -> String {
        if !self.program.holds(&f.ret) {
            return self.ty(&f.ret);
        }

        let from: BTreeSet<usize> = f.lending.returned.iter().map(|r| r.0).collect();
        let from: Vec<usize> = from.into_iter().filter(|&i| self.is_named(f, i, true)).collect();
        // `Sink { out: all }`: Rust wants what it leads to to last exactly as long.
        let behind = from.iter().find_map(|&i| match &f.params[i].1 {
            t if param_has_behind(self.program, t) => Some(self.names(f, i).behind),
            Ty::RefMut(_) => Some(self.names(f, i).here),
            t if is_pinned(self.program, t.strip()) => Some(self.names(f, i).here),
            _ => None,
        });
        let behind = behind.unwrap_or("'r".into());
        let inner = self.has_inner(f).then_some("'inner");

        if !is_borrow(&f.ret) {
            let lent = if self.gives_behind(f) { "'m" } else { "'r" };
            return self.ty_with(&f.ret, Lifetimes { here: "'r", lent, behind: &behind, inner });
        }

        // `&Entry<K, &V>`: the borrows inside are the ones of the parameter.
        let is_one = f.lending.returned.iter().all(|r| r.0 == f.lending.returned.first().unwrap().0);

        match from
            .first()
            .filter(|_| inner.is_none() && (is_one || has_mut_borrow(&f.ret)))
            .map(|&i| (i, self.names(f, i)))
        {
            Some((i, names)) => {
                // `sink.out`, or `sink.names`?
                let (of, part) = (without_borrow(&f.params[i].1), without_borrow(&f.ret));

                // A `&Pair` in there has the same names as a `Pair`.
                let is_lent = |t: &Ty| matches!(t, Ty::Ref(t) if **t == *part) && param_has_behind(self.program, part);
                let is_part = |t: &Ty| t == part || is_lent(t);

                if param_has_behind(self.program, of) && !has_any_part(self.program, of, &is_part, &mut Vec::new()) {
                    return self.lasting(&f.ret, "'r", Lifetimes::all(&behind));
                }

                let lent = if param_has_behind(self.program, &f.params[i].1) { &names.lent } else { "'r" };
                let here = if self.is_exact_option(&f.params[i].1) { names.behind } else { names.here };
                let here = self.given_back(f, i).unwrap_or(here);
                self.lasting(&f.ret, "'r", Lifetimes { here: &here, lent, behind: &behind, inner: None })
            }
            None => self.ty_with(&f.ret, Lifetimes { here: "'r", lent: "'r", behind: &behind, inner }),
        }
    }

    /// Does the type of a function say how long this borrow of a parameter lasts?
    pub(super) fn is_named(&self, f: &Function, i: usize, inside: bool) -> bool {
        // Rust wants a name for each borrow in an `impl Iterator<Item = &Order>`.
        if let (Ty::Lazy(item), true) = (&f.params[i].1, inside) {
            return self.program.holds(item);
        }

        if let (Ty::Fn(params, ret), true) = (f.params[i].1.strip(), inside) {
            let is_called = f.lending.given.is_some() && !f.lending.brief.contains(&i);
            return if self.any_holds(params) { is_called } else { self.program.holds(ret) };
        }

        let lending = &f.lending;
        let mut given = lending.given.iter().flatten().filter(|g| self.is_named(f, g.0, true));
        let is_given = given.any(|g| self.is_given(f, *g, i, inside));
        let mut kept = lending.kept.iter();
        let is_kept = is_given || kept.any(|k| (k.from, k.inside) == (i, inside) || (k.into, true) == (i, inside));
        // Then the borrows inside may be a part of the returned type.
        is_kept || lending.returned.contains(&(i, inside)) || inside && lending.returned.contains(&(i, false))
    }
    fn any_holds(&self, all: &[Ty]) -> bool {
        all.iter().any(|t| self.program.holds(t))
    }

    /// The type of a parameter that is a function. It is called either with
    /// borrows of the other parameters, which the closure may keep, or with any.
    fn function_type(&self, f: &Function, i: usize, t: &Ty) -> String {
        let Ty::Fn(params, ret) = t.strip() else { unreachable!() };
        let itself = match self.is_named(f, i, false) {
            // Rust can't shorten what a `&mut dyn FnMut` leads to.
            true if matches!(f.ret, Ty::Lazy(_)) => "'r ".to_string(),
            true => format!("'p{i} "),
            false => String::new(),
        };
        let param = (f.name.clone(), i);
        // The pieces of `nozomi run` can only declare functions without types of their own.
        // A lazy chain has all such types of its function in it.
        let is_free = !matches!(f.ret, Ty::Lazy(_)) || f.lending.returned.iter().any(|r| r.0 == i);
        let is_copied = !self.is_apart && is_free && self.functions.copied.contains(&param);
        // Only one thread can have a function that changes something.
        let is_shared = self.functions.shared.contains(&param) && !matches!(t, Ty::RefMut(_));
        // It goes along with the future of its function.
        let is_sent = self.program.sent.contains(&f.name) && matches!(t, Ty::RefMut(_));
        let how = match (is_copied, is_shared) {
            _ if is_sent => "dyn Send +",
            (true, true) => "impl ?Sized + Sync +",
            (true, false) => "impl ?Sized +",
            (false, true) => "dyn Sync +",
            (false, false) => "dyn",
        };

        if self.is_named(f, i, true) {
            let inside = format!("'in{i}");
            let out = self.given_back(f, i).unwrap_or(inside.clone());
            let lent = self.lent_back(f, i).unwrap_or(out.clone());
            return borrowed_function(t, &itself, how, |name| {
                let param = |t| match self.lent_to(f, i) {
                    Some(lent_to) => self.lasting(t, &lent_to, Lifetimes::all(&inside)),
                    None => self.ty_with(t, Lifetimes::all(&inside)),
                };
                let params: Vec<_> = params.iter().map(param).collect();
                format!("{name}({}) -> {}", params.join(", "), self.lasting(ret, &lent, Lifetimes::all(&out)))
            });
        }

        if self.any_holds(params) && self.program.holds(ret) {
            return borrowed_function(t, &itself, how, |name| self.lending_call(name, params, ret, |_| true));
        }

        borrowed_function(t, &itself, how, |name| self.call_type(name, params, ret, Lifetimes::all("'_")))
    }
    /// `Fn(u32) -> bool`, or an `FnMut`.
    pub(super) fn call_type(&self, name: &str, params: &[Ty], ret: &Ty, lifetimes: Lifetimes) -> String {
        let params: Vec<_> = params.iter().map(|t| self.ty_with(t, lifetimes)).collect();
        format!("{name}({}) -> {}", params.join(", "), self.ty_with(ret, lifetimes))
    }
    /// `for<'x> Fn(&'x Held<'x>) -> Held<'x>`: what comes out lasts as long as what
    /// goes in, as far as that `is_lent`.
    pub(super) fn lending_call(&self, name: &str, params: &[Ty], ret: &Ty, is_lent: impl Fn(usize) -> bool) -> String {
        let is_exact = params.iter().any(|t| is_exact(self.program, t));
        // `&Vector<&String> -> &Vector<&String>`: a text in the list can last longer than that.
        let is_deep = !is_exact && leads_on(self.program, ret) && !has_behind(self.program, ret);
        let (names, inner) = if is_exact || is_deep { ("'x, 'y", "'y") } else { ("'x", "'x") };
        let param = |(i, t): (usize, &Ty)| match t.strip() {
            Ty::Fn(..) => self.ty(t),
            _ if !is_lent(i) => self.ty_with(t, Lifetimes::all("'_")),
            _ => self.lasting(t, "'x", Lifetimes::all(inner)),
        };
        let params: Vec<_> = params.iter().enumerate().map(param).collect();
        let ret = match is_deep {
            true => self.ty_with(ret, Lifetimes { inner: Some("'y"), ..Lifetimes::all("'x") }),
            false => self.ty_with(ret, Lifetimes::all("'x")),
        };
        format!("for<{names}> {name}({}) -> {ret}", params.join(", "))
    }

    /// A type whose first borrow lasts `outer`, and the ones in that `inner`.
    pub(super) fn lasting(&self, t: &Ty, outer: &str, inner: Lifetimes) -> String {
        match t {
            Ty::Option(t) if is_borrow(t) => format!("Option<{}>", self.lasting(t, outer, inner)),
            Ty::Ref(of) if super::is_wide(t) => super::wide(outer, of, &|t| self.ty_with(t, inner)),
            Ty::Ref(t) => format!("&{outer} {}", self.ty_with(t, inner)),
            Ty::RefMut(t) => format!("&{outer} mut {}", self.ever(t, self.ty_with(t, inner))),
            t => self.ty_with(t, inner),
        }
    }
}

/// How a function is lent to another one. `call` says what a call of an `Fn` or an
/// `FnMut` takes and gives.
fn borrowed_function(t: &Ty, lifetime: &str, how: &str, call: impl Fn(&str) -> String) -> String {
    match t {
        Ty::RefMut(_) => format!("&{lifetime}mut ({how} {})", call("FnMut")),
        _ => format!("&{lifetime}({how} {})", call("Fn")),
    }
}

/// Is there a borrow in it that leads to more borrows, and not only in a type with a name? That one
/// has one lifetime for all of them.
fn leads_on(p: &Program, t: &Ty) -> bool {
    leads_to(t, &|of| p.holds(of) && !matches!(of, Ty::Fn(..)))
}
/// Is there a borrow of such a type in it, and not only in a type with a name?
fn leads_to(t: &Ty, is_it: &dyn Fn(&Ty) -> bool) -> bool {
    match t {
        Ty::Ref(of) => is_it(of),
        Ty::Vector(t) | Ty::Option(t) => leads_to(t, is_it),
        Ty::Result(a, b) => leads_to(a, is_it) || leads_to(b, is_it),
        Ty::Tuple(ts) => ts.iter().any(|t| leads_to(t, is_it)),
        _ => false,
    }
}
/// Is it a borrow, or an Option of one?
fn is_borrow(t: &Ty) -> bool {
    match t {
        Ty::Ref(_) | Ty::RefMut(_) => true,
        Ty::Option(t) => matches!(**t, Ty::Ref(_) | Ty::RefMut(_)),
        _ => false,
    }
}
fn without_borrow(t: &Ty) -> &Ty {
    match t {
        Ty::Ref(t) | Ty::RefMut(t) => t,
        Ty::Option(of) if is_borrow(t) => without_borrow(of),
        t => t,
    }
}
fn has_mut_borrow(t: &Ty) -> bool {
    match t {
        Ty::RefMut(_) => true,
        Ty::Option(t) => has_mut_borrow(t),
        _ => false,
    }
}
