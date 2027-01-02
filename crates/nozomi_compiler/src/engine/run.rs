//! Goes through the steps of a program.
//!
//! A step can be asked for its value, or only for a number, a test or nothing, which is faster.
//! Whatever leaves the usual order is an `Out`: a `break`, a `return`, an error.

use super::ends::Owner;
use super::numbers::{self, NOT_IN_ORDER};
use super::place::Place;
use super::room::{self, CALL_COST, STEP_COST};
use super::steps::*;
use super::value::{another_type, Lent, Value, Variant};
use super::walk::Walk;
use crate::ast::Span;
use crate::eval::{stack_is_full, stack_place, too_deep, RtError, World};
use std::cmp::Ordering;

/// Why a step gave nothing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Out {
    Break,
    Continue,
    /// The value is in `Machine::given`.
    Return,
    /// The function starts again with what is in `Machine::again`.
    Again,
    /// An error, or the end of the program. It is in `Machine::stopped`.
    Stop,
}

pub struct Machine<'c> {
    pub code: &'c Code,
    pub stack: Vec<Value>,
    /// Where the values of the running function start.
    pub base: usize,
    /// Which of `Code::kept` are worked out.
    pub made: Vec<bool>,
    pub given: Value,
    pub again: Vec<Value>,
    pub stopped: Option<Box<RtError>>,
    /// How many calls are inside each other.
    pub calls: usize,
    /// An address in the stack where the program starts.
    stack_start: usize,
    /// Where the hash of each key starts.
    pub seed: u64,
    pub world: World,
    pub printed: Vec<u8>,
    /// The lock of each Mutex: does somebody have it?
    pub locks: Vec<Option<bool>>,
    #[cfg(unix)]
    pub files: super::library::Files,
}

impl<'c> Machine<'c> {
    pub fn new(code: &'c Code, world: World) -> Machine<'c> {
        room::start(world.max_nested);

        Machine {
            code,
            stack: Vec::new(),
            base: 0,
            made: vec![false; code.kept.len()],
            given: Value::Empty,
            again: Vec::new(),
            stopped: None,
            calls: 0,
            stack_start: stack_place(),
            seed: crate::builtins::entropy((world.clock)()).into(),
            world,
            printed: Vec::new(),
            locks: Vec::new(),
            #[cfg(unix)]
            files: Default::default(),
        }
    }

    #[inline(always)]
    pub fn local(&self, n: u32) -> &Value {
        &self.stack[self.base + n as usize]
    }
    #[inline(always)]
    pub fn local_mut(&mut self, n: u32) -> &mut Value {
        &mut self.stack[self.base + n as usize]
    }

    /// Most values that go have nothing behind them, and need no call.
    #[inline(always)]
    pub fn set(&mut self, n: u32, value: Value) {
        let old = std::mem::replace(self.local_mut(n), value);

        if old.is_plain() {
            std::mem::forget(old);
        }
    }

    /// The program ends here with an error.
    #[cold]
    #[inline(never)]
    pub fn stop(&mut self, at: At, message: impl Into<String>) -> Out {
        self.stopped = Some(Box::new(RtError::new(&self.code.places[at as usize], message)));
        Out::Stop
    }

    /// Calls a function whose arguments are the last values on the stack.
    pub fn call(&mut self, function: u32, at: At) -> Result<Value, Out> {
        let code = self.code;
        self.enter(&code.functions[function as usize], at)
    }

    pub fn enter(&mut self, f: &'c Function, at: At) -> Result<Value, Out> {
        if self.code.sees_drops {
            self.end()?;
        }

        if self.calls == self.world.max_calls {
            let message = too_deep(self.calls);
            return Err(self.stop(at, message));
        }

        if self.stack_start.abs_diff(stack_place()) > self.world.max_stack {
            let message = stack_is_full(self.calls);
            return Err(self.stop(at, message));
        }

        let is_counted = self.world.max_nested != usize::MAX;

        let mut depth = 0;

        if is_counted {
            self.goes_in(at)?;
            depth = room::runs(f.depth);
        }

        self.calls += 1;
        let base = self.stack.len() - f.parameters;
        let before = std::mem::replace(&mut self.base, base);
        self.stack.resize_with(base + f.slots, || Value::Empty);

        let result = loop {
            match f.body.value(self) {
                Err(Out::Return) => break Ok(std::mem::replace(&mut self.given, Value::Empty)),
                Err(Out::Again) => {
                    self.stack.truncate(base);
                    self.stack.append(&mut self.again);
                    self.stack.resize_with(base + f.slots, || Value::Empty);
                }
                result => break result,
            }
        };

        if result.is_err() {
            self.add_call(f, at);
        }

        self.stack.truncate(base);
        self.base = before;
        self.calls -= 1;

        if is_counted {
            room::give_back(self.cost_of(at));
            room::runs(depth);
        }

        result
    }

    /// Counts how much of the stack is in use, and stops before its end.
    #[inline(never)]
    fn goes_in(&mut self, at: At) -> Result<(), Out> {
        if room::take(self.cost_of(at)) {
            return Ok(());
        }

        let message = stack_is_full(self.calls);
        Err(self.stop(at, message))
    }
    fn cost_of(&self, at: At) -> usize {
        CALL_COST + STEP_COST * usize::from(self.code.depths[at as usize])
    }

    /// The error shows which calls led to it.
    #[cold]
    #[inline(never)]
    fn add_call(&mut self, f: &Function, at: At) {
        let Some(error) = self.stopped.as_mut().filter(|_| !f.is_inside) else { return };
        let span = &self.code.places[at as usize];
        let is_library = |at: &Span| self.code.library.iter().any(|part| part.contains(&at.start));
        error.add_call(f.name.clone(), span, f.of_library, is_library);
    }
}

/// Does a loop go on after this round?
#[inline(always)]
pub fn goes_on(round: Result<(), Out>) -> Result<bool, Out> {
    match round {
        Ok(()) | Err(Out::Continue) => Ok(true),
        Err(Out::Break) => Ok(false),
        Err(out) => Err(out),
    }
}

impl Step {
    /// `int` for what is most often a side of an operator: a variable or a constant.
    #[inline(always)]
    pub fn side(&self, m: &mut Machine) -> Result<i64, Out> {
        match self {
            Step::Int(n) => Ok(*n),
            Step::Copy(Place::Local(n)) => Ok(m.local(*n).int()),
            _ => self.int(m),
        }
    }

