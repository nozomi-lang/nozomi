//! The steps of a chain such as `xs.filter f |> .map g |> .sum`. As in a built
//! program, each item goes through all of them before the next one starts.

use super::{as_count, as_place, err, Span};
use crate::eval::{Interp, R};
use crate::value::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Does the method `name` ask a Vector for its items one by one? If so, it can
/// follow a step.
pub fn takes_steps(name: &str) -> bool {
    matches!(
        name,
        "map"
            | "filter"
            | "filter_map"
            | "flat_map"
            | "enumerate"
            | "reversed"
            | "take"
            | "skip"
            | "step_by"
            | "take_while"
            | "skip_while"
            | "chunks"
            | "windows"
            | "chunk_by"
            | "inspect"
            | "scan"
            | "flatten"
            | "chain"
            | "zip"
            | "reduce"
            | "unzip"
            | "iter"
            | "lazy"
            | "collect"
            | "all_ok"
            | "all_some"
            | "len"
            | "count"
            | "is_empty"
            | "contains"
            | "position"
            | "partition"
            | "sum"
            | "product"
            | "max"
            | "min"
            | "max_by"
            | "min_by"
            | "top_by"
            | "max_with"
            | "min_with"
            | "first"
            | "last"
            | "get"
            | "join"
            | "find"
            | "any"
            | "all"
            | "fold"
    )
}

/// Does a lazy chain have the built-in method `name` of a Vector?
pub fn is_of_chain(name: &str) -> bool {
    takes_steps(name) && !matches!(name, "len" | "get" | "iter")
}

/// Does it give more steps, and no answer yet?
pub fn gives_steps(name: &str) -> bool {
    matches!(
        name,
        "map"
            | "filter"
            | "filter_map"
            | "flat_map"
            | "enumerate"
            | "reversed"
            | "take"
            | "skip"
            | "step_by"
            | "take_while"
            | "skip_while"
            | "chunks"
            | "windows"
            | "chunk_by"
            | "inspect"
            | "scan"
            | "flatten"
            | "chain"
            | "zip"
    )
}

