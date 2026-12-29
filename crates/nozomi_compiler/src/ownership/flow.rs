//! What was moved before each step, and which borrows are used after it.

use super::graph::{
    short_capture, Act, Body, Capture, From, Given, Graph, How, LentTo, Local, Node, Origin, PartKind, Place, Step,
    TextPart, Uses,
};
use crate::ast::Span;
use crate::check::CheckError;
use crate::core::{Closures, Kept, Lending, Ty};
use crate::fix::{Applies, Fix};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::rc::Rc;

/// Borrows, by the step that makes them.
type Borrows = BTreeSet<usize>;
/// The borrows of each variable. There is a state for every step, and most steps change
/// nothing, so the states share them.
type Held = BTreeMap<usize, Rc<Borrows>>;

#[derive(Clone, Default, PartialEq)]
struct State {
    /// The steps that moved something that hasn't got a new value since.
    moved: BTreeSet<usize>,
    /// The borrows that each variable can hold.
    holds: Held,
    /// Those of them that a `drop` in it uses. Only known if `Graph::has_mixed`.
    dropped: Held,
}

#[derive(Clone, Copy, PartialEq)]
enum Use {
    Look,
    Change,
    /// A new value, whatever the old one was.
    Replace,
}

/// The errors in a function, and what its closures do with the borrows that they
/// are called with.
pub fn errors(graph: &Graph) -> (Vec<CheckError>, Closures) {
    let (mut errors, mut closures) = (Vec::new(), Closures::default());

    for body in &graph.bodies {
        let mut flow = Flow::new(graph, body);
        flow.find_errors();
        errors.append(&mut flow.errors);
        closures.lending.extend(flow.lending);

        for (holder, is_kept) in flow.closures {
            let of = graph.locals[holder].given.as_ref().expect("a closure's parameter");

            if is_kept {
                closures.kept.insert(of.name.clone());
            } else {
                closures.returned.insert(of.name.clone(), of.how == How::Change);
            }
        }
    }

    (errors, closures)
}

/// The parameters that are functions and that this one has several futures of at once.
pub fn together(graph: &Graph) -> BTreeSet<usize> {
    let all = graph.bodies.iter().map(|body| {
        let mut flow = Flow::new(graph, body);
        flow.find_errors();
        flow.together
    });
    all.flatten().collect()
}

/// The types of the functions stored here whose futures borrow what the function has.
pub fn lending_stored(graph: &Graph) -> Vec<Ty> {
    let mut all = Vec::new();

    for body in &graph.bodies {
        let flow = Flow::new(graph, body);

        for (node, state) in body.nodes.iter().zip(flow.states()) {
            if let (Act::Stored { function, ty, .. }, Some(state)) = (&node.act, state) {
                if flow.is_lending(&state, &flow.results_of(&state, *function)) {
                    all.push(ty.clone());
                }
            }
        }
    }

    all
}

/// Every `x.clone` that is the last use of `x`.
pub fn needless_clones(graph: &Graph) -> Vec<CheckError> {
    graph.bodies.iter().flat_map(|body| Flow::new(graph, body).needless_clones()).collect()
}

/// Which of the borrows that a function gets it returns, and which it keeps.
pub fn lending(graph: &Graph) -> Lending {
    let body = graph.bodies.last().expect("the function's own body");
    let flow = Flow::new(graph, body);
    let origin = |b: &usize| {
        let of = flow.borrowed(*b).0.local;
        graph.origins.iter().find(|o| o.0 == of)
    };
    let lent = |b: &usize| origin(b).map(|o| (o.1, o.2 != Origin::Value));
    let mut lending = Lending::default();
    let mut given_by = BTreeSet::new();

    for (node, state) in body.nodes.iter().zip(flow.states()) {
        let Some(state) = state else { continue };

        if let Act::Give { to, from, is_brief, .. } = &node.act {
            let functions = state.held(*to).iter().filter_map(origin).map(|o| o.1).collect::<BTreeSet<_>>();

            if *is_brief {
                lending.brief.extend(&functions);
            }

            for b in flow.all_from(&state, from) {
                match lent(&b) {
                    Some((i, inside)) => given_by.extend(functions.iter().map(|&f| (f, i, inside))),
                    // What a reference leads to can stay, unless it is changed later.
                    None if flow.borrowed(b).0.is_behind_reference() && !flow.is_disturbed(b) => {}
                    None => lending.brief.extend(&functions),
                }
            }
        }

        if let Act::Return(value) = node.act {
            lending.returned.extend(state.held(value).iter().filter_map(lent));
        }

        for &(value, into, at) in graph.origins.iter().filter(|o| o.2 != Origin::Inside) {
            let behind = at == Origin::Behind;

            for &(_, from, of) in state.held(value).iter().filter_map(origin) {
                // `self.out.push self.text` is new, and the rest was there.
                if from != into || behind && of == Origin::Inside {
                    lending.kept.insert(Kept { into, behind, from, inside: of != Origin::Value });
                }
            }
        }
    }

    lending.given = Some(given_by);
    lending
}

struct Flow<'a> {
    graph: &'a Graph,
    locals: &'a [Local],
    nodes: &'a [Node],
    captures: &'a [Capture],
    is_closure: bool,
    is_short: bool,
    /// The variables from outside a closure that can hold borrows. What they
    /// hold lasts longer than the closure.
    outside: BTreeSet<usize>,
    before: Vec<Vec<usize>>,
    /// The variables whose borrows are used after each step.
    used_after: Vec<BTreeSet<usize>>,
    /// The variables whose `drop` still runs after each step.
    dropped_after: Vec<BTreeSet<usize>>,
    /// The parameters of closures that outlive a call, and whether they stay
    /// somewhere. Otherwise the closure only gives them back.
    closures: BTreeMap<usize, bool>,
    /// The other parameters of closures: what they are called with is free again
    /// after the call.
    brief: BTreeSet<usize>,
    /// See `Closures::lending` and `Lending::together`.
    lending: HashSet<Span>,
    together: BTreeSet<usize>,
    errors: Vec<CheckError>,
    reported: HashSet<(usize, usize)>,
    /// The borrows that were an error already, because their place was lent.
    clashing: HashSet<usize>,
}

impl<'a> Flow<'a> {
    fn new(graph: &'a Graph, Body { nodes, captures, is_closure, is_short }: &'a Body) -> Flow<'a> {
        let locals = &graph.locals[..];
        let mut before = vec![Vec::new(); nodes.len()];

        for (i, node) in nodes.iter().enumerate() {
            node.next.iter().for_each(|&n| before[n].push(i));
        }

