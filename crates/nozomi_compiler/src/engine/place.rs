//! Where a value is: a variable, what a borrow leads to, or a part of one of those. Reading,
//! changing and lending a place all go the same way to it.

use super::ends::{Node, Owner};
use super::run::{Machine, Out};
use super::steps::{At, Step};
use super::value::{another_type, Far, Lent, Start, Value};
use std::rc::Rc;

pub enum Place {
    Local(u32),
    /// What the borrow in this variable leads to.
    Behind(u32),
    /// A constant.
    Fixed(u32),
    Far(Box<Way>),
}

pub struct Way {
    pub from: From,
    /// At most `LONGEST`.
    pub turns: Box<[Turn]>,
}

pub enum From {
    Local(u32),
    Behind(u32),
    Fixed(u32),
    /// What this borrow leads to.
    Borrow(Step),
    /// A value without a name, which gets this slot.
    Value(Step, u32),
}

pub enum Turn {
    /// A field of a struct, a tuple or a variant.
    Field(u32),
    Item(Item),
    /// So many items before the end, as in the pattern `[.., last]`.
    FromEnd(u32),
}

pub struct Item {
    pub index: Step,
    pub at: At,
    /// Whoever works out this index can see whether the one before it was wrong.
    pub is_checked_before: bool,
}

pub const LONGEST: usize = 6;
type Numbers = ([u32; LONGEST], usize);

/// The place has no such item: which turn was wrong, and how many items there are.
struct Missing {
    turn: usize,
    length: usize,
}

impl Place {
    #[inline(always)]
    pub fn read<R>(&self, m: &mut Machine, f: impl FnOnce(&Value) -> R) -> Result<R, Out> {
        match self {
            Place::Local(n) => Ok(f(m.local(*n))),
            _ => self.read_far(m, f),
        }
    }

    fn read_far<R>(&self, m: &mut Machine, f: impl FnOnce(&Value) -> R) -> Result<R, Out> {
        match self {
            Place::Local(n) => Ok(f(m.local(*n))),
            Place::Fixed(n) => Ok(f(&m.stack[*n as usize])),
            Place::Behind(n) => Ok(m.behind(m.local(*n), f)),
            Place::Far(way) => way.read(m, f),
        }
    }

    #[inline(always)]
    pub fn change<R>(&self, m: &mut Machine, f: impl FnOnce(&mut Value) -> R) -> Result<R, Out> {
        match self {
            Place::Local(n) => Ok(f(m.local_mut(*n))),
            _ => self.change_far(m, f),
        }
    }

    fn change_far<R>(&self, m: &mut Machine, f: impl FnOnce(&mut Value) -> R) -> Result<R, Out> {
        match self {
            Place::Local(n) => Ok(f(m.local_mut(*n))),
            Place::Behind(n) => {
                let borrow = m.local(*n).copy();
                Ok(m.change_behind(&borrow, f))
            }
            Place::Fixed(_) => another_type(),
            Place::Far(way) => way.change(m, f),
        }
    }

    /// A borrow of it.
    pub fn lend(&self, m: &mut Machine) -> Result<Value, Out> {
        Ok(match self {
            Place::Local(n) => m.lend_slot(m.base as u32 + n),
            Place::Fixed(n) => Value::Lent(Lent::At(*n)),
            Place::Behind(n) => m.local(*n).copy(),
            Place::Far(way) => {
                let (from, numbers) = way.find(m)?;
                m.lend_further(&from, &numbers.0[..numbers.1]).or_else(|missing| way.stop(m, numbers, missing))?
            }
        })
    }
}

impl Way {
    fn read<R>(&self, m: &mut Machine, f: impl FnOnce(&Value) -> R) -> Result<R, Out> {
        let missing = {
            match &self.from {
                // The most frequent ones need no borrow for themselves.
                From::Local(n) => {
                    let numbers = self.numbers(m)?;
                    let way = &numbers.0[..numbers.1];
                    (go(m.local(*n), Joined(way, &[]), f).map_err(|e| of(e, way)), numbers)
                }
                From::Behind(n) => {
                    let numbers = self.numbers(m)?;
                    (m.look(m.local(*n), &numbers.0[..numbers.1], f), numbers)
                }
                _ => {
                    let (from, numbers) = self.find(m)?;
                    (m.look(&from, &numbers.0[..numbers.1], f), numbers)
                }
            }
        };

        match missing {
            (Ok(r), _) => Ok(r),
            (Err(missing), numbers) => self.stop(m, numbers, missing),
        }
    }