    /// The value of a whole number.
    pub fn int(&self, m: &mut Machine) -> Result<i64, Out> {
        match self {
            Step::Int(n) => Ok(*n),
            Step::Copy(place) => place.read(m, Value::int),
            Step::Add(width, of, at) => {
                let (a, b) = both(of, m)?;

                match numbers::add(*width, a, b) {
                    Some(n) => Ok(n),
                    None => Err(overflow(m, Math::Add, *width, *at)),
                }
            }
            Step::Sub(width, of, at) => {
                let (a, b) = both(of, m)?;

                match numbers::sub(*width, a, b) {
                    Some(n) => Ok(n),
                    None => Err(overflow(m, Math::Sub, *width, *at)),
                }
            }
            Step::Mul(width, of, at) => {
                let (a, b) = both(of, m)?;

                match numbers::mul(*width, a, b) {
                    Some(n) => Ok(n),
                    None => Err(overflow(m, Math::Mul, *width, *at)),
                }
            }
            Step::Whole(math, width, of, at) => {
                let (a, b) = both(of, m)?;
                numbers::whole(*math, *width, a, b).map_err(|why| m.stop(*at, why))
            }
            Step::If(parts) => {
                let [test, then, other] = &**parts;

                if test.test(m)? {
                    then.int(m)
                } else {
                    other.int(m)
                }
            }
            _ => Ok(self.value(m)?.int()),
        }
    }

    /// The value of a number with a point.
    pub fn float(&self, m: &mut Machine) -> Result<f64, Out> {
        match self {
            Step::Float(x) => Ok(*x),
            Step::Copy(place) => place.read(m, Value::float),
            Step::Real(math, of) => {
                let a = of[0].float(m)?;
                Ok(numbers::real(*math, a, of[1].float(m)?))
            }
            Step::NegateReal(x) => Ok(-x.float(m)?),
            _ => Ok(self.value(m)?.float()),
        }
    }