        let used_after = vec![BTreeSet::new(); nodes.len()];
        let dropped_after = used_after.clone();
        let outside = captures.iter().map(|c| c.place.local).filter(|&l| locals[l].holds).collect();
        let (closures, brief, lending, together, errors, reported, clashing) = Default::default();
        Flow {
            graph,
            locals,
            nodes,
            captures,
            is_closure: *is_closure,
            is_short: *is_short,
            outside,
            before,
            used_after,
            dropped_after,
            closures,
            brief,
            lending,
            together,
            errors,
            reported,
            clashing,
        }
    }

    fn find_errors(&mut self) {
        self.find_uses();
        let states = self.states_of_closures();
        let mut there = self.returned(&states);
        self.find_shared(&states, &mut there);

        for (i, state) in states.iter().enumerate() {
            if let Some(state) = state {
                self.check_kept(state);
                self.check_brief(i, state);
                self.check_given(i, state);

                if !self.nodes[i].is_inside {
                    self.check(i, state, &there[i]);
                }
            }
        }

        // Last, because the errors above say more about the same borrow.
        states.iter().flatten().for_each(|state| self.check_unwound(state));
    }

    /// One closure can call another, so what the first keeps is known only after the second.
    fn states_of_closures(&mut self) -> Vec<Option<State>> {
        loop {
            let states = self.states();
            self.closures = self.find_closures(&states);
            let holders = (0..self.locals.len()).filter(|&l| self.locals[l].given.is_some());
            let brief: BTreeSet<usize> = holders.filter(|l| !self.closures.contains_key(l)).collect();

            if brief == self.brief {
                return states;
            }

            self.brief = brief;
        }
    }

    fn needless_clones(mut self) -> Vec<CheckError> {
        if self.nodes.iter().all(|n| n.clone_until.is_none()) {
            return Vec::new();
        }

        self.find_uses();
        let states = self.states();
        let mut found = Vec::new();

        for (i, node) in self.nodes.iter().enumerate() {
            let (Some(end), Act::Borrow { place, .. }, Some(state)) = (node.clone_until, &node.act, &states[i]) else {
                continue;
            };
            // In a generic function, a copy of a number says nothing about the rest.
            let is_own = self.locals[place.local].moves
                && self.nodes.iter().any(|n| matches!(n.act, Act::Start(l) if l == place.local));
            let is_borrowed = self.used_later(i, state).iter().any(|&b| self.borrowed(b).0.local == place.local);
            let (span, name) = (&node.span, &self.locals[place.local].name);

            if name.is_none() || !place.path.is_empty() || !is_own || is_borrowed || span.end >= end {
                continue;
            }

            if !self.is_used_after(i, place.local) {
                let message = format!("{} isn't used after this, so it needs no copy", self.name(place));
                found.push(CheckError {
                    help: Some("leave out the `.clone`".into()),
                    fix: Fix::replace(Applies::Machine, span.end..end, ""),
                    ..CheckError::new("needless-clone", &(span.start..end), message)
                });
            }
        }

        found
    }

    fn is_used_after(&self, step: usize, local: usize) -> bool {
        let mut work = self.nodes[step].next.clone();
        let mut seen = HashSet::new();

        while let Some(i) = work.pop() {
            if !seen.insert(i) {
                continue;
            }

            let act = &self.nodes[i].act;
            let is_part_of_it = matches!(act, Act::Write(p) if p.local == local && !p.path.is_empty());

            if is_part_of_it || uses(act).contains(&local) {
                return true;
            }

            if starts_over(act) != Some(local) {
                work.extend(&self.nodes[i].next);
            }
        }

        false
    }

    // ------------------------------------------------------------- facts

    fn find_uses(&mut self) {
        self.used_after = self.after(|act| {
            let uses = uses(act).into_iter();
            uses.filter(|&l| self.locals[l].holds).collect()
        });
        self.dropped_after = self.after(|act| {
            let gone = starts_over(act).into_iter();
            gone.filter(|&l| !matches!(act, Act::Hold { .. }) && self.locals[l].has_drop).collect()
        });
    }
    /// The variables that these steps use, before each has a new value.
    fn after(&self, uses: impl Fn(&Act) -> Vec<usize>) -> Vec<BTreeSet<usize>> {
        let mut after = vec![BTreeSet::new(); self.nodes.len()];
        let mut work: Vec<usize> = (0..self.nodes.len()).collect();

        while let Some(i) = work.pop() {
            let mut used = after[i].clone();

            if let Some(new) = starts_over(&self.nodes[i].act) {
                used.remove(&new);
            }

            used.extend(uses(&self.nodes[i].act));

            for &b in &self.before[i] {
                let known = after[b].len();
                after[b].extend(&used);

                if after[b].len() > known {
                    work.push(b);
                }
            }
        }

        after
    }

    /// The state before each step that can be reached.
    fn states(&self) -> Vec<Option<State>> {
        let mut states: Vec<Option<State>> = vec![None; self.nodes.len()];
        states[0] = Some(State::default());
        let mut work = vec![0];

        while let Some(i) = work.pop() {
            let mut state = states[i].clone().expect("only reached steps are in `work`");
            self.step(i, &mut state);
            let next = &self.nodes[i].next;

            for (n, &to) in next.iter().enumerate() {
                let is_new = match &mut states[to] {
                    Some(old) => old.join(&state),
                    empty => {
                        *empty = Some(if n + 1 == next.len() { std::mem::take(&mut state) } else { state.clone() });
                        true
                    }
                };

                if is_new {
                    work.push(to);
                }
            }
        }

        states
    }

    fn step(&self, i: usize, state: &mut State) {
        match &self.nodes[i].act {
            Act::Move(place) => {
                state.moved.insert(i);

                if place.path.is_empty() && !self.outside.contains(&place.local) {
                    state.holds.remove(&place.local);
                    state.dropped.remove(&place.local);
                }
            }
            Act::Write(place) => {
                state.moved.retain(|&m| !self.moved_place(m).is_in(place));
                self.forget(state, |at| at.is_in(place) && has_reference(&at.path[place.path.len()..]));

                if place.path.is_empty() && !self.outside.contains(&place.local) {
                    state.holds.remove(&place.local);
                    state.dropped.remove(&place.local);
                }
            }
            Act::Borrow { to, place, .. } => {
                let mut held = self.kept_by(state, place);
                held.insert(i);
                add(&mut state.holds, *to, held);
            }
            Act::Load { to, place } => {
                let held = self.borrows_in(state, place, 0);
                add(&mut state.holds, *to, held);

                if self.graph.has_mixed {
                    let dropped = self.dropped_in(state, place, 0);
                    add(&mut state.dropped, *to, dropped);
                }
            }
            Act::Hold { to, from } => {
                let held = Rc::new(self.all_from(state, from));

                if self.graph.has_mixed {
                    state.dropped.insert(*to, Rc::new(self.dropped_from(state, from)));
                }

                state.holds.insert(*to, held);
            }
            Act::Uses(local) => {
                state.dropped.insert(*local, Rc::new(state.held(*local).clone()));
            }
            Act::Store { into, mutable, behind, from } => {
                let (held, dropped) = (self.all_from(state, from), self.dropped_from(state, from));
                self.add_behind(state, (*into, *mutable), 1 + usize::from(*behind), &held, &dropped);
            }
            Act::StoreAt { into, from } => {
                let (held, dropped) = (state.held(*from).clone(), self.dropped_from(state, &[From::Same(*from)]));
                self.add_at(state, into, &held, &dropped);
            }
            Act::Give { to, param, from, .. } => {
                let (held, dropped) = (self.all_from(state, from), self.dropped_from(state, from));

                for holder in self.holders(state, *to, *param).difference(&self.brief) {
                    self.add_to(state, *holder, &held, &dropped);
                }
            }
            Act::Start(local) | Act::End(local) => {
                state.holds.remove(local);
                state.dropped.remove(local);
                state.moved.retain(|&m| self.moved_place(m).local != *local);
                self.forget(state, |at| at.local == *local);
            }
            Act::Read(_) | Act::Change(_) | Act::Use(_) | Act::Together(_) | Act::Stored { .. } => {}
            Act::Wait(_) | Act::Return(_) | Act::Nothing => {}
        }
    }

    /// Drop the borrows of places that are no longer what they were.
    fn forget(&self, state: &mut State, is_gone: impl Fn(&Place) -> bool) {
        for held in state.holds.values_mut().chain(state.dropped.values_mut()) {
            if held.iter().any(|&b| is_gone(self.borrowed(b).0)) {
                Rc::make_mut(held).retain(|&b| !is_gone(self.borrowed(b).0));
            }
        }
    }
    /// Adds to what a reference leads to, through this many of them. The other part of
    /// `to` says whether it is a `&mut`.
    fn add_behind(&self, state: &mut State, to: (usize, bool), steps: usize, held: &Borrows, dropped: &Borrows) {
        let (reference, mutable) = to;
        let mut into = BTreeSet::from([reference]);

        for step in 0..steps {
            let next: BTreeSet<_> = into.iter().flat_map(|&l| self.led_to(state, l, mutable || step > 0)).collect();

            if next.is_empty() {
                break;
            }

            into = next;
        }

        into.remove(&reference);
        into.into_iter().for_each(|local| self.add_to(state, local, held, dropped));
    }
    fn add_to(&self, state: &mut State, local: usize, held: &Borrows, dropped: &Borrows) {
        // `lexer.tokens.push lexer.text`: the tokens don't get the `&mut` of themselves.
        let is_itself = |&&b: &&usize| matches!(self.borrowed(b), (p, true) if *p == Place { local, path: vec![] });
        add(&mut state.holds, local, held.iter().filter(|b| !is_itself(b)).copied());

        if self.graph.has_mixed {
            let dropped = if self.locals[local].drop_uses == Uses::All { held } else { dropped };
            add(&mut state.dropped, local, dropped.iter().copied());
        }
    }
    /// Those borrows of these that a `drop` in the values uses.
    fn dropped_from(&self, state: &State, from: &[From]) -> Borrows {
        if !self.graph.has_mixed {
            return Borrows::new();
        }

        let each = from.iter().flat_map(|f| match f {
            From::Same(l) => self.dropped(state, *l),
            From::Inside(l) => self.dropped_behind(state, &state.held(*l), 0),
            From::Result(l) => {
                let of = self.reached(*l, state, Borrows::new()).into_iter().map(|b| self.borrowed(b).0.local);
                of.filter(|&l| self.locals[l].result_of.is_some()).flat_map(|l| self.dropped(state, l)).collect()
            }
        });
        each.collect()
    }
    fn dropped(&self, state: &State, local: usize) -> Borrows {
        match self.locals[local].drop_uses {
            Uses::Nothing => Borrows::new(),
            _ => state.dropped.get(&local).map_or(Borrows::new(), |held| (**held).clone()),
        }
    }
    fn dropped_behind(&self, state: &State, borrows: &Borrows, depth: usize) -> Borrows {
        let of = |&b: &usize| match &self.nodes[b].act {
            Act::Borrow { place, carries: true, .. } if depth < 8 => self.dropped_in(state, place, depth + 1),
            _ => Borrows::new(),
        };
        borrows.iter().flat_map(of).collect()
    }
    fn dropped_in(&self, state: &State, place: &Place, depth: usize) -> Borrows {
        match place.path.iter().rposition(|s| matches!(s, Step::Deref(_))) {
            None => self.dropped(state, place.local),
            Some(last) => {
                let reference = Place { local: place.local, path: place.path[..last].to_vec() };
                self.dropped_behind(state, &self.borrows_in(state, &reference, depth), depth)
            }
        }
    }
    /// The variables that a reference can lead to.
    fn led_to(&self, state: &State, reference: usize, is_changed: bool) -> BTreeSet<usize> {
        let (mut work, mut seen, mut found) = (vec![reference], BTreeSet::new(), BTreeSet::new());

        while let Some(reference) = work.pop() {
            for &b in state.held(reference).iter().filter(|&&b| seen.insert(b)) {
                let (place, mutable) = self.borrowed(b);

                if is_changed && !mutable {
                    continue;
                }

                if self.leads_on(state, place) {
                    work.push(place.local);
                } else {
                    found.insert(place.local);
                }
            }
        }

        found
    }
    fn add_at(&self, state: &mut State, place: &Place, held: &Borrows, dropped: &Borrows) {
        if self.leads_on(state, place) {
            self.add_behind(state, (place.local, true), place.references(), held, dropped);
        } else {
            self.add_to(state, place.local, held, dropped);
        }
    }
    /// What `*all` is can hold more, and not the reference `all`.
    fn leads_on(&self, state: &State, place: &Place) -> bool {
        place.is_behind_reference() && !state.held(place.local).is_empty()
    }

    fn moved_place(&self, step: usize) -> &'a Place {
        let Act::Move(place) = &self.nodes[step].act else { unreachable!() };
        place
    }
    /// What a borrow is of, and whether it is a `&mut`.
    fn borrowed(&self, step: usize) -> (&'a Place, bool) {
        let Act::Borrow { place, mutable, .. } = &self.nodes[step].act else { unreachable!() };
        (place, *mutable)
    }

    fn all_from(&self, state: &State, from: &[From]) -> Borrows {
        let each = from.iter().flat_map(|f| match f {
            From::Same(l) => state.held(*l).clone(),
            From::Inside(l) => &self.inside(state, state.held(*l), 0) | &self.to_lending(state, *l),
            From::Result(l) => &self.results(state, *l) | &self.to_lending(state, *l),
        });
        each.collect()
    }
    /// The borrows that lead to a stored function, if its futures need those.
    fn to_lending(&self, state: &State, function: usize) -> Borrows {
        let held = state.held(function);
        held.iter().any(|&b| self.nodes[b].is_lending).then(|| held.clone()).unwrap_or_default()
    }
    /// What holds the borrows that a closure gets as this parameter.
    fn holders(&self, state: &State, closure: usize, param: usize) -> BTreeSet<usize> {
        let all = self.reached(closure, state, Borrows::new()).into_iter().map(|b| self.borrowed(b).0.local);
        all.filter(|&l| self.locals[l].given.as_ref().is_some_and(|g| g.number == param)).collect()
    }
    fn find_closures(&self, states: &[Option<State>]) -> BTreeMap<usize, bool> {
        let of = |b: &usize| -> Option<(usize, &Given)> {
            let Act::Borrow { to, place, .. } = &self.nodes[*b].act else { return None };
            (*to == place.local).then_some(())?;
            Some((*to, self.locals[*to].given.as_ref()?))
        };
        // What a stored function gives always lasts as long as what it is called with.
        let steps = self.nodes.iter().zip(states).filter_map(|(node, state)| Some((&node.act, state.as_ref()?)));
        let stored: BTreeSet<usize> = steps
            .filter_map(
                |(act, state)| if let Act::Stored { function, .. } = act { Some((*function, state)) } else { None },
            )
            .flat_map(|(function, state)| self.reached(function, state, Borrows::new()))
            .map(|b| self.borrowed(b).0.local)
            .collect();
        let mut all = BTreeMap::new();

        for (&local, held) in states.iter().flatten().flat_map(|s| &s.holds) {
            for (holder, given) in held.iter().filter_map(of) {
                let is_result = given.result == Some(local);

                if is_result || local < given.first {
                    let is_own = |b| of(b).is_some_and(|o| o.1.result == Some(local));
                    let is_mixed = given.is_exact || given.how == How::Take || !held.iter().all(is_own);
                    *all.entry(holder).or_default() |= !is_result || is_mixed && !stored.contains(&holder);
                }
            }
        }

        all
    }
    /// The borrows that a function gives, other than what it is called with. If what it
    /// gives borrows what the function has, that needs the function too.
    fn results(&self, state: &State, function: usize) -> Borrows {
        let of = |b: &usize| &self.locals[self.borrowed(*b).0.local];
        let results = self.results_of(state, function);
        let given = results.iter().flat_map(|&l| state.held(l)).filter(|b| of(b).given.is_none() && !of(b).is_env);
        let mut all: Borrows = given.copied().collect();
        let is_lending = self.is_lending(state, &results);

        if is_lending || !self.unknown(state, function, &results).is_empty() {
            let own = state.held(function).iter().filter(|b| of(b).given.is_none() && of(b).result_of.is_none());
            all.extend(own.filter(|b| is_lending || self.nodes[**b].is_call));
        }

        all
    }
    /// What holds the borrows that it gives.
    fn results_of(&self, state: &State, function: usize) -> BTreeSet<usize> {
        let of = self.reached(function, state, Borrows::new()).into_iter().map(|b| self.borrowed(b).0.local);
        of.filter(|&l| self.locals[l].result_of.is_some()).collect()
    }
    /// Is what it gives still right after the function itself is gone? A closure that owns
    /// nothing only has borrows, and those last.
    fn outlasts(&self, state: &State, function: usize) -> bool {
        let results = self.results_of(state, function);
        !results.is_empty() && !self.env_borrows(state, &results).any(|b| !self.borrowed(b).1)
    }
    /// Does it give a future that borrows what the function owns or changes?
    fn is_lending(&self, state: &State, results: &BTreeSet<usize>) -> bool {
        self.env_borrows(state, results).next().is_some()
    }
    fn env_borrows<'s>(&'s self, state: &'s State, results: &'s BTreeSet<usize>) -> impl Iterator<Item = usize> + 's {
        // Anything else than a future that does this is an error where the closure is.
        let gives_future = |l: &usize| self.locals[*l].closure.as_ref().is_some_and(|c| c.gives_future);
        let held = results.iter().copied().filter(gives_future).flat_map(|l| state.held(l));
        held.copied().filter(|&b| self.locals[self.borrowed(b).0.local].is_env)
    }
    /// The parameters that this function calls, if only those know whether they do that.
    fn unknown(&self, state: &State, function: usize, results: &BTreeSet<usize>) -> BTreeSet<usize> {
        let held = results.iter().flat_map(|&l| state.held(l)).chain(state.held(function));
        let of = held.map(|&b| (self.borrowed(b), &self.locals[self.borrowed(b).0.local].function));
        let of = of.filter(|((_, mutable), f)| *mutable && f.changes.is_none()).flat_map(|(_, f)| &f.calls);
        of.copied().collect()
    }
    /// The borrows in what these borrows are of.
    fn inside(&self, state: &State, borrows: &Borrows, depth: usize) -> Borrows {
        let of = |&b: &usize| match &self.nodes[b].act {
            Act::Borrow { place, carries: true, .. } if depth < 8 => self.borrows_in(state, place, depth + 1),
            _ => Borrows::new(),
        };
        borrows.iter().flat_map(of).collect()
    }
    /// The borrows that the value in a place holds.
    fn borrows_in(&self, state: &State, place: &Place, depth: usize) -> Borrows {
        let mut held = state.held(place.local).clone();

        for step in &place.path {
            if let Step::Deref(_) = step {
                held = self.inside(state, &held, depth);
            }
        }

        held
    }
    /// The borrows that a borrow of this place needs: `&(*r).name` can't last
    /// longer than `r` does.
    fn kept_by(&self, state: &State, place: &Place) -> Borrows {
        let mut kept = Borrows::new();

        for (i, step) in place.path.iter().enumerate().rev() {
            if let Step::Deref(mutable) = step {
                let reference = Place { local: place.local, path: place.path[..i].to_vec() };
                kept.extend(self.borrows_in(state, &reference, 0));

                if !mutable {
                    break;
                }
            }
        }

        kept
    }

    /// Borrows that the function returns, on any of its ways out. To `rustc`
    /// they last from where they are made until every way out.
    fn returned(&self, states: &[Option<State>]) -> Vec<Borrows> {
        let mut returned = Borrows::new();

        for (node, state) in self.nodes.iter().zip(states) {
            if let (Act::Return(value), Some(state)) = (&node.act, state) {
                returned.extend(state.held(*value).iter().filter(|&&b| self.borrowed(b).0.is_behind_reference()));
            }
        }

        let mut at = vec![Borrows::new(); self.nodes.len()];

        for b in returned {
            for i in self.steps_after(b, |_| true) {
                at[i].insert(b);
            }
        }

        at
    }
    /// Borrows that more than one variable has at some point. To `rustc` they last as
    /// long as any of these is used, also on a way where only another one got it:
    /// `match one with | Some _ -> kept.push r | None -> word = "b"`.
    fn find_shared(&self, states: &[Option<State>], there: &mut [Borrows]) {
        let mut holders: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();

        for state in states.iter().flatten() {
            for (&local, held) in state.holds.iter().filter(|(&l, _)| self.locals[l].name.is_some()) {
                for &b in held.iter() {
                    holders.entry(b).or_default().insert(local);
                }
            }
        }

        // What has a borrow of `kept` leads to what `kept` has.
        loop {
            let mut more = Vec::new();

            for (&b, by) in &holders {
                let of = match &self.nodes[b].act {
                    Act::Borrow { place, carries: true, .. } if !place.is_behind_reference() => place,
                    _ => continue,
                };

                for (&inner, has) in &holders {
                    if inner != b && has.contains(&of.local) && !by.is_subset(has) {
                        more.push((inner, by.clone()));
                    }
                }
            }

            if more.is_empty() {
                break;
            }

            more.into_iter().for_each(|(b, by)| holders.get_mut(&b).unwrap().extend(by));
        }

        for (&b, by) in holders.iter().filter(|h| h.1.len() > 1) {
            let is_there = |i: usize| {
                let new = starts_over(&self.nodes[i].act);
                let has =
                    |l: &usize| states[i].as_ref().is_some_and(|s| s.holds.get(l).is_some_and(|h| h.contains(&b)));
                self.used_after[i].iter().any(|l| Some(*l) != new && (by.contains(l) || has(l)))
            };

            for i in self.steps_after(b, is_there) {
                there[i].insert(b);
            }
        }
    }
    /// The steps that can follow a borrow before its place is another one, as far
    /// as the borrow is there.
    fn steps_after(&self, borrow: usize, is_there: impl Fn(usize) -> bool) -> BTreeSet<usize> {
        let place = self.borrowed(borrow).0;
        let mut steps = BTreeSet::new();
        let mut work = self.nodes[borrow].next.clone();

        while let Some(i) = work.pop() {
            let is_gone = match &self.nodes[i].act {
                Act::Write(p) => place.is_in(p) && has_reference(&place.path[p.path.len()..]),
                Act::Start(l) | Act::End(l) => *l == place.local,
                _ => false,
            };

            if is_there(i) && steps.insert(i) && !is_gone {
                work.extend(&self.nodes[i].next);
            }
        }

        steps
    }
    /// Is the place of this borrow changed or gone at some point after it?
    fn is_disturbed(&self, borrow: usize) -> bool {
        let (of, mutable) = self.borrowed(borrow);
        self.steps_after(borrow, |_| true).into_iter().any(|i| {
            let step = step_on(&self.nodes[i].act);
            step.is_some_and(|(place, how)| (how != Use::Look || mutable) && conflicts(of, &place, how))
        })
    }

    // ------------------------------------------------------------- checks

    /// `there` are borrows that count here although nothing on this way has them.
    fn check(&mut self, i: usize, state: &State, there: &Borrows) {
        let act = &self.nodes[i].act;

        match act {
            Act::Read(p) | Act::Move(p) | Act::Borrow { place: p, .. } | Act::Change(p) => {
                self.check_moved(i, p, state, |m, p| m.is_in(p) || p.is_in(m))
            }
            Act::Write(p) => self.check_moved(i, p, state, |m, p| p.is_in(m) && p != m),
            Act::Return(value) => self.check_returned(i, *value, state),
            Act::Wait(locks) => self.check_locks(i, locks, state),
            _ => {}
        }

        let Some((place, how)) = step_on(act) else { return };
        let here = self.used_later(i, state);
        let mut borrows = here.clone();
        borrows.extend(there);

        for b in borrows {
            let (of, mutable) = self.borrowed(b);
            // A task can still have the `&mut` that the last round of a loop made here.
            let is_itself = b == i && !(mutable && here.contains(&b));

            if is_itself || how == Use::Look && !mutable || !conflicts(of, &place, how) {
                continue;
            }

            // The call itself, or a use of what was moved, is where the error is then.
            let is_moved = self.nodes[b].lent.is_some_and(|l| i <= l.until) && matches!(act, Act::Move(_));

            if is_moved || self.clashing.contains(&b) {
                continue;
            }

            if !self.reported.insert((b, place.local)) {
                continue;
            }

            match act {
                Act::End(_) if !self.nodes[b].is_for_later && self.outlasts(state, place.local) => {}
                Act::End(_) => {
                    let mut dropped = self.dropped_after[i].difference(&self.used_after[i]);
                    let user = dropped.find(|&&l| self.used_by_drop(l, state, Borrows::new()).contains(&b));
                    self.outlives(i, b, &place, user.copied())
                }
                _ if how != Use::Look && self.part_in_use(i, b, &place, state) => {}
                _ => self.conflict(i, b, &place, how, here.contains(&b)),
            }
        }
    }

    /// The borrows that something can still use after this step.
    fn used_later(&self, i: usize, state: &State) -> Borrows {
        let new = match &self.nodes[i].act {
            Act::Borrow { to, .. } => Some(*to),
            act => starts_over(act),
        };

        let used = self.used_after[i].iter().chain(&self.outside).filter(|&&l| Some(l) != new);
        let used = used.fold(Borrows::new(), |all, &local| self.reached(local, state, all));
        let dropped = self.dropped_after[i].iter().filter(|&&l| Some(l) != new && !self.is_moved(l, state));
        dropped.fold(used, |all, &local| self.used_by_drop(local, state, all))
    }
    /// What a variable holds, and what is held by what it leads to.
    fn reached(&self, local: usize, state: &State, all: Borrows) -> Borrows {
        self.reached_from(state.held(local).clone(), state, all)
    }
    /// The same for what its end can use.
    fn used_by_drop(&self, local: usize, state: &State, all: Borrows) -> Borrows {
        let is_mixed = self.locals[local].drop_uses == Uses::Part;
        let held = if is_mixed { self.dropped(state, local) } else { state.held(local).clone() };
        self.reached_from(held, state, all)
    }
    fn reached_from(&self, mut more: Borrows, state: &State, mut all: Borrows) -> Borrows {
        while !more.is_empty() {
            let inside = self.inside(state, &more, 0);
            all.extend(&more);
            more = inside.difference(&all).copied().collect();
        }

        all
    }
    /// Without a part of it, the rest still has its `drop`. To `rustc` that uses all that
    /// the whole value held.
    fn is_moved(&self, local: usize, state: &State) -> bool {
        state.moved.iter().any(|&m| *self.moved_place(m) == Place { local, path: vec![] })
    }

    /// Another task that wants the lock would stop the thread for ever.
    fn check_locks(&mut self, i: usize, locks: &[usize], state: &State) {
        if locks.iter().any(|&l| !self.is_moved(l, state)) {
            self.errors.push(CheckError {
                help: Some("let it go first: `drop` it, or use it in a function that doesn't wait".into()),
                ..CheckError::new("lock-while-waiting", &self.nodes[i].span, "a lock can't be held during an `await`")
            });
        }
    }

    fn check_moved(&mut self, i: usize, place: &Place, state: &State, overlaps: impl Fn(&Place, &Place) -> bool) {
        for &m in &state.moved {
            if overlaps(self.moved_place(m), place) && self.reported.insert((m, usize::MAX)) {
                if matches!(self.locals[place.local].ty.strip(), Ty::Fn(..)) {
                    self.function_moved(i, m, place);
                    return;
                }

                let message = format!("{} was moved, so it can't be used here", self.name(place));
                let e = CheckError {
                    notes: self.note(m, i, "it was moved here"),
                    help: Some("copy it with `.clone` where it is moved, or borrow it instead".into()),
                    fix: self.copied(m),
                    ..CheckError::new("use-after-move", &self.nodes[i].span, message)
                };
                self.errors.push(e);
                return;
            }
        }
    }

    /// A function that changes something, or that owns something, isn't copied.
    fn function_moved(&mut self, i: usize, moved: usize, place: &Place) {
        let local = &self.locals[place.local];

        if self.report_to_givers(i, place) {
            return;
        }

        let (name, value) = (self.name(place), &local.function);

        let message = match (&value.moves, &value.changes) {
            (Some((what, _)), _) => format!("{name} moves {what}, so it can be used only once"),
            (_, Some((what, _))) => format!("{name} changes {what}, so it was moved, and can't be used here"),
            _ => format!("{name} was moved, so it can't be used here"),
        };

        let text = if value.moves.is_some() { "it is used here first" } else { "it was moved here" };
        self.errors.push(CheckError {
            notes: self.note(moved, i, text),
            help: Some("make a second `fun`, or use only one name for it".into()),
            ..CheckError::new("use-after-move", &self.nodes[i].span, message)
        });
    }

    /// Is this only wrong because a call gives this parameter a function that changes
    /// something? Then those calls are where the errors are.
    fn report_to_givers(&mut self, i: usize, place: &Place) -> bool {
        let function = &self.locals[place.local].function;

        if function.changes.is_some() {
            return false;
        }

        for giver in &function.givers {
            let mut e = giver.error("borrow-conflict", "has this function in two places at once");
            e.notes.push((self.nodes[i].span.clone(), "the second place is here".into()));
            e.help = Some("give it a function that changes nothing, or count in an `Atomic`".into());
            self.errors.push(e);
        }

        !function.givers.is_empty()
    }

    /// `eat names` with `names.clone`. A closure takes a variable without
    /// naming it alone: `Fix::fits` finds that out from the text.
    fn copied(&self, step: usize) -> Option<Fix> {
        let place = self.moved_place(step);
        let name = self.name(place);
        Fix::replace(Applies::Maybe, self.nodes[step].span.clone(), format!("{}.clone", name.trim_matches('`')))
    }

    fn check_returned(&mut self, i: usize, value: usize, state: &State) {
        let is_own = |l: usize| self.nodes.iter().any(|n| matches!(n.act, Act::Start(s) if s == l));

        for &b in state.held(value) {
            let (place, _) = self.borrowed(b);
            let lasts = !self.nodes[b].is_for_later && self.outlasts(state, place.local);
            let is_short = !place.is_behind_reference() && is_own(place.local) && !lasts;

            if is_short && self.reported.insert((b, place.local)) {
                let e = match self.text_part(b, place) {
                    Some(part) => self.part_returned(part, &self.nodes[i].span, place),
                    None => CheckError {
                        notes: self.note(b, i, "it is borrowed here"),
                        ..self.too_short(b, place, &self.nodes[i].span)
                    },
                };
                self.errors.push(e);
            }
        }
    }

    /// A variable from outside keeps what a closure stores in it, also when the
    /// closure and what it has are gone, or when it runs again.
    fn check_kept(&mut self, state: &State) {
        for &b in self.outside.iter().flat_map(|&l| state.held(l)) {
            let (place, _) = self.borrowed(b);

            if short_capture(place, self.captures).is_some() && self.reported.insert((b, place.local)) {
                let help =
                    "a borrow of what a `fun` changes or owns lasts for one call: store a copy made with `.clone`";
                let e = self.too_short(b, place, &self.nodes[b].span);
                self.errors.push(CheckError { help: Some(help.into()), ..e });
            }
        }
    }

    /// A closure can give a future that borrows what the closure has, but nothing else that
    /// does.
    fn check_given(&mut self, i: usize, state: &State) {
        match &self.nodes[i].act {
            Act::StoreAt { into, from } => {
                let Some(closure) = &self.locals[into.local].closure else { return };

                if !state.held(*from).iter().any(|&b| self.locals[self.borrowed(b).0.local].is_env) {
                    return;
                }

                if closure.gives_future {
                    self.lending.insert(closure.span.clone());
                    return;
                }

                let e = CheckError::new(
                    "borrow-outlives-value",
                    &self.nodes[i].span,
                    "a `fun` can't give a borrow of what it owns or changes",
                );
                self.errors.push(CheckError { help: Some("give a copy, made with `.clone`".into()), ..e });
            }
            Act::Stored { function, lends, .. } => {
                let reached = self.reached(*function, state, Borrows::new());
                let params = reached.iter().filter_map(|&b| self.locals[self.borrowed(b).0.local].given.as_ref());
                let params: Vec<&Given> = params.collect();
                let given = |b: &usize| self.locals[self.borrowed(*b).0.local].given.as_ref();
                let is_lent = |b: &usize| {
                    let of = self.borrowed(*b).0.local;
                    let number = given(b).map(|g| g.number);
                    let is_from = |g: &&Given| g.origins.iter().any(|o| o.0 == of);
                    let number = number.or_else(|| params.iter().copied().find(is_from).map(|g| g.number));
                    number.is_some_and(|n| lends.get(n) == Some(&true))
                };
                let lends_any = lends.contains(&true);
                let is_wrong = |b: &usize| if lends_any { !is_lent(b) } else { given(b).is_some() };
                let results = self.results_of(state, *function);
                let wrong = results.iter().flat_map(|&l| state.held(l)).copied().find(is_wrong);

                if let Some(b) = wrong {
                    let message = match lends_any {
                        true => "a stored function that takes a borrow can only give a borrow of that one",
                        false => "a stored function can't give a borrow of a function that it is called with",
                    };
                    return self.too_brief(b, i, message);
                }

                for &b in &reached {
                    if self.closures.get(&self.borrowed(b).0.local) == Some(&true) {
                        return self.too_brief(b, i, "a stored function can't keep a borrow of its argument");
                    }
                }

                if let Some(b) = params.iter().find_map(|g| self.put_in(g, state)) {
                    self.too_brief(b, i, "a stored function can't put another borrow in what it changes");
                }
            }
            Act::Together(function) => {
                let results = self.results_of(state, *function);

                if !self.is_lending(state, &results) {
                    self.together.extend(self.unknown(state, *function, &results));
                    return;
                }

                let changes = results.iter().filter_map(|&l| self.locals[l].closure.as_ref()?.changes.as_ref()).next();

                let (what, notes) = match changes {
                    Some((place, at)) => (self.name(place), vec![(at.clone(), "it is changed here".to_string())]),
                    None => ("something".to_string(), vec![]),
                };

                let message = format!("this function changes {what}, so there can't be several of its futures at once");
                let help = "`await` each one before the next call, in a loop, or share the value in a `Mutex`";
                let e = CheckError::new("borrow-conflict", &self.nodes[i].span, message);
                self.errors.push(CheckError { notes, help: Some(help.into()), ..e });
            }
            _ => {}
        }
    }

    /// A borrow that a function puts in what this parameter leads to, and that wasn't there.
    fn put_in(&self, param: &Given, state: &State) -> Option<usize> {
        let own = |b: &usize| {
            let of = self.borrowed(*b).0.local;
            let is_param = self.locals[of].given.as_ref().is_some_and(|g| std::ptr::eq(g, param));
            is_param || param.origins.iter().any(|o| o.0 == of)
        };
        let into = param.origins.iter().filter(|o| o.1 != Origin::Inside);
        into.flat_map(|o| state.held(o.0)).copied().find(|b| !own(b))
    }

    /// A function can call a closure with a borrow that ends before the call does.
    fn check_brief(&mut self, i: usize, state: &State) {
        let is_brief = |b: &usize| {
            let of = &self.locals[self.borrowed(*b).0.local];
            of.is_brief && of.result_of.is_none()
        };

        if let Act::Give { to, param, from, .. } = &self.nodes[i].act {
            let is_kept = |l: &usize| self.closures.get(l) == Some(&true);
            let brief = self.all_from(state, from).into_iter().find(is_brief);

            if let Some(b) = brief.filter(|_| self.holders(state, *to, *param).iter().any(is_kept)) {
                return self.too_brief(b, i, "this `fun` keeps what it is called with, and that ends too early here");
            }
        }

        let mut futures = Vec::new();

        for (&local, held) in &state.holds {
            let into = &self.locals[local];

            if let (Some(first), true) = (into.result_of, into.is_brief) {
                let is_other = |b: &&usize| !is_brief(b) && self.borrowed(**b).0.local < first;

                if let Some(&b) = held.iter().find(is_other) {
                    if let Some(closure) = into.closure.as_ref().filter(|c| c.gives_future) {
                        futures.push(closure.span.clone());
                        continue;
                    }

                    let text = "this `fun` is called with borrows that end early, so it can't give a longer one";
                    return self.too_brief(b, i, text);
                }
            } else if into.given.is_none() && into.result_of.is_none() {
                let is_older = |b: &&usize| is_brief(b) && local < self.borrowed(**b).0.local;

                if let Some(&b) = held.iter().find(is_older) {
                    return self.too_brief(b, i, "this `fun` is called with a borrow that ends too early to be kept");
                }
            }
        }

        self.lending.extend(futures);
    }
    fn too_brief(&mut self, borrow: usize, i: usize, message: &str) {
        if self.reported.insert((borrow, usize::MAX)) {
            let help = "store or give a copy, made with `.clone`";
            let e = CheckError::new("borrow-outlives-value", &self.nodes[i].span, message);
            self.errors.push(CheckError { help: Some(help.into()), ..e });
        }
    }

    /// A panic runs each `drop` too, the last variable first. So one that uses
    /// a borrow can't hold it for a while either.
    fn check_unwound(&mut self, state: &State) {
        let users = (0..self.locals.len()).filter(|&l| self.locals[l].has_drop);

        for user in users.collect::<Vec<_>>() {
            if !state.holds.contains_key(&user) || self.outside.contains(&user) || self.is_moved(user, state) {
                continue;
            }

            for b in self.used_by_drop(user, state, Borrows::new()) {
                let (place, _) = self.borrowed(b);
                let is_later = place.local > user && self.locals[place.local].has_end;

                if is_later && !place.is_behind_reference() && self.reported.insert((b, place.local)) {
                    self.outlives(self.nodes.len(), b, &Place { local: place.local, path: vec![] }, Some(user));
                }
            }
        }
    }

    /// `user` is what still uses the borrow in its `drop`.
    fn outlives(&mut self, i: usize, borrow: usize, place: &Place, user: Option<usize>) {
        let mut e = match self.text_part(borrow, place) {
            Some(part) if self.is_result(i) => self.part_returned(part, &part.span, place),
            Some(part) => self.part_too_long(part, i, place),
            None => self.too_short(borrow, place, &self.nodes[borrow].span),
        };

        if let (Some(user), Some(_)) = (user, &self.locals[place.local].name) {
            let (user, name) = (self.name(&Place { local: user, path: vec![] }), self.name(place));
            e.help =
                Some(format!("{user} was made before {name}, and its `drop` still uses {name}: make {name} first"));
            e.fix = None;
        }

        self.errors.push(e);
    }
    fn too_short(&self, borrow: usize, place: &Place, span: &Span) -> CheckError {
        let message = format!("{} doesn't live long enough for this borrow", self.name(place));
        let mut e = CheckError::new("borrow-outlives-value", span, message);
        let local = &self.locals[place.local];

        if matches!(local.ty.strip(), Ty::Fn(..)) && !self.nodes[borrow].is_for_later {
            let function = if local.name.is_some() { self.name(place) } else { "this `fun`".into() };
            e.message = format!("a future that {function} gives borrows what the `fun` owns, so it can't last longer");
            let help = "leave out the `move` if the value lasts long enough outside, or write an `async` function \
                        that takes the value and awaits this in it";
            e.help = Some(help.into());
        } else if local.is_part && local.ty == Ty::Str {
            e.help = Some("keep the list and index it where the text is used, or make a copy with `.clone`".into());
        } else if local.is_part {
            e.help = Some("give the part a name first, as in `let part = &xs[1..]`, or copy it with `.clone`".into());
        } else if local.is_rust_copy {
            e.message =
                format!("Rust gets a copy of this `{}`, which doesn't live long enough for this borrow", local.ty);
            e.help = Some("use the result in the same statement, and keep only a `.clone` of what is in it".into());
        } else if self.nodes[borrow].part.as_ref().is_some_and(|p| p.kind == PartKind::Bytes) {
            let or_name = if local.name.is_none() { ", or give the text a name first" } else { "" };
            e.help = Some(format!("the bytes are gone when the text is: copy them with `.clone`{or_name}"));
        } else if let Some(fix) = self.needless_copy(borrow).filter(|_| local.name.is_none()) {
            e.message = "this copy is gone while a borrow of it is still in use".into();
            e.help = Some("a borrow is enough here: leave out the `.clone`".into());
            e.fix = Some(fix);
        } else if local.name.is_none() {
            e.help = Some("give the value a name first, in a `let` of its own".into());

            if matches!(local.ty.strip(), Ty::Fn(..)) {
                e.help = Some(
                    "write `move` before the `fun` that uses it, so that one takes this along, or give this a name first"
                        .into(),
                );
            }
        } else if self.nodes[borrow].is_capture && place.path.is_empty() {
            let help = format!("write `move fun`: then the `fun` takes {} along", self.name(place));
            e.help = Some(help);
        }

        e
    }

    /// The part of a text that this borrow is for. The bytes of one have their own messages.
    fn text_part(&self, borrow: usize, place: &Place) -> Option<&'a TextPart> {
        let is_part = self.locals[place.local].is_part;
        self.nodes[borrow].part.as_ref().filter(|p| p.kind != PartKind::Bytes && !is_part)
    }
    /// What has this borrow at a step.
    fn holders_of<'s>(&'s self, borrow: usize, state: &'s State) -> impl Iterator<Item = usize> + 's {
        let has = move |l: &usize| self.reached(*l, state, Borrows::new()).contains(&borrow);
        state.holds.keys().copied().filter(has)
    }

    /// `text.push 'c'` while `first`, which is `text.trim`, is used after it.
    fn part_in_use(&mut self, i: usize, borrow: usize, place: &Place, state: &State) -> bool {
        let Some(part) = self.text_part(borrow, place) else { return false };

        if self.nodes[borrow].lent.is_some_and(|l| i <= l.until) {
            return false;
        }

        let name = self.name(place);
        let holders = self.holders_of(borrow, state).filter(|l| self.used_after[i].contains(l));
        let (named, others): (BTreeSet<_>, BTreeSet<_>) = holders.partition(|&l| self.locals[l].name.is_some());
        let is_loop = part.kind == PartKind::Loop && !others.is_empty();
        let next = if is_loop { None } else { self.next_use(i, &named) };

        let what = match &self.nodes[i].act {
            Act::Move(_) => "be given away",
            _ => "change",
        };
        let why = if is_loop { "a loop still goes through it" } else { "a part of it is still in use" };
        let note = match part.kind {
            _ if is_loop => "the loop goes through it here",
            PartKind::One | PartKind::Option => "this is a part of it",
            _ => "these are parts of it",
        };

        let (help, fix) = if is_loop {
            let end = self.nodes[borrow].span.end;
            let fix = Fix::insert(Applies::Machine, end, ".clone");
            ("go through a copy of the text, made with `.clone`".to_string(), fix)
        } else {
            let (help, fix) = self.copy_part(part);
            (format!("{help}, or finish using it first"), fix)
        };

        let mut notes = vec![(part.span.clone(), note.to_string())];

        if let Some((local, step)) = next {
            let user = self.name(&Place { local, path: vec![] });
            notes.push((self.nodes[step].span.clone(), format!("{user} is still used here")));
        }

        let message = format!("{name} can't {what} here, because {why}");
        let e = CheckError::new("borrow-conflict", &self.nodes[i].span, message);
        self.errors.push(CheckError { notes, help: Some(help), fix, ..e });
        true
    }
    /// The first step after `i` that uses one of these.
    fn next_use(&self, i: usize, holders: &BTreeSet<usize>) -> Option<(usize, usize)> {
        let mut seen = HashSet::new();
        let mut work: VecDeque<usize> = self.nodes[i].next.iter().copied().collect();

        while let Some(step) = work.pop_front() {
            if !seen.insert(step) {
                continue;
            }

            if let Some(local) = uses(&self.nodes[step].act).into_iter().find(|l| holders.contains(l)) {
                return Some((local, step));
            }

            work.extend(&self.nodes[step].next);
        }

        None
    }

    /// The steps that always follow this one, up to a loop or a branch.
    fn steps_from(&self, i: usize) -> impl Iterator<Item = &'a Act> + '_ {
        let next = |&i: &usize| match self.nodes.get(i).map(|n| &n.next[..]) {
            Some(&[one]) if one > i => Some(one),
            _ => None,
        };
        std::iter::successors(next(&i), next).map(|i| &self.nodes[i].act)
    }
    /// Does the function give its value right after this step?
    fn is_result(&self, i: usize) -> bool {
        let is_quiet = |a: &&Act| matches!(a, Act::End(_) | Act::Hold { .. } | Act::Use(_) | Act::Nothing);
        self.steps_from(i).find(|a| !is_quiet(a)).is_some_and(|a| matches!(a, Act::Return(_)))
    }
    /// Is this the end of a `let`, and not of `all.push …`?
    fn is_let(&self, i: usize) -> bool {
        let to = self.steps_from(i).find_map(|act| match act {
            Act::Store { .. } => Some(None),
            Act::Hold { to, .. } | Act::StoreAt { into: Place { local: to, .. }, .. } => {
                self.locals[*to].name.as_ref().map(Some)
            }
            _ => None,
        });
        to.flatten().is_some()
    }

    /// `all.push line.trim`, where `line` is gone before `all` is.
    fn part_too_long(&self, part: &TextPart, i: usize, place: &Place) -> CheckError {
        let has_name = self.locals[place.local].name.is_some();
        let (mut help, fix) = self.copy_part(part);

        if !has_name && self.is_let(i) {
            help += ", or give the text a name first, in a `let` of its own";
        }

        let message = match has_name {
            true => format!("a part of {} is still in use after the text is gone", self.name(place)),
            false => "a part of this text is still in use after the text is gone".into(),
        };
        let e = CheckError::new("borrow-outlives-value", &part.span, message);
        CheckError { help: Some(help), fix, ..e }
    }
    /// A function gives a part of a text that it made.
    fn part_returned(&self, part: &TextPart, span: &Span, place: &Place) -> CheckError {
        let name = if self.locals[place.local].name.is_some() { self.name(place) } else { "a text".into() };
        let (copy, fix) = self.copy_part(part);
        let function = if self.is_closure { "`fun`" } else { "function" };
        let message = format!("this gives a part of {name}, which is gone when the {function} is done");
        let own = match part.kind {
            PartKind::List => "a `Vector<String>`",
            PartKind::Option => "a `String?`",
            _ => "a `String`",
        };
        let notes = if part.span == *span { vec![] } else { vec![(part.span.clone(), "the part is made here".into())] };
        let e = CheckError::new("borrow-outlives-value", span, message);

        // What a `fun` gives is seldom written.
        if self.is_closure {
            let fix = match self.is_short {
                true => fix.and_then(|f| f.with_fun(part.span.start)),
                false => fix.filter(|_| self.locals[place.local].name.is_some()),
            };
            return CheckError { notes, help: Some(copy), fix, ..e };
        }

        CheckError { notes, help: Some(format!("{copy}, and let the function give {own}")), ..e }
    }
    fn copy_part(&self, part: &TextPart) -> (String, Option<Fix>) {
        let copy = part.copy.as_ref().map_or("", |f| f.edits[0].new.trim_start_matches(" |> "));

        match part.kind {
            _ if part.is_field => ("make the field a `String`, and copy the part with `.clone`".into(), None),
            PartKind::One | PartKind::Option => (format!("copy the part with `{copy}`"), part.copy.clone()),
            PartKind::Loop => ("copy the parts that you keep with `.clone`".into(), None),
            _ if copy.is_empty() => ("copy the parts with `.clone`".into(), None),
            _ => (format!("copy the parts with `{copy}`"), part.copy.clone()),
        }
    }
    /// `names.first |> .unwrap_or other.clone`, where a borrow of `other` is what is needed.
    fn needless_copy(&self, borrow: usize) -> Option<Fix> {
        let span = &self.nodes[borrow].span;
        let is_copied = |n: &&Node| n.clone_until == Some(span.end) && n.span.start == span.start;
        let copied = self.nodes.iter().find(is_copied)?;
        Fix::replace(Applies::Machine, copied.span.end..span.end, "")
    }

    fn conflict(&mut self, i: usize, borrow: usize, place: &Place, how: Use, is_here: bool) {
        let name = self.name(place);
        let function = &self.locals[place.local].function;

        if self.nodes[borrow].is_call && function.is_changing() {
            // The future of an earlier call still has it.
            let Some((what, _)) = &function.changes else {
                self.together.extend(&function.calls);
                return;
            };
            let message = format!("{name} changes {what}, and a future that it gave can still do that");
            let help = "`await` that future before this, or share the value in a `Mutex`";
            let e = CheckError::new("borrow-conflict", &self.nodes[i].span, message);
            let notes = self.note(borrow, i, "the future is made here");
            self.errors.push(CheckError { notes, help: Some(help.into()), ..e });
            return;
        }

        if self.report_to_givers(i, place) {
            return;
        }

        if let Some((what, _)) = &self.locals[place.local].function.changes {
            self.errors.push(CheckError {
                notes: self.note(borrow, i, "the first place is here"),
                help: Some("do both in one `fun`, or count in an `Atomic`".into()),
                ..CheckError::new(
                    "borrow-conflict",
                    &self.nodes[i].span,
                    format!("{name} changes {what}, so it can't be in two places at once"),
                )
            });
            return;
        }

        if let Some(lent) = self.nodes[borrow].lent.filter(|l| how != Use::Look && i <= l.until) {
            self.clashing.insert(i);

            if !self.nodes[i].is_capture {
                return self.changed_while_lent(i, borrow, lent.to);
            }
        }

        let message = match how {
            Use::Look => format!("{name} is still borrowed with `&mut`, so it can't be used here"),
            _ => format!("{name} is still borrowed, so it can't be changed or moved here"),
        };

        let copy = self.nodes[borrow].copy.as_ref().filter(|_| is_here && borrow != i);

        if let Some(fix) = copy {
            let written = fix.edits[0].new.trim_start_matches(" |> ");
            self.errors.push(CheckError {
                notes: self.note(borrow, i, "its items are lent here"),
                help: Some(format!("finish using the items first, or copy them with `{written}`")),
                fix: Some(fix.clone()),
                ..CheckError::new("borrow-conflict", &self.nodes[i].span, message)
            });
            return;
        }

        let e = CheckError {
            notes: self.note(borrow, i, "it is borrowed here"),
            help: Some(if borrow == i {
                "the last round of the loop still has it, so only one round can use it".into()
            } else if is_here {
                "finish using the borrow first, or copy what you need with `.clone`".into()
            } else {
                "another branch keeps the borrow: make it only there, or copy what you need with `.clone`".to_string()
            }),
            ..CheckError::new("borrow-conflict", &self.nodes[i].span, message)
        };
        self.errors.push(e);
    }

    /// `f (&mut n) (g &mut n)`, and `xs[grow &mut xs]`.
    fn changed_while_lent(&mut self, i: usize, lent: usize, to: LentTo) {
        let name = self.name(self.borrowed(lent).0);

        let (message, note, help) = match to {
            LentTo::Call => (
                format!("{name} is already lent to this call, so the rest of the call can't change it"),
                "it is lent here",
                "work out this value first, in a `let` before the call",
            ),
            LentTo::Index => (
                format!("{name} is indexed here, so working out the index can't change it"),
                "this is what the index is for",
                "work out the index first, in a `let` of its own",
            ),
        };

        self.errors.push(CheckError {
            notes: self.note(lent, i, note),
            help: Some(help.into()),
            ..CheckError::new("borrow-conflict", &self.nodes[i].span, message)
        });
    }

    fn note(&self, step: usize, at: usize, text: &str) -> Vec<(Span, String)> {
        let span = &self.nodes[step].span;
        let is_same = *span == self.nodes[at].span;

        if is_same {
            vec![]
        } else {
            vec![(span.clone(), text.to_string())]
        }
    }

    /// `order.items`, as far as it has names.
    fn name(&self, place: &Place) -> String {
        let local = &self.locals[place.local];
        let Some(name) = &local.name else {
            if local.is_part && local.ty == Ty::Str {
                return "this borrowed text".into();
            }

            return if local.is_part { "this part of a Vector" } else { "this value" }.into();
        };
        let mut name = name.clone();

        for step in &place.path {
            match step {
                Step::Field(f) if !f.contains('.') => name = format!("{name}.{f}"),
                Step::Deref(_) => {}
                _ => break,
            }
        }

        format!("`{name}`")
    }
}

