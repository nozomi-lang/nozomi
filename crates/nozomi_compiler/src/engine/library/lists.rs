//! Vectors, and parts of them.

use super::super::place::out_of_bounds;
use super::super::run::{Machine, Out};
use super::super::steps::Do;
use super::super::value::Value;
use super::super::walk::Walk;
use super::{room_for, Gives};
use std::cmp::Ordering;

pub fn len(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    Ok(Value::size(m.length(&list)))
}
pub fn is_empty(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    Ok(Value::Bool(m.length(&list) == 0))
}

// ---- making one

pub fn vector_new(_: &mut Machine, _: &Do) -> Gives {
    Ok(Value::many(vec![]))
}
pub fn vector_with_capacity(m: &mut Machine, of: &Do) -> Gives {
    let count = of.given[0].int(m)? as u64;
    Ok(Value::many(room_for(m, count, of.at)?))
}
/// `Vector.filled count item`
pub fn vector_filled(m: &mut Machine, of: &Do) -> Gives {
    let count = of.given[0].int(m)? as u64;
    let item = of.given[1].value(m)?;
    let mut items = room_for(m, count, of.at)?;

    for _ in 0..count {
        items.push(m.clone_of(&item, of.form, of.at)?);
    }

    Ok(Value::many(items))
}

// ---- changing one

pub fn vector_push(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let item = of.given[1].value(m)?;
    m.change_items(&list, |items| items.push(item));
    Ok(Value::Empty)
}
pub fn vector_pop(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let last = m.change_items(&list, Vec::pop);
    Ok(Value::option(last, of.is_bare))
}
/// A borrow of the last item, to change it.
pub fn vector_last_mut(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let last = m.length(&list).checked_sub(1).and_then(|i| m.lent_item(&list, i as u32));
    Ok(Value::option(last, of.is_bare))
}
/// The same, where the items are such borrows themselves.
pub fn vector_last_held(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let last = m.length(&list).checked_sub(1).and_then(|i| m.item(&list, i as u32));
    Ok(Value::option(last, of.is_bare))
}
pub fn vector_insert(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let i = of.given[1].int(m)? as u64;
    let item = of.given[2].value(m)?;
    let length = m.length(&list);

    if i > length as u64 {
        return Err(m.stop(of.at, format!("insert {}", out_of_bounds(i, length))));
    }

    m.change_items(&list, |items| items.insert(i as usize, item));
    Ok(Value::Empty)
}
pub fn vector_remove(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let i = index(m, of, 1, &list)?;
    Ok(m.change_items(&list, |items| items.remove(i)))
}
/// An index in this list.
fn index(m: &mut Machine, of: &Do, n: usize, list: &Value) -> Result<usize, Out> {
    let i = of.given[n].int(m)? as u64;
    check(m, of, i, list)
}
fn check(m: &mut Machine, of: &Do, i: u64, list: &Value) -> Result<usize, Out> {
    let length = m.length(list);

    if i >= length as u64 {
        return Err(m.stop(of.at, out_of_bounds(i, length)));
    }

    Ok(i as usize)
}
pub fn vector_swap(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let (i, j) = (of.given[1].int(m)? as u64, of.given[2].int(m)? as u64);
    let (i, j) = (check(m, of, i, &list)?, check(m, of, j, &list)?);
    m.change_part(&list, |items| items.swap(i, j));
    Ok(Value::Empty)
}
pub fn vector_reverse(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    m.change_part(&list, <[Value]>::reverse);
    Ok(Value::Empty)
}
/// Moves an item of a Heap up to where it belongs, as `rise` in `std/core/vector.nz`.
pub fn vector_rise(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let start = of.given[1].int(m)? as usize;
    rise(m, of, &list, start)
}
fn rise(m: &mut Machine, of: &Do, list: &Value, mut i: usize) -> Gives {
    while i > 0 {
        let parent = (i - 1) / 2;

        if !is_larger(m, of, list, [i, parent])? {
            break;
        }

        m.change_part(list, |items| items.swap(i, parent));
        i = parent;
    }

    Ok(Value::Empty)
}
/// Moves the first item of a Heap down to where it belongs, as `sink` there does: all the way down
/// first, and then back up a little.
pub fn vector_sink(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let (mut i, mut child, length) = (0, 1, m.length(&list));

    while child < length {
        if child + 1 < length && is_larger(m, of, &list, [child + 1, child])? {
            child += 1;
        }

        m.change_part(&list, |items| items.swap(i, child));
        i = child;
        child = i * 2 + 1;
    }

    rise(m, of, &list, i)
}
fn is_larger(m: &mut Machine, of: &Do, list: &Value, places: [usize; 2]) -> Result<bool, Out> {
    let [a, b] = places.map(|i| m.part(list, i as u32, of.form));
    Ok(m.order(&a, &b, [of.form; 2], of.at)? == Some(Ordering::Greater))
}
pub fn part_fill(m: &mut Machine, of: &Do) -> Gives {
    let (list, item) = (of.given[0].value(m)?, of.given[1].value(m)?);

    for i in 0..m.length(&list) {
        let item = m.clone_of(&item, of.form, of.at)?;
        m.change_part(&list, |items| items[i] = item);
    }

    Ok(Value::Empty)
}
/// The items of the second Vector move to the end of the first one.
pub fn vector_extend(m: &mut Machine, of: &Do) -> Gives {
    let (list, more) = (of.given[0].value(m)?, of.given[1].value(m)?);
    let mut more = m.change_items(&more, std::mem::take);
    m.change_items(&list, |items| items.append(&mut more));
    Ok(Value::Empty)
}
pub fn vector_split_off(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let i = of.given[1].int(m)? as u64;
    let length = m.length(&list);

    if i > length as u64 {
        return Err(m.stop(of.at, out_of_bounds(i, length)));
    }

    Ok(Value::many(m.change_items(&list, |items| items.split_off(i as usize))))
}

