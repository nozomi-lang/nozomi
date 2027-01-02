//! How long the borrows in the types of functions last. Nozomi has no word for it:
//! `ownership/lending.rs` finds out what the functions do.
//!
//! A parameter can have six lifetimes, and `'r` is that of the result:
//!
//! ```text
//! sink: &'p0 mut Sink<'in0, 'far0, 'mu0, 'at0, 'be0>
//! ```
//!
//! Most have only the first two: `names: &'p0 Vec<&'in0 str>`. `'far0` is for what the borrows inside
//! lead to, as in a `&Vector<&Vector<&String>>`, and `'mu0`, `'at0` and `'be0` are for a `&mut` in there
//! that leads to more borrows. One that says nothing about another is a `'_`.

use super::flows::{At, Flow, Flows, Known, Place, Slot};
use super::{needs, Printer};
use crate::core::*;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

/// How long the borrows in a value last. There is one for each depth, up to the second: in a
/// `&'a Vector<&'i String>`, the texts can last longer than the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Lifetimes<T> {
    pub here: T,
    /// The borrows that one of those leads to.
    pub inner: T,
    /// A `&mut` in it that leads to more borrows, as in `out: &mut Vector<&String>`,
    pub lent: T,
    /// and those borrows. Rust wants to know exactly how long they last, so the rest
    /// can't be counted as one with them.
    pub behind: T,
    /// The ones that those lead to.
    pub beyond: T,
}

impl<T: Copy> Lifetimes<T> {
    pub fn all(lifetime: T) -> Lifetimes<T> {
        Lifetimes { here: lifetime, inner: lifetime, lent: lifetime, behind: lifetime, beyond: lifetime }
    }
    /// The ones of what a `&mut` leads to.
    pub fn of_behind(&self) -> Lifetimes<T> {
        Lifetimes { here: self.behind, inner: self.beyond, lent: self.behind, behind: self.beyond, ..*self }
    }
    /// The ones that a type has.
    pub fn each(&self, depths: &Depths) -> Vec<T> {
        let all = [
            (depths.here, self.here),
            (depths.inner, self.inner),
            (depths.behind, self.lent),
            (depths.behind, self.behind),
            (depths.beyond, self.beyond),
        ];
        all.iter().filter(|(has_it, _)| *has_it).map(|(_, one)| *one).collect()
    }
}
impl Lifetimes<&str> {
    pub fn args(&self, depths: &Depths) -> String {
        format!("<{}>", self.each(depths).join(", "))
    }
}

/// Which lifetimes a type has of its own. See `Lifetimes`.
pub(super) struct Depths {
    here: bool,
    inner: bool,
    behind: bool,
    beyond: bool,
}

impl Depths {
    /// None if it has one lifetime or none.
    pub fn of(p: &Program, t: &Ty) -> Option<Depths> {
        let depths = Depths {
            here: has_here(p, t, &mut Vec::new()),
            inner: leads_on(p, t),
            behind: has_behind(p, t),
            beyond: leads_on_behind(p, t),
        };
        (depths.inner || depths.behind).then_some(depths)
    }
    /// What the fields of the type have. One that it has none of its own for lasts as long as what
    /// is around it.
    pub fn of_fields<T: Copy>(&self, all: Lifetimes<T>) -> Lifetimes<T> {
        let inner = if self.inner { all.inner } else { all.here };
        let beyond = if self.beyond { all.beyond } else { all.behind };
        Lifetimes { inner, beyond, ..all }
    }
}

/// The lifetimes in the type of a function.
#[derive(Default)]
pub(super) struct Signature {
    names: HashMap<Slot, String>,
    /// The names that it declares, and what lasts at least as long as what.
    declared: Vec<String>,
}

impl Signature {
    fn name(&self, slot: Slot) -> &str {
        self.names.get(&slot).map_or("'_", |name| name)
    }
    fn all(&self, of: Lifetimes<Slot>) -> Lifetimes<&str> {
        Lifetimes {
            here: self.name(of.here),
            inner: self.name(of.inner),
            lent: self.name(of.lent),
            behind: self.name(of.behind),
            beyond: self.name(of.beyond),
        }
    }
}