/// Gives a variable more borrows. Were any of them new?
fn add(all: &mut Held, local: usize, more: impl IntoIterator<Item = usize>) -> bool {
    let held = all.entry(local).or_default();
    let known = held.len();

    for b in more {
        if !held.contains(&b) {
            Rc::make_mut(held).insert(b);
        }
    }

    held.len() > known
}

impl State {
    fn held(&self, local: usize) -> &Borrows {
        static NONE: Borrows = Borrows::new();
        self.holds.get(&local).map_or(&NONE, |held| held)
    }
    /// Add what is known on another way here. Was anything new?
    fn join(&mut self, other: &State) -> bool {
        let known = self.moved.len();
        self.moved.extend(&other.moved);
        let mut is_new = self.moved.len() > known;

        for (own, other) in [(&mut self.holds, &other.holds), (&mut self.dropped, &other.dropped)] {
            for (&local, held) in other {
                let is_same = own.get(&local).is_some_and(|own| Rc::ptr_eq(own, held));
                is_new |= !is_same && add(own, local, held.iter().copied());
            }
        }

        is_new
    }
}

impl Place {
    /// `order.items` is in `order`, and in itself.
    pub fn is_in(&self, other: &Place) -> bool {
        self.local == other.local && self.path.starts_with(&other.path)
    }
}