    fn change<R>(&self, m: &mut Machine, f: impl FnOnce(&mut Value) -> R) -> Result<R, Out> {
        let (from, numbers) = self.find(m)?;
        let changed = m.look_to_change(&from, &numbers.0[..numbers.1], f);
        changed.or_else(|missing| self.stop(m, numbers, missing))
    }

    /// Where it starts, as a borrow, and the numbers of its turns.
    fn find(&self, m: &mut Machine) -> Result<(Value, Numbers), Out> {
        let from = match &self.from {
            From::Local(n) => Value::Lent(Lent::At(m.base as u32 + n)),
            From::Fixed(n) => Value::Lent(Lent::At(*n)),
            From::Behind(n) => m.local(*n).copy(),
            From::Borrow(step) => step.value(m)?,
            From::Value(step, n) => {
                let value = step.value(m)?;
                *m.local_mut(*n) = value;
                Value::Lent(Lent::At(m.base as u32 + n))
            }
        };
        let numbers = self.numbers_from(m, Some(&from))?;
        Ok((from, numbers))
    }

    #[inline]
    fn numbers(&self, m: &mut Machine) -> Result<Numbers, Out> {
        self.numbers_from(m, None)
    }

    #[inline]
    fn numbers_from(&self, m: &mut Machine, from: Option<&Value>) -> Result<Numbers, Out> {
        let mut numbers = [0; LONGEST];

        for (i, turn) in self.turns.iter().enumerate() {
            numbers[i] = match turn {
                Turn::Field(n) => *n,
                Turn::Item(item) => {
                    if item.is_checked_before {
                        self.look_first(m, from, &(numbers, i))?;
                    }

                    let index = item.index.side(m)?;

                    match u32::try_from(index) {
                        Ok(index) => index,
                        Err(_) => return self.stop_far(m, from, &(numbers, i), index as u64),
                    }
                }
                Turn::FromEnd(n) => self.length(m, from, &(numbers, i)) as u32 - n,
            };
        }

        Ok((numbers, self.turns.len()))
    }

    fn start(&self, m: &Machine, from: Option<&Value>) -> Value {
        match (from, &self.from) {
            (Some(from), _) => from.copy(),
            (None, From::Local(n)) => Value::Lent(Lent::At(m.base as u32 + n)),
            (None, From::Behind(n)) => m.local(*n).copy(),
            (None, _) => another_type(),
        }
    }

    /// Stops if there is no such item yet.
    #[inline(never)]
    fn look_first(&self, m: &mut Machine, from: Option<&Value>, numbers: &Numbers) -> Result<(), Out> {
        let found = m.look(&self.start(m, from), &numbers.0[..numbers.1], |_| ());
        found.or_else(|missing| self.stop(m, *numbers, missing))
    }

    #[inline(never)]
    fn length(&self, m: &Machine, from: Option<&Value>, numbers: &Numbers) -> usize {
        m.look(&self.start(m, from), &numbers.0[..numbers.1], length).unwrap_or(0)
    }

    /// An index that is larger than any list.
    #[cold]
    #[inline(never)]
    fn stop_far<R>(&self, m: &mut Machine, from: Option<&Value>, before: &Numbers, index: u64) -> Result<R, Out> {
        self.look_first(m, from, before)?;
        let length = self.length(m, from, before);
        let Turn::Item(item) = &self.turns[before.1] else { another_type() };
        Err(m.stop(item.at, out_of_bounds(index, length)))
    }

    #[cold]
    #[inline(never)]
    fn stop<R>(&self, m: &mut Machine, numbers: Numbers, missing: Missing) -> Result<R, Out> {
        let Turn::Item(item) = &self.turns[missing.turn] else { another_type() };
        Err(m.stop(item.at, out_of_bounds(u64::from(numbers.0[missing.turn]), missing.length)))
    }
}

