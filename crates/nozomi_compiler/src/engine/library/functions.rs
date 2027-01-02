//! What goes through the items of something with a function: `find`, `fold`, `max_by`, `sort_by`.

use super::super::functions::Given;
use super::super::run::{Machine, Out};
use super::super::steps::Do;
use super::super::value::{another_type, Value};
use super::super::walk::Walk;
use super::items::walk;
use super::steps::{fun, look};
use super::{capped, Gives};
use crate::builtins::sorted;
use std::cmp::Ordering;

// ---- a question about the items

pub fn items_any(m: &mut Machine, of: &Do) -> Gives {
    let (mut walk, test) = (walk(m, of)?, fun(m, of, 1)?);

    while let Some(item) = walk.next(m)? {
        if test.test(m, [item])? {
            return Ok(Value::Bool(true));
        }
    }

    Ok(Value::Bool(false))
}
pub fn items_all(m: &mut Machine, of: &Do) -> Gives {
    let (mut walk, test) = (walk(m, of)?, fun(m, of, 1)?);

    while let Some(item) = walk.next(m)? {
        if !test.test(m, [item])? {
            return Ok(Value::Bool(false));
        }
    }

    Ok(Value::Bool(true))
}
pub fn items_find(m: &mut Machine, of: &Do) -> Gives {
    let (mut walk, test) = (walk(m, of)?, look(m, of, 1)?);

    while let Some(item) = walk.next(m)? {
        let (item, passes) = test.test(m, item)?;

        if passes {
            return Ok(Value::option(Some(item), of.is_bare));
        }
    }

    Ok(Value::option(None, of.is_bare))
}
pub fn items_position(m: &mut Machine, of: &Do) -> Gives {
    let (mut walk, test) = (walk(m, of)?, look(m, of, 1)?);
    let mut place = 0;

    while let Some(item) = walk.next(m)? {
        if test.test(m, item)?.1 {
            return Ok(Value::option(Some(Value::size(place)), of.is_bare));
        }

        place += 1;
    }

    Ok(Value::option(None, of.is_bare))
}

// ---- one value of all of them

pub fn items_fold(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let mut all = of.given[1].value(m)?;
    let fun = fun(m, of, 2)?;

    while let Some(item) = walk.next(m)? {
        all = fun.call(m, [all, item])?;
    }

    Ok(all)
}
pub fn items_reduce(m: &mut Machine, of: &Do) -> Gives {
    let (mut walk, fun) = (walk(m, of)?, fun(m, of, 1)?);
    let Some(mut all) = walk.next(m)? else { return Ok(Value::option(None, of.is_bare)) };

    while let Some(item) = walk.next(m)? {
        all = fun.call(m, [all, item])?;
    }

    Ok(Value::option(Some(all), of.is_bare))
}
pub fn items_partition(m: &mut Machine, of: &Do) -> Gives {
    let (mut walk, test) = (walk(m, of)?, look(m, of, 1)?);
    let (mut passed, mut failed) = (Vec::new(), Vec::new());

    while let Some(item) = walk.next(m)? {
        let (item, passes) = test.test(m, item)?;
        if passes { &mut passed } else { &mut failed }.push(item);
    }

    Ok(Value::pair(Value::many(passed), Value::many(failed), of.ends))
}

// ---- the best ones

pub fn items_max_with(m: &mut Machine, of: &Do) -> Gives {
    best_with(m, of, true)
}
pub fn items_min_with(m: &mut Machine, of: &Do) -> Gives {
    best_with(m, of, false)
}
/// The function gets the new item first for `max_with`, and the best one until then for `min_with`.
fn best_with(m: &mut Machine, of: &Do, is_max: bool) -> Gives {
    let (mut walk, order) = (walk(m, of)?, look(m, of, 1)?);
    let Some(mut best) = walk.next(m)? else { return Ok(Value::option(None, of.is_bare)) };

    while let Some(item) = walk.next(m)? {
        let (a, b) = if is_max { (item, best) } else { (best, item) };
        let (a, b, order) = order.both(m, a, b)?;
        let (item, old) = if is_max { (a, b) } else { (b, a) };
        best = if order.int() > 0 { item } else { old };
    }

    Ok(Value::option(Some(best), of.is_bare))
}

