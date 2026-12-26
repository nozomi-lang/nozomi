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
            | "enumerate"
            | "take"
            | "skip"
            | "zip"
            | "iter"
            | "collect"
            | "len"
            | "count"
            | "sum"
            | "max"
            | "min"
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
    /// A value with a `next`.
    Next(Value<'a>, Span),
    Map(Before<'a>, Value<'a>, Span),
    Filter(Before<'a>, Value<'a>, Span),
    Enumerate(Before<'a>, i64),
    Take(Before<'a>, i64),
    Skip(Before<'a>, i64),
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

    /// `before.name args`, for the methods that make a step.
    pub fn add(before: Rc<Self>, name: &str, arg: impl FnOnce() -> R<'a, Value<'a>>, span: &Span) -> R<'a, Value<'a>> {
        let step = match name {
            "map" => Step::Map(before, arg()?, span.clone()),
            "filter" => Step::Filter(before, arg()?, span.clone()),
            "enumerate" => Step::Enumerate(before, 0),
            "take" => Step::Take(before, as_place(&arg()?, span)?),
            "skip" => Step::Skip(before, as_place(&arg()?, span)?),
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
