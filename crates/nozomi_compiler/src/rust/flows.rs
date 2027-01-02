//! Which lifetimes in the type of a function have to last as long as which others.
//!
//! The ownership check knows that a borrow in this parameter goes into that one, or into the result.
//! Here the types on both sides are laid next to each other: where a `&String` can go into another one,
//! the first may last longer, and below a `&mut` or in a `Channel` both have to last exactly as long.

use super::lifetimes::{is_borrow, Depths, Lifetimes};
use crate::core::*;
use crate::dyn_traits::is_dyn;
use crate::link::CORE_MAP;
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::collections::{BTreeMap, BTreeSet};

/// A lifetime in the type of a function: in which parameter, or the result, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Slot {
    pub of: usize,
    pub at: At,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum At {
    /// The `&` that the type starts with.
    Itself,
    /// See `Lifetimes`.
    Here,
    Inner,
    Lent,
    Behind,
    Beyond,
    /// What a function is called with, where there are more borrows behind it,
    Arg,
    /// the same for what it gives,
    Of,
    /// and what it gives.
    Out,
}

impl Slot {
    /// All that a type has at once.
    pub fn all(of: usize) -> Lifetimes<Slot> {
        let at = |at| Slot { of, at };
        Lifetimes {
            here: at(At::Here),
            inner: at(At::Inner),
            lent: at(At::Lent),
            behind: at(At::Behind),
            beyond: at(At::Beyond),
        }
    }
}

/// A part of a type, and the lifetimes of the borrows in it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Place<'p> {
    pub ty: &'p Ty,
    pub at: Lifetimes<Slot>,
    /// Its own borrow, if that has a lifetime apart from the others.
    pub itself: Option<Slot>,
}

/// What a borrow leads to.
struct Lent<'p> {
    lifetime: Slot,
    is_mut: bool,
    inside: Place<'p>,
}

/// What goes somewhere: the places that it comes from, and whether that is a borrow of the
/// parameter itself.
pub(super) struct Flow<'p> {
    pub from: Vec<Place<'p>>,
    pub is_itself: bool,
}

/// A part that a borrow can lead to. The borrow may last as long as `lifetime`: of `&x.names`, where
/// `x` is a `&Team`, that is the one of `x`.
struct Source<'p> {
    lifetime: Option<Slot>,
    place: Place<'p>,
}

pub(super) struct Flows<'p> {
    pub program: &'p Program,
    pub with_more: &'p HashMap<Ty, Depths>,
    /// The first one lasts at least as long as the second one.
    pub longer: BTreeSet<(Slot, Slot)>,
    /// These last exactly as long as each other.
    pub same: BTreeSet<(Slot, Slot)>,
    related: HashSet<(Place<'p>, Place<'p>, bool)>,
}

