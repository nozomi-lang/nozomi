//! What a program does with an Atomic, which any borrow can change.

use super::super::numbers::whole;
use super::super::run::Machine;
use super::super::steps::{Do, Math};
use super::super::value::Value;
use super::Gives;

pub fn atomic_store(m: &mut Machine, of: &Do) -> Gives {
    atomic_swap(m, of).map(|_| Value::Empty)
}
pub fn atomic_swap(m: &mut Machine, of: &Do) -> Gives {
    let atomic = of.given[0].value(m)?;
    let new = of.given[1].value(m)?;
    Ok(m.change_behind(&atomic, |at| std::mem::replace(at, new)))
}

pub fn atomic_fetch_add(m: &mut Machine, of: &Do) -> Gives {
    fetch(m, of, Math::Add)
}
pub fn atomic_fetch_sub(m: &mut Machine, of: &Do) -> Gives {
    fetch(m, of, Math::Sub)
}
fn fetch(m: &mut Machine, of: &Do, math: Math) -> Gives {
    let atomic = of.given[0].value(m)?;
    let by = of.given[1].int(m)?;
    let old = m.behind(&atomic, Value::int);
    let new = whole(math, of.width, old, by).map_err(|why| m.stop(of.at, why))?;
    m.change_behind(&atomic, |at| *at = Value::Int(new));
    Ok(Value::Int(old))
}