pub fn out_of_bounds(index: u64, length: usize) -> String {
    format!("index {index} is out of bounds for length {length}")
}

/// How many items a Vector has, or bytes a text.
pub fn length(of: &Value) -> usize {
    match of {
        Value::Many(items) => items.len(),
        Value::Text(text) => text.len(),
        _ => another_type(),
    }
}

/// Goes this way from `at`, and gives `f` what is there.
#[inline(always)]
fn go<R>(mut at: &Value, mut way: Joined, f: impl FnOnce(&Value) -> R) -> Result<R, Missing> {
    loop {
        let before = way;
        let Some(number) = way.next() else { return Ok(f(at)) };

        at = match at {
            Value::Many(items) => match items.get(number as usize) {
                Some(item) => item,
                None => return Err(Missing { turn: way.len(), length: items.len() }),
            },
            Value::Map(map) => match map.entries.get(number as usize) {
                Some(part) => part,
                None => return Err(Missing { turn: way.len(), length: map.entries.len() }),
            },
            Value::Variant(of) => of.field(number),
            Value::Node(node) => return go_in(node, before, f),
            Value::Text(text) => match text.as_bytes().get(number as usize) {
                Some(byte) => return Ok(f(&Value::Int(i64::from(*byte)))),
                None => return Err(Missing { turn: way.len(), length: text.len() }),
            },
            _ => another_type(),
        };
    }
}

/// The same from a node.
#[inline(never)]
fn go_in<R>(node: &Rc<Node>, way: Joined, f: impl FnOnce(&Value) -> R) -> Result<R, Missing> {
    if way.len() == 0 {
        // The node itself, and not only what is in it.
        return Ok(Owner::with(node, f));
    }

    go(&node.borrow(), way, f)
}

fn go_to_change<R>(mut at: &mut Value, mut way: Joined, f: impl FnOnce(&mut Value) -> R) -> Result<R, Missing> {
    loop {
        let before = way;
        let Some(number) = way.next() else { return Ok(f(at)) };

        at = match at {
            Value::Many(items) => {
                let length = items.len();

                match items.get_mut(number as usize) {
                    Some(item) => item,
                    None => return Err(Missing { turn: way.len(), length }),
                }
            }
            Value::Map(map) => {
                let length = map.entries.len();

                match map.entries.get_mut(number as usize) {
                    Some(part) => part,
                    None => return Err(Missing { turn: way.len(), length }),
                }
            }
            Value::Variant(of) => of.field_mut(number),
            Value::Node(node) => return change_in(node, before, f),
            _ => another_type(),
        };
    }
}

#[inline(never)]
fn change_in<R>(node: &Rc<Node>, way: Joined, f: impl FnOnce(&mut Value) -> R) -> Result<R, Missing> {
    if way.len() == 0 {
        return Ok(change_node(node, f));
    }

    go_to_change(&mut node.borrow_mut(), way, f)
}

/// Whoever has a borrow of this node keeps it, and only what is in it changes.
fn change_node<R>(node: &Rc<Node>, f: impl FnOnce(&mut Value) -> R) -> R {
    let mut whole = Value::Node(Owner::new(node.take(), node.ends));
    let result = f(&mut whole);

    if let Value::Node(new) = whole {
        node.replace(new.open());
    }

    result
}