pub struct Steps<'a> {
    step: RefCell<Step<'a>>,
    /// Can a name keep it? `.lazy` says so.
    is_lazy: Cell<bool>,
}
type Before<'a> = Rc<Steps<'a>>;
#[derive(Clone)]
enum Step<'a> {
    Items(std::vec::IntoIter<Value<'a>>),
    Range(i128, i128),
    /// The same, from its end on.
    Down(i128, i128),
    /// A value with a `next`.
    Next(Value<'a>, Span),
    Map(Before<'a>, Value<'a>, Span),
    Filter(Before<'a>, Value<'a>, Span),
    FilterMap(Before<'a>, Value<'a>, Span),
    /// The last one is where the items come from now.
    FlatMap(Before<'a>, Value<'a>, Span, Option<Before<'a>>),
    Enumerate(Before<'a>, usize),
    Take(Before<'a>, usize),
    Skip(Before<'a>, usize),
    /// The step, and whether an item has gone out yet.
    StepBy(Before<'a>, usize, bool),
    /// Without the step before it at the end.
    TakeWhile(Option<Before<'a>>, Value<'a>, Span),
    /// Without the test when an item didn't pass it.
    SkipWhile(Before<'a>, Option<Value<'a>>, Span),
    /// Without the step before it at the end.
    Chunks(Option<Before<'a>>, i64),
    /// The last one is the window before.
    Windows(Before<'a>, i64, Option<Vec<Value<'a>>>, Span),
    /// The first item of the next run, when it is already known.
    ChunkBy(Option<Before<'a>>, Option<Value<'a>>, Value<'a>, Span),
    Inspect(Before<'a>, Value<'a>, Span),
    /// The state, and the function that gives the next one.
    Scan(Before<'a>, Value<'a>, Value<'a>, Span),
    /// The last one is where the items come from now.
    Flatten(Before<'a>, Option<Before<'a>>, Span),
    /// Without the first steps at their end.
    Chain(Option<Before<'a>>, Before<'a>),
    Zip(Before<'a>, Before<'a>),
    /// The steps before it until they have run, and their items.
    Reversed(Option<Before<'a>>, std::vec::IntoIter<Value<'a>>),
}

impl<'a> Steps<'a> {
    pub fn of(v: &Value<'a>, span: &Span) -> R<'a, Rc<Self>> {
        let first = match v {
            Value::Steps(steps) => return Ok(steps.clone()),
            Value::List(l) => Step::Items(l.borrow().clone().into_iter()),
            Value::Range(r) => Step::Range(r.0, r.1),
            Value::Map(m) => {
                let pair = |(k, v): &(Value<'a>, Value<'a>)| Value::tuple(vec![k.clone(), v.clone()]);
                Step::Items(m.borrow().entries.iter().map(pair).collect::<Vec<_>>().into_iter())
            }
            Value::Struct(_) | Value::Variant(_) => Step::Next(v.copied(), span.clone()),
            other => return err(span, format!("expected a Vector, found {}", other.type_name())),
        };

        Ok(Steps::new(first, false))
    }

    /// `v.lazy`: a name can keep these steps, and those that follow.
    pub fn lazy(v: &Value<'a>, span: &Span) -> R<'a, Value<'a>> {
        let steps = Steps::of(v, span)?;
        steps.is_lazy.set(true);
        Ok(Value::Steps(steps))
    }

    /// `chain.collect`: what follows takes its items one by one, as those of a Vector.
    pub fn no_longer_lazy(self: Rc<Self>) -> Value<'a> {
        self.is_lazy.set(false);
        Value::Steps(self)
    }

    pub fn is_lazy(&self) -> bool {
        self.is_lazy.get()
    }

    /// The same steps once more, for a chain that only borrows its items.
    pub fn copy(&self) -> Rc<Self> {
        let mut step = self.step.borrow().clone();

        match &mut step {
            Step::Items(_) | Step::Range(..) | Step::Down(..) | Step::Next(..) => {}
            Step::Map(before, ..)
            | Step::Filter(before, ..)
            | Step::FilterMap(before, ..)
            | Step::Enumerate(before, _)
            | Step::Take(before, _)
            | Step::Skip(before, _)
            | Step::StepBy(before, ..)
            | Step::SkipWhile(before, ..)
            | Step::Windows(before, ..)
            | Step::Inspect(before, ..) => *before = before.copy(),
            Step::TakeWhile(before, ..)
            | Step::Chunks(before, _)
            | Step::ChunkBy(before, ..)
            | Step::Reversed(before, _) => {
                *before = before.as_ref().map(|before| before.copy());
            }
            Step::FlatMap(before, _, _, now) => {
                *before = before.copy();
                *now = now.as_ref().map(|now| now.copy());
            }
            Step::Flatten(before, now, _) => {
                *before = before.copy();
                *now = now.as_ref().map(|now| now.copy());
            }
            Step::Scan(before, state, ..) => (*before, *state) = (before.copy(), state.deep_clone()),
            Step::Chain(a, b) => (*a, *b) = (a.as_ref().map(|a| a.copy()), b.copy()),
            Step::Zip(a, b) => (*a, *b) = (a.copy(), b.copy()),
        }

        Steps::new(step, self.is_lazy())
    }

    fn new(step: Step<'a>, is_lazy: bool) -> Rc<Self> {
        Rc::new(Steps { step: RefCell::new(step), is_lazy: Cell::new(is_lazy) })
    }

    /// Only a range knows its last items without the ones before them.
    pub fn reversed(self: Rc<Self>, it: &mut Interp<'a>) -> R<'a, Value<'a>> {
        let range = if let Step::Range(start, end) = &*self.step.borrow() { Some((*start, *end)) } else { None };
        let is_lazy = self.is_lazy();
        let step = match range {
            Some((start, end)) => Step::Down(start, end),
            None if is_lazy => Step::Reversed(Some(self), Vec::new().into_iter()),
            None => Step::Items(self.backwards(it)?),
        };
        Ok(Value::Steps(Steps::new(step, is_lazy)))
    }

    fn backwards(&self, it: &mut Interp<'a>) -> R<'a, std::vec::IntoIter<Value<'a>>> {
        let mut items = self.collect(it)?;
        items.reverse();
        Ok(items.into_iter())
    }

    /// `before.name args`, for the methods that make a step.
    pub fn add(before: Rc<Self>, name: &str, arg: impl FnOnce() -> R<'a, Value<'a>>, span: &Span) -> R<'a, Value<'a>> {
        let is_lazy = before.is_lazy();
        let step = match name {
            "map" => Step::Map(before, arg()?, span.clone()),
            "filter" => Step::Filter(before, arg()?, span.clone()),
            "filter_map" => Step::FilterMap(before, arg()?, span.clone()),
            "flat_map" => Step::FlatMap(before, arg()?, span.clone(), None),
            "enumerate" => Step::Enumerate(before, 0),
            "take" => Step::Take(before, as_count(&arg()?, span)?),
            "skip" => Step::Skip(before, as_count(&arg()?, span)?),
            "step_by" => {
                let step = as_count(&arg()?, span)?;
                if step == 0 {
                    return err(span, "`step_by` needs a step of at least 1");
                }
                Step::StepBy(before, step, false)
            }
            "take_while" => Step::TakeWhile(Some(before), arg()?, span.clone()),
            "skip_while" => Step::SkipWhile(before, Some(arg()?), span.clone()),
            "chunks" | "windows" => {
                let size = as_place(&arg()?, span)?;
                if size == 0 {
                    return err(span, format!("`{name}` needs at least 1 item in a group"));
                }
                match name {
                    "chunks" => Step::Chunks(Some(before), size),
                    _ => Step::Windows(before, size, None, span.clone()),
                }
            }
            "chunk_by" => Step::ChunkBy(Some(before), None, arg()?, span.clone()),
            "inspect" => Step::Inspect(before, arg()?, span.clone()),
            "flatten" => Step::Flatten(before, None, span.clone()),
            "chain" => Step::Chain(Some(before), Steps::of(&arg()?, span)?),
            "zip" => Step::Zip(before, Steps::of(&arg()?, span)?),
            _ => unreachable!("not a step: {name}"),
        };

        Ok(Value::Steps(Steps::new(step, is_lazy)))
    }

    /// `before.scan start f`, the only step with two arguments.
    pub fn scan(before: Rc<Self>, start: Value<'a>, f: Value<'a>, span: &Span) -> Value<'a> {
        let is_lazy = before.is_lazy();
        Value::Steps(Steps::new(Step::Scan(before, start, f, span.clone()), is_lazy))
    }

    /// The next item. It is a value of its own, not one that is shared with
    /// where it comes from.
    pub fn next(&self, it: &mut Interp<'a>) -> R<'a, Option<Value<'a>>> {
        Ok(self.step(it)?.map(|x| x.copied()))
    }

    fn step(&self, it: &mut Interp<'a>) -> R<'a, Option<Value<'a>>> {
        Ok(match &mut *self.step.borrow_mut() {
            Step::Items(items) => items.next(),
            Step::Reversed(before, items) => {
                if let Some(before) = before.take() {
                    *items = before.backwards(it)?;
                }
                items.next()
            }
            Step::Range(start, end) => (start < end).then(|| {
                *start += 1;
                Value::number(*start - 1)
            }),
            Step::Down(start, end) => (start < end).then(|| {
                *end -= 1;
                Value::number(*end)
            }),
            Step::Next(walk, span) => it.next_item(walk, span)?,
            Step::Map(before, f, span) => match before.next(it)? {
                Some(x) => Some(it.apply(f, vec![(None, x)], span)?),
                None => None,
            },
            Step::Filter(before, f, span) => loop {
                let Some(x) = before.next(it)? else { break None };

                if let Value::Bool(true) = it.apply(f, vec![(None, x.clone())], span)? {
                    break Some(x);
                }
            },
            Step::FilterMap(before, f, span) => loop {
                let Some(x) = before.next(it)? else { break None };

                match it.apply(f, vec![(None, x)], span)? {
                    Value::Variant(found) if found.name == "Some" => break Some(found.fields.borrow()[0].clone()),
                    _ => {}
                }
            },
            Step::FlatMap(before, f, span, now) => loop {
                if let Some(items) = now {
                    if let Some(x) = items.next(it)? {
                        break Some(x);
                    }
                }

                let Some(x) = before.next(it)? else {
                    *now = None;
                    break None;
                };
                *now = Some(Steps::of(&it.apply(f, vec![(None, x)], span)?, span)?);
            },
            Step::Enumerate(before, i) => before.next(it)?.map(|x| {
                *i += 1;
                Value::tuple(vec![Value::whole(*i - 1), x])
            }),
            Step::Take(_, 0) => None,
            Step::Take(before, left) => {
                *left -= 1;
                before.next(it)?
            }
            Step::Skip(before, left) => {
                if before.skip(it, std::mem::take(left))? > 0 {
                    return Ok(None);
                }

                before.next(it)?
            }
            Step::StepBy(before, step, started) => {
                if *started && before.skip(it, *step - 1)? > 0 {
                    return Ok(None);
                }
                *started = true;
                before.next(it)?
            }
            Step::TakeWhile(before, test, span) => {
                let Some(from) = before else { return Ok(None) };
                let Some(x) = from.next(it)? else { return Ok(None) };

                if let Value::Bool(true) = it.apply(test, vec![(None, x.clone())], span)? {
                    Some(x)
                } else {
                    *before = None;
                    None
                }
            }
            Step::SkipWhile(before, test, span) => loop {
                let Some(x) = before.next(it)? else { break None };

                if let Some(f) = test {
                    if let Value::Bool(true) = it.apply(f, vec![(None, x.clone())], span)? {
                        continue;
                    }
                }

                *test = None;
                break Some(x);
            },
            Step::Chunks(before, size) => {
                let mut chunk = Vec::new();

                while let Some(from) = before {
                    match from.next(it)? {
                        Some(x) => chunk.push(x),
                        None => *before = None,
                    }

                    if chunk.len() as i64 == *size {
                        break;
                    }
                }

                (!chunk.is_empty()).then(|| Value::list(chunk))
            }
            Step::Windows(before, size, last, span) => {
                let is_first = last.is_none();
                let window = last.get_or_insert_default();

                for _ in 0..if is_first { *size } else { 1 } {
                    let Some(x) = before.next(it)? else { return Ok(None) };
                    window.push(x);
                }

                if !is_first {
                    window.remove(0);
                }

                Some(it.window(window, span)?)
            }
            Step::ChunkBy(before, start, same, span) => {
                let Some(first) = (match start.take() {
                    Some(x) => Some(x),
                    None => match before {
                        Some(from) => from.next(it)?,
                        None => None,
                    },
                }) else {
                    *before = None;
                    return Ok(None);
                };
                let mut run = vec![first];

                while let Some(from) = before {
                    let Some(x) = from.next(it)? else {
                        *before = None;
                        break;
                    };
                    let last = run.last().expect("a run has an item").clone();

                    if let Value::Bool(true) = it.apply(same, vec![(None, last), (None, x.clone())], span)? {
                        run.push(x);
                    } else {
                        *start = Some(x);
                        break;
                    }
                }

                Some(Value::list(run))
            }
            Step::Inspect(before, f, span) => match before.next(it)? {
                Some(x) => {
                    it.apply(f, vec![(None, x.clone())], span)?;
                    Some(x)
                }
                None => None,
            },
            Step::Scan(before, state, f, span) => match before.next(it)? {
                Some(x) => {
                    let last = std::mem::replace(state, Value::Unit);
                    let made = it.apply(f, vec![(None, last), (None, x)], span)?;
                    let (next, x) = made.pair().expect("the checker knows that it is a pair");
                    *state = next;
                    Some(x)
                }
                None => None,
            },
            Step::Flatten(before, now, span) => loop {
                if let Some(items) = now {
                    if let Some(x) = items.next(it)? {
                        break Some(x);
                    }
                }

                let Some(x) = before.next(it)? else {
                    *now = None;
                    break None;
                };

                match x {
                    Value::Variant(found) if found.name == "Some" => break Some(found.fields.borrow()[0].clone()),
                    Value::Variant(found) if found.name == "None" => {}
                    x => *now = Some(Steps::of(&x, span)?),
                }
            },
            Step::Chain(first, then) => {
                if let Some(from) = first {
                    if let Some(x) = from.next(it)? {
                        return Ok(Some(x));
                    }

                    *first = None;
                }

                then.next(it)?
            }
            Step::Zip(a, b) => match a.next(it)? {
                Some(x) => b.next(it)?.map(|y| Value::tuple(vec![x, y])),
                None => None,
            },
        })
    }

    pub fn count(&self, it: &mut Interp<'a>) -> R<'a, usize> {
        Ok(usize::MAX - self.skip(it, usize::MAX)?)
    }

    /// Goes past so many items, and gives how many are missing for that. A range jumps: it can have
    /// more than anybody can count.
    fn skip(&self, it: &mut Interp<'a>, count: usize) -> R<'a, usize> {
        // Then nobody asks the steps before for anything, as in Rust.
        if count == 0 {
            return Ok(0);
        }

        let most = |start: i128, end: i128| (count as i128).min(end.saturating_sub(start)).max(0);

        match &mut *self.step.borrow_mut() {
            Step::Range(start, end) => {
                let gone = most(*start, *end);
                *start += gone;
                return Ok(count - gone as usize);
            }
            Step::Down(start, end) => {
                let gone = most(*start, *end);
                *end -= gone;
                return Ok(count - gone as usize);
            }
            Step::Chain(first, then) => {
                let missing = first.as_ref().map_or(Ok(count), |first| first.skip(it, count))?;

                if missing == 0 {
                    return Ok(0);
                }

                *first = None;
                return then.skip(it, missing);
            }
            Step::Enumerate(before, i) => {
                let missing = before.skip(it, count)?;
                *i += count - missing;
                return Ok(missing);
            }
            Step::Take(before, left) => {
                let wanted = count.min(*left);
                let missing = before.skip(it, wanted)?;
                *left -= wanted;
                return Ok(count - wanted + missing);
            }
            Step::Skip(before, first) => {
                let missing = before.skip(it, std::mem::take(first))?;
                return if missing == 0 { before.skip(it, count) } else { Ok(count) };
            }
            _ => {}
        }

        for gone in 0..count {
            if self.next(it)?.is_none() {
                return Ok(count - gone);
            }
        }

        Ok(0)
    }

    pub fn collect(&self, it: &mut Interp<'a>) -> R<'a, Vec<Value<'a>>> {
        let mut all = Vec::new();

        while let Some(x) = self.next(it)? {
            all.push(x);
        }

        Ok(all)
    }
}
