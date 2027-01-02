//! What was moved before each step, and which borrows are used after it.

use super::graph::{
    short_capture, Act, Body, Capture, From, Given, Graph, How, LentTo, Local, Node, Origin, PartKind, Place, Step,
    TextPart, To, ToMove, Uses,
};
use crate::ast::Span;
use crate::check::CheckError;
use crate::core::{Closures, Kept, Lending, Ty};
use crate::fix::{Applies, Fix, GivenTo};
use crate::lower::no_borrow_to_return;
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

/// What to do about a borrow that a `fun` keeps for as long as it is there.
const KEPT_BY_FUN: &str = "a `fun` that can also give a borrow of something else, or that keeps one, needs this as \
                           long as it is used itself: write a function that gets both";
const GIVES_LONGER: &str = "this `fun` is called with borrows that end early, so it can't give a longer one";

/// Borrows, by the step that makes them.
type Borrows = BTreeSet<usize>;
const NONE: &Borrows = &Borrows::new();
/// The borrows of each variable. There is a state for every step, and most steps change
/// nothing, so the states share them.
type Held = BTreeMap<usize, Rc<Borrows>>;

#[derive(Clone, Default)]
struct State {
    /// The steps that moved something that hasn't got a new value since.
    moved: BTreeSet<usize>,
    /// The borrows that each variable can hold.
    holds: Held,
    /// Those of them that a `drop` in it uses. Only known if `Graph::has_mixed`.
    dropped: Held,
    /// Reverse index: borrowed local -> holder locals that may hold a borrow of it.
    by_source: BTreeMap<usize, Rc<BTreeSet<usize>>>,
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
    let called = called_from_inside(graph);
    let mut only_look = BTreeSet::new();
    let mut known = None;

    // The flow of the whole function comes first. A closure doesn't know what is around it, so it is
    // told what the functions do that it calls.
    for mut flow in flows(graph).into_iter().rev() {
        flow.called = called.clone();
        flow.only_look = only_look;
        flow.find_errors();
        errors.push(flow.errors);
        closures.lending.extend(flow.lending);

        only_look = flow.only_look;
        known.get_or_insert(flow.closures);
    }

    let mut errors: Vec<CheckError> = errors.into_iter().rev().flatten().collect();
    // What a closure stores is looked at in it, and with what is around it.
    let mut seen = HashSet::new();
    errors.retain(|e| seen.insert((e.span.start, e.message.clone())));

    for (holder, is_kept) in known.unwrap_or_default() {
        let of = graph.locals[holder].given.as_ref().expect("a closure's parameter");

        if is_kept {
            closures.kept.insert(of.name.clone());
        } else {
            closures.returned.insert(of.name.clone(), of.how == How::Change);
        }
    }

    (errors, closures)
}

/// The values that a closure calls and that are a function from outside of it: which variable has that.
fn called_from_inside(graph: &Graph) -> HashMap<usize, usize> {
    let mut all = HashMap::new();

    for body in graph.bodies.iter().filter(|b| b.is_closure) {
        for node in &body.nodes {
            match &node.act {
                Act::Load { to, place, .. } | Act::Borrow { to, place, .. }
                    if place.path.is_empty()
                        && place.local < body.locals.start
                        && matches!(graph.locals[place.local].ty.strip(), Ty::Fn(..)) =>
                {
                    all.insert(*to, place.local);
                }
                _ => {}
            }
        }
    }

    all
}

/// The parameters that are functions and that this one has several futures of at once.
pub fn together(graph: &Graph) -> BTreeSet<usize> {
    let all = flows(graph).into_iter().map(|mut flow| {
        flow.find_errors();
        flow.together
    });
    all.flatten().collect()
}

/// One for each body. Each closure knows which functions from outside give futures that
/// borrow what those have.
fn flows(graph: &Graph) -> Vec<Flow<'_>> {
    let mut lending = HashSet::new();
    let mut all = Vec::new();

    // A closure comes before the body that it is in.
    for body in graph.bodies.iter().rev() {
        let mut flow = Flow::new(graph, body);
        flow.lending_outside = lending.clone();

        if graph.bodies.len() > 1 {
            lending.extend(flow.lending_functions());
        }

        all.push(flow);
    }

    all.reverse();
    all
}

/// The types of the functions stored here whose futures borrow what the function has.
pub fn lending_stored(graph: &Graph) -> Vec<Ty> {
    let mut all = Vec::new();

    for body in &graph.bodies {
        let flow = Flow::new(graph, body);
        let states = flow.states();

        flow.for_each_state(&states, |i, state| {
            if let Act::Stored { function, ty, .. } = &body.nodes[i].act {
                if flow.is_lending(state, &flow.results_of(state, *function)) {
                    all.push(ty.clone());
                }
            }
        });
    }

    all
}

/// Does a name get another borrow while a closure still uses what the old one leads to?
/// `let age = fun () -> last.age` and then `last = &other`: `age` stays with the old one.
pub fn replaces_captured(graph: &Graph) -> bool {
    let is_behind = |of: &Place, place: &Place| of.is_in(place) && has_reference(&of.path[place.path.len()..]);

    let captured = |body: &Body, i: usize| match &body.nodes[i].act {
        Act::Borrow { place, .. } if body.nodes[i].is_capture => Some(place.clone()),
        _ => None,
    };

    let replaced = |act: &Act| match act {
        Act::Write(place) | Act::Borrow { place, mutable: true, .. } => Some(place.clone()),
        _ => None,
    };

    graph.bodies.iter().any(|body| {
        let all: Vec<Place> = (0..body.nodes.len()).filter_map(|i| captured(body, i)).collect();
        let can_be = |place: &Place| all.iter().any(|of| is_behind(of, place));

        if !body.nodes.iter().filter_map(|n| replaced(&n.act)).any(|place| can_be(&place)) {
            return false;
        }

        let mut flow = Flow::new(graph, body);
        flow.find_uses();
        let mut found = false;

        flow.for_each_state(&flow.states(), |i, state| {
            let Some(place) = replaced(&body.nodes[i].act).filter(|place| can_be(place)) else { return };
            let is_old = |&b: &usize| captured(body, b).is_some_and(|of| is_behind(&of, &place));
            found |= flow.used_later(i, state).iter().any(is_old);
        });

        found
    })
}

/// Every `x.clone` that is the last use of `x`.
pub fn needless_clones(graph: &Graph) -> Vec<CheckError> {
    let has_clones = |body: &&Body| body.nodes.iter().any(|n| n.clone_until.is_some());
    graph.bodies.iter().filter(has_clones).flat_map(|body| Flow::new(graph, body).needless_clones()).collect()
}

/// Which of the borrows that a function gets it returns, and which it keeps.
pub fn lending(graph: &Graph) -> Lending {
    let body = graph.bodies.last().expect("the function's own body");
    let mut flow = Flow::new(graph, body);
    let mut states = flow.states_of_closures();
    let replaced = flow.replaced(&states);

    if !replaced.is_empty() {
        states = flow.states_for_rust(&replaced);
    }

    states = flow.with_all_grown(states, replaced);

    let origin = |b: &usize| {
        let of = flow.borrowed(*b).0.local;
        graph.origins.iter().find(|o| o.0 == of)
    };
    let lent = |b: &usize| origin(b).map(|o| (o.1, o.2 != Origin::Value));
    // A closure that is called here can borrow the other parameters, but those aren't called.
    let is_function = |i: &usize| {
        let mut inside = graph.origins.iter().filter(|o| o.1 == *i && o.2 == Origin::Inside);
        inside.any(|o| graph.locals[o.0].result_of.is_some())
    };
    let mut lending = Lending::default();
    let mut given_by = BTreeSet::new();

    flow.for_each_state(&states, |i, state| {
        let node = &body.nodes[i];

        if let Act::Give { to, from, is_brief, .. } = &node.act {
            let functions = state.held(*to).iter().filter_map(origin).map(|o| o.1);
            let functions: BTreeSet<_> = functions.filter(is_function).collect();

            if *is_brief {
                lending.brief.extend(&functions);
            }

            for b in flow.all_from(state, from) {
                match lent(&b) {
                    Some((i, inside)) => given_by.extend(functions.iter().map(|&f| (f, i, inside))),
                    // What a reference leads to can stay, unless it is changed later.
                    None if flow.borrowed(b).0.is_behind_reference() && !flow.is_disturbed(b) => {}
                    None if flow.locals[flow.borrowed(b).0.local].is_one => {}
                    None => lending.brief.extend(&functions),
                }
            }
        }

        if let Act::Return(value) = node.act {
            lending.returned.extend(flow.held_through(state, value).iter().filter_map(lent));
        }

        for &(value, into, at) in graph.origins.iter().filter(|o| o.2 != Origin::Inside) {
            let behind = at == Origin::Behind;

            for b in flow.held_through(state, value) {
                let Some(&(_, from, of)) = origin(&b) else { continue };
                let through = of == Origin::Behind && flow.borrowed(b).1;

                // `self.out.push self.text` and `self.text = self.out.text` are new, and the rest
                // was there.
                let is_new = if behind { of == Origin::Inside } else { of == Origin::Behind && !through };

                if from != into || is_new {
                    lending.kept.insert(Kept { into, behind, from, inside: of != Origin::Value, through });
                }
            }
        }
    });

    lending.given = Some(given_by);
    lending
}

/// Entry state for each basic block.
struct BlockStates(Vec<Option<State>>);

#[derive(Clone, Default, PartialEq)]
struct BitSet(Vec<u64>);

impl BitSet {
    fn insert(&mut self, i: usize) -> bool {
        let (w, bit) = (i / 64, 1u64 << (i % 64));

        if w >= self.0.len() {
            self.0.resize(w + 1, 0);
        }

        let was = self.0[w] & bit != 0;
        self.0[w] |= bit;
        !was
    }
    fn remove(&mut self, i: usize) {
        let (w, bit) = (i / 64, 1u64 << (i % 64));

        if w < self.0.len() {
            self.0[w] &= !bit;
        }
    }
    fn contains(&self, i: usize) -> bool {
        let (w, bit) = (i / 64, 1u64 << (i % 64));
        w < self.0.len() && (self.0[w] & bit != 0)
    }
    fn union_with(&mut self, other: &BitSet) -> bool {
        if other.0.len() > self.0.len() {
            self.0.resize(other.0.len(), 0);
        }

        let mut changed = false;

        for (a, &b) in self.0.iter_mut().zip(&other.0) {
            let new = *a | b;

            if new != *a {
                *a = new;
                changed = true;
            }
        }

        changed
    }
    fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().enumerate().flat_map(|(w, &bits)| BitIter { base: w * 64, bits })
    }
}

struct BitIter {
    base: usize,
    bits: u64,
}

impl Iterator for BitIter {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        if self.bits == 0 {
            return None;
        }

        let tz = self.bits.trailing_zeros() as usize;
        self.bits &= self.bits - 1;
        Some(self.base + tz)
    }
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
    /// Straight-line basic blocks of CFG nodes, and which block each node belongs to.
    blocks: Vec<Vec<usize>>,
    block_of: Vec<usize>,
    /// The blocks that can be reached, each after all that lead to it, except for the ends of loops.
    order: Vec<usize>,
    /// Precomputed summaries to skip O(N) scans when a local is never borrowed or dropped.
    has_any_borrow: Vec<bool>,
    has_mut_borrow: Vec<bool>,
    has_brief: bool,
    has_given: bool,
    /// The variables that nobody asks about once nothing uses them any more, if the body is long. See
    /// `forget`.
    is_plain: Vec<bool>,
    drop_locals: Vec<usize>,
    /// The variables whose borrows are used after each step. See `find_uses`.
    used_after: Vec<BitSet>,
    /// The variables whose `drop` still runs after each step.
    dropped_after: Vec<BitSet>,
    /// The parameters of closures that outlive a call, and whether they stay
    /// somewhere. Otherwise the closure only gives them back.
    closures: BTreeMap<usize, bool>,
    /// Those that don't stay, and all other parameters of closures: what they are called with is
    /// free again after the call, or when its result is gone.
    brief: BTreeSet<usize>,
    /// The ones of these that the closure doesn't give back either.
    looked_at: BTreeSet<usize>,
    /// See `called_from_inside`.
    called: HashMap<usize, usize>,
    /// The variables with a function that a closure calls, each with the number of a parameter that
    /// this function doesn't keep or give back.
    only_look: BTreeSet<(usize, usize)>,
    /// What each variable that gets another borrow ever holds. See `states_for_rust`.
    ever: BTreeMap<usize, Borrows>,
    /// Do variables keep the borrows of what is gone? To Rust, that is where the mistake is.
    keeps_ended: bool,
    /// The variables that had a borrow, and are given back with another one.
    had_by: BTreeMap<usize, usize>,
    /// The variables that never had a borrow, but got others from where that one was.
    takers: BTreeMap<usize, BTreeSet<usize>>,
    /// The variables whose `drop` uses each borrow that several have, to Rust.
    ended: BTreeMap<usize, BTreeSet<usize>>,
    /// See `Closures::lending` and `Lending::together`.
    lending: HashSet<Span>,
    together: BTreeSet<usize>,
    /// The functions from outside a closure whose futures borrow what those functions have.
    lending_outside: HashSet<usize>,
    errors: Vec<CheckError>,
    reported: HashSet<(usize, usize)>,
    /// The borrows that were an error already, because their place was lent.
    clashing: HashSet<usize>,
}