pub fn items_max_by(m: &mut Machine, of: &Do) -> Gives {
    best_by(m, of, Ordering::Greater)
}
pub fn items_min_by(m: &mut Machine, of: &Do) -> Gives {
    best_by(m, of, Ordering::Less)
}
/// Each key is worked out once.
fn best_by(m: &mut Machine, of: &Do, better: Ordering) -> Gives {
    let (mut walk, key) = (walk(m, of)?, look(m, of, 1)?);
    let Some(first) = walk.next(m)? else { return Ok(Value::option(None, of.is_bare)) };
    let mut best = key.value(m, first)?;

    while let Some(item) = walk.next(m)? {
        let new = key.value(m, item)?;

        if in_order(m, of, &new.1, &best.1)? == better {
            best = new;
        }
    }

    Ok(Value::option(Some(best.0), of.is_bare))
}
/// Two keys.
fn in_order(m: &mut Machine, of: &Do, a: &Value, b: &Value) -> Result<Ordering, Out> {
    Ok(m.order(a, b, [of.made; 2], of.at)?.unwrap_or(Ordering::Equal))
}
/// The largest keys first, and of equal ones those that come first.
pub fn items_top_by(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let count = capped(of.given[1].int(m)?);
    let key = look(m, of, 2)?;
    let mut best: Vec<(Value, Value)> = Vec::new();

    while let Some(item) = walk.next(m)? {
        let new = key.value(m, item)?;
        add_to_best(m, of, &mut best, new, count)?;
    }

    Ok(Value::many(best.into_iter().map(|(item, _)| item).collect()))
}
/// The pairs with the largest values.
pub fn items_top_values(m: &mut Machine, of: &Do) -> Gives {
    let mut walk = walk(m, of)?;
    let count = capped(of.given[1].int(m)?);
    let mut best: Vec<(Value, Value)> = Vec::new();

    while let Some(pair) = walk.next(m)? {
        let Ok([key, value]) = <[Value; 2]>::try_from(pair.into_many()) else { another_type() };
        add_to_best(m, of, &mut best, (key, value), count)?;
    }

    Ok(Value::many(best.into_iter().map(|(key, value)| Value::many(vec![key, value])).collect()))
}
fn add_to_best(
    m: &mut Machine,
    of: &Do,
    best: &mut Vec<(Value, Value)>,
    new: (Value, Value),
    count: usize,
) -> Result<(), Out> {
    // Most items aren't among the best.
    if best.len() >= count {
        let Some(last) = best.last() else { return Ok(()) };

        if in_order(m, of, &new.1, &last.1)? != Ordering::Greater {
            return Ok(());
        }
    }

    let mut place = best.len();

    while place > 0 && in_order(m, of, &new.1, &best[place - 1].1)? == Ordering::Greater {
        place -= 1;
    }

    best.insert(place, new);
    best.truncate(count);
    Ok(())
}

// ---- where the keys can borrow from the items, those have a place while the keys are there

/// Keeps the items on the stack, and gives the key of each one with its number.
fn with_keys<R>(
    m: &mut Machine,
    of: &Do,
    key: usize,
    items: Vec<Value>,
    choose: impl FnOnce(&mut Machine, Vec<(Value, Value)>) -> Result<R, Out>,
) -> Result<(Vec<Value>, R), Out> {
    let key = fun(m, of, key)?;
    let (items, chosen) = m.while_lent(Value::many(items), |m, list| {
        let keys = keys_of(m, of, &list, &key)?;
        choose(m, keys)
    })?;
    Ok((items.into_many(), chosen))
}
fn keys_of(m: &mut Machine, of: &Do, list: &Value, key: &Given) -> Result<Vec<(Value, Value)>, Out> {
    let count = m.length(list);
    let mut keys = Vec::with_capacity(count);

    for i in 0..count {
        let item = m.part(list, i as u32, of.form);
        keys.push((Value::size(i), key.call(m, [item])?));
    }

    Ok(keys)
}
fn all(m: &mut Machine, mut walk: Box<Walk>) -> Result<Vec<Value>, Out> {
    let mut items = Vec::new();

    while let Some(item) = walk.next(m)? {
        items.push(item);
    }

    Ok(items)
}

pub fn items_max_by_lent(m: &mut Machine, of: &Do) -> Gives {
    best_by_lent(m, of, Ordering::Greater)
}
pub fn items_min_by_lent(m: &mut Machine, of: &Do) -> Gives {
    best_by_lent(m, of, Ordering::Less)
}
fn best_by_lent(m: &mut Machine, of: &Do, better: Ordering) -> Gives {
    let walk = walk(m, of)?;
    let items = all(m, walk)?;
    let (mut items, place) = with_keys(m, of, 1, items, |m, keys| {
        let mut keys = keys.into_iter();
        let Some(mut best) = keys.next() else { return Ok(None) };

        for new in keys {
            if in_order(m, of, &new.1, &best.1)? == better {
                best = new;
            }
        }

        Ok(Some(best.0.int() as usize))
    })?;
    Ok(Value::option(place.map(|place| items.swap_remove(place)), of.is_bare))
}
pub fn items_top_by_lent(m: &mut Machine, of: &Do) -> Gives {
    let walk = walk(m, of)?;
    let items = all(m, walk)?;
    let (mut items, places) = with_keys(m, of, 2, items, |m, keys| {
        let count = capped(of.given[1].int(m)?);
        let mut best = Vec::new();

        for new in keys {
            add_to_best(m, of, &mut best, new, count)?;
        }

        Ok(best)
    })?;
    let items = places.into_iter().map(|(place, _)| std::mem::take(&mut items[place.int() as usize]));
    Ok(Value::many(items.collect()))
}

// ---- sorting

/// Each key is worked out once, and items with equal keys keep their order.
pub fn vector_sort_by(m: &mut Machine, of: &Do) -> Gives {
    let (list, key) = (of.given[0].value(m)?, fun(m, of, 1)?);
    let mut keys = keys_of(m, of, &list, &key)?;

    match m.sorts_unsigned(of.made, keys.first().map(|key| &key.1)) {
        Some(true) => keys.sort_by_key(|key| key.1.int() as u64),
        Some(false) => keys.sort_by_key(|key| key.1.int()),
        None => keys = sorted(keys, &mut |a, b| in_order(m, of, &a.1, &b.1))?,
    }

    let places = keys.into_iter().map(|key| key.0.int() as usize).collect();
    m.put_in_order(&list, places);
    Ok(Value::Empty)
}
pub fn vector_sort_with(m: &mut Machine, of: &Do) -> Gives {
    let (list, order) = (of.given[0].value(m)?, fun(m, of, 1)?);
    let places = sorted((0..m.length(&list)).collect(), &mut |a: &usize, b: &usize| {
        let both = [*a, *b].map(|i| m.part(&list, i as u32, of.form));
        Ok(order.call(m, both)?.int().cmp(&0))
    })?;
    m.put_in_order(&list, places);
    Ok(Value::Empty)
}