    pub fn test(&self, m: &mut Machine) -> Result<bool, Out> {
        match self {
            Step::Bool(b) => Ok(*b),
            Step::Copy(place) => place.read(m, Value::bool),
            Step::Less(of) => {
                let (a, b) = both(of, m)?;
                Ok(a < b)
            }
            Step::Same(of) => {
                let (a, b) = both(of, m)?;
                Ok(a == b)
            }
            Step::Compare(test, kind, of, at) => compare(*test, *kind, of, *at, m),
            Step::Is(of) => {
                let (place, check) = &**of;
                place.read(m, |v| check.holds(v))
            }
            Step::Not(x) => Ok(!x.test(m)?),
            Step::And(of) => Ok(of[0].test(m)? && of[1].test(m)?),
            Step::Or(of) => Ok(of[0].test(m)? || of[1].test(m)?),
            Step::Order(of) => of.test(m),
            Step::Block(steps) => {
                let Some((last, steps)) = steps.split_last() else { another_type() };

                for step in steps {
                    step.run(m)?;
                }

                last.test(m)
            }
            _ => Ok(self.value(m)?.bool()),
        }
    }

    /// Only does what it does, and drops its value.
    pub fn run(&self, m: &mut Machine) -> Result<(), Out> {
        match self {
            Step::Empty => Ok(()),
            Step::Let(slot, value) => {
                let value = value.value(m)?;
                m.set(*slot, value);
                Ok(())
            }
            Step::Set(of) => {
                let (place, value) = &**of;
                let value = value.value(m)?;
                place.change(m, |at| *at = value)
            }
            Step::Change(..) | Step::ChangeReal(..) => self.change(m),
            Step::ChangeWide(..) => self.change_wide(m),
            Step::ChangeTime(..) => self.change_time(m),
            Step::If(parts) => {
                let [test, then, other] = &**parts;

                if test.test(m)? {
                    then.run(m)
                } else {
                    other.run(m)
                }
            }
            Step::Block(steps) => steps.iter().try_for_each(|step| step.run(m)),
            Step::Count(of) => of.run(m),
            Step::Each(of) => of.run(m),
            Step::EachEntry(of) => of.run(m),
            Step::Next(of) => of.run(m),
            Step::While(of) => {
                let [test, body] = &**of;

                while test.test(m)? {
                    if !goes_on(body.run(m))? {
                        break;
                    }
                }

                Ok(())
            }
            Step::Match(arms) => chosen(arms, m)?.run(m),
            Step::End(slots) => {
                m.end()?;
                slots.iter().try_for_each(|slot| m.end_slot(*slot))
            }
            Step::Break => Err(Out::Break),
            Step::Continue => Err(Out::Continue),
            _ => self.value(m).map(drop),
        }
    }

    /// `x += 1`
    #[inline(never)]
    fn change(&self, m: &mut Machine) -> Result<(), Out> {
        match self {
            Step::Change(math, width, of, at) => {
                let (place, by) = &**of;
                let by = by.side(m)?;
                let changed = place.change(m, |of| {
                    let Value::Int(n) = of else { another_type() };
                    let new = match math {
                        Math::Add => numbers::add(*width, *n, by).ok_or(()),
                        Math::Sub => numbers::sub(*width, *n, by).ok_or(()),
                        _ => return numbers::whole(*math, *width, *n, by).map(|new| *n = new),
                    };

                    match new {
                        Ok(new) => *n = new,
                        Err(()) => return Err(numbers::overflow(*math, *width)),
                    }

                    Ok(())
                })?;
                changed.map_err(|why| m.stop(*at, why))
            }
            Step::ChangeReal(math, of) => {
                let (place, by) = &**of;
                let by = by.float(m)?;
                place.change(m, |of| match of {
                    Value::Float(x) => *x = numbers::real(*math, *x, by),
                    Value::Single(x) => *x = numbers::real(*math, *x, by as f32),
                    _ => another_type(),
                })
            }
            _ => another_type(),
        }
    }

