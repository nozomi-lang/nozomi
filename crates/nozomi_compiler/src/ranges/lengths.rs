//! Finds the indices that are inside their Vector, which need no check.
//!
//! What is known at one place of a function is a list of facts, `i + room <= xs.len`.
//! `xs[i]` needs no check if there is one with a `room` of at least 1:
//!
//! ```text
//! let last = xs.len - 1  // last + 1 <= xs.len
//! for i in 0..last       // i + 2 <= xs.len
//!   xs[i + 1]            // inside
//! xs.pop                 // nothing is known about `xs.len` any more
//! ```
//!
//! A fact is about the values that a name and a length have right now. It ends
//! when the name gets another value, unless that is known to be small enough
//! too, and when something may change how many items the Vector has:
//!
//! - It, or a value that it is a part of, is assigned, moved or borrowed with
//!   `&mut`. That borrow may live on, but `xs.len` ends it, and each fact comes
//!   from reading `xs.len` or from making `xs`.
//! - A closure does one of these. The fact ends where the closure is made,
//!   because the calls can come at any time after that.
//! - A loop does one of these in its body: then nothing is known at the start
//!   of a round.
//!
//! `xs[i] = x` changes an item, and not how many there are. After `xs.push x` there is one more,
//! so what fitted still does.
//!
//! After `let part = &xs[a..a + n]`, `n <= part.len`.
//!
//! Two more kinds of facts look the same:
//!
//! - `0 + room <= xs.len`, after a test like `xs.len > 0`. Then `xs[0]` needs no check.
//! - `b + room <= a` for two numbers, after a test like `a >= b`. Then `a - b` needs none. It
//!   also ends when `a` gets another value, even a smaller one.

use super::*;
use crate::constants::LENT;
use std::rc::Rc;

/// More facts than this are too slow to go through, and the oldest ones go.
const MOST: usize = 64;

/// The name in a fact about how long a list is at least.
const ZERO: &str = "";

/// What stands for the number `name` on the right side of a fact, where a list has its length.
fn number(name: &str) -> Rc<str> {
    format!("{name}{NUMBER}").into()
}
const NUMBER: char = '#';

/// `name + room <= list.len`
#[derive(Clone, Debug)]
struct Fact {
    /// Or `ZERO`.
    name: Rc<str>,
    /// `name` is a list too, and this is about its length.
    is_length: bool,
    /// Or a `number`.
    list: Rc<str>,
    room: i128,
}

impl Fact {
    fn is_of_numbers(&self) -> bool {
        self.list.ends_with(NUMBER)
    }

    /// Does it say something about one of these numbers?
    fn has(&self, is_one: impl Fn(&str) -> bool) -> bool {
        !self.is_length && is_one(&self.name) || self.list.strip_suffix(NUMBER).is_some_and(is_one)
    }
}

/// The lists that a number fits in, and the room that it leaves.
pub(super) type Rooms = Vec<(Rc<str>, i128)>;

#[derive(Clone, Default)]
pub(super) struct Facts {
    all: Vec<Fact>,
    /// What a test said about something like `x + 1`, which has the numbers of variables.
    results: Vec<(Expr, Range)>,
    /// The numbers that fields have now: `self.count`
    fields: Vec<(String, Range)>,
}

impl Facts {
    fn of(&self, name: &str, is_length: bool) -> Rooms {
        let facts = self.all.iter().filter(|f| f.is_length == is_length && *f.name == *name);
        facts.map(|f| (f.list.clone(), f.room)).collect()
    }

    fn add(&mut self, name: &str, is_length: bool, (list, room): (Rc<str>, i128)) {
        if is_length && is_related(name, &list) || !is_length && list.strip_suffix(NUMBER) == Some(name) {
            return;
        }

        let known = self.all.iter_mut().find(|f| f.is_length == is_length && *f.name == *name && f.list == list);

        if let Some(f) = known {
            f.room = f.room.max(room);
            return;
        }

        let fact = Fact { name: name.into(), is_length, list, room };

        // An index gains more than a `-`.
        if self.all.len() == MOST {
            match self.all.iter().position(Fact::is_of_numbers) {
                Some(i) => drop(self.all.remove(i)),
                None if fact.is_of_numbers() => return,
                None => drop(self.all.remove(0)),
            }
        }

        self.all.push(fact);
    }

