//! What the library does in the engine. `make/library.rs` says which function of the library is
//! which of these.

mod atomics;
mod constants;
mod functions;
mod input;
mod items;
mod lists;
mod maps;
mod memory;
mod numbers;
mod options;
mod steps;
mod system;
mod texts;
mod wide;

pub use atomics::*;
pub use constants::*;
pub use functions::*;
pub use input::*;
pub use items::*;
pub use lists::*;
pub use maps::*;
pub use memory::*;
pub use numbers::*;
pub use options::*;
pub use steps::*;
pub use system::*;
pub use texts::*;
pub use wide::*;

use super::run::{Machine, Out};
use super::steps::{At, Do};
use super::value::Value;

pub type Gives = Result<Value, Out>;

/// A place, or a number of items. A web page has 32 bits for those, so there a larger one is the
/// largest, which is past the end of everything too.
fn capped(n: i64) -> usize {
    usize::try_from(n as u64).unwrap_or(usize::MAX)
}

/// Memory for so many items, if the system has as much.
fn room_for<T>(m: &mut Machine, count: u64, at: At) -> Result<Vec<T>, Out> {
    let mut items = Vec::new();

    match items.try_reserve_exact(capped(count as i64)) {
        Ok(()) => Ok(items),
        Err(_) => Err(m.stop(at, "this is too much memory")),
    }
}

/// A copy with everything in it.
pub fn clone(m: &mut Machine, of: &Do) -> Gives {
    let borrow = of.given[0].value(m)?;
    m.clone_of(&borrow, of.form, of.at)
}
pub fn drop(m: &mut Machine, of: &Do) -> Gives {
    of.given[0].value(m)?;
    Ok(Value::Empty)
}
/// Puts a new value in a place, and gives the old one.
pub fn replace(m: &mut Machine, of: &Do) -> Gives {
    let place = of.given[0].value(m)?;
    let new = of.given[1].value(m)?;
    Ok(m.change_behind(&place, |v| std::mem::replace(v, new)))
}
/// Which one comes first, as -1, 0 or 1.
pub fn cmp(m: &mut Machine, of: &Do) -> Gives {
    let (a, b) = (of.given[0].value(m)?, of.given[1].value(m)?);
    let order = m.order(&a, &b, [of.form; 2], of.at)?;
    Ok(Value::Int(order.map_or(0, |order| order as i64)))
}
/// The library doesn't take what it got.
pub fn refuse(m: &mut Machine, of: &Do) -> Gives {
    let why = of.given[0].value(m)?;
    let why = m.with_text(&why, str::to_string);
    let out = m.stop(of.at, why);
    m.stopped = m.stopped.take().map(|error| Box::new(error.of_call()));
    Err(out)
}