    pub fn value(&self, m: &mut Machine) -> Result<Value, Out> {
        #[cfg(test)]
        STEPS.set(STEPS.get() + 1);

        Ok(match self {
            Step::Empty => Value::Empty,
            Step::Int(_) | Step::Add(..) | Step::Sub(..) | Step::Mul(..) | Step::Whole(..) => Value::Int(self.int(m)?),
            Step::Float(_) | Step::Real(..) => Value::Float(self.float(m)?),
            Step::Bool(_)
            | Step::Less(_)
            | Step::Same(_)
            | Step::Compare(..)
            | Step::Is(_)
            | Step::Not(_)
            | Step::And(_)
            | Step::Or(_)
            | Step::Order(_) => Value::Bool(self.test(m)?),
            Step::Copy(place) => place.read(m, Value::copy)?,
            Step::Take(place) => place.change(m, |at| std::mem::replace(at, Value::Empty))?,
            Step::Glance(place, at) => {
                let mut copy = place.read(m, Value::copy)?;
                m.was_room(*at)?;

                if m.code.sees_drops {
                    copy.hush();
                    m.was_room(*at)?;
                }

                copy
            }
            Step::Lend(place) => place.lend(m)?,
            Step::If(parts) => {
                let [test, then, other] = &**parts;

                if test.test(m)? {
                    then.value(m)?
                } else {
                    other.value(m)?
                }
            }
            Step::Block(steps) => {
                let Some((last, steps)) = steps.split_last() else { return Ok(Value::Empty) };

                for step in steps {
                    step.run(m)?;
                }

                last.value(m)?
            }
            Step::Return(x) => {
                m.given = x.value(m)?;
                return Err(Out::Return);
            }
            Step::Call(of) => {
                for given in &of.given {
                    let value = given.value(m)?;
                    m.stack.push(value);
                }

                m.call(of.function, of.at)?
            }
            Step::Do(of) => {
                let value = (of.run)(m, of)?;

                if m.code.sees_drops {
                    m.end()?;
                }

                value
            }
            Step::Entries(of) => of.walk(m)?,
            Step::NextEntry(of) => of.next(m)?,
            Step::PartOf(entries, part) => Value::Walk(Box::new(Walk::Part(Walk::of(entries.value(m)?), *part))),
            Step::CallValue(of) => {
                let fun = of.fun.value(m)?;

                for given in &of.given {
                    let value = given.value(m)?;
                    m.stack.push(value);
                }

                m.call_with_given(&fun, of.at)?
            }
            Step::Here(n) => Value::Here(*n),
            Step::Fun(of) => of.make(m)?,
            Step::Time(..) => self.time(m)?,
            Step::Big(_) | Step::Wide(..) | Step::Widen(_) => Value::of_wide(self.wide(m)?),
            Step::Single(x) => Value::Single(*x),
            Step::Char(c) => Value::Char(*c),
            Step::Tag(tag) => Value::Tag(*tag),
            Step::Text(text) => Value::text(&**text),
            Step::Real32(math, of) => {
                let a = of[0].float(m)? as f32;
                Value::Single(numbers::real(*math, a, of[1].float(m)? as f32))
            }
            Step::Negate(width, x, at) => {
                let x = x.int(m)?;
                Value::Int(numbers::negate(*width, x).map_err(|why| m.stop(*at, why))?)
            }
            Step::NegateReal(x) => match x.value(m)? {
                Value::Float(x) => Value::Float(-x),
                Value::Single(x) => Value::Single(-x),
                _ => another_type(),
            },
            Step::Inline(x) => match x.value(m) {
                Err(Out::Return) => std::mem::replace(&mut m.given, Value::Empty),
                result => result?,
            },
            Step::Again(given) => {
                let mut again = Vec::with_capacity(given.len());

                for given in given {
                    again.push(given.value(m)?);
                }

                m.again = again;
                return Err(Out::Again);
            }
            Step::Many(items) => Value::many(values(items, m)?),
            Step::Variant(tag, fields) => {
                let Some((first, others)) = fields.split_first() else { another_type() };
                let first = first.value(m)?;
                Value::Variant(Box::new(Variant { tag: *tag, first, others: values(others, m)? }))
            }
            Step::Lanes(of) => of.value(m)?,
            Step::Node(x, ends) => Value::Node(Owner::new(x.value(m)?, *ends)),
            Step::Scope(of) => {
                let (step, slots) = &**of;
                let height = m.stack.len();
                let result = step.value(m);

                if let Err(Out::Stop) = result {
                    return result;
                }

                m.end_slots(slots.clone(), height)?;
                result?
            }
            Step::Update(of) => {
                let (base, fields) = &**of;
                let mut base = base.value(m)?;
                let mut new = Vec::with_capacity(fields.len());

                for (_, field) in fields {
                    new.push(field.value(m)?);
                }

                let mut set = |base: &mut Value| {
                    let Value::Many(items) = base else { another_type() };

                    for ((n, _), new) in fields.iter().zip(new.drain(..)) {
                        items[*n as usize] = new;
                    }
                };

                if let Value::Node(node) = &base {
                    set(&mut node.borrow_mut());
                } else {
                    set(&mut base);
                }

                base
            }
            Step::Exit(code, at) => {
                let code = code.int(m)?;
                m.stopped = Some(Box::new(RtError::exit(&m.code.places[*at as usize], code as u8)));
                return Err(Out::Stop);
            }
            Step::Stop(why, at) => return Err(m.stop(*at, &**why)),
            Step::Assert(of) => of.check(m)?,
            Step::Format(of) => Value::text(super::show::format(m, of)?),
            Step::Match(arms) => chosen(arms, m)?.value(m)?,
            _ => {
                self.run(m)?;
                Value::Empty
            }
        })
    }
}

fn chosen<'s>(arms: &'s [(Step, Step)], m: &mut Machine) -> Result<&'s Step, Out> {
    for (test, step) in arms {
        if test.test(m)? {
            return Ok(step);
        }
    }

    another_type()
}