    /// How many items a list has at least.
    pub(super) fn least(&self, list: &str) -> i128 {
        self.of(ZERO, false).iter().filter(|r| *r.0 == *list).map(|r| r.1).max().unwrap_or(0)
    }

    /// `e` is in this range, a result of variables.
    pub(super) fn limit(&mut self, e: &Expr, to: Range) {
        if let Some(known) = self.results.iter_mut().find(|r| is_same(&r.0, e)) {
            known.1 = (known.1 .0.max(to.0), known.1 .1.min(to.1));
            return;
        }

        if self.results.len() == MOST {
            self.results.remove(0);
        }

        self.results.push((e.clone(), to));
    }
    /// What such a test says about `e`, together with `found`.
    pub(super) fn both(&self, e: &Expr, found: Option<Range>) -> Option<Range> {
        let known = self.results.iter().find(|r| is_same(&r.0, e)).map(|r| r.1);
        let (Some(known), Some(any)) = (known, range_of(&e.ty)) else { return found };
        let found = found.unwrap_or(any);
        Some((found.0.max(known.0), found.1.min(known.1))).filter(|r| r.0 <= r.1).or(Some(found))
    }

    pub(super) fn fields(&self) -> usize {
        self.fields.len()
    }
    pub(super) fn number_at(&self, field: &str) -> Option<Range> {
        self.fields.iter().find(|f| f.0 == field).map(|f| f.1)
    }
    pub(super) fn set_number_at(&mut self, field: String, now: Range) {
        self.fields.retain(|f| f.0 != field);

        if self.fields.len() == MOST {
            self.fields.remove(0);
        }

        self.fields.push((field, now));
    }

    /// What holds in both.
    pub(super) fn join(&mut self, other: &Facts) {
        self.results.retain_mut(|(e, r)| {
            let Some((_, o)) = other.results.iter().find(|o| is_same(&o.0, e)) else { return false };
            *r = (r.0.min(o.0), r.1.max(o.1));
            true
        });
        self.fields.retain_mut(|(field, r)| {
            let Some(o) = other.number_at(field) else { return false };
            *r = (r.0.min(o.0), r.1.max(o.1));
            true
        });

        self.all.retain_mut(|f| {
            let same = |o: &&Fact| o.is_length == f.is_length && o.name == f.name && o.list == f.list;
            let Some(o) = other.all.iter().find(same) else { return false };
            f.room = f.room.min(o.room);
            true
        });
    }

    /// These names get other values.
    pub(super) fn forget(&mut self, names: &HashSet<String>) {
        self.all.retain(|f| !f.has(|name| names.contains(name)));
        self.results.retain(|r| !has_name(&r.0, &|name| names.contains(name)));
    }
    pub(super) fn forget_name(&mut self, name: &str) {
        self.all.retain(|f| !f.has(|n| n == name));
        self.results.retain(|r| !has_name(&r.0, &|n| n == name));
    }

    /// The same at the start of a round. A name that something is only taken from still fits
    /// where it did, but what fitted in it may not.
    pub(super) fn forget_in_loop(&mut self, assigned: &HashSet<String>, raised: &HashSet<String>) {
        self.forget(raised);
        self.results.retain(|r| !has_name(&r.0, &|name| assigned.contains(name)));
        self.all.retain(|f| !is_number_in(&f.list, assigned));
    }

