//! What goes through all items of something: a Vector, a range, the words of a text.

use super::super::numbers::{self, NOT_IN_ORDER};
use super::super::run::{Machine, Out};
use super::super::steps::{Do, Math};
use super::super::value::{another_type, Value};
use super::super::walk::Walk;
use super::super::wide::{self, Numbers};
use super::Gives;
use std::cmp::Ordering;

pub(super) fn walk(m: &mut Machine, of: &Do) -> Result<Box<Walk>, Out> {
    Ok(Walk::of(of.given[0].value(m)?))
}

// ---- what can be walked through

pub fn items_copied(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    Ok(m.items_of(list, true))
}
/// A borrow of something small is a copy of it.
pub fn items_borrowed(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    Ok(m.items_of(list, m.code.is_small[of.form as usize]))
}
pub fn items_range(m: &mut Machine, of: &Do) -> Gives {
    let range = of.given[0].value(m)?;

    if of.from.is_wide() {
        let (at, end) = m.wide_ends(&range);
        return Ok(Value::Walk(Box::new(Walk::CountWide(Box::new(Numbers { at, end, width: of.from })))));
    }

    let (at, end) = m.ends(&range);
    Ok(Value::Walk(Box::new(Walk::Count { at, end, is_unsigned: of.from.is_unsigned() })))
}

// ---- what is made of them

pub fn items_collect(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let mut all = Vec::with_capacity(walk.size().unwrap_or(0));

    while let Some(item) = walk.next(m)? {
        all.push(item);
    }

    Ok(Value::many(all))
}
pub fn items_count(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let count = match walk.size() {
        Some(count) => count as u64,
        None => u64::MAX - walk.skip(m, u64::MAX)?,
    };
    Ok(Value::Int(count as i64))
}
pub fn items_sum(m: &mut Machine, of: &Do) -> Gives {
    all_together(m, of, Math::Add, 0)
}
pub fn items_product(m: &mut Machine, of: &Do) -> Gives {
    all_together(m, of, Math::Mul, 1)
}
fn all_together(m: &mut Machine, of: &Do, math: Math, start: i64) -> Gives {
    let mut walk = walk(m, of)?;

    if of.width.is_wide() {
        let mut n = i128::from(start);

        while let Some(item) = walk.next(m)? {
            n = wide::whole(math, of.width, n, item.wide()).map_err(|why| m.stop(of.at, why))?;
        }

        return Ok(Value::of_wide(n));
    }

    let mut n = start;

    while let Some(item) = walk.next(m)? {
        n = numbers::whole(math, of.width, n, item.int()).map_err(|why| m.stop(of.at, why))?;
    }

    Ok(Value::Int(n))
}
pub fn floats_sum(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let mut sum = 0.0;

    while let Some(item) = walk.next(m)? {
        sum += item.float();
    }

    Ok(Value::Float(sum))
}
pub fn floats_product(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let mut product = 1.0;

    while let Some(item) = walk.next(m)? {
        product *= item.float();
    }

    Ok(Value::Float(product))
}
pub fn singles_sum(m: &mut Machine, of: &Do) -> Gives {
    singles_together(m, of, 0.0, |a, b| a + b)
}
pub fn singles_product(m: &mut Machine, of: &Do) -> Gives {
    singles_together(m, of, 1.0, |a, b| a * b)
}
fn singles_together(m: &mut Machine, of: &Do, start: f32, math: fn(f32, f32) -> f32) -> Gives {
    let mut walk = walk(m, of)?;
    let mut all = start;

    while let Some(item) = walk.next(m)? {
        all = math(all, item.float() as f32);
    }

    Ok(Value::Single(all))
}
pub fn items_max(m: &mut Machine, of: &Do) -> Gives {
    best(m, of, Ordering::Greater)
}
pub fn items_min(m: &mut Machine, of: &Do) -> Gives {
    best(m, of, Ordering::Less)
}
/// The first one that no other is better than.
fn best(m: &mut Machine, of: &Do, better: Ordering) -> Gives {
    let mut walk = walk(m, of)?;
    let Some(mut best) = walk.next(m)? else { return Ok(Value::option(None, of.is_bare)) };

    while let Some(item) = walk.next(m)? {
        match m.order(&item, &best, [of.form; 2], of.at)? {
            Some(order) if order == better => best = item,
            Some(_) => {}
            None => return Err(m.stop(of.at, NOT_IN_ORDER)),
        }
    }

    Ok(Value::option(Some(best), of.is_bare))
}
pub fn items_join(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let between = of.given[1].value(m)?;
    let between = m.with_text(&between, str::to_string);
    let mut text = String::new();
    let mut is_first = true;

    while let Some(item) = walk.next(m)? {
        if !std::mem::replace(&mut is_first, false) {
            text.push_str(&between);
        }

        m.display(&item, of.form, &mut text);
        m.was_room(of.at)?;
    }

    Ok(Value::text(text))
}
/// All values, or the first error.
pub fn items_all_ok(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let mut all = Vec::new();

    while let Some(item) = walk.next(m)? {
        match item.into_result() {
            Ok(value) => all.push(value),
            Err(error) => {
                // What is left in there ends first.
                std::mem::drop(walk);
                return Ok(Value::variant(super::super::value::ERR, vec![error]));
            }
        }
    }

    Ok(Value::result(Ok(Value::many(all))))
}
/// All values, or `None` if one is missing. An Option of a Vector is always bare.
pub fn items_all_some(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let mut all = Vec::new();

    while let Some(item) = walk.next(m)? {
        match item.into_option(of.is_bare) {
            Some(value) => all.push(value),
            None => {
                std::mem::drop(walk);
                return Ok(Value::Empty);
            }
        }
    }

    Ok(Value::many(all))
}
pub fn items_unzip(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let (mut firsts, mut seconds) = (Vec::new(), Vec::new());

    while let Some(pair) = walk.next(m)? {
        let mut pair = pair.into_many().into_iter();
        let (Some(first), Some(second)) = (pair.next(), pair.next()) else { another_type() };
        firsts.push(first);
        seconds.push(second);
    }

    Ok(Value::pair(Value::many(firsts), Value::many(seconds), of.ends))
}