impl Assert {
    fn check(&self, m: &mut Machine) -> Result<Value, Out> {
        if self.test.test(m)? {
            return Ok(Value::Empty);
        }

        let mut why = "this isn't true".to_string();

        if let Some(sides) = &self.sides {
            let [left, right] = sides.map(|(slot, form)| {
                let mut shown = String::new();
                m.debug(m.local(slot), form, &mut shown);
                shown
            });
            m.was_room(self.at)?;
            why += &crate::both_sides(&left, &right);
        }

        Err(m.stop(self.at, why))
    }
}

impl Order {
    fn test(&self, m: &mut Machine) -> Result<bool, Out> {
        let a = self.of[0].value(m)?;
        let b = self.of[1].value(m)?;

        Ok(match self.test {
            Test::Same => m.same(&a, &b, self.forms, self.at)?,
            Test::Differ => !m.same(&a, &b, self.forms, self.at)?,
            test => m.order(&a, &b, self.forms, self.at)?.is_some_and(|order| test.holds_for(order)),
        })
    }
}

fn values(steps: &[Step], m: &mut Machine) -> Result<Vec<Value>, Out> {
    let mut all = Vec::with_capacity(steps.len());

    for step in steps {
        match step.value(m) {
            Ok(value) => all.push(value),
            Err(out) => {
                // From last to first, as everything ends.
                while all.pop().is_some() {}
                return Err(out);
            }
        }
    }

    Ok(all)
}

#[inline(always)]
fn both(of: &[Step; 2], m: &mut Machine) -> Result<(i64, i64), Out> {
    let a = of[0].side(m)?;
    Ok((a, of[1].side(m)?))
}

#[cold]
#[inline(never)]
fn overflow(m: &mut Machine, math: Math, width: Width, at: At) -> Out {
    m.stop(at, numbers::overflow(math, width))
}