impl<'a> Flow<'a> {
    fn new(graph: &'a Graph, Body { nodes, captures, is_closure, is_short, .. }: &'a Body) -> Flow<'a> {
        let locals = &graph.locals[..];
        let mut before = vec![Vec::new(); nodes.len()];

        for (i, node) in nodes.iter().enumerate() {
            node.next.iter().for_each(|&n| before[n].push(i));
        }

        let is_head =
            |i: usize| i == 0 || before[i].len() != 1 || nodes[before[i][0]].next.len() != 1 || before[i][0] == i;
        let mut blocks = Vec::new();
        let mut block_of = vec![usize::MAX; nodes.len()];

        for i in 0..nodes.len() {
            if !is_head(i) {
                continue;
            }

            let id = blocks.len();
            let mut chain = vec![i];
            block_of[i] = id;
            let mut cur = i;

            while nodes[cur].next.len() == 1 {
                let nxt = nodes[cur].next[0];

                if is_head(nxt) || block_of[nxt] != usize::MAX {
                    break;
                }

                chain.push(nxt);
                block_of[nxt] = id;
                cur = nxt;
            }

            blocks.push(chain);
        }

        // Unreachable isolated cycles: put each remaining node in its own block.
        for i in 0..nodes.len() {
            if block_of[i] == usize::MAX {
                block_of[i] = blocks.len();
                blocks.push(vec![i]);
            }
        }

        let mut has_any_borrow = vec![false; locals.len()];
        let mut has_mut_borrow = vec![false; locals.len()];

        for node in nodes {
            if let Act::Borrow { place, mutable, .. } = &node.act {
                has_any_borrow[place.local] = true;

                if *mutable {
                    has_mut_borrow[place.local] = true;
                }
            }
        }

        let has_brief = locals.iter().any(|l| l.is_brief);
        let has_given = locals.iter().any(|l| l.given.is_some());
        let drop_locals = (0..locals.len()).filter(|&l| locals[l].has_drop).collect();
        let outside = captures.iter().map(|c| c.place.local).filter(|&l| locals[l].holds).collect();
        // In a short body it isn't worth it, and most closures have one.
        let is_plain = if blocks.len() < 16 { Vec::new() } else { plain(graph, nodes, &has_any_borrow) };
        let (closures, brief, lending, together, errors, reported, clashing) = Default::default();
        let mut flow = Flow {
            graph,
            locals,
            nodes,
            captures,
            is_closure: *is_closure,
            is_short: *is_short,
            outside,
            before,
            order: in_order(nodes, &blocks, &block_of),
            blocks,
            block_of,
            has_any_borrow,
            has_mut_borrow,
            has_brief,
            has_given,
            is_plain,
            drop_locals,
            used_after: Vec::new(),
            dropped_after: Vec::new(),
            closures,
            brief,
            looked_at: BTreeSet::new(),
            called: HashMap::new(),
            only_look: BTreeSet::new(),
            ever: BTreeMap::new(),
            keeps_ended: false,
            had_by: BTreeMap::new(),
            takers: BTreeMap::new(),
            ended: BTreeMap::new(),
            lending,
            together,
            lending_outside: HashSet::new(),
            errors,
            reported,
            clashing,
        };

        if !flow.is_plain.is_empty() {
            flow.find_uses();
        }