impl<'a> Printer<'a> {
    /// The lifetimes that the definition of a type has, and uses in its fields.
    pub(super) fn lifetimes_of(&self, t: &Ty) -> (String, Lifetimes<&'static str>) {
        let all = Lifetimes { here: "'a", inner: "'i", lent: "'m", behind: "'b", beyond: "'c" };

        match self.with_more.get(t) {
            Some(depths) => (all.args(depths), depths.of_fields(all)),
            None if self.program.holds(t) => ("<'a>".into(), Lifetimes::all("'a")),
            None => (String::new(), Lifetimes::all("'a")),
        }
    }

    fn signature_of(&self, f: &Function) -> Rc<Signature> {
        if let Some(known) = self.signatures.borrow().get(&f.name) {
            return known.clone();
        }

        let signature = Rc::new(self.find_signature(f));
        self.signatures.borrow_mut().insert(f.name.clone(), signature.clone());
        signature
    }
    fn find_signature(&self, f: &Function) -> Signature {
        let lending = &f.lending;
        let has_names = |(i, (_, t)): (usize, &(String, Ty))| matches!(t, Ty::Lazy(_)) || self.is_named_call(f, i);
        let says_something = !lending.returned.is_empty() || !lending.kept.is_empty();

        if !says_something && !self.program.holds(&f.ret) && !f.params.iter().enumerate().any(has_names) {
            return Signature::default();
        }

        let result = f.params.len();
        let known = self.known_lifetimes(f);

        // The names of all, to see which ones are needed.
        let name = |slot: Slot| {
            let of = match slot.at {
                At::Itself if slot.of == result => return "'r".to_string(),
                At::Here if slot.of == result && is_borrow(&f.ret) => return "'inner".to_string(),
                At::Here if slot.of == result => return "'r".to_string(),
                At::Inner if slot.of == result && is_borrow(&f.ret) => return "'deep".to_string(),
                At::Inner if slot.of == result => return "'inner".to_string(),
                At::Lent if slot.of == result => return "'m".to_string(),
                At::Behind if slot.of == result => return "'b".to_string(),
                At::Beyond if slot.of == result => return "'c".to_string(),
                At::Itself => "p",
                At::Here => "in",
                At::Inner => "far",
                At::Lent => "mu",
                At::Behind => "at",
                At::Beyond => "be",
                At::Arg => "arg",
                At::Of => "of",
                At::Out => "out",
            };
            format!("'{of}{}", slot.of)
        };
        let ats = [At::Itself, At::Here, At::Inner, At::Lent, At::Behind, At::Beyond, At::Arg, At::Of, At::Out];
        let slots: Vec<Slot> = (0..=result)
            .flat_map(|of| ats.map(|at| Slot { of, at }))
            .filter(|slot| slot.of != result || slot.at != At::Itself || is_borrow(&f.ret))
            .collect();
        let names = slots.iter().map(|&slot| (slot, name(known.of(slot)))).collect();
        let mut signature = Signature { names, declared: Vec::new() };

        let params: Vec<String> =
            f.params.iter().enumerate().map(|(i, (_, t))| self.param_with(f, i, t, &signature)).collect();
        let ret = self.result_with(f, &signature);
        let count = |text: &str, name: &str| needs::words(text).filter(|word| *word == &name[1..]).count();
        let is_there = |slot: &Slot| params.iter().chain([&ret]).any(|text| count(text, &name(*slot)) > 0);

        let longer: Vec<(Slot, Slot)> =
            known.longer.iter().filter(|(long, short)| is_there(long) && is_there(short)).copied().collect();

        for &slot in slots.iter().filter(|&&slot| known.of(slot) == slot && is_there(&slot)) {
            let bounds: Vec<String> = longer.iter().filter(|l| l.0 == slot).map(|l| name(l.1)).collect();
            let own = name(slot);

            // Rust wants a name for each borrow in an `impl Iterator<Item = &Order>`.
            let is_needed = !bounds.is_empty()
                || longer.iter().any(|l| l.1 == slot)
                || count(&ret, &own) > 0
                || params.iter().map(|text| count(text, &own)).sum::<usize>() > 1
                || params.iter().any(|text| text.contains("impl ") && count(text, &own) > 0);

            if !is_needed {
                signature.names.retain(|_, name| *name != own);
            } else if bounds.is_empty() {
                signature.declared.push(own);
            } else {
                signature.declared.push(format!("{own}: {}", bounds.join(" + ")));
            }
        }

        signature
    }

