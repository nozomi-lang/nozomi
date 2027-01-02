//! Raw memory, which `std/block.nz` and the like are made of, and the lock of a Mutex.
//!
//! The memory is a list in a node, and a pointer is a borrow of one of its slots. So a program that
//! uses a slot wrongly gets an error of the engine, and never the memory of something else.

use super::super::ends::{Ends, Node};
use super::super::run::Machine;
use super::super::steps::{At, Do};
use super::super::value::{another_type, Lent, Value};
use super::{capped, room_for, Gives};

/// A built program looks at these only with `--debug`.
pub fn debug_check(m: &mut Machine, of: &Do) -> Gives {
    if !of.given[0].test(m)? {
        return Err(m.stop(of.at, "an unsafe operation was used outside its rules"));
    }

    Ok(Value::Empty)
}

// ---- memory

pub fn alloc(m: &mut Machine, of: &Do) -> Gives {
    let count = of.given[0].int(m)? as u64;
    new_memory(m, count, of.at)
}
/// The slots come when they are filled.
fn new_memory(m: &mut Machine, count: u64, at: At) -> Gives {
    let slots = room_for(m, count, at)?;
    Ok(start_of(slots))
}
fn start_of(slots: Vec<Value>) -> Value {
    Value::Lent(Lent::Field([0], Node::new(Value::many(slots), Ends::Quietly)))
}
pub fn alloc_filled(m: &mut Machine, of: &Do) -> Gives {
    let slots = super::vector_filled(m, of)?;
    Ok(start_of(slots.into_many()))
}
pub fn resize(m: &mut Machine, of: &Do) -> Gives {
    let start = of.given[0].value(m)?;
    let count = of.given[2].int(m)? as u64;
    let more = count.saturating_sub(with_slots(&start, |slots| slots.len() as u64));
    let is_there = with_slots(&start, |slots| slots.try_reserve_exact(capped(more as i64)).is_ok());

    if !is_there {
        return Err(m.stop(of.at, "this is too much memory"));
    }

    let left: Vec<Value> = with_slots(&start, |slots| slots.drain(slots.len().min(capped(count as i64))..).collect());
    forget(m, left);
    Ok(start)
}
pub fn free(m: &mut Machine, of: &Do) -> Gives {
    let start = of.given[0].value(m)?;
    let left = with_slots(&start, std::mem::take);
    forget(m, left);
    Ok(Value::Empty)
}
/// Nothing sees the end of these.
fn forget(m: &Machine, mut left: Vec<Value>) {
    if m.code.sees_drops {
        left.iter_mut().for_each(Value::hush);
    }
}
/// All slots of the memory that this pointer is the start of.
fn with_slots<R>(start: &Value, f: impl FnOnce(&mut Vec<Value>) -> R) -> R {
    match start {
        Value::Lent(Lent::Field(_, memory)) => match &mut *memory.borrow_mut() {
            Value::Many(slots) => f(slots),
            _ => another_type(),
        },
        _ => another_type(),
    }
}

// ---- pointers

/// Nothing has a null pointer as its place.
pub fn ptr_null(_: &mut Machine, _: &Do) -> Gives {
    Ok(Value::Empty)
}
pub fn ptr_is_null(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(of.given[0].value(m)?.is_none()))
}
/// A borrow that becomes a pointer, or the other way round.
pub fn ptr_same(m: &mut Machine, of: &Do) -> Gives {
    of.given[0].value(m)
}
pub fn ptr_add(m: &mut Machine, of: &Do) -> Gives {
    let pointer = of.given[0].value(m)?;
    let count = of.given[1].int(m)? as u32;
    Ok(further(pointer, count))
}
fn further(pointer: Value, count: u32) -> Value {
    Value::Lent(match pointer {
        Value::Lent(lent) if count == 0 => lent,
        Value::Lent(Lent::Field([i], node)) => Lent::Field([i + count], node),
        Value::Lent(Lent::One(slot, [i])) => Lent::One(slot, [i + count]),
        Value::Lent(Lent::Two(slot, [field, i])) => Lent::Two(slot, [field, i + count]),
        Value::Lent(Lent::Far(mut far)) if far.part.is_none() => {
            *far.way.last_mut().unwrap_or_else(|| another_type()) += count;
            Lent::Far(far)
        }
        _ => another_type(),
    })
}