        flow
    }

    fn for_each_state(&self, states: &BlockStates, mut f: impl FnMut(usize, &State)) {
        for (b, block) in self.blocks.iter().enumerate() {
            let Some(start) = &states.0[b] else { continue };
            let mut state = start.clone();

            for (idx, &i) in block.iter().enumerate() {
                f(i, &state);

                if idx + 1 < block.len() {
                    self.step(i, &mut state);
                }
            }
        }
    }

    fn find_errors(&mut self) {
        self.find_uses();
        let states = self.states_of_closures();
        self.find_only_look(&states);
        let mut there = self.returned_everywhere(&states);
        self.find_shared(&states, &mut there);

        for b in 0..self.blocks.len() {
            let Some(mut state) = states.0[b].clone() else { continue };

            for idx in 0..self.blocks[b].len() {
                let i = self.blocks[b][idx];
                self.check_kept(&state);
                self.check_brief(i, &state);
                self.check_given(i, &state);

                match self.nodes[i].act {
                    _ if !self.nodes[i].is_inside => self.check(i, &state, &there[i]),
                    Act::End(local) => self.check_inside(i, local, &state),
                    _ => {}
                }

                if idx + 1 < self.blocks[b].len() {
                    self.step(i, &mut state);
                }
            }
        }

        // Last, because the errors above say more about the same borrow.
        self.find_put_in(&states);

        if !self.drop_locals.is_empty() {
            for b in 0..self.blocks.len() {
                let Some(mut state) = states.0[b].clone() else { continue };

                for idx in 0..self.blocks[b].len() {
                    let i = self.blocks[b][idx];
                    self.check_unwound(&state, &there[i]);

                    if idx + 1 < self.blocks[b].len() {
                        self.step(i, &mut state);
                    }
                }
            }
        }
    }

    /// One closure can call another, so what the first keeps is known only after the second.
    fn states_of_closures(&mut self) -> BlockStates {
        loop {
            let mut states = self.states();
            let known = self.closures.clone();
            self.closures = self.find_closures(&states);

            let replaced = if self.has_given { self.replaced(&states) } else { BTreeSet::new() };

            if !replaced.is_empty() {
                let states = self.states_for_rust(&replaced);
                self.closures = self.find_closures(&states);
                self.ever.clear();
            }

            let holders = (0..self.locals.len()).filter(|&l| self.locals[l].given.is_some());
            let brief: BTreeSet<usize> = holders.filter(|l| self.closures.get(l) != Some(&true)).collect();
            let looked_at = brief.iter().copied().filter(|l| !self.closures.contains_key(l)).collect();

            if brief == self.brief && looked_at == self.looked_at {
                // What a `fun` gives depends on what its other calls got.
                let is_kept = |all: &BTreeMap<usize, bool>, l: &usize| all.get(l) == Some(&true);

                if self.closures.keys().chain(known.keys()).any(|l| is_kept(&self.closures, l) != is_kept(&known, l)) {
                    states = self.states();
                }

                return self.with_all_in_closures(states);
            }

            (self.brief, self.looked_at) = (brief, looked_at);
        }
    }

    /// The result of a `fun` borrows all that a variable in it ever had, if it can give that back. These
    /// variables keep what they had from here on.
    fn with_all_in_closures(&mut self, states: BlockStates) -> BlockStates {
        if self.graph.bodies.len() == 1 {
            return states;
        }

        let own = self.graph.bodies.iter().find(|b| std::ptr::eq(b.nodes.as_slice(), self.nodes));
        let own = own.map_or(0, |b| b.locals.len());
        let inner: Vec<_> = self.graph.bodies.iter().map(|b| &b.locals).filter(|l| l.len() < own).collect();
        let mut replaced = self.replaced(&states);
        replaced.retain(|l| inner.iter().any(|locals| locals.contains(l)));

        if replaced.is_empty() {
            states
        } else {
            self.states_for_rust(&replaced)
        }
    }

    fn needless_clones(mut self) -> Vec<CheckError> {
        self.find_uses();
        let states = self.states();
        let mut found = Vec::new();

        self.for_each_state(&states, |i, state| {
            let node = &self.nodes[i];
            let (Some(end), Act::Borrow { place, .. }) = (node.clone_until, &node.act) else {
                return;
            };
            // In a generic function, a copy of a number says nothing about the rest.
            let is_own = self.locals[place.local].moves
                && self.nodes.iter().any(|n| matches!(n.act, Act::Start(l) if l == place.local));
            let is_borrowed = self.used_later(i, state).iter().any(|&b| self.borrowed(b).0.local == place.local);
            let (span, name) = (&node.span, &self.locals[place.local].name);

            if name.is_none() || !place.path.is_empty() || !is_own || is_borrowed || span.end >= end {
                return;
            }

            if !self.is_used_after(i, place.local) {
                let message = format!("{} isn't used after this, so it needs no copy", self.name(place));
                found.push(CheckError {
                    help: Some("leave out the `.clone`".into()),
                    fix: Fix::replace(Applies::Machine, span.end..end, ""),
                    ..CheckError::new("needless-clone", &(span.start..end), message)
                });
            }
        });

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
        if !self.used_after.is_empty() {
            return;
        }

        self.used_after = self.after(|act| {
            let uses = uses(act).into_iter();
            uses.filter(|&l| self.locals[l].holds).collect()
        });
        self.dropped_after = self.after(|act| {
            let gone = starts_over(act).into_iter();
            gone.filter(|&l| !matches!(act, Act::Hold { .. } | Act::Start(_)) && self.locals[l].has_drop).collect()
        });
    }
    /// The variables that these steps use, before each has a new value.
    fn after(&self, uses: impl Fn(&Act) -> Vec<usize>) -> Vec<BitSet> {
        let mut after = vec![BitSet::default(); self.nodes.len()];
        let mut work: Vec<usize> = (0..self.blocks.len()).collect();

        while let Some(b) = work.pop() {
            let block = &self.blocks[b];
            let tail = *block.last().unwrap();
            let mut live = after[tail].clone();

            for &i in block.iter().rev() {
                if i != tail {
                    after[i] = live.clone();
                }

                if let Some(new) = starts_over(&self.nodes[i].act) {
                    live.remove(new);
                }

                for l in uses(&self.nodes[i].act) {
                    live.insert(l);
                }
            }

            let head = block[0];

            for &pred in &self.before[head] {
                if after[pred].union_with(&live) {
                    work.push(self.block_of[pred]);
                }
            }
        }

        after
    }

    /// The state before each basic block that can be reached.
    fn states(&self) -> BlockStates {
        let mut states: Vec<Option<State>> = vec![None; self.blocks.len()];
        let entry = self.block_of[0];
        states[entry] = Some(State::default());
        // The first of them in `order`, so that all ways to a block are known before it is looked at.
        let mut place = vec![0; self.blocks.len()];
        self.order.iter().enumerate().for_each(|(at, &b)| place[b] = at);
        let mut work = BTreeSet::from([place[entry]]);

        while let Some(at) = work.pop_first() {
            let b = self.order[at];
            let mut state = states[b].clone().expect("only reached blocks are in `work`");
            #[cfg(test)]
            STATES_WORK.set(STATES_WORK.get() + state.holds.len() + 1);

            for &i in &self.blocks[b] {
                self.step(i, &mut state);
            }

            let tail = *self.blocks[b].last().unwrap();
            let next = &self.nodes[tail].next;
            self.forget(tail, &mut state);

            for (n, &to) in next.iter().enumerate() {
                let to_b = self.block_of[to];
                let is_new = match &mut states[to_b] {
                    Some(old) => old.join(&state),
                    empty => {
                        *empty = Some(if n + 1 == next.len() { std::mem::take(&mut state) } else { state.clone() });
                        true
                    }
                };

                if is_new {
                    work.insert(place[to_b]);
                }
            }
        }

        BlockStates(states)
    }

    /// What a step of an expression had, and nothing uses after this one, is as good as gone. A long
    /// function has many of these, and each block would get those of all before it.
    fn forget(&self, step: usize, state: &mut State) {
        if self.has_brief || self.is_plain.is_empty() {
            return;
        }

        // What a closure is called with counts for as long as anything has it.
        let is_given = |b: &usize| self.locals[self.borrowed(*b).0.local].given.is_some();
        let is_gone = |local: usize, held: &Borrows| {
            self.is_plain[local]
                && !self.used_after[step].contains(local)
                && !(self.has_given && held.iter().any(is_given))
        };
        let gone: Vec<usize> = state.holds.iter().filter(|(l, held)| is_gone(**l, held)).map(|(&l, _)| l).collect();

        for local in gone {
            let held = state.holds.remove(&local).unwrap_or_default();
            state.dropped.remove(&local);

            for &b in held.iter() {
                let of = self.borrowed(b).0.local;
                let Some(holders) = state.by_source.get_mut(&of).filter(|by| by.contains(&local)) else { continue };
                Rc::make_mut(holders).remove(&local);

                if holders.is_empty() {
                    state.by_source.remove(&of);
                }
            }
        }
    }

    /// The variable that can hold a borrow and gets another value in this step.
    fn gets_new_value(&self, i: usize) -> Option<usize> {
        let place = match &self.nodes[i].act {
            Act::Write(p) => p,
            // `last = p` in a closure.
            Act::StoreAt { into, .. } if self.nodes[i].is_inside && self.locals[into.local].name.is_some() => into,
            _ => return None,
        };
        (place.path.is_empty() && self.locals[place.local].holds).then_some(place.local)
    }
    /// The variables that can hold a borrow, and get another value. What they had before can be the borrow
    /// of a parameter, which isn't always known here.
    fn replaced(&self, states: &BlockStates) -> BTreeSet<usize> {
        let mut all = BTreeSet::new();

        if (0..self.nodes.len()).any(|i| self.gets_new_value(i).is_some()) {
            self.for_each_state(states, |i, _| all.extend(self.gets_new_value(i)));
        }

        &all - &self.outside
    }
    /// After `last = other`, `last` has only the new borrow. But to Rust, a variable has one lifetime,
    /// so what comes from `last` is a borrow of all that it ever holds.
    fn states_for_rust(&mut self, replaced: &BTreeSet<usize>) -> BlockStates {
        loop {
            let states = self.states();
            let mut ever = self.ever.clone();

            self.for_each_state(&states, |i, state| {
                if let Some(local) = starts_over(&self.nodes[i].act).filter(|l| replaced.contains(l)) {
                    ever.entry(local).or_default().extend(state.held(local));
                }
            });

            if ever == self.ever {
                return states;
            }

            self.ever = ever;
        }
    }

    /// The same for a variable that only gets more: after `all[0] = mine.text`, `all` also has what
    /// `mine.many = other` puts there later.
    fn with_all_grown(&mut self, mut states: BlockStates, mut replaced: BTreeSet<usize>) -> BlockStates {
        loop {
            let known = self.ever.clone();

            for (local, held) in self.grown(&states) {
                replaced.insert(local);
                self.ever.entry(local).or_default().extend(held);
            }

            if self.ever == known {
                return states;
            }

            states = self.states_for_rust(&replaced);
        }
    }
    /// The variables that get more borrows than they have when something is taken from them, and all that
    /// they ever have.
    fn grown(&self, states: &BlockStates) -> BTreeMap<usize, Borrows> {
        let (mut all, mut taken) = (BTreeMap::<usize, Borrows>::new(), BTreeMap::<usize, Vec<Rc<Borrows>>>::new());

        if !self.nodes.iter().any(|n| matches!(n.act, Act::Store { .. } | Act::StoreAt { .. })) {
            return all;
        }

        self.for_each_state(states, |i, state| {
            let (from, into, held) = match &self.nodes[i].act {
                Act::Load { place, .. } => (self.givers(state, place, 0), BTreeSet::new(), Borrows::new()),
                Act::Borrow { place, .. } => (self.givers_kept(state, place), BTreeSet::new(), Borrows::new()),
                Act::Hold { from, .. } => (self.givers_of(state, from), BTreeSet::new(), Borrows::new()),
                Act::Store { into, mutable, from, .. } => {
                    (self.givers_of(state, from), self.led_to(state, *into, *mutable), self.all_from(state, from))
                }
                Act::StoreAt { into, from } => {
                    let leads_on = self.leads_on(state, into);
                    let places = if leads_on { self.led_to(state, into.local, true) } else { [into.local].into() };
                    (BTreeSet::from([*from]), places, state.held(*from).clone())
                }
                _ => return,
            };

            for local in from {
                taken.entry(local).or_default().extend(state.holds.get(&local).cloned());
            }

            for local in into {
                let all = all.entry(local).or_default();
                all.extend(state.held(local));
                all.extend(&held);
            }
        });

        all.retain(|local, held| taken.get(local).is_some_and(|t| t.iter().any(|had| !held.is_subset(had))));
        all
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
                if !state.moved.is_empty() {
                    state.moved.retain(|&m| !self.moved_place(m).is_in(place));
                }

                if self.has_any_borrow[place.local] {
                    self.forget_local(state, place.local, false, |at| {
                        at.is_in(place) && has_reference(&at.path[place.path.len()..])
                    });
                }

                if place.path.is_empty() && !self.outside.contains(&place.local) {
                    state.holds.remove(&place.local);
                    state.dropped.remove(&place.local);
                }
            }
            Act::Borrow { to, place, .. } => {
                let mut held = self.kept_by(state, place);
                held.insert(i);
                self.record_sources(state, *to, &held);
                add(&mut state.holds, *to, held);
            }
            Act::Load { to, place, beside } => {
                let mut held = self.borrows_in(state, place.local, &place.path, 0).into_owned();

                if let Some(behind) = beside {
                    held.retain(|&b| !matches!(self.borrowed(b), (of, true) if of.local == *behind));
                }

                self.record_sources(state, *to, &held);
                self.give(&mut state.holds, *to, &held);

                if self.graph.has_mixed {
                    let dropped = self.dropped_in(state, place, 0);
                    self.record_sources(state, *to, &dropped);
                    self.give(&mut state.dropped, *to, &dropped);
                }
            }
            Act::Hold { to, from } => {
                let held = Rc::new(self.all_from(state, from));
                self.record_sources(state, *to, &held);

                if self.graph.has_mixed {
                    let dropped = Rc::new(self.dropped_from(state, from));
                    self.record_sources(state, *to, &dropped);
                    self.set(&mut state.dropped, *to, dropped);
                }

                self.set(&mut state.holds, *to, held);
            }
            Act::Uses(local) => {
                let held = state.holds.get(local).cloned().unwrap_or_default();
                self.set(&mut state.dropped, *local, held);
            }
            Act::Store { into, from, .. } if is_lent_to_itself(*into, from) => {
                self.lend_to_itself(state, *into);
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

                if !state.moved.is_empty() {
                    state.moved.retain(|&m| self.moved_place(m).local != *local);
                }

                if self.has_any_borrow[*local] && !self.keeps_ended {
                    self.forget_local(state, *local, true, |at| at.local == *local);
                }
            }
            Act::Read(_)
            | Act::Change(_)
            | Act::Use(_)
            | Act::Together(_)
            | Act::ForRust { .. }
            | Act::Stored { .. } => {}
            Act::Wait(_) | Act::Leave(_) | Act::Return(_) | Act::Nothing => {}
        }

        if self.ever.is_empty() || matches!(self.nodes[i].act, Act::End(_)) {
            return;
        }

        if let Some((&local, held)) = starts_over(&self.nodes[i].act).and_then(|l| self.ever.get_key_value(&l)) {
            self.record_sources(state, local, held);
            self.give(&mut state.holds, local, held);
        }
    }

    fn record_sources(&self, state: &mut State, holder: usize, borrows: &Borrows) {
        for &b in borrows {
            let src = self.borrowed(b).0.local;
            state.has_borrow_of(src, holder);
        }
    }

    /// Drop the borrows of places in `local` that are no longer what they were.
    fn forget_local(&self, state: &mut State, local: usize, remove_all: bool, is_gone: impl Fn(&Place) -> bool) {
        let holders = if remove_all { state.by_source.remove(&local) } else { state.by_source.get(&local).cloned() };
        let Some(holders) = holders else { return };
        #[cfg(test)]
        FORGET_WORK.set(FORGET_WORK.get() + holders.len());

        for &holder in holders.iter() {
            for map in [&mut state.holds, &mut state.dropped] {
                if let Some(held) = map.get_mut(&holder) {
                    if held.iter().any(|&b| is_gone(self.borrowed(b).0)) {
                        Rc::make_mut(held).retain(|&b| !is_gone(self.borrowed(b).0));
                    }

                    if held.is_empty() && !self.is_noted(holder) {
                        map.remove(&holder);
                    }
                }
            }
        }
    }
    /// What these borrows are of keeps them itself, as a `Sink<'a>` does that Rust gets as
    /// a `&'a mut Sink<'a>`.
    fn lend_to_itself(&self, state: &mut State, value: usize) {
        for b in state.held(value).clone() {
            let local = self.borrowed(b).0.local;

            if !self.is_of_param(local) {
                state.has_borrow_of(local, local);
                self.give(&mut state.holds, local, &Borrows::from([b]));
            }
        }
    }
    /// Does it stand for something that a parameter leads to?
    fn is_of_param(&self, local: usize) -> bool {
        self.graph.origins.iter().any(|o| o.0 == local)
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

        if !mutable {
            let all = into.iter().flat_map(|&l| state.held(l)).map(|&b| self.borrowed(b).0.local);
            let in_channels: Vec<usize> = all.filter(|&l| self.locals[l].is_in_channel).collect();
            into.extend(in_channels);
        }

        into.into_iter().for_each(|local| self.add_to(state, local, held, dropped));
    }
    fn add_to(&self, state: &mut State, local: usize, held: &Borrows, dropped: &Borrows) {
        // `lexer.tokens.push lexer.text`: the tokens don't get the `&mut` of themselves.
        let is_itself = |&&b: &&usize| matches!(self.borrowed(b), (p, true) if *p == Place { local, path: vec![] });
        let filtered: Borrows = held.iter().filter(|b| !is_itself(b)).copied().collect();

        for &b in &filtered {
            state.has_borrow_of(self.borrowed(b).0.local, local);
        }

        self.give(&mut state.holds, local, &filtered);

        if self.graph.has_mixed {
            let dropped = if self.locals[local].drop_uses == Uses::All { held } else { dropped };

            for &b in dropped {
                state.has_borrow_of(self.borrowed(b).0.local, local);
            }

            self.give(&mut state.dropped, local, dropped);
        }
    }

    /// Is it known of this variable that it holds nothing? All others aren't in the lists then: a
    /// state is copied for every way through the code, and a long function has many variables.
    fn is_noted(&self, local: usize) -> bool {
        !self.locals[local].leads_to.is_empty()
    }
    /// What a variable holds from now on.
    fn set(&self, all: &mut Held, local: usize, held: Rc<Borrows>) {
        if held.is_empty() && !self.is_noted(local) {
            all.remove(&local);
        } else {
            all.insert(local, held);
        }
    }
    /// What it holds besides.
    fn give(&self, all: &mut Held, local: usize, more: &Borrows) {
        if !more.is_empty() || self.is_noted(local) {
            add(all, local, more.iter().copied());
        }
    }

    /// Those borrows of these that a `drop` in the values uses.
    fn dropped_from(&self, state: &State, from: &[From]) -> Borrows {
        if !self.graph.has_mixed {
            return Borrows::new();
        }

        let each = from.iter().flat_map(|f| match f {
            From::Same(l) | From::Items { of: l, .. } => self.dropped(state, *l),
            From::Argument { function, param, value } if self.gives_back(state, *function, *param) => {
                self.dropped(state, *value)
            }
            From::Argument { .. } => Borrows::new(),
            From::Inside(l) => self.dropped_behind(state, &state.held(*l), 0),
            From::Behind(l) => self.dropped_behind(state, &self.inside(state, state.held(*l), 0), 0),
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
                let held = self.borrows_in(state, place.local, &place.path[..last], depth);
                self.dropped_behind(state, &held, depth)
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
            From::Items { of, texts } => {
                let held = state.held(*of).iter().copied().filter(|&b| !self.nodes[b].is_capture);
                let items: Borrows = held.chain(self.results(state, *of)).collect();
                if *texts {
                    self.originals(state, &items, 0)
                } else {
                    items
                }
            }
            From::Argument { function, param, value } if self.gives_back(state, *function, *param) => {
                state.held(*value).clone()
            }
            From::Argument { .. } => Borrows::new(),
            From::Inside(l) => &*self.inside(state, state.held(*l), 0) | &self.to_lending(state, *l),
            From::Behind(l) => self.inside(state, &self.inside(state, state.held(*l), 0), 0).into_owned(),
            From::Result(l) => &self.results(state, *l) | &self.to_lending(state, *l),
        });
        each.collect()
    }
    /// These borrows, and for one of a copy that Rust got, those that the copy is made of.
    fn originals(&self, state: &State, borrows: &Borrows, depth: usize) -> Borrows {
        let of = |&b: &usize| {
            let local = self.borrowed(b).0.local;

            match self.locals[local].is_rust_copy && depth < 8 {
                true => self.originals(state, state.held(local), depth + 1),
                false => Borrows::from([b]),
            }
        };
        borrows.iter().flat_map(of).collect()
    }
    /// The borrows that lead to a stored function, if its futures need those.
    fn to_lending(&self, state: &State, function: usize) -> Borrows {
        let held = state.held(function);
        held.iter().any(|&b| self.nodes[b].is_lending).then(|| held.clone()).unwrap_or_default()
    }
    /// What a variable holds, also what a closure put there: `last = p` in it says only that `last` has
    /// what the closure is called with.
    fn held_through(&self, state: &State, local: usize) -> Borrows {
        let mut all = state.held(local).clone();
        let mut work = all.clone();

        while let Some(b) = work.pop_first() {
            let of = self.borrowed(b).0.local;

            if self.locals[of].given.is_some() {
                work.extend(state.held(of).difference(&all));
                all.extend(state.held(of));
            }
        }

        all
    }
    /// What holds the borrows that a closure gets as this parameter.
    fn holders(&self, state: &State, closure: usize, param: usize) -> BTreeSet<usize> {
        let all = self.reached(closure, state, Borrows::new()).into_iter().map(|b| self.borrowed(b).0.local);
        all.filter(|&l| self.locals[l].given.as_ref().is_some_and(|g| g.number == param)).collect()
    }
    /// The same borrows, with those that a reference of a closure had in place of the ones of
    /// what it leads to: `&mut p.age` comes from where `p` does. The variables of the closure
    /// start at `first`.
    fn led_from(&self, state: &State, held: &Borrows, first: usize) -> Borrows {
        let (mut work, mut seen, mut found) = (held.clone(), Borrows::new(), Borrows::new());

        while let Some(b) = work.pop_first() {
            let (place, _) = self.borrowed(b);

            if place.local < first || !place.is_behind_reference() {
                found.insert(b);
            } else if seen.insert(b) {
                work.extend(state.held(place.local));
            }
        }

        found
    }
    /// Can the result of this function hold a borrow of this argument?
    fn gives_back(&self, state: &State, function: usize, param: usize) -> bool {
        let holders = self.holders(state, function, param);

        if holders.is_empty() {
            return !self.called.get(&function).is_some_and(|&of| self.only_look.contains(&(of, param)));
        }

        !holders.is_subset(&self.looked_at)
    }
    fn find_only_look(&mut self, states: &BlockStates) {
        let functions: BTreeSet<usize> = self.called.values().copied().collect();

        if functions.is_empty() {
            return;
        }

        let (mut all, mut others) = (BTreeSet::new(), BTreeSet::new());

        self.for_each_state(states, |_, state| {
            for &function in &functions {
                let given = self.reached(function, state, Borrows::new()).into_iter();
                let given = given.filter_map(|b| self.locals[self.borrowed(b).0.local].given.as_ref());

                for number in given.map(|g| g.number) {
                    let found = if self.gives_back(state, function, number) { &mut others } else { &mut all };
                    found.insert((function, number));
                }
            }
        });

        self.only_look.extend(&all - &others);
    }
    fn find_closures(&self, states: &BlockStates) -> BTreeMap<usize, bool> {
        if !self.has_given {
            return BTreeMap::new();
        }

        // What a closure is called with borrows itself, as far as the closure knows.
        let given_itself = |act: &Act| match act {
            Act::Borrow { to, place, .. } if *to == place.local && self.locals[*to].given.is_some() => Some(*to),
            _ => None,
        };
        let result_of = |b: &usize| self.locals[given_itself(&self.nodes[*b].act)?].given.as_ref()?.result;
        // What a stored function gives always lasts as long as what it is called with.
        let mut stored: BTreeSet<usize> = BTreeSet::new();
        let mut all = BTreeMap::new();

        if self.nodes.iter().any(|n| matches!(n.act, Act::Stored { .. })) {
            self.for_each_state(states, |i, state| {
                if let Act::Stored { function, takes, .. } = &self.nodes[i].act {
                    stored.extend(self.params_of_stored(state, *function, takes));
                }
            });
        }

        let holders: BTreeSet<usize> = self.nodes.iter().filter_map(|n| given_itself(&n.act)).collect();

        self.for_each_state(states, |_, state| {
            for &holder in &holders {
                let given = self.locals[holder].given.as_ref().unwrap();

                for &local in state.by_source.get(&holder).into_iter().flat_map(|all| all.iter()) {
                    let held = state.held(local);

                    if !held.iter().any(|&b| given_itself(&self.nodes[b].act) == Some(holder)) {
                        continue;
                    }

                    let is_result = given.result == Some(local);

                    if is_result || local < given.first {
                        let is_own = |b: &usize| result_of(b) == Some(local);
                        let is_mixed = || {
                            given.is_exact
                                || given.how == How::Take
                                || !self.led_from(state, held, given.first).iter().all(is_own)
                        };
                        let is_kept = all.entry(holder).or_default();
                        *is_kept = *is_kept || !is_result || !stored.contains(&holder) && is_mixed();
                    }
                }
            }
        });

        // In Rust, a closure either lends or keeps, also if those are different parameters.
        let first = |l: &usize| self.locals[*l].given.as_ref().map(|g| g.first);
        let keeping: BTreeSet<_> = all.iter().filter(|(_, is_kept)| **is_kept).map(|(l, _)| first(l)).collect();

        for (holder, is_kept) in &mut all {
            *is_kept |= keeping.contains(&first(holder));
        }

        all
    }
    /// What holds the borrows that a stored function is called with. What it uses has parameters
    /// too, and nobody stores those: a function that it calls, or a `fun` around it.
    fn params_of_stored(&self, state: &State, function: usize, takes: &[bool]) -> BTreeSet<usize> {
        let params = |function: usize| -> BTreeSet<usize> {
            let of = |b: usize| match &self.nodes[b].act {
                Act::Borrow { to, place, .. } if *to != place.local && !self.nodes[b].is_capture => Some(place.local),
                _ => None,
            };
            let all = self.reached(function, state, Borrows::new()).into_iter().filter_map(of);
            all.filter(|&l| self.locals[l].given.is_some()).collect()
        };
        let given = |l: &usize| self.locals[*l].given.as_ref().unwrap();
        let used = |l: &usize| {
            let first = given(l).first;
            let body = self.graph.bodies.iter().find(|b| b.is_closure && b.locals.start == first);
            let captured = body.into_iter().flat_map(|b| &b.captures).map(|c| c.place.local);
            captured.flat_map(params).collect::<Vec<_>>()
        };
        let all = params(function);
        let others: BTreeSet<usize> = all.iter().flat_map(used).collect();
        let is_stored = |l: &&usize| takes.get(given(l).number) == Some(&true) && !others.contains(l);
        all.iter().filter(is_stored).copied().collect()
    }
    /// The borrows that a function gives, other than what it is called with. If what it
    /// gives borrows what the function has, that needs the function too.
    fn results(&self, state: &State, function: usize) -> Borrows {
        let of = |b: &usize| &self.locals[self.borrowed(*b).0.local];
        let results = self.results_of(state, function);
        // What a closure around this one has, its caller still has to know.
        let own_env: Vec<usize> = results.iter().filter_map(|&l| Some(self.locals[l].closure.as_ref()?.env)).collect();
        let is_own_env = |b: &usize| own_env.contains(&self.borrowed(*b).0.local);
        // It can also give what a closure around it is called with.
        let is_argument = |b: &usize| {
            let result = of(b).given.as_ref().and_then(|g| g.result);
            result.is_some_and(|l| results.contains(&l))
        };
        let given = results.iter().flat_map(|&l| state.held(l)).filter(|b| !is_argument(b) && !is_own_env(b));
        let mut all: Borrows = given.copied().collect();
        let is_lending = self.is_lending(state, &results) || self.lends_from_outside(state, function).is_some();

        // To Rust, all calls of one that keeps something have the same lifetime, also those that come later.
        if !results.is_empty() {
            let holders = self.reached(function, state, Borrows::new()).into_iter().map(|b| self.borrowed(b).0.local);
            let kept: Vec<usize> = holders.filter(|l| self.closures.get(l) == Some(&true)).collect();
            all.extend(kept.iter().flat_map(|&l| state.held(l)));
        }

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
    /// The function from outside this closure that it is, if that one is `is_lending`.
    fn lends_from_outside(&self, state: &State, function: usize) -> Option<usize> {
        let reached = self.reached(function, state, Borrows::new());
        let mut all = reached.into_iter().map(|b| self.borrowed(b).0.local);
        all.find(|l| self.lending_outside.contains(l))
    }
    /// The variables with a function that `is_lending`, which a closure could use.
    fn lending_functions(&self) -> HashSet<usize> {
        let mut all = HashSet::new();
        let captured = self.graph.bodies.iter().flat_map(|b| &b.captures).map(|c| c.place.local);
        let captured: HashSet<usize> = captured.filter(|&l| matches!(self.locals[l].ty.strip(), Ty::Fn(..))).collect();

        if captured.is_empty() {
            return all;
        }

        self.for_each_state(&self.states(), |i, state| {
            let Some((place, _)) = step_on(&self.nodes[i].act) else { return };
            let l = place.local;

            if captured.contains(&l) && !all.contains(&l) {
                let is_lending = self.is_lending(state, &self.results_of(state, l));

                if is_lending || self.lends_from_outside(state, l).is_some() {
                    all.insert(l);
                }
            }
        });

        all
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
    fn inside<'s>(&self, state: &'s State, borrows: &Borrows, depth: usize) -> Cow<'s, Borrows> {
        let mut all = Cow::Borrowed(NONE);

        for &b in borrows {
            let Act::Borrow { place, carries: true, .. } = &self.nodes[b].act else { continue };

            if depth < 8 {
                let more = self.borrows_in(state, place.local, &place.path, depth + 1);

                if all.is_empty() {
                    all = more;
                } else if !more.is_subset(&all) {
                    all.to_mut().extend(more.iter());
                }
            }
        }

        all
    }
    /// The borrows that the value in a place holds.
    fn borrows_in<'s>(&self, state: &'s State, local: usize, path: &[Step], depth: usize) -> Cow<'s, Borrows> {
        let mut held = Cow::Borrowed(state.held(local));

        for step in path {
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
                kept.extend(self.borrows_in(state, place.local, &place.path[..i], 0).iter());

                if !mutable {
                    break;
                }
            }
        }

        kept
    }

    /// Borrows that the function returns, on any of its ways out. To `rustc`
    /// they last from where they are made until every way out.
    fn returned_everywhere(&mut self, states: &BlockStates) -> Vec<Borrows> {
        let all = self.returned(states);
        let is_long = |b: &usize| self.borrowed(*b).0.is_behind_reference();
        let mut returned: Borrows = all.iter().copied().filter(is_long).collect();
        let returns = self.nodes.iter().any(|n| matches!(n.act, Act::Return(value) if self.locals[value].holds));
        let lends = returns || self.graph.origins.iter().any(|o| o.2 != Origin::Inside);
        let mut replaced = BTreeSet::new();

        if lends && (0..self.nodes.len()).any(|i| self.gets_new_value(i).is_some()) {
            // `if is_first then best = &own`: after that, `own` is gone, but its borrow counts.
            self.keeps_ended = true;
            replaced = self.replaced(&self.states());
            self.keeps_ended = false;
        }

        if !replaced.is_empty() {
            self.keeps_ended = true;
            let in_closures = self.ever.clone();
            let known = &all | &self.stored(states);
            let states = self.states_for_rust(&replaced);
            let more = &(&self.returned(&states) | &self.stored(&states)) - &known;
            let ever = std::mem::replace(&mut self.ever, in_closures);
            self.keeps_ended = false;
            let had_by = |b: &usize| ever.iter().find(|(_, held)| held.contains(b)).map(|(&l, _)| (*b, l));
            self.had_by = more.iter().filter_map(had_by).collect();
            returned.extend(more);
        }

        if lends {
            returned.extend(self.through_ended(&all));
        }

        let mut at = vec![Borrows::new(); self.nodes.len()];

        for b in returned {
            for i in self.steps_after(b, |_| true) {
                at[i].insert(b);
            }
        }

        at
    }
    /// The same for `&mut slot`, where `slot` is a `&mut` itself and over at the end. What it leads to is
    /// still there, and borrowed.
    fn through_ended(&mut self, known: &Borrows) -> Borrows {
        let ends = |act: &Act| if let Act::End(local) = act { Some(*local) } else { None };
        let ended: BTreeSet<usize> = self.nodes.iter().filter_map(|n| ends(&n.act)).collect();
        let is_through = |b: &usize| match &self.nodes[*b].act {
            Act::Borrow { place, .. } => place.is_behind_reference() && ended.contains(&place.local),
            _ => false,
        };
        let through: Borrows = (0..self.nodes.len()).filter(|b| !known.contains(b) && is_through(b)).collect();

        if through.is_empty() {
            return through;
        }

        self.keeps_ended = true;
        let states = self.states();
        let kept = &self.returned(&states) | &self.stored(&states);
        self.keeps_ended = false;
        &kept & &through
    }
    /// What is ever put behind a `&mut` parameter: `found.push word` gives it to the caller too.
    fn stored(&self, states: &BlockStates) -> Borrows {
        let of_params: Vec<usize> = self.graph.origins.iter().filter(|o| o.2 != Origin::Inside).map(|o| o.0).collect();
        let mut stored = Borrows::new();

        if !of_params.is_empty() {
            self.for_each_state(states, |_, state| {
                of_params.iter().for_each(|&l| stored.extend(state.held(l)));
            });
        }

        stored
    }
    fn returned(&self, states: &BlockStates) -> Borrows {
        let mut returned = Borrows::new();

        self.for_each_state(states, |i, state| {
            if let Act::Return(value) = self.nodes[i].act {
                returned.extend(self.held_through(state, value));
            }
        });

        returned
    }
    /// Borrows that more than one variable has at some point. To `rustc` they last as
    /// long as any of these is used, also on a way where only another one got it:
    /// `match one with | Some _ -> kept.push r | None -> word = "b"`. The same goes for what
    /// ever took a borrow from one of them: `x` in `let x = all[0]; all.push r`.
    fn find_shared(&mut self, states: &BlockStates, there: &mut [Borrows]) {
        let mut holders: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        let record_local = |local: usize, state: &State, holders: &mut BTreeMap<usize, BTreeSet<usize>>| {
            if self.locals[local].name.is_some() {
                for &b in state.held(local) {
                    holders.entry(b).or_default().insert(local);
                }
            }
        };

        for (b, block) in self.blocks.iter().enumerate() {
            let Some(start) = &states.0[b] else { continue };
            let mut state = start.clone();

            for (&local, held) in state.holds.iter().filter(|(&l, _)| self.locals[l].name.is_some()) {
                for &borrow in held.iter() {
                    holders.entry(borrow).or_default().insert(local);
                }
            }

            for (idx, &i) in block.iter().enumerate() {
                if idx + 1 >= block.len() {
                    break;
                }

                self.step(i, &mut state);

                match &self.nodes[i].act {
                    Act::Borrow { to, .. } | Act::Load { to, .. } | Act::Hold { to, .. } => {
                        record_local(*to, &state, &mut holders);
                    }
                    Act::StoreAt { into, .. } if !into.is_behind_reference() => {
                        record_local(into.local, &state, &mut holders);
                    }
                    Act::Store { .. } | Act::StoreAt { .. } | Act::Give { .. } => {
                        for (&local, held) in state.holds.iter().filter(|(&l, _)| self.locals[l].name.is_some()) {
                            for &borrow in held.iter() {
                                holders.entry(borrow).or_default().insert(local);
                            }
                        }
                    }
                    _ => {}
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

        self.takers = self.add_takers(states, &mut holders);
        // A value without a name counts if it stays: `&mut jobs.recv` in an Option has a `drop` later.
        let stays = |l: &&usize| self.locals[**l].name.is_some() || self.locals[**l].drop_uses == Uses::All;
        let is_shared = |by: &BTreeSet<usize>| by.iter().filter(stays).nth(1).is_some();
        holders.retain(|_, by| is_shared(by));

        if holders.is_empty() {
            return;
        }

        // For shared borrows, also track unnamed locals that hold them at each step.
        let mut unnamed_has: BTreeMap<usize, Vec<BitSet>> = BTreeMap::new();
        // Those whose end uses what they have. They can have nothing that is known here: a parameter
        // is a borrow too.
        let mut ends = vec![BitSet::default(); self.nodes.len()];
        self.for_each_state(states, |i, state| {
            let uses_all = |l: &usize| self.locals[*l].drop_uses == Uses::All && !self.is_gone(*l, state);
            self.drop_locals.iter().filter(|l| uses_all(l)).for_each(|&l| _ = ends[i].insert(l));

            for (&local, held) in &state.holds {
                if self.locals[local].name.is_some() {
                    continue;
                }

                for &b in held.iter() {
                    if holders.contains_key(&b) {
                        unnamed_has.entry(b).or_insert_with(|| vec![BitSet::default(); self.nodes.len()])[i]
                            .insert(local);
                    }
                }
            }
        });

        let uses_all = |l: &usize| self.locals[*l].drop_uses == Uses::All;
        let ended =
            |by: &BTreeSet<usize>| self.drop_locals.iter().copied().filter(|l| uses_all(l) && by.contains(l)).collect();
        self.ended = holders.iter().map(|(&b, by)| (b, ended(by))).collect();

        for (&b, by) in &holders {
            let unnamed = unnamed_has.get(&b);
            let is_there = |i: usize| {
                let new = starts_over(&self.nodes[i].act);
                let has = |l: usize| unnamed.is_some_and(|u| u[i].contains(l));
                let used = self.used_after[i].iter().filter(|&l| Some(l) != new).chain(uses(&self.nodes[i].act));
                used.into_iter().any(|l| by.contains(&l) || has(l))
                    || self.dropped_after[i].iter().any(|l| Some(l) != new && by.contains(&l) && ends[i].contains(l))
            };

            for i in self.steps_after(b, is_there) {
                there[i].insert(b);
            }
        }
    }
    /// Adds what ever got a borrow from one of the `holders`, also values without a name: `f ()` in
    /// `let kept = f ()` has it before `kept` does. Gives those with a name.
    fn add_takers(
        &self,
        states: &BlockStates,
        holders: &mut BTreeMap<usize, BTreeSet<usize>>,
    ) -> BTreeMap<usize, BTreeSet<usize>> {
        let mut takers: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();

        self.for_each_state(states, |i, state| {
            let (from, into) = match &self.nodes[i].act {
                Act::Load { to, place, .. } => (self.givers(state, place, 0), BTreeSet::from([*to])),
                Act::Borrow { to, place, .. } => (self.givers_kept(state, place), BTreeSet::from([*to])),
                Act::Hold { to, from } => (self.givers_of(state, from), BTreeSet::from([*to])),
                Act::Store { into, mutable, from, .. } => {
                    (self.givers_of(state, from), self.led_to(state, *into, *mutable))
                }
                Act::StoreAt { into, from } if self.leads_on(state, into) => {
                    (BTreeSet::from([*from]), self.led_to(state, into.local, true))
                }
                Act::StoreAt { into, from } => (BTreeSet::from([*from]), BTreeSet::from([into.local])),
                Act::Give { to, param, from, .. } => {
                    let into = &self.holders(state, *to, *param) - &self.brief;

                    for b in self.all_from(state, from) {
                        holders.entry(b).or_default().extend(&into);
                    }

                    (self.givers_of(state, from), into)
                }
                _ => return,
            };

            for from in from {
                takers.entry(from).or_default().extend(into.iter().filter(|&&l| l != from));
            }
        });

        let mut all = BTreeMap::new();

        for (&b, by) in holders {
            let mut open: Vec<usize> = by.iter().copied().collect();
            let had = by.clone();

            while let Some(l) = open.pop() {
                open.extend(takers.get(&l).into_iter().flatten().filter(|&&t| by.insert(t)));
            }

            all.insert(b, by.difference(&had).copied().filter(|&l| self.locals[l].name.is_some()).collect());
        }

        all
    }
    /// The variables that a value here gets its borrows from. In Rust, each part of a tuple
    /// has a lifetime of its own.
    fn givers(&self, state: &State, place: &Place, depth: usize) -> BTreeSet<usize> {
        match place.path.iter().rposition(|s| matches!(s, Step::Deref(_))) {
            None if !place.path.is_empty() && matches!(self.locals[place.local].ty, Ty::Tuple(_)) => BTreeSet::new(),
            None => BTreeSet::from([place.local]),
            Some(last) => {
                let held = self.borrows_in(state, place.local, &place.path[..last], depth);
                self.givers_behind(state, &held, depth)
            }
        }
    }
    /// See `kept_by`.
    fn givers_kept(&self, state: &State, place: &Place) -> BTreeSet<usize> {
        let mut all = BTreeSet::new();

        for (i, step) in place.path.iter().enumerate().rev() {
            if let Step::Deref(mutable) = step {
                let reference = Place { local: place.local, path: place.path[..i].to_vec() };
                all.extend(self.givers(state, &reference, 0));

                if !mutable {
                    break;
                }
            }
        }

        all
    }
    fn givers_behind(&self, state: &State, borrows: &Borrows, depth: usize) -> BTreeSet<usize> {
        let of = |&b: &usize| match &self.nodes[b].act {
            Act::Borrow { place, carries: true, .. } if depth < 8 => self.givers(state, place, depth + 1),
            _ => BTreeSet::new(),
        };
        borrows.iter().flat_map(of).collect()
    }
    fn givers_of(&self, state: &State, from: &[From]) -> BTreeSet<usize> {
        let each = from.iter().flat_map(|f| match f {
            From::Same(l) | From::Items { of: l, .. } => BTreeSet::from([*l]),
            From::Argument { function, param, value } if self.gives_back(state, *function, *param) => {
                BTreeSet::from([*value])
            }
            From::Argument { .. } => BTreeSet::new(),
            From::Inside(l) => self.givers_behind(state, state.held(*l), 0),
            From::Behind(l) => self.givers_behind(state, &self.inside(state, state.held(*l), 0), 0),
            From::Result(l) => self.results_of(state, *l),
        });
        each.collect()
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
            Act::Leave(staying) => self.check_staying(i, staying, state),
            Act::Store { into, from, .. } if is_lent_to_itself(*into, from) => {
                if state.held(*into).iter().any(|&b| self.is_of_param(self.borrowed(b).0.local)) {
                    let message = "a value behind a `&mut` can't be lent to itself, as Rust wants it here";
                    self.errors.push(CheckError {
                        help: Some("do this where the value itself is, or let the function take that".into()),
                        ..CheckError::new("borrow-outlives-value", &self.nodes[i].span, message)
                    });
                }
            }
            _ => {}
        }

        let Some((place, how)) = step_on(act) else { return };

        if !self.has_any_borrow[place.local] || (how == Use::Look && !self.has_mut_borrow[place.local]) {
            return;
        }

        // What a parameter leads to is borrowed before the function starts.
        if matches!(act, Act::Borrow { .. }) && self.is_of_param(place.local) {
            return;
        }

        let here = self.used_later(i, state);
        let mut borrows = here.clone();
        borrows.extend(there);

        // What a `&'a mut Sink<'a>` was made of is lent to itself. So every use of it needs that borrow.
        let is_use = match act {
            Act::Write(p) => !p.path.is_empty(),
            Act::End(local) => self.locals[*local].has_drop,
            _ => true,
        };

        if is_use && !self.is_of_param(place.local) {
            let is_own = |&&b: &&usize| {
                let of = self.borrowed(b).0;
                of.local == place.local && !has_reference(&of.path)
            };
            borrows.extend(state.held(place.local).iter().filter(is_own));
        }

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

            // The future that a function gave can go on without it.
            let is_end = matches!(act, Act::End(_));

            if is_end && !self.nodes[b].is_for_later && self.outlasts(state, place.local) {
                continue;
            }

            if !self.reported.insert((b, place.local)) {
                continue;
            }

            match act {
                Act::End(_) => {
                    let user = self.dropped_after[i]
                        .iter()
                        .filter(|&l| !self.used_after[i].contains(l))
                        .find(|&l| self.used_by_drop(l, state, Borrows::new()).contains(&b));
                    self.outlives(i, b, &place, user, state)
                }
                _ if how != Use::Look && self.part_in_use(i, b, &place, state) => {}
                _ => self.conflict(i, b, &place, how, here.contains(&b), state),
            }
        }
    }

    /// The borrows that something can still use after this step.
    fn used_later(&self, i: usize, state: &State) -> Borrows {
        let new = match &self.nodes[i].act {
            // The `fun` is new too, but it already has what it took along before this.
            Act::Borrow { .. } if self.nodes[i].is_capture => None,
            Act::Borrow { to, .. } => Some(*to),
            act => starts_over(act),
        };

        let used = self.used_after[i].iter().chain(self.outside.iter().copied()).filter(|&l| Some(l) != new);
        let used = used.fold(Borrows::new(), |all, local| self.reached(local, state, all));
        let dropped = self.dropped_after[i].iter().filter(|&l| Some(l) != new && !self.is_gone(l, state));
        dropped.fold(used, |all, local| self.used_by_drop(local, state, all))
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
    /// Was it moved on every way here? Then it holds nothing any more.
    fn is_gone(&self, local: usize, state: &State) -> bool {
        self.is_moved(local, state) && (state.held(local).is_empty() || self.outside.contains(&local))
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

    /// A Rust crate awaits this function, and can go on with it on another thread.
    fn check_staying(&mut self, i: usize, staying: &[usize], state: &State) {
        let is_held = |l: &&usize| self.locals[**l].name.is_some() && !self.is_moved(**l, state);
        let Some(&l) = staying.iter().find(is_held) else { return };
        let name = self.locals[l].name.as_deref().unwrap_or_default();
        let ty = &self.locals[l].ty;
        let message = format!("`{name}` can't be held during this `await`: a `{ty}` stays on the thread that made it");
        self.errors.push(CheckError {
            help: Some("a Rust crate runs this function, and goes on on another thread after an `await`. Use it in a function that doesn't wait".into()),
            ..CheckError::new("data-race", &self.nodes[i].span, message)
        });
    }

    fn check_moved(&mut self, i: usize, place: &Place, state: &State, overlaps: impl Fn(&Place, &Place) -> bool) {
        for &m in &state.moved {
            if overlaps(self.moved_place(m), place) && self.reported.insert((m, usize::MAX)) {
                if matches!(self.locals[place.local].ty.strip(), Ty::Fn(..)) {
                    self.function_moved(i, m, place);
                    return;
                }

                if matches!(self.locals[place.local].ty, Ty::Lazy(_)) {
                    self.chain_used(i, m, place);
                    return;
                }

                let notes = self.note(m, i, "it was moved here");
                let message = if notes.is_empty() {
                    format!("{} was moved in the round before, so it can't be used here", self.name(place))
                } else {
                    format!("{} was moved, so it can't be used here", self.name(place))
                };
                let (help, fix) = self.keep(m, place);
                let e = CheckError {
                    notes,
                    help: Some(help),
                    fix,
                    ..CheckError::new("use-after-move", &self.nodes[i].span, message)
                };
                let given_to = match &self.nodes[m].moved_to {
                    Some(To::Call(function, param)) => {
                        Some(GivenTo { function: function.clone(), param: *param, reads: None })
                    }
                    _ => None,
                };
                let e = CheckError { given_to, ..e };
                self.errors.push(e);
                return;
            }
        }
    }

    /// How to still have a value after this step, which moves it.
    fn keep(&self, step: usize, place: &Place) -> (String, Option<Fix>) {
        let (node, name) = (&self.nodes[step], self.name(place));

        if !node.can_copy {
            return ("it can't be copied: borrow it with `&` where it is moved".into(), None);
        }

        if node.is_capture {
            let help = format!(
                "leave out the `move` if a borrow is enough for the `fun`, or let it use a copy of {name} that \
                 has a name of its own"
            );
            return (help, None);
        }

        let named = if let Some(To::Name(local)) = node.moved_to { Some(local) } else { None };

        if named.is_some_and(|name| self.is_only_read(name, step) && self.is_only_read(place.local, step)) {
            let fix = Fix::insert(Applies::Maybe, node.span.start, "&");
            return ("borrow it with `&` where it is moved, or copy it there with `.clone`".into(), fix);
        }

        ("copy it with `.clone` where it is moved, or borrow it instead".into(), self.copied(step))
    }
    /// Is a borrow of this variable enough for all but one step?
    fn is_only_read(&self, local: usize, but: usize) -> bool {
        let needs_more = |act: &Act| match act {
            Act::Move(p) | Act::Write(p) | Act::Change(p) | Act::Borrow { place: p, mutable: true, .. } => {
                p.local == local
            }
            _ => false,
        };
        !self.nodes.iter().enumerate().any(|(i, n)| i != but && needs_more(&n.act))
    }

    /// The steps of a lazy chain go on from item to item, so nothing is left after them.
    fn chain_used(&mut self, i: usize, used: usize, place: &Place) {
        let message = format!("{} is a lazy chain, which can be used only once", self.name(place));
        self.errors.push(CheckError {
            notes: self.note(used, i, "it is used here first"),
            help: Some("run a copy of it first, with `.clone`, or make a Vector of its items with `.collect`".into()),
            fix: self.copied(used),
            ..CheckError::new("use-after-move", &self.nodes[i].span, message)
        });
    }

    /// A function that changes something, or that owns something, isn't copied.
    fn function_moved(&mut self, i: usize, moved: usize, place: &Place) {
        let local = &self.locals[place.local];

        if self.report_to_givers(i, place) {
            return;
        }

        let (name, value) = (self.name(place), &local.function);

        let text = if value.moves.is_some() { "it is used here first" } else { "it was moved here" };
        let notes = self.note(moved, i, text);
        let message = match (&value.moves, &value.changes) {
            (Some((what, _)), _) => format!("{name} moves {what}, so it can be used only once"),
            (_, Some((what, _))) => format!("{name} changes {what}, so it was moved, and can't be used here"),
            _ if notes.is_empty() => format!("{name} was moved in the round before, so it can't be used here"),
            _ => format!("{name} was moved, so it can't be used here"),
        };

        self.errors.push(CheckError {
            notes,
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
                        notes: if self.locals[place.local].is_lent_briefly {
                            vec![]
                        } else {
                            self.note(b, i, "it is borrowed here")
                        },
                        ..self.too_short(b, place, &self.nodes[i].span, state)
                    },
                };
                let e = if e.help.is_none() { self.given_back(e, place) } else { e };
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
                let e = self.too_short(b, place, &self.nodes[b].span, state);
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

                let held = state.held(*from).iter().copied();
                // It can lend what a closure around it owns.
                let Some(b) = held.into_iter().find(|&b| self.borrowed(b).0.local == closure.env) else { return };

                if closure.gives_future {
                    self.lending.insert(closure.span.clone());
                    return;
                }

                self.lends_own(i, b);
            }
            Act::Stored { function, takes, lends, .. } => {
                // What the closure calls has parameters of its own, which nobody stores.
                let reached = state.held(*function);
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
                // `&*x` in the function lasts as long as what `x` is a borrow of, which is here too.
                let first = params.first().map_or(usize::MAX, |g| g.first);
                let is_passed_on = |b: &usize| {
                    let place = self.borrowed(*b).0;
                    let is_one = self.locals[place.local].is_one;
                    is_one || place.local >= first && place.is_behind_reference() && given(b).is_none()
                };
                let is_wrong = |b: &usize| if lends_any { !is_lent(b) && !is_passed_on(b) } else { given(b).is_some() };
                let results = reached.iter().map(|&b| self.borrowed(b).0.local);
                let results: Vec<_> = results.filter(|&l| self.locals[l].result_of.is_some()).collect();
                let wrong = results.iter().flat_map(|&l| state.held(l)).copied().find(is_wrong);

                if let Some(b) = wrong {
                    let message = match lends_any {
                        true => "a stored function that takes a borrow can only give a borrow of that one",
                        false => "a stored function can't give a borrow of a function that it is called with",
                    };
                    return self.too_brief(b, i, message);
                }

                let own = self.params_of_stored(state, *function, takes);
                let is_kept = |b: &&usize| {
                    let of = self.borrowed(**b).0.local;
                    own.contains(&of) && self.closures.get(&of) == Some(&true)
                };

                if let Some(&b) = reached.iter().find(is_kept) {
                    return self.too_brief(b, i, "a stored function can't keep a borrow of its argument");
                }

                if let Some(b) = params.iter().find_map(|g| self.put_in(g, state)) {
                    self.too_brief(b, i, "a stored function can't put another borrow in what it changes");
                }
            }
            Act::Together(function) => {
                let results = self.results_of(state, *function);
                let from_outside = self.lends_from_outside(state, *function);

                if from_outside.is_none() && !self.is_lending(state, &results) {
                    self.together.extend(self.unknown(state, *function, &results));
                    return;
                }

                let (what, notes) = match self.changed_by(&results, from_outside) {
                    Some((name, at)) => (name, vec![(at, "it is changed here".to_string())]),
                    None => ("something".to_string(), vec![]),
                };

                let message = format!("this function changes {what}, so there can't be several of its futures at once");
                let help = "`await` each one before the next call, in a loop, or share the value in a `Mutex`";
                let e = CheckError::new("borrow-conflict", &self.nodes[i].span, message);
                self.errors.push(CheckError { notes, help: Some(help.into()), ..e });
            }
            Act::ForRust { function, once, stays } => self.check_for_rust(i, *function, *once, *stays, state),
            _ => {}
        }
    }

    /// What a function that gives these changes, and where.
    fn changed_by(&self, results: &BTreeSet<usize>, from_outside: Option<usize>) -> Option<(String, Span)> {
        let of_closure = |&l: &usize| self.locals[l].closure.as_ref()?.changes.as_ref();
        let own = results.iter().filter_map(of_closure).map(|(place, at)| (self.name(place), at.clone())).next();
        own.or_else(|| self.locals[from_outside?].function.changes.clone())
    }

    /// The signature of a crate doesn't say how long it keeps a future, or how many it has at once.
    /// `nz::unbound` hides from Rust what one borrows, so it is refused here, as Rust would do it.
    fn check_for_rust(&mut self, i: usize, function: usize, once: bool, stays: bool, state: &State) {
        let results = self.results_of(state, function);
        let from_outside = self.lends_from_outside(state, function);

        if from_outside.is_none() && !self.is_lending(state, &results) {
            if !once {
                self.together.extend(self.unknown(state, function, &results));
            }

            return;
        }

        let owned = self.env_borrows(state, &results).find(|&b| !self.borrowed(b).1).filter(|_| !stays);
        let changed = self.changed_by(&results, from_outside).filter(|_| !once);

        let (message, at, help) = if let Some(b) = owned {
            (
                "Rust can drop this function before its future is done, and that borrows what the function owns".into(),
                (self.nodes[b].span.clone(), "it is borrowed here".to_string()),
                "call an `async` function that takes the value and not a `&`, with a `.clone` if Rust calls this more than once",
            )
        } else if let Some((name, at)) = changed {
            (
                format!("Rust can have several futures of this function at once, and each one changes {name}"),
                (at, format!("{name} is changed here")),
                "share the value in an `Atomic` or a `Mutex`",
            )
        } else {
            return;
        };

        let e = CheckError::new("borrow-conflict", &self.nodes[i].span, message);
        self.errors.push(CheckError { notes: vec![at], help: Some(help.into()), ..e });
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

    /// Rust can't be told that a closure puts a borrow in what it is called with, as in
    /// `fun (bell: &mut Bell) -> bell.on (fun s -> all.len)`.
    fn find_put_in(&mut self, states: &BlockStates) {
        let changed: Vec<usize> = (0..self.locals.len()).filter(|&l| !self.locals[l].leads_to.is_empty()).collect();

        // An error about what keeps such a closure says more.
        if changed.is_empty() || !self.errors.is_empty() {
            return;
        }

        let mut found: Borrows = BTreeSet::new();
        self.for_each_state(states, |_, state| {
            // The body of the closure itself has the same steps, without what it is called with.
            for &param in changed.iter().filter(|l| state.holds.contains_key(l)) {
                let own = &self.locals[param].leads_to;
                let into = own.iter().filter(|o| o.1 != Origin::Inside).flat_map(|o| state.held(o.0));
                let is_new = |b: &&usize| {
                    let of = self.borrowed(**b).0.local;
                    !state.held(param).contains(b) && !own.iter().any(|o| o.0 == of)
                };
                found.extend(into.filter(is_new));
            }
        });

        let places: BTreeSet<_> = found.into_iter().map(|b| &self.nodes[b].span).map(|s| (s.start, s.end)).collect();
        // The whole `fun` stands for what it is called with, which has a place of its own in it.
        let is_whole = |of: &(usize, usize)| places.iter().any(|p| p != of && of.0 <= p.0 && p.1 <= of.1);
        let places: Vec<Span> = places.iter().filter(|p| !is_whole(p)).map(|p| p.0..p.1).collect();

        for span in places {
            let message = "a `fun` can't put a borrow in what it is called with";
            let e = CheckError::new("borrow-outlives-value", &span, message);
            self.errors.push(CheckError { help: Some("write a function that gets both".into()), ..e });
        }
    }

    /// A function can call a closure with a borrow that ends before the call does.
    fn check_brief(&mut self, i: usize, state: &State) {
        let is_brief = |b: &usize| {
            let of = &self.locals[self.borrowed(*b).0.local];
            of.is_brief && of.result_of.is_none()
        };

        if let Act::Give { to, param, from, is_brief: is_passed_on } = &self.nodes[i].act {
            let is_kept = |l: &usize| self.closures.get(l) == Some(&true);
            let brief = self.all_from(state, from).into_iter().find(is_brief);

            if let Some(b) = brief.filter(|_| self.holders(state, *to, *param).iter().any(is_kept)) {
                return self.too_brief(b, i, "this `fun` keeps what it is called with, and that ends too early here");
            }

            if let Some(b) = brief.filter(|_| *is_passed_on).and_then(|_| self.gives_longer(state, *to)) {
                return self.too_brief(b, i, GIVES_LONGER);
            }
        }

        if !self.has_brief {
            return;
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

                    return self.too_brief(b, i, GIVES_LONGER);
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
    /// A borrow that this function gives, and that comes from outside of it. What it gives itself, not
    /// what the functions do that it calls.
    fn gives_longer(&self, state: &State, function: usize) -> Option<usize> {
        let (mut work, mut seen) = (state.held(function).clone(), Borrows::new());

        while let Some(b) = work.pop_first() {
            let of = self.borrowed(b).0.local;
            let local = &self.locals[of];

            if let (Some(first), Some(closure)) = (local.result_of, &local.closure) {
                let longer = state.held(of).iter().copied().find(|&b| self.borrowed(b).0.local < first);

                if longer.is_some() && !closure.gives_future {
                    return longer;
                }
            } else if matches!(local.ty.strip(), Ty::Fn(..)) && !self.nodes[b].is_capture && seen.insert(b) {
                // `with_own f` can get `&f`, or `&mut &f`.
                work.extend(state.held(of));
            }
        }

        None
    }
    /// A closure can't lend what it owns or changes, which `borrow` is a borrow of: it can be gone,
    /// or be called again, while that is still in use.
    fn lends_own(&mut self, i: usize, borrow: usize) {
        // The borrow of the variable itself is the step before.
        let captured = self.nodes.iter().find(|n| n.next == [borrow]).and_then(|n| match &n.act {
            Act::Borrow { place, .. } => Some(self.name(&Place { local: place.local, path: vec![] })),
            _ => None,
        });
        let (what, help) = match captured.filter(|_| self.borrowed(borrow).1) {
            Some(name) => (format!("{name}, which it changes"), "write a function that gets it as a `&mut`"),
            None => ("what it owns".into(), "leave out the `move` if the value lasts long enough outside"),
        };
        let message = format!("a `fun` can't give a borrow of {what}");
        let e = CheckError::new("borrow-outlives-value", &self.nodes[i].span, message);
        self.errors.push(CheckError { help: Some(format!("{help}, or give a copy, made with `.clone`")), ..e });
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
    fn check_unwound(&mut self, state: &State, there: &Borrows) {
        for user in self.drop_locals.clone() {
            if self.outside.contains(&user) || self.is_moved(user, state) {
                continue;
            }

            let is_shared = |b: &&usize| self.ended.get(b).is_some_and(|by| by.contains(&user));
            let shared: Borrows = there.iter().filter(is_shared).copied().collect();

            // The variables of a `fun` that runs are gone before any around it.
            let inner = self.graph.bodies.iter().filter(|b| b.is_closure).map(|b| &b.locals);
            let inner: Vec<_> = inner.filter(|locals| locals.contains(&user)).collect();

            for b in self.used_by_drop(user, state, shared) {
                let (place, _) = self.borrowed(b);
                let is_around = inner.iter().any(|locals| !locals.contains(&place.local));
                let is_later = !is_around && place.local > user && self.locals[place.local].has_end;

                if is_later && !place.is_behind_reference() && self.reported.insert((b, place.local)) {
                    self.outlives(self.nodes.len(), b, &Place { local: place.local, path: vec![] }, Some(user), state);
                }
            }
        }
    }

    /// A closure around this variable called one from outside with a borrow of it, and that one
    /// keeps what it gets.
    fn check_inside(&mut self, i: usize, local: usize, state: &State) {
        let around = self.graph.bodies.iter().map(|b| &b.locals).filter(|l| l.contains(&local)).min_by_key(|l| l.len());
        let Some(around) = around.cloned() else { return };
        let kept = self.closures.iter().filter(|(l, is_kept)| **is_kept && !around.contains(l));
        let is_of_it = |b: &usize| {
            let (place, _) = self.borrowed(*b);
            place.local == local && !place.is_behind_reference()
        };
        let borrow = kept.flat_map(|(l, _)| state.held(*l)).copied().find(is_of_it);

        if let Some(b) = borrow.filter(|&b| self.reported.insert((b, local))) {
            self.outlives(i, b, &Place { local, path: vec![] }, None, state);

            // A name in the closure around it wouldn't help.
            if let (None, Some(e)) = (&self.locals[local].name, self.errors.last_mut()) {
                e.help = Some(KEPT_BY_FUN.into());
            }
        }
    }

    /// Does a closure with a name still have this borrow, which it was called with?
    fn is_kept_by_fun(&self, borrow: usize, state: &State) -> bool {
        let is_kept = |l: &usize| self.closures.get(l) == Some(&true) && state.held(*l).contains(&borrow);
        state.holds.keys().any(is_kept)
    }
    /// Does a closure give a borrow of this, which is outside of it?
    fn is_lent_by_fun(&self, place: &Place, state: &State) -> bool {
        let lends = |l: &usize| {
            let Local { result_of, closure, .. } = &self.locals[*l];
            result_of.is_some() && closure.as_ref().is_some_and(|c| !c.gives_future)
        };
        let results = state.holds.iter().filter(|(l, _)| lends(l));
        results.flat_map(|(_, held)| held.iter()).any(|b| self.borrowed(*b).0.local == place.local)
    }
    /// `user` is what still uses the borrow in its `drop`.
    fn outlives(&mut self, i: usize, borrow: usize, place: &Place, user: Option<usize>, state: &State) {
        if let Some((name, span)) = self.graph.gets_no_borrow.as_ref().filter(|_| !self.is_closure && self.is_result(i))
        {
            let e = no_borrow_to_return(name, span);
            return self.errors.push(e);
        }

        let mut e = match self.text_part(borrow, place) {
            Some(part) if self.is_result(i) => self.part_returned(part, &part.span, place),
            Some(part) => self.part_too_long(part, i, place),
            None => self.too_short(borrow, place, &self.nodes[borrow].span, state),
        };

        if self.is_closure && self.is_result(i) && e.help.is_none() {
            let name = self.name(&Place { local: place.local, path: vec![] });
            e.message = format!("{name} is gone when the `fun` ends, so it can't be lent");
            let is_all = self.borrowed(borrow).0.path.is_empty();
            let result = self.nodes.iter().find(|n| matches!(n.act, Act::Return(_)));
            // `Path.parent p` and not `&p`: a call lends a part of it.
            let is_found = result.is_some_and(|r| r.span.start + 1 < self.nodes[borrow].span.start);
            e.help = Some(match is_all {
                true if is_found => "give a copy of what this finds: put `.clone` after it, or `|> .map .clone` if it \
                                     is an Option"
                    .into(),
                true => format!("give {name} itself, without the `&`"),
                false => format!("give a copy, made with `.clone`, or let the `fun` borrow {name} from outside"),
            });
        } else if e.help.is_none() && self.is_kept_by_fun(borrow, state) {
            e.help = Some(KEPT_BY_FUN.into());
        }

        if let (Some(user), Some(_)) = (user, &self.locals[place.local].name) {
            let (user, name) = (self.name(&Place { local: user, path: vec![] }), self.name(place));
            e.help =
                Some(format!("{user} was made before {name}, and its `drop` still uses {name}: make {name} first"));
            e.fix = None;
        }

        if let Some(help) = self.given_back_later(borrow) {
            (e.help, e.fix) = (Some(help), None);
        }

        if e.help.is_none() && self.is_result(i) {
            e = self.given_back(e, place);
        } else if e.help.is_none() {
            if let Some((help, note)) = self.lasting_longer(i, borrow, place, state) {
                e.help = Some(help);
                e.notes.extend(note);
            }
        }

        self.errors.push(e);
    }
    /// The function gives a borrow of what is gone when it ends.
    fn given_back(&self, e: CheckError, place: &Place) -> CheckError {
        let name = self.name(&Place { local: place.local, path: vec![] });
        let help = match self.graph.gives_future {
            true => "the function gives back work that still needs {name}: `await` it here, in an `async` function",
            false => {
                "the function gives back a borrow of it: give a copy, made with `.clone`, or take {name} as a \
                      `&` parameter"
            }
        };
        let local = &self.locals[place.local];
        let param = local.name.clone().filter(|_| local.is_param && !self.is_closure);
        let given_to =
            param.map(|p| GivenTo { function: String::new(), param: 0, reads: Some((self.graph.span.clone(), p)) });
        CheckError { help: Some(help.replace("{name}", &name)), given_to, ..e }
    }
    /// What still has this borrow when the variable is gone, and what can be done about that.
    fn lasting_longer(
        &self,
        end: usize,
        borrow: usize,
        place: &Place,
        state: &State,
    ) -> Option<(String, Option<(Span, String)>)> {
        let name = self.name(&Place { local: place.local, path: vec![] });

        let is_later = |l: &usize| self.used_after[end].contains(*l) || self.dropped_after[end].contains(*l);
        let is_other = |l: &usize| *l != place.local && self.locals[*l].name.is_some();
        let named: BTreeSet<usize> = self
            .holders_of(borrow, state)
            .filter(|l| is_other(l) && (is_later(l) || self.outside.contains(l)))
            .collect();
        let next = self.next_use(end, &named);
        let has_tasks = |l: usize| matches!(self.locals[l].ty.strip(), Ty::Tasks(_));
        let tasks = self.holders_of(borrow, state).find(|&l| is_other(&l) && has_tasks(l));
        let Some(holder) = tasks.or(next.map(|n| n.0)).or(named.first().copied()) else {
            let help =
                format!("this is used after {name} is gone: give a copy, made with `.clone`, or make {name} earlier");
            return Some((help, None));
        };
        let of = &self.locals[holder];
        let user = self.name(&Place { local: holder, path: vec![] });
        let note = next.map(|(_, step)| (self.nodes[step].span.clone(), format!("{user} is still used here")));
        let note = note.filter(|n| n.0 != self.nodes[borrow].span && !of.is_param);

        if has_tasks(holder) {
            let help = "a task can go on after this: make {name} before the `Task.scope`, or give the task a value \
                        of its own";
            return Some((help.replace("{name}", &name), None));
        }

        let own = match of.ty {
            Ty::Ref(_) | Ty::RefMut(_) if !of.is_param => {
                format!("let {user} have a value of its own instead of a borrow")
            }
            _ => format!("let {user} have values of its own instead of borrows"),
        };
        let local = &self.locals[place.local];
        let is_function = matches!(local.ty.strip(), Ty::Fn(..));
        let is_kept_apart = of.is_param || local.is_param || self.is_in_loop_without(end, place.local, holder);
        let help = match () {
            _ if is_function => {
                format!("{user} lasts longer than {name}, and still needs it: make {name} before {user}")
            }
            _ if is_kept_apart => format!("{user} lasts longer than {name}: {own}"),
            _ => format!("{user} lasts longer than {name}: make {name} before {user}, or {own}"),
        };
        Some((help, note))
    }
    /// Is this variable made anew in each round, and the other one not?
    fn is_in_loop_without(&self, end: usize, local: usize, other: usize) -> bool {
        let mut seen = HashSet::new();
        let mut work = vec![end];
        let mut is_again = false;

        while let Some(step) = work.pop() {
            for &next in self.nodes[step].next.iter().filter(|&&n| seen.insert(n)) {
                match self.nodes[next].act {
                    Act::Start(l) if l == other => return false,
                    Act::Start(l) if l == local => is_again = true,
                    _ => work.push(next),
                }
            }
        }

        is_again
    }
    fn given_back_later(&self, borrow: usize) -> Option<String> {
        let name = self.name(&Place { local: *self.had_by.get(&borrow)?, path: vec![] });
        Some(format!(
            "{name} is given back later, and to Rust all that {name} ever borrows has to last as long: \
             use a new name for the other borrow"
        ))
    }
    fn too_short(&self, borrow: usize, place: &Place, span: &Span, state: &State) -> CheckError {
        let message = format!("{} doesn't live long enough for this borrow", self.name(place));
        let mut e = CheckError::new("borrow-outlives-value", span, message);
        let local = &self.locals[place.local];

        if matches!(local.ty.strip(), Ty::Fn(..)) && !self.nodes[borrow].is_for_later {
            let function = if local.name.is_some() { self.name(place) } else { "this `fun`".into() };
            e.message = format!("a future that {function} gives borrows what the `fun` owns, so it can't last longer");
            let help = "leave out the `move` if the value lasts long enough outside, or write an `async` function \
                        that takes the value and awaits this in it";
            e.help = Some(help.into());
        } else if local.is_lent_briefly {
            e.message =
                format!("Rust lends {} only as long as the `fun` runs, so it can't give this back", self.name(place));
            e.help = Some("give a copy, made with `.clone`".into());
        } else if local.is_part && local.ty == Ty::Str {
            e.help = Some("keep the list and index it where the text is used, or make a copy with `.clone`".into());
        } else if local.is_part {
            e.help = Some("give the part a name first, as in `let part = &xs[1..]`, or copy it with `.clone`".into());
        } else if local.is_for_dyn {
            e.message = format!("a `dyn` of a Rust crate for a `{}` doesn't live long enough here", local.ty);
            let help = "give it a name first, in the block where it is used: `let name: &dyn Shape = dyn &…`";
            e.help = Some(help.into());
        } else if local.is_header {
            e.message = format!("a `dyn` of a borrowed `{}` doesn't live long enough here", local.ty);
            let help = "make it where the value itself is, as in `dyn &order.name` or `dyn &names[0]`, \
                        or give it a name first if that lasts long enough: `let name: &dyn Shape = dyn &…`";
            e.help = Some(help.into());
        } else if local.is_rust_copy {
            e.message =
                format!("Rust gets a copy of this `{}`, which doesn't live long enough for this borrow", local.ty);
            e.help = Some("use the result in the same statement, and keep only a `.clone` of what is in it".into());
        } else if local.is_out_of_rust {
            e.message = "this borrow of a part of a Rust value ends here, when the change goes back to Rust".into();
            e.help = Some(
                "change the part where it is, as in `state.sites[0].hits += 1`, or look at it with `if let` or `match`"
                    .into(),
            );
        } else if local.is_rust_lent {
            let (ty, what) = (local.ty.strip(), if local.ty == Ty::Str { "text" } else { "list" });
            e.help = Some(format!(
                "keep a `{ty}` instead of a `&{ty}`: Rust lent this {what} from a value that lasts longer, \
                 and Nozomi copies it"
            ));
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
        } else if self.nodes[borrow].is_capture && self.is_lent_by_fun(place, state) {
            // With `move` it would lend what it owns, which it can't either.
            e.help = Some("a `fun` can't lend this after it is gone: give a copy, made with `.clone`".into());
        } else if self.nodes[borrow].is_capture {
            let name = self.name(place);
            let to_move = self.nodes[borrow].to_move.as_ref();
            let is_later = |l: &usize| self.is_used_after(borrow, *l);
            // Another `fun` can have a borrow of it.
            let is_shared = |m: &&ToMove| {
                let is_other = |b: &usize| {
                    let is_same = self.nodes[*b].span == self.nodes[borrow].span;
                    !is_same && m.gone.contains(&self.borrowed(*b).0.local)
                };
                state.holds.values().flat_map(|held| held.iter()).any(is_other)
            };
            e.fix = to_move.filter(|m| !m.gone.iter().any(is_later) && !is_shared(m)).map(|m| m.fix.clone());

            let is_gone = to_move.is_some_and(|m| m.gone.contains(&place.local));

            if is_gone && is_later(&place.local) {
                e.help = Some(format!(
                    "write `move fun`, and as {name} is used later, let the `fun` use a copy of it that has a name of its own"
                ));
            } else if place.path.is_empty() || e.fix.is_some() {
                e.help = Some(format!("write `move fun`: then the `fun` takes {name} along"));
            }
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
        let holders = self.holders_of(borrow, state).filter(|l| self.used_after[i].contains(*l));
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

    /// The variable that a borrow counts for after this step, though it never had it.
    fn taker(&self, borrow: usize, i: usize) -> Option<String> {
        let takers = self.takers.get(&borrow)?;
        let mut later = self.used_after[i].iter().chain(self.dropped_after[i].iter());
        later.find(|l| takers.contains(l)).map(|local| self.name(&Place { local, path: vec![] }))
    }
    fn conflict(&mut self, i: usize, borrow: usize, place: &Place, how: Use, is_here: bool, state: &State) {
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

            if !self.nodes[i].is_capture || matches!(self.nodes[i].act, Act::Move(_)) {
                return self.changed_while_lent(i, borrow, lent.to);
            }
        }

        let message = match how {
            Use::Look => format!("{name} is still borrowed with `&mut`, so it can't be used here"),
            _ => format!("{name} is still borrowed, so it can't be changed or moved here"),
        };

        let user = self.user(i, borrow, how, state).filter(|_| is_here && borrow != i);
        let copy = self.nodes[borrow].copy.as_ref().filter(|_| is_here && borrow != i);
        let is_one = user.as_ref().is_some_and(|u| u.is_one);
        // To copy one item is less than to copy the list that it is in.
        let is_less = is_one && user.as_ref().is_some_and(|u| u.copy.is_some());
        let is_kept = user.as_ref().is_some_and(|u| u.is_kept);

        if let Some(fix) = copy.filter(|_| !is_less && !is_kept) {
            let written = fix.edits[0].new.trim_start_matches(" |> ");
            let mut notes = self.note(borrow, i, "its items are lent here");
            notes.extend(user.and_then(|u| u.note));
            self.errors.push(CheckError {
                notes,
                help: Some(match is_one {
                    true => format!("finish using it first, or copy it with `{written}`"),
                    false => format!("finish using the items first, or copy them with `{written}`"),
                }),
                fix: Some(fix.clone()),
                ..CheckError::new("borrow-conflict", &self.nodes[i].span, message)
            });
            return;
        }

        let mut notes = self.note(borrow, i, "it is borrowed here");

        if let Some(user) = user.filter(|_| self.given_back_later(borrow).is_none()) {
            notes.extend(user.note);
            let e = CheckError::new("borrow-conflict", &self.nodes[i].span, message);
            self.errors.push(CheckError { notes, help: Some(user.help), fix: user.copy.cloned(), ..e });
            return;
        }

        let e = CheckError {
            notes,
            help: Some(if let Some(help) = self.given_back_later(borrow) {
                help
            } else if borrow == i {
                "the last round of the loop still has it, so only one round can use it".into()
            } else if is_here && self.nodes[i].is_capture {
                "the `fun` also takes along what has this borrow: let it use only one of the two, or a copy".into()
            } else if is_here {
                "both are needed at once: work out one of them first, in a `let` of its own, or copy what you need with \
                 `.clone`"
                    .into()
            } else if let Some(user) = self.taker(borrow, i) {
                format!("{user} got its borrow from where this one is, so to Rust this one lasts as long: make {user} a copy with `.clone`")
            } else {
                "another branch keeps the borrow: make it only there, or copy what you need with `.clone`".to_string()
            }),
            ..CheckError::new("borrow-conflict", &self.nodes[i].span, message)
        };
        self.errors.push(e);
    }

    /// What still has a borrow after a step, and what can be done about that.
    fn user(&self, i: usize, borrow: usize, how: Use, state: &State) -> Option<User<'a>> {
        let is_used = |l: &usize| self.used_after[i].contains(*l);
        let is_dropped = |l: &usize| self.dropped_after[i].contains(*l) && !self.is_gone(*l, state);
        let holders: BTreeSet<usize> = self.holders_of(borrow, state).filter(|l| is_used(l) || is_dropped(l)).collect();
        let named: BTreeSet<usize> = holders.iter().copied().filter(|&l| self.locals[l].name.is_some()).collect();
        let (node, is_mutable) = (&self.nodes[borrow], self.borrowed(borrow).1);
        let is_new = |l: &usize| self.nodes[borrow..].iter().any(|n| matches!(n.act, Act::Start(s) if s == *l));
        let is_kept = !named.iter().all(is_new);
        // With another one that has it too, only a copy of what both got is enough.
        let is_first = |l: usize| named.len() < 2 || self.locals[l].first <= borrow;
        let has_copy = |l: usize| self.locals[l].copy.is_some() && is_first(l);
        let is_lent = |l: usize| node.can_copy && !is_mutable && !is_kept && has_copy(l);

        let has_tasks = |l: usize| matches!(self.locals[l].ty.strip(), Ty::Tasks(_));

        if self.holders_of(borrow, state).any(has_tasks) {
            let help = match is_mutable || !node.can_copy {
                true => "a task can still use it: do this after the `Task.scope`",
                false => "a task can still use it: do this after the `Task.scope`, or give the task a copy",
            };
            return Some(User { help: help.into(), copy: None, is_one: false, is_kept, note: None });
        }

        if let Some(&all) = holders.iter().find(|&&l| self.locals[l].is_loop) {
            let copy = self.locals[all].copy.as_ref().filter(|_| is_lent(all));
            let help = match copy {
                Some(_) => "do this after the loop, or go through a copy, made with `.clone`",
                None if how == Use::Look => "do this before the loop, or after it",
                None => "do this after the loop",
            };
            return Some(User { help: help.into(), copy, is_one: false, is_kept, note: None });
        }

        let next = self.next_use(i, &named);

        // No line uses it: it is the caller's, and there after the end of the function.
        if let Some((local, _)) = next.filter(|(_, step)| self.nodes[*step].span.is_empty()) {
            let name = self.name(&Place { local, path: vec![] });
            let help = format!(
                "{name} lasts longer than this function, and keeps the borrow: do this first, or let {name} have \
                 values of its own instead of borrows"
            );
            return Some(User { help, copy: None, is_one: false, is_kept, note: None });
        }

        let (local, note) = match next {
            Some((local, step)) => {
                let is_known = [i, borrow].iter().any(|&at| self.nodes[at].span == self.nodes[step].span);
                let name = self.name(&Place { local, path: vec![] });
                let note = (self.nodes[step].span.clone(), format!("{name} is still used here"));
                (local, Some(note).filter(|_| !is_known))
            }
            None => (*named.first()?, None),
        };
        let name = self.name(&Place { local, path: vec![] });
        let first = named.first().copied().filter(|&l| is_lent(l));
        let copy = first.and_then(|l| self.locals[l].copy.as_ref());

        let done = match note.is_none() && !is_used(&local) {
            true => {
                format!("{name} still uses it in its `drop`: do this before {name} is made, or `drop` {name} first")
            }
            false => format!("finish using {name} before this"),
        };
        let to_move = node.to_move.as_ref().filter(|m| m.gone.is_empty() && copy.is_none()).map(|m| &m.fix);
        let help = match copy {
            Some(_) => format!("{done}, or copy what it borrows with `.clone`"),
            None if to_move.is_some() => format!("{done}, or write `move fun`, which takes its own copy along"),
            None if is_mutable || !node.can_copy => done,
            None if node.is_capture => format!("{done}, or let the `fun` use a copy that has a name of its own"),
            None => format!("{done}, or copy what it needs with `.clone`"),
        };
        let is_one = named.first().is_some_and(|&l| matches!(self.locals[l].ty, Ty::Ref(_) | Ty::Option(_)));
        Some(User { help, copy: copy.or(to_move), is_one, is_kept, note })
    }

    /// `f &mut n (g &mut n)`, and `xs[grow &mut xs]`.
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

        // Its fields are only known in the library.
        if matches!(local.ty.strip(), Ty::Named(of, _) if of == "Mutex.Guard") {
            return format!("`{name}`");
        }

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

/// See `Flow::user`.
struct User<'a> {
    help: String,
    /// What gives it a copy instead.
    copy: Option<&'a Fix>,
    /// Has it no more than one of the items?
    is_one: bool,
    /// Has a variable from before the borrow got it too? A copy of the value here isn't
    /// enough then.
    is_kept: bool,
    note: Option<(Span, String)>,
}

/// See `Flow::is_plain`: a step of an expression without a `drop`, that has nothing to do with a
/// closure and that nothing borrows.
fn plain(graph: &Graph, nodes: &[Node], is_borrowed: &[bool]) -> Vec<bool> {
    let is_plain = |(l, local): (usize, &Local)| {
        let is_of_closure = local.given.is_some()
            || local.result_of.is_some()
            || local.closure.is_some()
            || local.is_brief
            || local.is_env
            || !local.leads_to.is_empty();
        let has_end = local.has_drop || local.has_end;
        local.holds && local.name.is_none() && !is_of_closure && !has_end && !is_borrowed[l]
    };
    let mut all: Vec<bool> = graph.locals.iter().enumerate().map(is_plain).collect();
    let captured = graph.bodies.iter().flat_map(|b| &b.captures).map(|c| c.place.local);
    captured.chain(graph.origins.iter().map(|o| o.0)).for_each(|l| all[l] = false);

    for local in &graph.locals {
        let given = local.given.iter().flat_map(|g| g.origins.iter().map(|o| o.0).chain(g.result));
        given.chain(local.leads_to.iter().map(|o| o.0)).for_each(|l| all[l] = false);
    }

    // `uses` doesn't name these.
    for node in nodes {
        let (Act::Hold { from, .. } | Act::Store { from, .. } | Act::Give { from, .. }) = &node.act else { continue };

        for f in from {
            if let From::Argument { function, .. } = f {
                all[*function] = false;
            }
        }
    }

    all
}

/// See `Flow::order`.
fn in_order(nodes: &[Node], blocks: &[Vec<usize>], block_of: &[usize]) -> Vec<usize> {
    let next = |b: usize| blocks[b].last().map_or(&[][..], |&tail| &nodes[tail].next);
    let mut order = Vec::new();
    let mut seen = vec![false; blocks.len()];
    let mut work = Vec::new();

    if let Some(&entry) = block_of.first() {
        seen[entry] = true;
        work.push((entry, next(entry).iter()));
    }

    // A block is done after all that can follow it. So the last one that is done is the first.
    while let Some((b, left)) = work.last_mut() {
        match left.next().map(|&to| block_of[to]) {
            Some(to) if !seen[to] => {
                seen[to] = true;
                work.push((to, next(to).iter()));
            }
            Some(_) => {}
            None => {
                order.push(*b);
                work.pop();
            }
        }
    }

    order.reverse();
    order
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
        self.holds.get(&local).map_or(NONE, |held| held)
    }
    fn has_borrow_of(&mut self, source: usize, holder: usize) {
        let holders = self.by_source.entry(source).or_default();

        if !holders.contains(&holder) {
            Rc::make_mut(holders).insert(holder);
        }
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

        if is_new {
            for (&src, holders) in &other.by_source {
                let own = self.by_source.entry(src).or_insert_with(|| holders.clone());

                if !Rc::ptr_eq(own, holders) && !holders.is_subset(own) {
                    Rc::make_mut(own).extend(&**holders);
                }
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
        match (a, b) {
            (Step::Item(Some((p, i))), Step::Item(Some((q, j)))) if p == q && i != j => return false,
            (Step::Item(_), _) | (_, Step::Item(_)) => return true,
            _ if a != b => return false,
            _ => {}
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

/// See `Flow::lend_to_itself`.
fn is_lent_to_itself(into: usize, from: &[From]) -> bool {
    matches!(from, [From::Same(value)] if *value == into)
}

fn uses(act: &Act) -> Vec<usize> {
    let of = |f: &From| match f {
        From::Same(l)
        | From::Items { of: l, .. }
        | From::Inside(l)
        | From::Behind(l)
        | From::Result(l)
        | From::Argument { value: l, .. } => *l,
    };

    match act {
        Act::Read(p) | Act::Move(p) | Act::Change(p) | Act::Borrow { place: p, .. } | Act::Load { place: p, .. } => {
            vec![p.local]
        }
        // A new value for a part needs the rest to be right.
        Act::Write(p) if !p.path.is_empty() => vec![p.local],
        // What it had before only counts if something uses it later.
        Act::Hold { to, from } => from.iter().map(of).filter(|from| from != to).collect(),
        Act::Store { into: to, from, .. } | Act::Give { to, from, .. } => from.iter().map(of).chain([*to]).collect(),
        Act::StoreAt { into, from } if into.is_behind_reference() => vec![*from, into.local],
        Act::StoreAt { from, .. }
        | Act::Use(from)
        | Act::Together(from)
        | Act::ForRust { function: from, .. }
        | Act::Stored { function: from, .. }
        | Act::Uses(from)
        | Act::Return(from) => {
            vec![*from]
        }
        Act::Write(_) | Act::Start(_) | Act::End(_) | Act::Wait(_) | Act::Leave(_) | Act::Nothing => vec![],
    }
}

// For each thread, because other tests run at the same time.
#[cfg(test)]
thread_local! {
    static STATES_WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static FORGET_WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::{FORGET_WORK, STATES_WORK};

    fn many_live_borrows_program(n: usize) -> String {
        let mut s = String::from("let main () =\n");

        for i in 0..n {
            s.push_str(&format!("  let s{i} = \"item{i}\"\n"));
        }

        for i in 0..n {
            s.push_str(&format!("  let r{i} = &s{i}\n"));
        }

        s.push_str("  let mut total: usize = 0\n");

        for i in 0..n {
            s.push_str(&format!("  total += r{i}.len\n"));
        }

        s.push_str("  print total\n");
        s
    }

    fn work_for(n: usize) -> (usize, usize) {
        let source = many_live_borrows_program(n);
        STATES_WORK.set(0);
        FORGET_WORK.set(0);
        crate::build::to_rust("main.nz", &source).unwrap_or_else(|_| panic!("many live borrows should check"));
        (STATES_WORK.get(), FORGET_WORK.get())
    }

    /// The code after an `if` is looked at once, and not again for each way that leads there. What
    /// the closures before it had is still known then, so twice as many are four times the work.
    #[test]
    fn the_code_after_a_branch_is_looked_at_once() {
        let work_for = |n: usize| {
            let branch = "  if true then
    let mut pool = Pool.new
    _ = pool.add \"a\"
    let kept: Vector<&String> = pool.iter.collect
    print \"#{kept:?}\"
    _ = pool.add \"b\"
";
            STATES_WORK.set(0);
            let source = format!("use Nozomi.Pool\n\nlet main () =\n{}", branch.repeat(n));
            crate::build::to_rust("main.nz", &source).unwrap_or_else(|_| panic!("many branches should check"));
            STATES_WORK.get()
        };
        let (small, large) = (work_for(40), work_for(80));
        assert!(small > 0, "the work isn't counted on this thread");
        assert!(large <= small * 9 / 2, "N=40 took {small}, N=80 took {large}");
    }

    /// What the steps of an expression had is forgotten when nothing uses it any more.
    #[test]
    fn many_temporaries_scale_linearly() {
        let work_for = |n: usize| {
            let branch = "  if true then
    let mut rows = [[\"a\"], [\"b\"]]
    let lent = rows.flat_map fun row -> row
    print \"#{lent:?}\"
    rows.clear
";
            STATES_WORK.set(0);
            let source = format!("let main () =\n{}", branch.repeat(n));
            crate::build::to_rust("main.nz", &source).unwrap_or_else(|_| panic!("many temporaries should check"));
            STATES_WORK.get()
        };
        let (small, large) = (work_for(40), work_for(80));
        assert!(small > 0, "the work isn't counted on this thread");
        assert!(large <= small * 5 / 2, "N=40 took {small}, N=80 took {large}");
    }

    #[test]
    fn many_live_borrows_scale_linearly() {
        let (s1, f1) = work_for(40);
        let (s2, f2) = work_for(80);
        let small = s1 + f1;
        let large = s2 + f2;
        assert!(small > 0, "the work isn't counted on this thread");
        assert!(
            large <= small * 3,
            "ownership flow grew faster than linear: N=40 took states={s1} forget={f1}, N=80 took states={s2} forget={f2}"
        );
    }
}