fn has_reference(path: &[Step]) -> bool {
    path.iter().any(|s| matches!(s, Step::Deref(_)))
}

/// Does using `place` this way disturb a borrow of `of`?
fn conflicts(of: &Place, place: &Place, how: Use) -> bool {
    if of.local != place.local {
        return false;
    }

    for (a, b) in of.path.iter().zip(&place.path) {
        if *a == Step::Item || *b == Step::Item {
            return true;
        }

        if a != b {
            return false;
        }
    }

    // What a reference leads to stays when the reference itself goes.
    let rest = of.path.get(place.path.len()..).unwrap_or_default();

    match how {
        Use::Replace => !has_reference(rest),
        _ => !rest.contains(&Step::Deref(false)),
    }
}

/// The place that a step uses, and how.
fn step_on(act: &Act) -> Option<(Place, Use)> {
    Some(match act {
        Act::Read(p) | Act::Borrow { place: p, mutable: false, .. } => (p.clone(), Use::Look),
        Act::Move(p) | Act::Borrow { place: p, .. } | Act::Change(p) => (p.clone(), Use::Change),
        Act::Write(p) => (p.clone(), Use::Replace),
        Act::End(l) => (Place { local: *l, path: vec![] }, Use::Replace),
        _ => return None,
    })
}