// ---- one of them

pub fn items_is_empty(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(walk(m, of)?.next(m)?.is_none()))
}
pub fn items_first(m: &mut Machine, of: &Do) -> Gives {
    let first = walk(m, of)?.next(m)?;
    Ok(Value::option(first, of.is_bare))
}
pub fn items_last(m: &mut Machine, of: &Do) -> Gives {
    let last = walk(m, of)?.next_back(m)?;
    Ok(Value::option(last, of.is_bare))
}
/// The last one of what can only be walked through from its start.
pub fn steps_last(m: &mut Machine, of: &Do) -> Gives {
    let walk = walk(m, of)?;
    Ok(Value::option(last_of(m, *walk)?, of.is_bare))
}
fn last_of(m: &mut Machine, mut walk: Walk) -> Result<Option<Value>, Out> {
    // The last one of the first part stays until the second part is through.
    if let Walk::Chain(first, second) = walk {
        let before = first.map_or(Ok(None), |first| last_of(m, *first))?;
        return Ok(last_of(m, *second)?.or(before));
    }

    let mut last = None;

    while let Some(item) = walk.next(m)? {
        last = Some(item);
    }

    Ok(last)
}
pub fn items_get(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let i = of.given[1].int(m)? as u64;

    let is_there = walk.skip(m, i)? == 0;
    let item = if is_there { walk.next(m)? } else { None };
    Ok(Value::option(item, of.is_bare))
}
pub fn items_contains(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let wanted = of.given[1].value(m)?;

    while let Some(item) = walk.next(m)? {
        if m.same(&item, &wanted, [of.form; 2], of.at)? {
            return Ok(Value::Bool(true));
        }
    }

    Ok(Value::Bool(false))
}