    /// These lists may get another length.
    pub(super) fn end(&mut self, lists: &HashSet<String>) {
        lists.iter().for_each(|list| self.end_list(list));
    }
    /// `list` has so many more items now.
    pub(super) fn grow(&mut self, list: &str, by: i128) {
        self.fields.retain(|f| !is_related(&f.0, list));
        self.all.retain(|f| !(f.is_length && is_related(&f.name, list)));

        for fact in self.all.iter_mut().filter(|f| *f.list == *list) {
            fact.room = fact.room.saturating_add(by).min(LONGEST);
        }
    }
    pub(super) fn end_list(&mut self, list: &str) {
        self.fields.retain(|f| !is_related(&f.0, list));
        self.all.retain(|f| !is_related(&f.list, list) && !(f.is_length && is_related(&f.name, list)));
    }
}

/// Is there a variable in it for which `is_one` is true?
fn has_name(e: &Expr, is_one: &dyn Fn(&str) -> bool) -> bool {
    let mut found = matches!(&e.kind, Kind::Local(name) if is_one(name));
    e.parts_ref(&mut |x| found = found || has_name(x, is_one));
    found
}

/// Is one of these places inside the other, as `world.rows` is in `world`?
pub(super) fn is_related(a: &str, b: &str) -> bool {
    let (long, short) = if a.len() > b.len() { (a, b) } else { (b, a) };
    long.strip_prefix(short).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Is this the right side of a fact about one of these numbers?
pub(super) fn is_number_in(list: &str, names: &HashSet<String>) -> bool {
    list.strip_suffix(NUMBER).is_some_and(|name| names.contains(name))
}

/// A variable or a field of one, as `world.rows`. A borrow stands for what it
/// borrows, which nothing else can change while it is used.
pub(super) fn path(place: &Expr) -> Option<String> {
    match &place.kind {
        Kind::Local(name) => Some(name.clone()),
        Kind::Field(of, name) => Some(format!("{}.{name}", path(of)?)),
        Kind::Copy(x) | Kind::Ref(x) => path(x),
        Kind::Deref(x) if matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)) => path(x),
        // `text.bytes`
        Kind::Call(name, xs) if name == "string_bytes" => Some(format!("{}.utf8", path(&xs[0])?)),
        _ => None,
    }
}

/// The place whose lists may get another length when `place` changes. An item
/// of a Vector isn't one: the Vector still has as many.
pub(super) fn changed(place: &Expr) -> Option<String> {
    path(place).filter(|_| !matches!((&place.kind, &place.ty), (Kind::Local(_), Ty::Int(_))))
}

/// The place whose list this pushes to, and its name.
pub(super) fn pushed(e: &Expr) -> Option<(&Expr, String)> {
    let Kind::Call(name, xs) = &e.kind else { return None };
    let [Expr { kind: Kind::RefMut(place), .. }, _] = &xs[..] else { return None };
    let list = path(place).filter(|_| name == "vector_push" && matches!(place.ty, Ty::Vector(_)))?;
    Some((place, list))
}

/// The lists that each whole round of a loop pushes to, and how often, if no round ends early.
pub(super) fn pushes_of_each_round(body: &Expr) -> Vec<(String, i128)> {
    fn ends_early(e: &Expr) -> bool {
        let mut found = matches!(e.kind, Kind::Break | Kind::Continue | Kind::Return(_));
        e.parts_ref(&mut |x| found = found || ends_early(x));
        found
    }

    let mut lists: Vec<(String, i128)> = Vec::new();
    let Kind::Block(stmts, last) = &body.kind else {
        return pushed(body).map(|(_, list)| (list, 1)).into_iter().collect();
    };
    let each = stmts.iter().filter_map(|s| if let Stmt::Expr(e) = s { Some(e) } else { None });

    for (_, list) in each.chain(last.as_deref()).filter_map(pushed) {
        match lists.iter_mut().find(|known| known.0 == list) {
            Some(known) => known.1 += 1,
            None => lists.push((list, 1)),
        }
    }

    if lists.is_empty() || ends_early(body) {
        return vec![];
    }

    lists
}

/// The Vector whose length this is. A String has as many bytes as its own one.
pub(super) fn measured(e: &Expr) -> Option<String> {
    asked(e, "len")
}