/// The variable whose borrows this step replaces.
fn starts_over(act: &Act) -> Option<usize> {
    match act {
        Act::Hold { to: local, .. } | Act::Start(local) | Act::End(local) => Some(*local),
        Act::Write(place) if place.path.is_empty() => Some(place.local),
        _ => None,
    }
}

fn uses(act: &Act) -> Vec<usize> {
    let of = |f: &From| match f {
        From::Same(l) | From::Inside(l) | From::Result(l) => *l,
    };

    match act {
        Act::Read(p) | Act::Move(p) | Act::Change(p) | Act::Borrow { place: p, .. } | Act::Load { place: p, .. } => {
            vec![p.local]
        }
        Act::Write(p) if p.is_behind_reference() => vec![p.local],
        Act::Hold { from, .. } => from.iter().map(of).collect(),
        Act::Store { into: to, from, .. } | Act::Give { to, from, .. } => from.iter().map(of).chain([*to]).collect(),
        Act::StoreAt { into, from } if into.is_behind_reference() => vec![*from, into.local],
        Act::StoreAt { from, .. }
        | Act::Use(from)
        | Act::Together(from)
        | Act::Stored { function: from, .. }
        | Act::Uses(from)
        | Act::Return(from) => {
            vec![*from]
        }
        Act::Write(_) | Act::Start(_) | Act::End(_) | Act::Wait(_) | Act::Nothing => vec![],
    }
}