impl<'p> Flows<'p> {
    pub fn new(program: &'p Program, with_more: &'p HashMap<Ty, Depths>) -> Flows<'p> {
        let (longer, same) = (BTreeSet::new(), BTreeSet::new());
        Flows { program, with_more, longer, same, related: HashSet::new() }
    }

    /// What is in a value, without what its borrows lead to.
    fn parts(&self, of: Place<'p>) -> Vec<Place<'p>> {
        let part = |ty, at| Place { ty, at, itself: None };
        let all = of.at;

        match of.ty {
            Ty::Option(t) => vec![Place { itself: of.itself.filter(|_| is_borrow(of.ty)), ..part(&**t, all) }],
            Ty::Vector(t) | Ty::Ptr(t, _) | Ty::Future(t) | Ty::Tasks(t) | Ty::Lazy(t) => vec![part(&**t, all)],
            Ty::Map(k, v) => {
                let map = Ty::Named(CORE_MAP.into(), vec![(**k).clone(), (**v).clone()]);
                self.program.types.get(&map).map_or(Vec::new(), |d| self.parts(part(&d.ty, all)))
            }
            Ty::Result(a, b) => vec![part(&**a, all), part(&**b, all)],
            Ty::Tuple(ts) => ts.iter().map(|t| part(t, all)).collect(),
            Ty::Named(n, _) if is_dyn(n) => {
                // As the `impl` for each type says it.
                let at = Lifetimes { inner: all.here, beyond: all.behind, ..all };
                let of_it = self.program.dyns.iter().filter(|d| d.ty == *of.ty);
                of_it.flat_map(|d| &d.impls).map(|i| part(&i.0, at)).collect()
            }
            Ty::Named(..) => {
                let at = match self.with_more.get(of.ty) {
                    Some(depths) => depths.of_fields(all),
                    None => Lifetimes::all(all.here),
                };
                self.program.fields(of.ty).into_iter().map(|f| part(&f.ty, at)).collect()
            }
            _ => Vec::new(),
        }
    }
    fn lent(&self, of: Place<'p>) -> Option<Lent<'p>> {
        let (ty, is_mut) = match of.ty {
            Ty::Ref(t) => (&**t, false),
            Ty::RefMut(t) => (&**t, true),
            _ => return None,
        };
        let holds_more = |t| self.program.holds(t) || hides(self.program, t);
        let is_function = matches!(ty, Ty::Fn(..));

        let (lifetime, at) = match of.itself {
            Some(itself) => (itself, of.at),
            None if is_function => (of.at.here, of.at),
            None if is_mut && holds_more(ty) || is_pinned(self.program, ty) => (of.at.lent, of.at.of_behind()),
            None if is_mut => (of.at.here, of.at),
            None => (of.at.here, Lifetimes { here: of.at.inner, ..of.at }),
        };

        Some(Lent { lifetime, is_mut, inside: Place { ty, at, itself: None } })
    }

    /// What is behind a `&mut` in there, or in a `Channel`: `sink.out`, where `sink` is a `Sink`.
    pub fn behind(&self, of: Place<'p>) -> Vec<Place<'p>> {
        let (mut all, mut open, mut seen) = (Vec::new(), vec![of], HashSet::new());

        while let Some(place) = open.pop() {
            if !self.program.holds(place.ty) || !seen.insert(place) {
                continue;
            }

            match self.lent(place) {
                Some(lent) if lent.is_mut || is_pinned(self.program, lent.inside.ty) => {
                    all.push(lent.inside);
                    open.push(lent.inside);
                }
                Some(_) => {}
                None => open.extend(self.parts(place)),
            }
        }

        all
    }

    /// What a borrow leads to lasts longer than that does. Rust knows it, but not in an `async` function.
    pub fn inside_last_longer(&self, of: Place<'p>) -> BTreeSet<(Slot, Slot)> {
        let (mut all, mut open, mut seen) = (BTreeSet::new(), vec![of], HashSet::new());

        while let Some(place) = open.pop() {
            if !self.program.holds(place.ty) || !seen.insert(place) {
                continue;
            }

            if let Some(lent) = self.lent(place) {
                all.extend(self.first_ones(lent.inside, true).into_iter().map(|inside| (inside, lent.lifetime)));
                open.push(lent.inside);
            } else {
                open.extend(self.parts(place));
            }
        }

        all
    }

    /// All of these can go into each of the places.
    pub fn flow(&mut self, flows: &[Flow<'p>], into: &[Place<'p>]) {
        let mut is_found = vec![false; flows.len()];
        let mut seen = HashSet::new();

        for &place in into {
            self.fill(flows, place, &mut is_found, &mut seen);
        }

        // It goes there as another type, or through a pointer.
        for (flow, _) in flows.iter().zip(&is_found).filter(|(_, is_found)| !**is_found) {
            for &place in into {
                for lifetime in self.first_ones(place, true) {
                    self.outlives(flow, lifetime);
                }
            }
        }
    }
    fn fill(&mut self, flows: &[Flow<'p>], into: Place<'p>, is_found: &mut [bool], seen: &mut HashSet<Place<'p>>) {
        if !self.program.holds(into.ty) || !seen.insert(into) {
            return;
        }

        if let Some(Lent { lifetime, is_mut, inside }) = self.lent(into) {
            let mut is_known = false;

            for (i, flow) in flows.iter().enumerate() {
                for source in self.sources(flow, inside.ty) {
                    let Some(long) = source.lifetime else { continue };
                    self.longer.insert((long, lifetime));
                    self.relate(source.place, inside, is_mut, true);
                    (is_known, is_found[i]) = (true, true);
                }
            }

            if !is_known {
                flows.iter().for_each(|flow| self.outlives(flow, lifetime));
            }

            return;
        }

        for (i, flow) in flows.iter().enumerate() {
            for source in self.sources(flow, into.ty) {
                self.relate(source.place, into, false, false);
                is_found[i] = true;
            }
        }

        // A function that is stored, or a future, can have anything in it.
        if matches!(into.ty, Ty::Stored(_) | Ty::Future(_)) || is_of_rust(into.ty) {
            flows.iter().for_each(|flow| self.outlives(flow, into.at.here));
        }

        for part in self.parts(into) {
            self.fill(flows, part, is_found, seen);
        }
    }

    /// Where such a value is in what comes from there.
    fn sources(&self, flow: &Flow<'p>, ty: &Ty) -> Vec<Source<'p>> {
        let (mut all, mut seen) = (Vec::new(), HashSet::new());
        let mut open: Vec<Source> = flow.from.iter().map(|&place| Source { lifetime: None, place }).collect();
        let impls = self.program.dyns.iter().filter(|d| d.ty == *ty).flat_map(|d| &d.impls);
        let impls: Vec<&Ty> = impls.map(|i| &i.0).collect();
        let is_it = |t: &Ty| t == ty || impls.contains(&t);

        while let Some(Source { lifetime, place }) = open.pop() {
            if !seen.insert((place, lifetime)) {
                continue;
            }

            if !self.program.holds(place.ty) {
                if has_any_part(self.program, place.ty, &is_it, &mut Vec::new()) {
                    all.push(Source { lifetime, place });
                }

                continue;
            }

            if is_it(place.ty) {
                all.push(Source { lifetime, place });
            }

            match self.lent(place) {
                Some(lent) => {
                    let own = Some(lent.lifetime).filter(|l| l.at != At::Itself || flow.is_itself);
                    // What is behind a `&` can be lent for as long as that, and what is behind a `&mut`
                    // only as long as what that is behind.
                    let lifetime = if lent.is_mut { lifetime.or(own) } else { own };
                    open.push(Source { lifetime, place: lent.inside });
                }
                None => open.extend(self.parts(place).into_iter().map(|place| Source { lifetime, place })),
            }
        }

        all
    }

    /// The lifetimes in a value that all others in it last longer than.
    fn first_ones(&self, of: Place<'p>, is_itself: bool) -> BTreeSet<Slot> {
        let (mut all, mut open, mut seen) = (BTreeSet::new(), vec![of], HashSet::new());

        while let Some(place) = open.pop() {
            if !self.program.holds(place.ty) || !seen.insert(place) {
                continue;
            }

            match self.lent(place) {
                Some(lent) if lent.lifetime.at == At::Itself && !is_itself => open.push(lent.inside),
                Some(lent) => _ = all.insert(lent.lifetime),
                None => {
                    if matches!(place.ty, Ty::Stored(_) | Ty::Future(_) | Ty::Tasks(_)) || is_of_rust(place.ty) {
                        all.insert(place.at.here);
                    }

                    all.extend(self.of_dyn(place));
                    open.extend(self.parts(place));
                }
            }
        }

        all
    }
    /// The lifetimes that a `dyn` has of its own.
    fn of_dyn(&self, of: Place<'p>) -> Vec<Slot> {
        let Ty::Named(n, _) = of.ty else { return Vec::new() };

        match self.with_more.get(of.ty) {
            _ if !is_dyn(n) || !self.program.holds(of.ty) => Vec::new(),
            Some(depths) => of.at.each(depths),
            None => vec![of.at.here],
        }
    }
    fn outlives(&mut self, flow: &Flow<'p>, lifetime: Slot) {
        for &from in &flow.from {
            let all = self.first_ones(from, flow.is_itself);
            self.longer.extend(all.into_iter().map(|long| (long, lifetime)));
        }
    }

    /// The chain that a function gives has all of this in it. Rust lets it have only lifetimes that
    /// are in its type, and can't shorten each of them.
    pub fn captured(&mut self, flow: &Flow<'p>, lifetime: Slot) {
        self.outlives(flow, lifetime);

        for &from in &flow.from {
            let mut alone = Flows::new(self.program, self.with_more);
            alone.relate(from, Place { at: Lifetimes::all(lifetime), itself: Some(lifetime), ..from }, false, false);
            self.same.extend(alone.same);
        }
    }

    /// A value of the same type goes from there to here. Below a `&mut` it `is_exact`.
    fn relate(&mut self, from: Place<'p>, into: Place<'p>, is_exact: bool, is_inside: bool) {
        if !self.program.holds(from.ty) || !self.related.insert((from, into, is_exact)) {
            return;
        }

        if from.ty != into.ty {
            // It becomes a `dyn`.
            let at = Lifetimes { inner: into.at.here, beyond: into.at.behind, ..into.at };
            return self.relate(from, Place { ty: from.ty, at, itself: None }, is_exact, is_inside);
        }

        if let (Some(a), Some(b)) = (self.lent(from), self.lent(into)) {
            let of = a.inside.ty;
            let is_hidden = a.is_mut && hides(self.program, of);
            // `&'a mut dyn Log` is a `&'a mut (dyn Log + 'a)`, and only a whole value of it can be shortened.
            let is_shut = a.is_mut && is_inside && matches!(of, Ty::Named(n, _) if is_dyn(n)) && self.program.holds(of);
            self.link(a.lifetime, b.lifetime, is_exact || is_shut);

            if is_hidden {
                self.link(from.at.behind, into.at.behind, is_exact || is_inside);
            }

            return self.relate(a.inside, b.inside, is_exact || a.is_mut, true);
        }

        for (a, b) in self.of_dyn(from).into_iter().zip(self.of_dyn(into)) {
            self.link(a, b, true);
        }

        let is_exact = match from.ty {
            Ty::Named(n, _) if is_dyn(n) => return,
            Ty::Stored(_) | Ty::Future(_) | Ty::Tasks(_) => {
                let is_tasks = matches!(from.ty, Ty::Tasks(_));
                self.link(from.at.here, into.at.here, is_exact || is_tasks);
                true
            }
            t if is_of_rust(t) => return self.link(from.at.here, into.at.here, true),
            Ty::Lazy(_) | Ty::Ptr(_, true) => true,
            _ => is_exact,
        };

        for (a, b) in self.parts(from).into_iter().zip(self.parts(into)) {
            self.relate(a, b, is_exact, true);
        }
    }
    fn link(&mut self, long: Slot, short: Slot, is_exact: bool) {
        if long == short {
            return;
        }

        if is_exact {
            self.same.insert((long, short));
            return;
        }

        self.longer.insert((long, short));

        // In a variable of the function, both can have one lifetime: `let all = Keep { it: words }`.
        if long.at == At::Inner {
            self.longer.insert((Slot { at: At::Here, ..long }, short));
        }
    }
}

fn is_of_rust(t: &Ty) -> bool {
    matches!(t, Ty::Named(n, _) if n.starts_with("Rust."))
}

/// What is known about the lifetimes of a function: which ones are one and the same, and what lasts
/// longer than what.
pub(super) struct Known {
    same: BTreeMap<Slot, Slot>,
    pub longer: BTreeSet<(Slot, Slot)>,
}

impl Known {
    /// `is_first` are those that give the others their name. Two lifetimes of a `fixed` parameter
    /// keep their own names.
    pub fn new(flows: Flows, is_first: impl Fn(Slot) -> bool, fixed: Option<usize>) -> Known {
        let mut known = Known { same: BTreeMap::new(), longer: flows.longer };

        for (a, b) in flows.same {
            known.join(a, b, &is_first, fixed);
        }

        known.settle();
        known
    }
    pub fn of(&self, slot: Slot) -> Slot {
        self.same.get(&slot).copied().unwrap_or(slot)
    }
    /// From now on both have one name.
    pub fn join(&mut self, a: Slot, b: Slot, is_first: &impl Fn(Slot) -> bool, fixed: Option<usize>) {
        let (a, b) = (self.of(a), self.of(b));

        if a == b {
            return;
        }

        let of_fixed = |one: Slot| {
            let mut all = self.same.iter().filter(|s| *s.1 == one).map(|s| *s.0).chain([one]);
            all.any(|s| Some(s.of) == fixed)
        };

        if of_fixed(a) && of_fixed(b) {
            self.longer.extend([(a, b), (b, a)]);
            return;
        }

        let (name, other) = if (!is_first(a), a) < (!is_first(b), b) { (a, b) } else { (b, a) };
        self.same.values_mut().filter(|to| **to == other).for_each(|to| *to = name);
        self.same.insert(other, name);
    }
    pub fn settle(&mut self) {
        let all = std::mem::take(&mut self.longer);
        let all = all.into_iter().map(|(long, short)| (self.of(long), self.of(short)));
        self.longer = all.filter(|(long, short)| long != short).collect();
    }
    /// The only one that this has to last shorter than, if nothing else is known about it.
    pub fn only_source(&self, slot: Slot) -> Option<Slot> {
        let mut longer = self.longer.iter().filter(|l| l.1 == slot);
        let only = longer.next()?.0;
        (longer.next().is_none() && !self.longer.iter().any(|l| l.0 == slot)).then_some(only)
    }
}