/// The Vector that this calls `len` or `is_empty` of.
fn asked(e: &Expr, method: &str) -> Option<String> {
    let Kind::Call(name, xs) = &e.kind else { return None };

    match name.strip_suffix(method)? {
        "vector_" if matches!(xs[0].ty.strip(), Ty::Vector(_)) => path(&xs[0]),
        "string_" => Some(format!("{}.utf8", path(&xs[0])?)),
        _ => None,
    }
}

/// How many items a list has that is written right here, or is a constant one.
pub(super) fn written(list: &Expr) -> Option<i128> {
    match &list.kind {
        Kind::Vector(items) => Some(items.len() as i128),
        Kind::Std(LENT, xs) => written(&xs[0]),
        Kind::Copy(x) | Kind::Ref(x) | Kind::Deref(x) => written(x),
        _ => None,
    }
}

/// `subject < 10`
fn compared(subject: &Expr, op: BinOp, n: &nozomi_syntax::whole::Whole) -> Expr {
    let (ty, span) = (Ty::clone(subject.ty.strip()), subject.span.clone());
    let number = Expr { kind: Kind::Int(*n), ty, span: span.clone() };
    Expr { kind: Kind::Compare(op, Box::new(subject.clone()), Box::new(number)), ty: Ty::Bool, span }
}

/// Is it made of names, numbers and lengths only? Then nothing in it changes
/// what another part of it reads.
pub(super) fn is_plain(e: &Expr) -> bool {
    match &e.kind {
        Kind::Int(_) | Kind::Local(_) => true,
        Kind::Field(x, _) | Kind::Deref(x) | Kind::Copy(x) | Kind::Ref(x) => is_plain(x),
        Kind::Arith(_, a, b, _) => is_plain(a) && is_plain(b),
        Kind::Std("int.from" | "int.min" | "int.max", xs) => xs.iter().all(is_plain),
        Kind::Call(..) => measured(e).is_some(),
        _ => false,
    }
}

/// Does it change nothing that it may read too?
pub(super) fn is_still(e: &Expr) -> bool {
    let changes = |s: &Stmt| matches!(s, Stmt::Assign(..) | Stmt::Update(..));

    let mut is_still = match &e.kind {
        // Nothing is known about a number that is lent like this.
        Kind::RefMut(place) => changed(place).is_none() && path(place).is_some(),
        Kind::Move(x) => !matches!(x.ty, Ty::RefMut(_)),
        Kind::Block(stmts, _) => !stmts.iter().any(changes),
        _ => true,
    };

    e.parts_ref(&mut |x| is_still = is_still && self::is_still(x));
    is_still
}

/// How many numbers `a..b` has: `n` in `a..a + n`, and `b` in `0..b`.
fn count_between<'e>(a: &Expr, b: &'e Expr) -> Option<&'e Expr> {
    match (&a.kind, &b.kind) {
        _ if !is_plain(b) => None,
        (Kind::Int(n), _) if n.to_string() == "0" => Some(b),
        (_, Kind::Arith(BinOp::Add, start, n, _)) if is_same(a, start) => Some(n),
        _ => None,
    }
}

/// Do these two give the same number, one right after the other?
fn is_same(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (Kind::Copy(a) | Kind::Ref(a) | Kind::Deref(a), _) => is_same(a, b),
        (_, Kind::Copy(b) | Kind::Ref(b) | Kind::Deref(b)) => is_same(a, b),
        (Kind::Int(a), Kind::Int(b)) => a == b,
        (Kind::Local(a), Kind::Local(b)) => a == b,
        (Kind::Field(a, x), Kind::Field(b, y)) => x == y && is_same(a, b),
        (Kind::Arith(x, a, b, _), Kind::Arith(y, c, d, _)) => x == y && is_same(a, c) && is_same(b, d),
        (Kind::Call(..), Kind::Call(..)) => measured(a).is_some() && measured(a) == measured(b),
        _ => false,
    }
}