    fn known_lifetimes(&self, f: &Function) -> Known {
        let (lending, result) = (&f.lending, f.params.len());
        let mut flows = Flows::new(self.program, &self.with_more);
        let is_chain = matches!(f.ret, Ty::Lazy(_));

        // What comes from each parameter, and whether the borrow of it does.
        let of = |from: &BTreeSet<(usize, bool)>| -> Vec<Flow> {
            let params: BTreeSet<usize> = from.iter().map(|f| f.0).collect();
            let flow = |i| Flow { from: self.given_by(f, i), is_itself: from.contains(&(i, false)) };
            params.into_iter().map(flow).collect()
        };

        let itself = is_borrow(&f.ret).then_some(Slot { of: result, at: At::Itself });
        let returned = Place { ty: &f.ret, at: Slot::all(result), itself };
        let first = itself.unwrap_or(returned.at.here);

        if self.program.holds(&f.ret) {
            let all = of(&lending.returned);
            flows.flow(&all, &[returned]);

            if is_chain {
                all.iter().for_each(|flow| flows.captured(flow, first));
            }

            // `'in0` and `'out0` are all that a function in a parameter says.
            for &(i, inside) in lending.returned.iter().filter(|r| matches!(f.params[r.0].1.strip(), Ty::Fn(..))) {
                let itself = Slot { of: i, at: At::Itself };

                if !inside && is_chain {
                    flows.same.insert((first, itself));
                } else if !inside {
                    flows.longer.insert((itself, first));
                } else {
                    flows.longer.extend([At::Here, At::Out].map(|at| (Slot { of: i, at }, first)));
                }
            }
        }

        let places: BTreeSet<(usize, bool)> = lending.kept.iter().map(|k| (k.into, k.behind)).collect();

        for (into, is_behind) in places {
            let from = lending.kept.iter().filter(|k| (k.into, k.behind) == (into, is_behind));
            let from = of(&from.map(|k| (k.from, k.inside)).collect());
            let whole = self.value_of(f, into);
            let behind = if is_behind { flows.behind(whole) } else { Vec::new() };
            flows.flow(&from, if behind.is_empty() { std::slice::from_ref(&whole) } else { &behind });
        }

        for to in 0..f.params.len() {
            let given = lending.given.iter().flatten().filter(|g| g.0 == to && self.is_named_call(f, to));
            let given: BTreeSet<(usize, bool)> = given.map(|g| (g.1, g.2)).collect();
            let gets_lists = self.lent_to(f, to);

            if let (Ty::Fn(params, _), false) = (f.params[to].1.strip(), given.is_empty()) {
                let itself = gets_lists.then_some(Slot { of: to, at: At::Arg });
                let at = Lifetimes::all(Slot { of: to, at: At::Here });
                let into: Vec<Place> = params.iter().map(|ty| Place { ty, at, itself }).collect();
                flows.flow(&of(&given), &into);
            }
        }

        let holds = self.program.holds(&f.ret);
        let inside = if holds { flows.inside_last_longer(returned) } else { BTreeSet::new() };
        let is_dispatch = matches!(f.body.kind, Kind::Dispatch(..));
        let fixed = is_dispatch.then_some(0);
        let is_first = |slot: Slot| slot.of != result || is_chain;
        let mut known = Known::new(flows, is_first, fixed);

        if !is_chain && self.program.holds(&f.ret) {
            let Lifetimes { here, inner, lent, behind, beyond } = returned.at;

            for slot in [here, inner, lent, behind, beyond].into_iter().filter(|&slot| slot != first) {
                if let Some(only) = known.only_source(slot).filter(|_| known.of(slot) == slot) {
                    known.join(only, slot, &is_first, fixed);
                    known.settle();
                }
            }
        }

        known.longer.extend(inside);
        known.settle();
        known
    }
    /// Where the borrows of a parameter are. Those of a function are in what it gives.
    fn given_by<'f>(&self, f: &'f Function, i: usize) -> Vec<Place<'f>> {
        let t = &f.params[i].1;

        if let Ty::Fn(_, ret) = t.strip() {
            let slot = |at| Slot { of: i, at };
            let out = slot(if self.given_back(f, i) { At::Out } else { At::Here });
            let itself = if self.lent_back(f, i) { slot(At::Of) } else { out };
            return if self.is_named_call(f, i) {
                vec![Place { ty: ret, at: Lifetimes::all(out), itself: Some(itself) }]
            } else {
                Vec::new()
            };
        }

        let itself = matches!(t, Ty::Ref(_) | Ty::RefMut(_)).then_some(Slot { of: i, at: At::Itself });
        vec![Place { ty: t, at: Slot::all(i), itself }]
    }
    /// The value of a parameter, without its own borrow.
    fn value_of<'f>(&self, f: &'f Function, i: usize) -> Place<'f> {
        let ty = match &f.params[i].1 {
            Ty::Ref(t) | Ty::RefMut(t) => t,
            t => t,
        };
        Place { ty, at: Slot::all(i), itself: None }
    }

    /// The names that a function declares, and what lasts at least as long as what.
    pub(super) fn lifetimes(&self, f: &Function) -> Vec<String> {
        self.signature_of(f).declared.clone()
    }
    /// The type of a parameter, with names for the lifetimes that matter.
    pub(super) fn param_type(&self, f: &Function, i: usize, t: &Ty) -> String {
        self.param_with(f, i, t, &self.signature_of(f))
    }
    /// The name for the borrow of a parameter, if it has one.
    pub(super) fn itself(&self, f: &Function, i: usize) -> Option<String> {
        let signature = self.signature_of(f);
        Some(signature.name(Slot { of: i, at: At::Itself }).to_string()).filter(|name| name != "'_")
    }
    pub(super) fn returned(&self, f: &Function) -> String {
        self.result_with(f, &self.signature_of(f))
    }

    fn param_with(&self, f: &Function, i: usize, t: &Ty, names: &Signature) -> String {
        if matches!(t.strip(), Ty::Fn(..)) {
            return self.function_type(f, i, t, names);
        }

        let text = self.lasting(t, names.name(Slot { of: i, at: At::Itself }), names.all(Slot::all(i)));
        let is_copied = self.program.copied_chains.contains(&(f.name.clone(), Some(i)));

        if is_copied {
            text + " + Clone"
        } else {
            text
        }
    }
    fn result_with(&self, f: &Function, names: &Signature) -> String {
        let of = f.params.len();
        let all = names.all(Slot::all(of));

        match &f.ret {
            t if !self.program.holds(t) => self.ty(t),
            t if is_borrow(t) => self.returning(t, names.name(Slot { of, at: At::Itself }), all),
            t => self.ty_with(t, all),
        }
    }
    /// An `Option<&'r Team<'in0>>` too.
    fn returning(&self, t: &Ty, outer: &str, inner: Lifetimes<&str>) -> String {
        match t {
            Ty::Option(of) if is_borrow(t) => format!("Option<{}>", self.returning(of, outer, inner)),
            t => self.lasting(t, outer, inner),
        }
    }

    /// Does the type of a function in a parameter say which borrows it is called with, or gives?
    fn is_named_call(&self, f: &Function, i: usize) -> bool {
        let Ty::Fn(params, ret) = f.params[i].1.strip() else { return false };
        let is_called = f.lending.given.is_some() && !f.lending.brief.contains(&i);
        if self.any_holds(params) {
            is_called
        } else {
            self.program.holds(ret)
        }
    }
    /// May the result of a function in a parameter last longer than what it is called with?
    /// `fun _ -> &people[0]`.
    fn given_back(&self, f: &Function, i: usize) -> bool {
        let Ty::Fn(params, ret) = f.params[i].1.strip() else { return false };
        self.any_holds(params) && self.program.holds(ret)
    }
    /// Does a function in a parameter give a borrow with more borrows behind it? Those can last
    /// longer: `fun i -> values.get i`.
    fn lent_back(&self, f: &Function, i: usize) -> bool {
        let Ty::Fn(_, ret) = f.params[i].1.strip() else { return false };
        is_borrow(ret) && self.program.holds(without_borrow(ret))
    }
    /// Does a function in a parameter only get borrows, and one with more borrows behind it:
    /// `(f: &Vector<&String> -> &Vector<&String>)`? Those can last longer.
    fn lent_to(&self, f: &Function, i: usize) -> bool {
        let Ty::Fn(params, ret) = f.params[i].1.strip() else { return false };
        let mut with_borrows = params.iter().filter(|t| self.program.holds(t));
        let is_lent = |t: &Ty| matches!(t, Ty::Ref(of) if !matches!(**of, Ty::Fn(..)) && !has_behind(self.program, t));
        let leads_on = params.iter().any(|t| matches!(t, Ty::Ref(of) if self.program.holds(of)));
        let is_plain = !matches!(f.ret, Ty::Lazy(_)) && self.program.holds(ret);
        is_plain && leads_on && with_borrows.all(is_lent)
    }
    fn any_holds(&self, all: &[Ty]) -> bool {
        all.iter().any(|t| self.program.holds(t))
    }

    /// The type of a parameter that is a function. It is called either with
    /// borrows of the other parameters, which the closure may keep, or with any.
    fn function_type(&self, f: &Function, i: usize, t: &Ty, names: &Signature) -> String {
        let Ty::Fn(params, ret) = t.strip() else { unreachable!() };
        let name = |at| names.name(Slot { of: i, at });
        let itself =
            Some(name(At::Itself)).filter(|name| *name != "'_").map_or(String::new(), |name| format!("{name} "));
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

        if self.is_named_call(f, i) {
            let inside = name(At::Here);
            let out = if self.given_back(f, i) { name(At::Out) } else { inside };
            let lent = if self.lent_back(f, i) { name(At::Of) } else { out };
            return borrowed_function(t, &itself, how, |name_of| {
                let param = |t| match self.lent_to(f, i) {
                    true => self.lasting(t, name(At::Arg), Lifetimes::all(inside)),
                    false => self.ty_with(t, Lifetimes::all(inside)),
                };
                let params: Vec<_> = params.iter().map(param).collect();
                format!("{name_of}({}) -> {}", params.join(", "), self.returning(ret, lent, Lifetimes::all(out)))
            });
        }

        if self.any_holds(params) && self.program.holds(ret) {
            return borrowed_function(t, &itself, how, |name| self.lending_call(name, params, ret, |_| true));
        }

        borrowed_function(t, &itself, how, |name| self.call_type(name, params, ret, Lifetimes::all("'_")))
    }
    /// `Fn(u32) -> bool`, or an `FnMut`.
    pub(super) fn call_type(&self, name: &str, params: &[Ty], ret: &Ty, lifetimes: Lifetimes<&str>) -> String {
        let params: Vec<_> = params.iter().map(|t| self.ty_with(t, lifetimes)).collect();
        format!("{name}({}) -> {}", params.join(", "), self.ty_with(ret, lifetimes))
    }
    /// `for<'x> Fn(&'x Held<'x>) -> Held<'x>`: what comes out lasts as long as what
    /// goes in, as far as that `is_lent`.
    pub(super) fn lending_call(&self, name: &str, params: &[Ty], ret: &Ty, is_lent: impl Fn(usize) -> bool) -> String {
        let is_exact = params.iter().any(|t| is_exact(self.program, t));
        // `&Vector<&String> -> &Vector<&String>`: a text in the list can last longer than that.
        let is_borrowed = params.iter().enumerate().any(|(i, t)| matches!(t, Ty::Ref(_)) && is_lent(i));
        let is_deep = !is_exact && is_borrowed && leads_on(self.program, ret) && !has_behind(self.program, ret);
        let (names, inner) = if is_exact || is_deep { ("'x, 'y", "'y") } else { ("'x", "'x") };
        let param = |(i, t): (usize, &Ty)| match t.strip() {
            Ty::Fn(..) => self.ty(t),
            _ if !is_lent(i) => self.ty_with(t, Lifetimes::all("'_")),
            _ => self.lasting(t, "'x", Lifetimes::all(inner)),
        };
        let params: Vec<_> = params.iter().enumerate().map(param).collect();
        let ret = match is_deep {
            true => self.ty_with(ret, Lifetimes { inner: "'y", ..Lifetimes::all("'x") }),
            false => self.ty_with(ret, Lifetimes::all("'x")),
        };
        format!("for<{names}> {name}({}) -> {ret}", params.join(", "))
    }

    /// A type whose first borrow lasts `outer`, and the ones in that `inner`.
    pub(super) fn lasting(&self, t: &Ty, outer: &str, inner: Lifetimes<&str>) -> String {
        match t {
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

/// Is it a borrow, or an Option of one?
pub(super) fn is_borrow(t: &Ty) -> bool {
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
