//! The steps of a chain such as `xs.filter f |> .map g |> .sum`. As in a built
//! program, each item goes through all of them before the next one starts.

use super::{as_place, err, Span};
use crate::eval::{Interp, R};
use crate::value::Value;
use std::cell::RefCell;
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
            | "take_while"
            | "skip_while"
            | "chunks"
            | "windows"
            | "zip"
            | "iter"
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

pub struct Steps<'a>(RefCell<Step<'a>>);
type Before<'a> = Rc<Steps<'a>>;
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
    Enumerate(Before<'a>, i64),
    Take(Before<'a>, i64),
    Skip(Before<'a>, i64),
    /// Without the step before it at the end.
    TakeWhile(Option<Before<'a>>, Value<'a>, Span),
    /// Without the test when an item didn't pass it.
    SkipWhile(Before<'a>, Option<Value<'a>>, Span),
    /// Without the step before it at the end.
    Chunks(Option<Before<'a>>, i64),
    /// The last one is the window before.
    Windows(Before<'a>, i64, Option<Vec<Value<'a>>>),
    Zip(Before<'a>, Before<'a>),
}

impl<'a> Steps<'a> {
    pub fn of(v: &Value<'a>, span: &Span) -> R<'a, Rc<Self>> {
        let first = match v {
            Value::Steps(steps) => return Ok(steps.clone()),
            Value::List(l) => Step::Items(l.borrow().clone().into_iter()),
            Value::Range(r) => Step::Range(r.0, r.1),
            Value::Struct(_) | Value::Variant(_) => Step::Next(v.copied(), span.clone()),
            other => return err(span, format!("expected a Vector, found {}", other.type_name())),
        };

        Ok(Rc::new(Steps(RefCell::new(first))))
    }

    /// Only a range knows its last items without the ones before them.
    pub fn reversed(&self, it: &mut Interp<'a>) -> R<'a, Value<'a>> {
        let range = if let Step::Range(start, end) = &*self.0.borrow() { Some((*start, *end)) } else { None };
        let step = match range {
            Some((start, end)) => Step::Down(start, end),
            None => {
                let mut items = self.collect(it)?;
                items.reverse();
                Step::Items(items.into_iter())
            }
        };
        Ok(Value::Steps(Rc::new(Steps(RefCell::new(step)))))
    }

    /// `before.name args`, for the methods that make a step.
    pub fn add(before: Rc<Self>, name: &str, arg: impl FnOnce() -> R<'a, Value<'a>>, span: &Span) -> R<'a, Value<'a>> {
        let step = match name {
            "map" => Step::Map(before, arg()?, span.clone()),
            "filter" => Step::Filter(before, arg()?, span.clone()),
            "filter_map" => Step::FilterMap(before, arg()?, span.clone()),
            "flat_map" => Step::FlatMap(before, arg()?, span.clone(), None),
            "enumerate" => Step::Enumerate(before, 0),
            "take" => Step::Take(before, as_place(&arg()?, span)?),
            "skip" => Step::Skip(before, as_place(&arg()?, span)?),
            "take_while" => Step::TakeWhile(Some(before), arg()?, span.clone()),
            "skip_while" => Step::SkipWhile(before, Some(arg()?), span.clone()),
            "chunks" | "windows" => {
                let size = as_place(&arg()?, span)?;
                if size == 0 {
                    return err(span, format!("`{name}` needs at least 1 item in a group"));
                }
                match name {
                    "chunks" => Step::Chunks(Some(before), size),
                    _ => Step::Windows(before, size, None),
                }
            }
            "zip" => Step::Zip(before, Steps::of(&arg()?, span)?),
            _ => unreachable!("not a step: {name}"),
        };

        Ok(Value::Steps(Rc::new(Steps(RefCell::new(step)))))
    }

    /// The next item. It is a value of its own, not one that is shared with
    /// where it comes from.
    pub fn next(&self, it: &mut Interp<'a>) -> R<'a, Option<Value<'a>>> {
        Ok(self.step(it)?.map(|x| x.copied()))
    }

    fn step(&self, it: &mut Interp<'a>) -> R<'a, Option<Value<'a>>> {
        Ok(match &mut *self.0.borrow_mut() {
            Step::Items(items) => items.next(),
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
                Value::tuple(vec![Value::Int(*i - 1), x])
            }),
            Step::Take(_, 0) => None,
            Step::Take(before, left) => {
                *left -= 1;
                before.next(it)?
            }
            Step::Skip(before, left) => {
                while *left > 0 {
                    *left -= 1;

                    if before.next(it)?.is_none() {
                        *left = 0;
                        return Ok(None);
                    }
                }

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
            Step::Windows(before, size, last) => {
                let is_first = last.is_none();
                let window = last.get_or_insert_default();

                for _ in 0..if is_first { *size } else { 1 } {
                    let Some(x) = before.next(it)? else { return Ok(None) };
                    window.push(x);
                }

                if !is_first {
                    window.remove(0);
                }

                Some(Value::list(window.iter().map(Value::copied).collect()))
            }
            Step::Zip(a, b) => match a.next(it)? {
                Some(x) => b.next(it)?.map(|y| Value::tuple(vec![x, y])),
                None => None,
            },
        })
    }

    pub fn collect(&self, it: &mut Interp<'a>) -> R<'a, Vec<Value<'a>>> {
        let mut all = Vec::new();

        while let Some(x) = self.next(it)? {
            all.push(x);
        }

        Ok(all)
    }
}