/// The same lists with this much more room.
pub(super) fn shifted(rooms: Rooms, by: i128) -> Rooms {
    rooms.into_iter().filter_map(|(list, room)| Some((list, room.checked_add(by)?))).collect()
}

/// The room of `a op b` in the lists that `a` and `b` fit in. The whole numbers
/// `op` gives are the real ones: it stops the program if they don't fit.
pub(super) fn rooms_after(op: BinOp, a: (Rooms, Range), b: (Rooms, Range)) -> Rooms {
    use BinOp::*;
    let ((mut rooms, a), (others, b)) = (a, b);

    match op {
        Add => {
            let mut all = shifted(rooms, -b.1);
            all.extend(shifted(others, -a.1));
            all
        }
        Sub => shifted(rooms, b.0),
        // At most `a`.
        Div if a.0 >= 0 && b.0 >= 0 => rooms,
        Shr if a.0 >= 0 => rooms,
        // At most `a`, and less than `b`.
        Rem if a.0 >= 0 && b.0 >= 0 => {
            rooms.extend(shifted(others, 1));
            rooms
        }
        // At most both.
        And if a.0 >= 0 && b.0 >= 0 => {
            rooms.extend(others);
            rooms
        }
        _ => Vec::new(),
    }
}

impl Prover<'_> {
    /// The lists that the number `e` fits in, for an `e` that was worked out just now.
    pub(super) fn rooms(&self, e: &Expr, st: &State) -> Rooms {
        match &e.kind {
            Kind::Local(name) if matches!(e.ty, Ty::Int(_)) => {
                let mut rooms = st.facts.of(name, false);

                if !self.names.shared.contains(name) {
                    rooms.push((number(name), 0));
                }

                rooms
            }
            Kind::Copy(x) | Kind::Ref(x) | Kind::Deref(x) => self.rooms(x, st),
            Kind::Std("int.from", xs) => self.rooms(&xs[0], st),
            Kind::Std("int.min", xs) if xs.iter().all(is_plain) => xs.iter().flat_map(|x| self.rooms(x, st)).collect(),
            Kind::Arith(op, a, b, _) if is_plain(a) && is_plain(b) => {
                let (Some(ra), Some(rb)) = (self.known(a, st), self.known(b, st)) else { return Vec::new() };
                rooms_after(*op, (self.rooms(a, st), ra), (self.rooms(b, st), rb))
            }
            Kind::Call(..) => {
                let Some(list) = measured(e) else { return Vec::new() };
                let mut rooms = st.facts.of(&list, true);

                if !self.names.has_address(&list) {
                    rooms.push((list.into(), 0));
                }

                rooms
            }
            _ => Vec::new(),
        }
    }

    /// `name` has a new value, which fits in these lists.
    pub(super) fn set_rooms(&self, name: &str, rooms: Rooms, st: &mut State) {
        st.facts.forget_name(name);

        if !self.names.shared.contains(name) {
            rooms.into_iter().for_each(|room| st.facts.add(name, false, room));
        }
    }

    /// The number `e` fits in these lists, so what it is made of does too.
    pub(super) fn fit(&self, e: &Expr, rooms: Rooms, st: &mut State) {
        if rooms.is_empty() {
            return;
        }

        if let Some((least, _)) = self.known(e, st) {
            self.learn_least(least, &rooms, st);
        }

        match &e.kind {
            Kind::Copy(x) | Kind::Ref(x) => self.fit(x, rooms, st),
            Kind::Std("int.from", xs) => self.fit(&xs[0], rooms, st),
            Kind::Local(name) if matches!(e.ty, Ty::Int(_)) && !self.names.shared.contains(name) => {
                rooms.into_iter().for_each(|room| st.facts.add(name, false, room));
            }
            Kind::Arith(op @ (BinOp::Add | BinOp::Sub), a, b, _) if is_plain(a) && is_plain(b) => {
                let (Some(ra), Some(rb)) = (self.known(a, st), self.known(b, st)) else { return };

                if *op == BinOp::Add {
                    self.fit(a, shifted(rooms.clone(), rb.0), st);
                    self.fit(b, shifted(rooms, ra.0), st);
                } else {
                    self.fit(a, shifted(rooms, -rb.1), st);
                }
            }
            Kind::Call(..) => {
                let Some(list) = measured(e).filter(|list| !self.names.has_address(list)) else { return };
                rooms.into_iter().for_each(|room| st.facts.add(&list, true, room));
            }
            _ => {}
        }
    }

    /// A number of at least `least` fits in these lists and numbers, so they aren't smaller.
    pub(super) fn learn_least(&self, least: i128, rooms: &Rooms, st: &mut State) {
        for (list, room) in rooms {
            let Some(count) = least.checked_add(*room).filter(|count| *count > 0) else { continue };

            match list.strip_suffix(NUMBER) {
                Some(name) => {
                    let (from, to) = st.ranges.get(name).copied().unwrap_or((count, i128::MAX));
                    st.set(name, Some((from.max(count), to)).filter(|r| r.0 <= r.1));
                }
                None => st.facts.add(ZERO, false, (list.clone(), count)),
            }
        }
    }

    /// `list` has at least `count` items.
    pub(super) fn learn_count(&self, list: Option<String>, count: i128, st: &mut State) {
        if let Some(list) = list.filter(|list| !self.names.has_address(list)) {
            self.learn_least(0, &vec![(list.into(), count)], st);
        }
    }

    /// `test` is false here. If it is `xs.is_empty`, there is an item.
    pub(super) fn learn_not_empty(&self, test: &Expr, st: &mut State) {
        self.learn_count(asked(test, "is_empty"), 1, st);
    }

    /// `subject` matches `pat`, or it doesn't.
    pub(super) fn learn_pattern(&self, subject: &Expr, pat: &Pat, is_match: bool, st: &mut State) {
        match pat {
            Pat::Int(n) if is_plain(subject) => {
                self.learn_from(&compared(subject, BinOp::Eq, n), is_match, st);
            }
            Pat::Range(start, end, inclusive) if is_plain(subject) && is_match => {
                let last = if *inclusive { BinOp::Le } else { BinOp::Lt };

                for (op, end) in [(BinOp::Ge, start), (last, end)] {
                    let Pat::Int(n) = &**end else { return };
                    self.learn_from(&compared(subject, op, n), true, st);
                }
            }
            Pat::Slice { before, after, .. } if is_match => {
                self.learn_count(path(subject), (before.len() + after.len()) as i128, st);
            }
            Pat::Slice { before, open: false, after, .. } => {
                let Some(list) = path(subject) else { return };
                let count = (before.len() + after.len()) as i128;
                let is_any = before.iter().chain(after).all(|p| matches!(p, Pat::Wild | Pat::Bind(..)));

                // It has another length, and isn't shorter.
                if is_any && st.facts.least(&list) == count {
                    self.learn_count(Some(list), count + 1, st);
                }
            }
            Pat::Deref(_, pat) => self.learn_pattern(subject, pat, is_match, st),
            _ => {}
        }
    }

    /// `a + more <= b`
    pub(super) fn learn_rooms(&self, a: &Expr, b: &Expr, more: i128, st: &mut State) {
        let rooms = shifted(self.rooms(b, st), more);
        self.fit(a, rooms, st);
    }

    /// `let name = value`: a Vector that is made with `count` items has them, and so has a part.
    pub(super) fn learn_length(&self, name: &str, value: &Expr, st: &mut State) {
        match &value.kind {
            Kind::Vector(items) => self.learn_count(Some(name.into()), items.len() as i128, st),
            Kind::Call(f, xs) if f == "vector_filled" && !self.names.has_address(name) => {
                self.fit(&xs[0], vec![(name.into(), 0)], st);
            }
            Kind::Copy(x) | Kind::Ref(x) => self.learn_length(name, x, st),
            // `xs[a..a + n]` has stopped the program if there aren't as many.
            Kind::Std("vector.part" | "vector.cut", xs) if !self.names.has_address(name) => {
                let places = if let Kind::Std("index.inside", xs) = &xs[1].kind { &xs[0] } else { &xs[1] };
                let Kind::Range(a, b, inclusive) = &places.kind else { return };

                if let Some(count) = count_between(a, b) {
                    self.fit(count, vec![(name.into(), i128::from(*inclusive))], st);
                }
            }
            _ => {}
        }
    }

    /// Is `index` inside? `found` is what `value` says about it.
    pub(super) fn fits_in(&self, list: &Expr, index: &Expr, found: Option<Range>, st: &State) -> bool {
        if !matches!(list.ty, Ty::Vector(_)) {
            return false;
        }

        let least = self.least(list, st);
        let found = found.or_else(|| self.known(index, st).filter(|_| is_plain(index)));

        found.is_some_and(|i| i.1 < least)
            || path(list).is_some_and(|list| self.rooms(index, st).iter().any(|r| *r.0 == *list && r.1 >= 1))
    }

    /// What `a - b` is at least, if something shows that `a` isn't smaller. Both were worked out
    /// just now.
    pub(super) fn difference(&self, a: &Expr, b: &Expr, st: &State) -> Option<i128> {
        let (place, more) = self.base(a, st).filter(|_| is_plain(a) && is_plain(b))?;
        let rooms = self.rooms(b, st).into_iter().filter(|r| r.0 == place);
        rooms.filter_map(|r| r.1.checked_add(more)).max().filter(|least| *least >= 0)
    }

    /// A number or a length, and `more`: `e` is at least `more` larger than it.
    fn base(&self, e: &Expr, st: &State) -> Option<(Rc<str>, i128)> {
        match &e.kind {
            Kind::Local(name) if matches!(e.ty, Ty::Int(_)) => Some((number(name), 0)),
            Kind::Copy(x) | Kind::Ref(x) | Kind::Deref(x) => self.base(x, st),
            Kind::Std("int.from", xs) => self.base(&xs[0], st),
            Kind::Arith(BinOp::Add, a, b, _) => {
                let (place, more) = self.base(a, st)?;
                Some((place, more.checked_add(self.known(b, st)?.0)?))
            }
            Kind::Arith(BinOp::Sub, a, b, _) => {
                let (place, more) = self.base(a, st)?;
                Some((place, more.checked_sub(self.known(b, st)?.1)?))
            }
            Kind::Call(..) => Some((measured(e)?.into(), 0)),
            _ => None,
        }
    }

    /// Leaves out the check of `list[index]`.
    pub(super) fn settle_index(&self, list: &Expr, index: &mut Expr, found: Option<Range>, st: &State) {
        if self.fits_in(list, index, found, st) {
            unchecked(index);
        }
    }

    /// The same for `list[a..b]`, if both ends are inside and in order.
    pub(super) fn settle_part(&self, list_and_places: &mut [Expr], st: &State) {
        let [list, places] = list_and_places else { return };
        let Kind::Range(a, b, inclusive) = &places.kind else { return };

        if !is_still(places) {
            return;
        }

        let (Some(from), Some(to)) = (self.known(a, st), self.known(b, st)) else { return };
        let is_in_order = from.1 <= to.0 || self.difference(b, a, st).is_some();

        if matches!(list.ty.strip(), Ty::Vector(_))
            && is_in_order
            && to.1 + i128::from(*inclusive) <= self.least(list, st)
        {
            unchecked(places);
        }
    }
}

fn unchecked(index: &mut Expr) {
    let bare = Expr { kind: Kind::Unit, ty: index.ty.clone(), span: index.span.clone() };
    let inner = std::mem::replace(index, bare);
    index.kind = Kind::Std("index.inside", vec![inner]);
}

/// An index as the program has it, with its check.
pub(super) fn checked_index(index: &mut Expr) {
    if let Kind::Std("index.inside", xs) = &mut index.kind {
        *index = xs.pop().expect("the index");
    }
}