// ---- a part of one

/// Both places of a range in a list of this length.
fn places(m: &mut Machine, of: &Do, length: usize) -> Result<(usize, usize), Out> {
    let range = of.given[1].value(m)?;
    let (start, end) = match range {
        // `2..`
        Value::Int(start) => (start as u64, length as u64),
        range => {
            let (start, end) = m.ends(&range);
            (start as u64, end as u64)
        }
    };

    if start > end || end > length as u64 {
        return Err(m.stop(of.at, format!("the range {start}..{end} is out of bounds for length {length}")));
    }

    Ok((start as usize, end as usize))
}
/// `&xs[2..5]`, which is a borrow.
pub fn vector_part(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let length = m.length(&list);
    let (start, end) = places(m, of, length)?;
    Ok(m.lent_part(&list, start, end))
}
/// The same of a Vector that nobody else has.
pub fn vector_cut(m: &mut Machine, of: &Do) -> Gives {
    let mut items = of.given[0].value(m)?.into_many();
    let (start, end) = places(m, of, items.len())?;
    items.truncate(end);
    Ok(Value::many(if start == 0 { items } else { items.split_off(start) }))
}
/// Copies of some items.
pub fn vector_slice(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let length = m.length(&list);
    let (start, end) = places(m, of, length)?;
    let copies = m.with_items(&list, |items| items[start..end].iter().map(Value::copy).collect());
    m.was_room(of.at)?;
    Ok(Value::many(copies))
}
/// `[first, rest.., last]`: without so many items at the start, and so many at the end.
pub fn rest(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    let (before, after) = (of.given[1].int(m)? as usize, of.given[2].int(m)? as usize);
    let length = m.length(&list);
    Ok(m.lent_part(&list, before, length - after))
}

// ---- looking for an item, and sorting

pub fn vector_contains(m: &mut Machine, of: &Do) -> Gives {
    let (list, item) = (of.given[0].value(m)?, of.given[1].value(m)?);
    let mut items = Walk::of(m.items_of(list, m.code.is_small[of.form as usize]));

    while let Some(next) = items.next(m)? {
        if m.same(&next, &item, [of.form; 2], of.at)? {
            return Ok(Value::Bool(true));
        }
    }

    Ok(Value::Bool(false))
}
/// Items that are the same keep their order.
pub fn vector_sort(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;

    if m.code.has_own[of.form as usize] {
        return sort_by_own(m, of, &list);
    }

    // They are outside while they are sorted. Nothing in them can be a borrow of another one.
    let mut items = m.change_part(&list, |items| items.iter_mut().map(std::mem::take).collect::<Vec<_>>());

    match m.sorts_unsigned(of.form, items.first()) {
        Some(true) => items.sort_unstable_by_key(|n| n.int() as u64),
        Some(false) => items.sort_unstable_by_key(Value::int),
        None => items.sort_by(|a, b| m.order_of(a, b, [of.form; 2]).unwrap_or(Ordering::Equal)),
    }

    m.change_part(&list, |places| places.iter_mut().zip(items).for_each(|(place, item)| *place = item));
    m.was_room(of.at)?;
    Ok(Value::Empty)
}
/// A type has its own `impl Ord`. It gets borrows of the items, so they stay until the order is known.
/// The sort of Rust can't stop at an error, and panics if the order contradicts itself.
fn sort_by_own(m: &mut Machine, of: &Do, list: &Value) -> Gives {
    let order = sorted((0..m.length(list)).collect(), &mut |a, b| {
        let [a, b] = [*a, *b].map(|i: usize| m.part(list, i as u32, of.form));
        Ok(m.order(&a, &b, [of.form; 2], of.at)?.unwrap_or(Ordering::Equal))
    })?;

    m.put_in_order(list, order);
    Ok(Value::Empty)
}

impl Machine<'_> {
    /// Item `order[0]` of this list comes first, and so on.
    pub fn put_in_order(&mut self, list: &Value, order: Vec<usize>) {
        self.change_part(list, |places| {
            let mut items: Vec<Value> = places.iter_mut().map(std::mem::take).collect();

            for (place, i) in places.iter_mut().zip(order) {
                *place = std::mem::take(&mut items[i]);
            }
        });
    }
}

/// A merge sort, because the comparison can stop the program.
pub fn sorted<T, E>(mut left: Vec<T>, compare: &mut impl FnMut(&T, &T) -> Result<Ordering, E>) -> Result<Vec<T>, E> {
    if left.len() < 2 {
        return Ok(left);
    }

    let right = left.split_off(left.len() / 2);
    let mut all = Vec::with_capacity(left.len() + right.len());
    let mut left = sorted(left, compare)?.into_iter().peekable();
    let mut right = sorted(right, compare)?.into_iter().peekable();

    while let (Some(x), Some(y)) = (left.peek(), right.peek()) {
        let is_right_first = compare(x, y)? == Ordering::Greater;
        all.extend(if is_right_first { right.next() } else { left.next() });
    }

    all.extend(left.chain(right));
    Ok(all)
}
