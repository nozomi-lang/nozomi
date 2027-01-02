//! The steps of a chain, when it is made. `chain.rs` says what they do then.

use super::super::functions::{with_home, Given};
use super::super::run::{Machine, Out};
use super::super::steps::Do;
use super::super::value::Value;
use super::super::walk::{goes, Gives as Kept, Look, Walk};
use super::super::wide::{self, Numbers};
use super::items::walk;
use super::{capped, Gives};
use std::cmp::Ordering;

fn step(walk: Walk) -> Gives {
    Ok(Value::Walk(Box::new(walk)))
}
/// The function that is this argument.
pub(super) fn fun(m: &mut Machine, of: &Do, n: usize) -> Result<Given, Out> {
    Ok(Given { fun: of.given[n].value(m)?, at: of.at })
}
/// The same for one that looks at an item which stays.
pub(super) fn look(m: &mut Machine, of: &Do, n: usize) -> Result<Look, Out> {
    Ok(Look { fun: fun(m, of, n)?, is_copied: of.is_copied })
}

/// A chain that a name keeps.
pub fn lazy_kept(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Walk(walk(m, of)?))
}

// ---- with a function

pub fn steps_map(m: &mut Machine, of: &Do) -> Gives {
    step(Walk::Map(walk(m, of)?, fun(m, of, 1)?))
}
pub fn steps_filter(m: &mut Machine, of: &Do) -> Gives {
    step(Walk::Filter(walk(m, of)?, look(m, of, 1)?))
}
pub fn steps_filter_map(m: &mut Machine, of: &Do) -> Gives {
    step(Walk::FilterMap { of: walk(m, of)?, fun: fun(m, of, 1)?, is_bare: of.is_bare })
}
pub fn steps_flat_map(m: &mut Machine, of: &Do) -> Gives {
    flat_map(m, of, Kept::Itself)
}
pub fn steps_flat_map_copied(m: &mut Machine, of: &Do) -> Gives {
    flat_map(m, of, Kept::Copy)
}
pub fn steps_flat_map_lent(m: &mut Machine, of: &Do) -> Gives {
    flat_map(m, of, Kept::Borrow)
}
fn flat_map(m: &mut Machine, of: &Do, gives: Kept) -> Gives {
    step(Walk::FlatMap { of: walk(m, of)?, fun: fun(m, of, 1)?, gives, inner: None })
}
pub fn steps_take_while(m: &mut Machine, of: &Do) -> Gives {
    step(Walk::TakeWhile { of: walk(m, of)?, test: look(m, of, 1)?, is_done: false })
}
pub fn steps_skip_while(m: &mut Machine, of: &Do) -> Gives {
    step(Walk::SkipWhile { of: walk(m, of)?, test: look(m, of, 1)?, is_skipping: true })
}
pub fn steps_inspect(m: &mut Machine, of: &Do) -> Gives {
    step(Walk::Inspect(walk(m, of)?, look(m, of, 1)?))
}
pub fn steps_scan(m: &mut Machine, of: &Do) -> Gives {
    let (walk, state) = (walk(m, of)?, of.given[1].value(m)?);
    step(Walk::Scan { of: walk, fun: fun(m, of, 2)?, state })
}
pub fn steps_chunk_by(m: &mut Machine, of: &Do) -> Gives {
    step(Walk::ChunkBy { of: Some(walk(m, of)?), next: None, same: look(m, of, 1)? })
}
pub fn steps_chunk_by_of(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    step(Walk::ChunkByOf { list, at: 0, same: fun(m, of, 1)?, form: of.form })
}
/// What a method `next` gives. It changes its value, which is only here.
pub fn steps_next(m: &mut Machine, of: &Do) -> Gives {
    let value = of.given[0].value(m)?;
    step(Walk::Next { of: with_home(value), next: fun(m, of, 1)?, is_bare: of.is_bare })
}

// ---- without one