impl Machine<'_> {
    /// Gives `f` what a borrow leads to. A borrow of something small is that itself, and so can
    /// be one of a text.
    #[inline]
    pub fn behind<R>(&self, borrow: &Value, f: impl FnOnce(&Value) -> R) -> R {
        match self.look(borrow, &[], f) {
            Ok(r) => r,
            Err(_) => gone(),
        }
    }
    pub fn change_behind<R>(&mut self, borrow: &Value, f: impl FnOnce(&mut Value) -> R) -> R {
        match self.look_to_change(borrow, &[], f) {
            Ok(r) => r,
            Err(_) => gone(),
        }
    }

    /// The same, where the borrow can be one of only a part: of these items, or these bytes.
    pub fn with_part<R>(&self, borrow: &Value, f: impl FnOnce(&Value, Option<(usize, usize)>) -> R) -> R {
        let Value::Lent(Lent::Far(far)) = borrow else { return self.behind(borrow, |v| f(v, None)) };
        let found = self.go_from(&far.start, Joined(&far.way, &[]), |v| f(v, far.part));
        found.unwrap_or_else(|_| gone())
    }

    /// The items of a borrowed Vector.
    #[inline]
    pub fn with_items<R>(&self, borrow: &Value, f: impl FnOnce(&[Value]) -> R) -> R {
        self.with_part(borrow, |v, part| match v {
            Value::Many(items) => match part {
                None => f(items),
                Some((start, end)) => f(&items[start..end]),
            },
            Value::Text(text) => {
                let (start, end) = part.unwrap_or((0, text.len()));
                let bytes: Vec<Value> = text.as_bytes()[start..end].iter().map(|b| Value::Int(i64::from(*b))).collect();
                f(&bytes)
            }
            _ => another_type(),
        })
    }

    /// So many items of a Vector from this one on, or how many it has if those aren't all there.
    pub fn with_some<R>(
        &self,
        borrow: &Value,
        at: u64,
        count: usize,
        f: impl FnOnce(&[Value]) -> R,
    ) -> Result<R, usize> {
        self.with_part(borrow, |v, part| {
            let (start, end) = part.unwrap_or_else(|| (0, length(v)));

            if at.checked_add(count as u64).is_none_or(|last| last > (end - start) as u64) {
                return Err(end - start);
            }

            let start = start + at as usize;

            Ok(match v {
                Value::Many(items) => f(&items[start..start + count]),
                Value::Text(text) => {
                    let bytes = &text.as_bytes()[start..start + count];
                    f(&bytes.iter().map(|b| Value::Int((*b).into())).collect::<Vec<_>>())
                }
                _ => another_type(),
            })
        })
    }

    /// The items of a Vector, to change them.
    pub fn change_items<R>(&mut self, borrow: &Value, f: impl FnOnce(&mut Vec<Value>) -> R) -> R {
        self.change_behind(borrow, |v| match v {
            Value::Many(items) => f(items),
            _ => another_type(),
        })
    }

    /// The same, where the borrow can be one of only some of them. Then nobody can add any.
    pub fn change_part<R>(&mut self, borrow: &Value, f: impl FnOnce(&mut [Value]) -> R) -> R {
        let part = if let Value::Lent(lent) = borrow { lent.part() } else { None };
        self.change_items(borrow, |items| match part {
            None => f(items),
            Some((start, end)) => f(&mut items[start..end]),
        })
    }

    /// How many items a borrowed Vector has, or bytes a text.
    pub fn length(&self, borrow: &Value) -> usize {
        self.with_part(borrow, |v, part| part.map_or_else(|| length(v), |(start, end)| end - start))
    }

    /// Adds copies of so many items from this one on, or fewer at the end.
    pub fn copy_items(&self, list: &Value, from: usize, count: usize, to: &mut Vec<Value>) {
        self.with_part(list, |v, part| {
            let (start, end) = part.unwrap_or_else(|| (0, length(v)));
            let start = (start + from).min(end);
            let items = start..end.min(start + count);

            match v {
                Value::Many(all) => to.extend(all[items].iter().map(Value::copy)),
                Value::Text(text) => to.extend(text.as_bytes()[items].iter().map(|b| Value::Int((*b).into()))),
                _ => another_type(),
            }
        });
    }

    /// A copy of an item, or `None` after the last one.
    pub fn item(&self, items: &Value, i: u32) -> Option<Value> {
        self.look(items, &[i], Value::copy).ok()
    }
    /// A borrow of one.
    pub fn lent_item(&self, items: &Value, i: u32) -> Option<Value> {
        if let Value::Lent(Lent::At(n)) = items {
            let all = match &self.stack[*n as usize] {
                Value::Many(all) => Some(&**all),
                Value::Map(map) => Some(&map.entries),
                _ => None,
            };

            if let Some(all) = all {
                return Some(match all.get(i as usize)? {
                    Value::Node(owner) => Value::Lent(Lent::In(owner.node())),
                    _ => Value::Lent(Lent::One(*n, [i])),
                });
            }
        }

        self.lend_further(items, &[i]).ok()
    }
    /// What something gets that only reads a value without a place. The value itself ends later.
    pub fn copy_to_read(&self, value: &Value) -> Value {
        let mut copy = value.copy();

        if self.code.sees_drops {
            copy.hush();
        }

        copy
    }
    /// A borrow of some items, or of some bytes of a text.
    pub fn lent_part(&self, of: &Value, start: usize, end: usize) -> Value {
        let (from, way, before) = match of {
            Value::Lent(lent) => {
                let (start, way) = lent.way();
                (start, way.to_vec(), lent.part().map_or(0, |part| part.0))
            }
            Value::Text(text) => return Value::text(&text[start..end]),
            Value::Many(items) => {
                return Value::many(items[start..end].iter().map(|item| self.copy_to_read(item)).collect())
            }
            _ => another_type(),
        };
        let part = Some((before + start, before + end));
        Value::Lent(Lent::Far(Box::new(Far { start: from, way, part })))
    }

    /// The same, and so many turns further.
    #[inline]
    fn look<R>(&self, borrow: &Value, further: &[u32], f: impl FnOnce(&Value) -> R) -> Result<R, Missing> {
        let Value::Lent(lent) = borrow else {
            return go(borrow, Joined(further, &[]), f).map_err(|e| of(e, further));
        };

        let found = match lent {
            Lent::At(n) => go(&self.stack[*n as usize], Joined(further, &[]), f),
            Lent::One(n, a) => go(&self.stack[*n as usize], Joined(a, further), f),
            Lent::Two(n, ab) => go(&self.stack[*n as usize], Joined(ab, further), f),
            Lent::In(node) => go_in(node, Joined(further, &[]), f),
            Lent::Field(a, node) => go_in(node, Joined(a, further), f),
            Lent::Far(far) => self.look_far(far, further, f),
        };
        found.map_err(|e| of(e, further))
    }

    fn look_far<R>(&self, far: &Far, further: &[u32], f: impl FnOnce(&Value) -> R) -> Result<R, Missing> {
        let Some((start, end)) = far.part else {
            return self.go_from(&far.start, Joined(&far.way, further), f);
        };

        match further.split_first() {
            // The part as a value of its own.
            None => {
                let mut part = self.go_from(&far.start, Joined(&far.way, &[]), |v| match v {
                    Value::Many(items) => Value::many(items[start..end].iter().map(Value::copy).collect()),
                    Value::Text(text) => Value::text(&text[start..end]),
                    _ => another_type(),
                })?;

                if self.code.sees_drops {
                    part.hush();
                }

                Ok(f(&part))
            }
            Some((first, rest)) => {
                let at = start + *first as usize;

                if at >= end {
                    return Err(Missing { turn: rest.len(), length: end - start });
                }

                let mut way = far.way.clone();
                way.push(at as u32);
                self.go_from(&far.start, Joined(&way, rest), f)
            }
        }
    }
    fn go_from<R>(&self, start: &Start, way: Joined, f: impl FnOnce(&Value) -> R) -> Result<R, Missing> {
        match start {
            Start::Slot(n) => go(&self.stack[*n as usize], way, f),
            Start::Node(node) => go_in(node, way, f),
        }
    }

    fn look_to_change<R>(
        &mut self,
        borrow: &Value,
        further: &[u32],
        f: impl FnOnce(&mut Value) -> R,
    ) -> Result<R, Missing> {
        let Value::Lent(lent) = borrow else { another_type() };

        if let (Some((start, end)), Some((first, rest))) = (lent.part(), further.split_first()) {
            if start + *first as usize >= end {
                return Err(Missing { turn: 0, length: end - start });
            }

            let (from, way) = lent.way();
            let way = [way, &[start as u32 + first]].concat();
            return self.change_from(&from, Joined(&way, rest), f).map_err(|e| of(e, further));
        }

        let changed = match lent {
            Lent::At(n) => go_to_change(&mut self.stack[*n as usize], Joined(further, &[]), f),
            Lent::In(node) => change_in(node, Joined(further, &[]), f),
            lent => {
                let (start, way) = lent.way();
                self.change_from(&start, Joined(way, further), f)
            }
        };
        changed.map_err(|e| of(e, further))
    }

    fn change_from<R>(&mut self, start: &Start, way: Joined, f: impl FnOnce(&mut Value) -> R) -> Result<R, Missing> {
        match start {
            Start::Slot(n) => go_to_change(&mut self.stack[*n as usize], way, f),
            Start::Node(node) => change_in(node, way, f),
        }
    }

    /// A borrow of what is at this place on the stack.
    #[inline]
    pub fn lend_slot(&self, slot: u32) -> Value {
        Value::Lent(match &self.stack[slot as usize] {
            Value::Node(owner) => Lent::In(owner.node()),
            _ => Lent::At(slot),
        })
    }

    /// A borrow of something in what this borrow leads to.
    fn lend_further(&self, borrow: &Value, further: &[u32]) -> Result<Value, Missing> {
        let Value::Lent(lent) = borrow else {
            // Something made for this borrow, which can only be read.
            return self.look(borrow, further, |v| self.copy_to_read(v));
        };

        if further.is_empty() {
            return Ok(Value::Lent(lent.clone()));
        }

        let (mut start, mut way) = lent.way();
        let mut left = Joined(way, further);
        let longer;

        // A borrow of only a part counts from where that starts.
        if let Some((from, end)) = lent.part() {
            let first = from + further[0] as usize;

            if first >= end {
                return Err(Missing { turn: 0, length: end - from });
            }

            longer = [way, &[first as u32]].concat();
            way = &longer;
            left = Joined(way, &further[1..]);
        }

        let found = match start.clone() {
            Start::Slot(n) => nearest(&self.stack[n as usize], &mut start, &mut left),
            Start::Node(node) => nearest(&node.borrow(), &mut start, &mut left),
        };
        found.map_err(|e| of(e, further))?;
        Ok(Value::Lent(Lent::new(start, left)))
    }
}