pub fn ptr_read(m: &mut Machine, of: &Do) -> Gives {
    let pointer = of.given[0].value(m)?;
    Ok(read(m, &pointer, of.is_copied))
}
/// What can't be copied isn't in its slot any more.
fn read(m: &mut Machine, pointer: &Value, is_copied: bool) -> Value {
    match is_copied {
        true => m.behind(pointer, Value::copy),
        false => m.change_behind(pointer, std::mem::take),
    }
}
/// A borrow of something small is a copy of it.
pub fn ptr_look(m: &mut Machine, of: &Do) -> Gives {
    let pointer = of.given[0].value(m)?;
    Ok(m.behind(&pointer, Value::copy))
}
pub fn ptr_write(m: &mut Machine, of: &Do) -> Gives {
    let pointer = of.given[0].value(m)?;
    let value = of.given[1].value(m)?;
    write(m, &pointer, value);
    Ok(Value::Empty)
}
fn write(m: &mut Machine, pointer: &Value, value: Value) {
    if let Value::Lent(Lent::Field([i], _)) = pointer {
        let count = *i as usize + 1;
        with_slots(pointer, |slots| slots.resize_with(slots.len().max(count), Value::default));
    }

    let old = m.change_behind(pointer, |slot| std::mem::replace(slot, value));
    forget(m, vec![old]);
}
pub fn ptr_drop_in_place(m: &mut Machine, of: &Do) -> Gives {
    let pointer = of.given[0].value(m)?;
    drop(read(m, &pointer, false));
    Ok(Value::Empty)
}
/// Memory gets its slots when something is written there.
fn is_written(pointer: &Value) -> bool {
    match pointer {
        Value::Lent(Lent::Field([i], _)) => with_slots(pointer, |slots| slots.len() > *i as usize),
        _ => true,
    }
}
/// The two parts can overlap.
pub fn ptr_copy_from(m: &mut Machine, of: &Do) -> Gives {
    let to = of.given[0].value(m)?;
    let from = of.given[1].value(m)?;
    let count = of.given[2].int(m)? as u32;
    let items: Vec<Value> = (0..count)
        .map(|i| further(from.copy(), i))
        .map(|slot| if is_written(&slot) { read(m, &slot, of.is_copied) } else { Value::Empty })
        .collect();

    for (i, item) in (0..).zip(items) {
        write(m, &further(to.copy(), i), item);
    }

    Ok(Value::Empty)
}

/// `pool[id]`
pub fn place_of_item(m: &mut Machine, of: &Do) -> Gives {
    let place = of.given[0].value(m)?;

    if place.is_none() {
        return Err(m.stop(of.at, "this pool has no item with this id"));
    }

    Ok(place)
}

// ---- locks

/// Its number. All that runs is one thread, so who takes a lock twice would wait for itself.
pub fn lock_new(m: &mut Machine, _: &Do) -> Gives {
    let free = m.locks.iter().position(Option::is_none).unwrap_or(m.locks.len());

    if free == m.locks.len() {
        m.locks.push(None);
    }

    m.locks[free] = Some(false);
    Ok(Value::size(free))
}
pub fn lock_take(m: &mut Machine, of: &Do) -> Gives {
    let number = of.given[0].int(m)? as usize;

    if m.locks[number].replace(true) == Some(true) {
        return Err(m.stop(of.at, "this thread has the lock already, so it would wait forever"));
    }

    Ok(Value::Empty)
}
pub fn lock_give_back(m: &mut Machine, of: &Do) -> Gives {
    let number = of.given[0].int(m)? as usize;
    m.locks[number] = Some(false);
    Ok(Value::Empty)
}
pub fn lock_free(m: &mut Machine, of: &Do) -> Gives {
    let number = of.given[0].int(m)? as usize;
    m.locks[number] = None;
    Ok(Value::Empty)
}