pub fn steps_enumerate(m: &mut Machine, of: &Do) -> Gives {
    step(Walk::Enumerate(walk(m, of)?, 0))
}
pub fn steps_reversed(m: &mut Machine, of: &Do) -> Gives {
    step(Walk::Reversed(walk(m, of)?))
}
/// The numbers of `(a..=b).reversed`. The last one can be the largest that there is, so that no end
/// comes after it.
pub fn steps_reversed_to(m: &mut Machine, of: &Do) -> Gives {
    if of.from.is_wide() {
        let (at, end) = (of.given[0].wide(m)?, of.given[1].wide(m)?);
        let others = Walk::Reversed(Box::new(Walk::CountWide(Box::new(Numbers { at, end, width: of.from }))));

        if wide::order(of.from, end, at) == Ordering::Less {
            return step(others);
        }

        let last = Walk::Own(vec![Value::of_wide(end)].into_iter());
        return step(Walk::Chain(Some(Box::new(last)), Box::new(others)));
    }

    let (from, last) = (of.given[0].int(m)?, of.given[1].int(m)?);
    let is_unsigned = of.from.is_unsigned();
    let others = Walk::Reversed(Box::new(Walk::Count { at: from, end: last, is_unsigned }));

    if goes(last, from, is_unsigned) {
        return step(others);
    }

    let last = Walk::Own(vec![Value::Int(last)].into_iter());
    step(Walk::Chain(Some(Box::new(last)), Box::new(others)))
}
pub fn steps_reversed_later(m: &mut Machine, of: &Do) -> Gives {
    step(Walk::ReversedLater(walk(m, of)?))
}
fn with_count(m: &mut Machine, of: &Do) -> Result<(Box<Walk>, u64), Out> {
    Ok((walk(m, of)?, of.given[1].int(m)? as u64))
}
pub fn steps_take(m: &mut Machine, of: &Do) -> Gives {
    let (walk, count) = with_count(m, of)?;
    step(Walk::Take(walk, count))
}
pub fn steps_skip(m: &mut Machine, of: &Do) -> Gives {
    let (walk, count) = with_count(m, of)?;
    step(Walk::Skip(walk, count))
}
pub fn steps_step_by(m: &mut Machine, of: &Do) -> Gives {
    let (walk, count) = with_count(m, of)?;

    if count == 0 {
        return Err(m.stop(of.at, "`step_by` needs a step of at least 1"));
    }

    step(Walk::StepBy { of: walk, step: count, is_first: true })
}
pub fn steps_zip(m: &mut Machine, of: &Do) -> Gives {
    let first = walk(m, of)?;
    let second = of.given[1].value(m)?;
    step(Walk::Zip(Box::new([*first, *Walk::of(second)]), of.ends))
}
pub fn steps_chain(m: &mut Machine, of: &Do) -> Gives {
    let first = walk(m, of)?;
    let second = of.given[1].value(m)?;
    step(Walk::Chain(Some(first), Walk::of(second)))
}

// ---- groups

fn size_of_group(m: &mut Machine, of: &Do, name: &str) -> Result<usize, Out> {
    match capped(of.given[1].int(m)?) {
        0 => Err(m.stop(of.at, format!("`{name}` needs at least 1 item in a group"))),
        size => Ok(size),
    }
}
pub fn steps_chunks(m: &mut Machine, of: &Do) -> Gives {
    let walk = walk(m, of)?;
    step(Walk::Chunks { of: Some(walk), size: size_of_group(m, of, "chunks")? })
}
pub fn steps_windows(m: &mut Machine, of: &Do) -> Gives {
    let walk = walk(m, of)?;
    let size = size_of_group(m, of, "windows")?;
    step(Walk::Windows { of: walk, size, window: Vec::new(), form: of.form, at: of.at })
}
pub fn steps_chunks_of(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    step(Walk::ChunksOf { list, at: 0, size: size_of_group(m, of, "chunks")? })
}
pub fn steps_windows_of(m: &mut Machine, of: &Do) -> Gives {
    let list = of.given[0].value(m)?;
    step(Walk::WindowsOf { list, at: 0, size: size_of_group(m, of, "windows")? })
}