fn compare(test: Test, kind: Kind, of: &[Step; 2], at: At, m: &mut Machine) -> Result<bool, Out> {
    match kind {
        Kind::Signed => {
            let (a, b) = both(of, m)?;
            Ok(test.holds(a, b))
        }
        Kind::Unsigned => {
            let (a, b) = both(of, m)?;
            Ok(test.holds(a as u64, b as u64))
        }
        Kind::Wide(width) => {
            let a = of[0].wide(m)?;
            let b = of[1].wide(m)?;
            Ok(test.holds_for(super::wide::order(width, a, b)))
        }
        Kind::Real => {
            let a = of[0].float(m)?;
            let b = of[1].float(m)?;

            // It equals nothing, not even itself.
            if !matches!(test, Test::Same | Test::Differ) && (a.is_nan() || b.is_nan()) {
                return Err(m.stop(at, NOT_IN_ORDER));
            }

            Ok(test.holds(a, b))
        }
        Kind::Other => {
            let a = of[0].value(m)?;
            let b = of[1].value(m)?;
            let order = match (&a, &b) {
                (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
                (Value::Char(a), Value::Char(b)) => a.cmp(b),
                (Value::Empty, Value::Empty) => Ordering::Equal,
                _ => another_type(),
            };
            Ok(test.holds_for(order))
        }
    }
}

impl Check {
    fn holds(&self, v: &Value) -> bool {
        match (self, v) {
            (_, Value::Node(node)) if !matches!(self, Check::Some | Check::None) => self.holds(&node.borrow()),
            (Check::Tag(tag), v) => v.tag() == *tag,
            (Check::Some, v) => !v.is_none(),
            (Check::None, v) => v.is_none(),
            (Check::Text(text), Value::Text(v)) => **v == **text,
            (Check::Length(n, is_open), v) => {
                let length = super::place::length(v);
                length == *n || *is_open && length > *n
            }
            _ => another_type(),
        }
    }
}

impl Count {
    fn run(&self, m: &mut Machine) -> Result<(), Out> {
        if self.width.is_wide() {
            return self.run_wide(m);
        }

        let (mut n, end) = (self.from.int(m)?, self.to.int(m)?);
        let is_unsigned = self.width.is_unsigned();

        loop {
            let goes = match (is_unsigned, self.is_inclusive) {
                (false, false) => n < end,
                (false, true) => n <= end,
                (true, false) => (n as u64) < end as u64,
                (true, true) => n as u64 <= end as u64,
            };

            if !goes {
                return Ok(());
            }

            if let Some(name) = self.name {
                m.set(name, Value::Int(n));
            }

            // The end can be the largest number that there is.
            if !goes_on(self.body.run(m))? || n == end {
                return Ok(());
            }

            n = n.wrapping_add(1);
        }
    }
}

impl Each {
    fn run(&self, m: &mut Machine) -> Result<(), Out> {
        let items = self.items.value(m)?;

        if self.gives == Gives::Itself {
            let mut items = Walk::of(items);

            // A loop that ends early drops the others.
            while let Some(item) = items.next(m)? {
                if let Some(name) = self.name {
                    m.set(name, item);
                }

                if !goes_on(self.body.run(m))? {
                    break;
                }
            }

            return Ok(());
        }

        // Something that was only made for this loop has to be somewhere.
        let items = match items {
            Value::Lent(lent) => Value::Lent(lent),
            other => {
                *m.local_mut(self.home) = other;
                Value::Lent(Lent::At(m.base as u32 + self.home))
            }
        };

        if self.gives == Gives::Copy {
            return self.run_with_copies(&items, m);
        }

        for i in 0.. {
            let Some(item) = m.lent_item(&items, i) else { break };

            if let Some(name) = self.name {
                m.set(name, item);
            }

            if !goes_on(self.body.run(m))? {
                break;
            }
        }

        Ok(())
    }
}

impl Each {
    /// Nobody can change the list while the loop runs, so it gets some copies at once: few at first,
    /// as the loop may end soon.
    fn run_with_copies(&self, items: &Value, m: &mut Machine) -> Result<(), Out> {
        let mut copies = Vec::new();
        let mut from = 0;
        let mut count = 4;

        loop {
            m.copy_items(items, from, count, &mut copies);

            if copies.is_empty() {
                return Ok(());
            }

            for item in copies.drain(..) {
                if let Some(name) = self.name {
                    m.set(name, item);
                }

                if !goes_on(self.body.run(m))? {
                    return Ok(());
                }
            }

            from += count;
            count = (count * 4).min(256);
        }
    }
}

impl Next {
    fn run(&self, m: &mut Machine) -> Result<(), Out> {
        let of = self.of.value(m)?;
        *m.local_mut(self.home) = of;

        loop {
            let borrow = match m.local(self.home) {
                // The loop goes through something that somebody else has.
                Value::Lent(lent) => Value::Lent(lent.clone()),
                _ => m.lend_slot(m.base as u32 + self.home),
            };
            m.stack.push(borrow);

            let Some(item) = m.call(self.next, self.at)?.into_option(self.is_bare) else { break };
            *m.local_mut(self.name) = item;

            if !goes_on(self.body.run(m))? {
                break;
            }
        }

        Ok(())
    }
}

// How many values were asked for. Each thread has its own, because other tests run at the same time.
#[cfg(test)]
thread_local! {
    pub static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