/// Makes `start` the last node on this way, and leaves what comes after it. The whole way has to
/// be there.
fn nearest(mut at: &Value, start: &mut Start, left: &mut Joined) -> Result<(), Missing> {
    let mut way = *left;

    loop {
        if let Value::Node(node) = at {
            (*start, *left) = (Start::Node(node.node()), way);
            return nearest(&node.borrow(), start, left);
        }

        let Some(number) = way.next() else { return Ok(()) };

        at = match at {
            Value::Many(items) => match items.get(number as usize) {
                Some(item) => item,
                None => return Err(Missing { turn: way.len(), length: items.len() }),
            },
            Value::Map(map) => match map.entries.get(number as usize) {
                Some(part) => part,
                None => return Err(Missing { turn: way.len(), length: map.entries.len() }),
            },
            Value::Variant(of) => of.field(number),
            _ => another_type(),
        };
    }
}

/// `go` counts the turns from the end.
fn of(missing: Missing, further: &[u32]) -> Missing {
    if missing.turn >= further.len() {
        gone()
    }

    Missing { turn: further.len() - 1 - missing.turn, ..missing }
}

/// The check of the borrows has shown that this can't be.
#[cold]
#[inline(never)]
fn gone() -> ! {
    panic!("a bug in `nozomi run`: what was borrowed isn't there")
}

/// One way after the other.
#[derive(Clone, Copy)]
pub struct Joined<'a>(pub &'a [u32], pub &'a [u32]);

impl Iterator for Joined<'_> {
    type Item = u32;

    #[inline(always)]
    fn next(&mut self) -> Option<u32> {
        let from = if self.0.is_empty() { &mut self.1 } else { &mut self.0 };
        let (first, rest) = from.split_first()?;
        *from = rest;
        Some(*first)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.0.len() + self.1.len();
        (left, Some(left))
    }
}
impl ExactSizeIterator for Joined<'_> {}
