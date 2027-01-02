//! The functions of a number of 128 bits. Its type is `Do::from`.

use super::super::run::Machine;
use super::super::steps::{Do, Width};
use super::super::value::Value;
use super::super::wide::{by_sign, Numbers};
use super::Gives;
use crate::builtins::overflow;

macro_rules! wide {
    ($($name:ident($m:ident, $of:ident, $n:ident: $t:ident) $body:block)*) => { $(
        pub fn $name($m: &mut Machine, $of: &Do) -> Gives {
            let n = $of.given[0].wide($m)?;
            by_sign!($of.from, $t => {
                let $n = n as $t;
                $body
            })
        }
    )* };
}
/// The same with a second number of this type. Each of these gives a third one.
macro_rules! of_two {
    ($($name:ident $math:ident)*) => {
        wide! { $(
            $name(m, of, n: T) {
                let other = of.given[1].wide(m)? as T;
                Ok(Value::of_wide(n.$math(other) as i128))
            }
        )* }
    };
}
/// Or `None`, if it overflows.
macro_rules! checked {
    ($($name:ident $math:ident)*) => {
        wide! { $(
            $name(m, of, n: T) {
                let other = of.given[1].wide(m)? as T;
                let made = n.$math(other).map(|n| Value::of_wide(n as i128));
                Ok(Value::option(made, of.is_bare))
            }
        )* }
    };
}
macro_rules! bits {
    ($($name:ident $count:ident)*) => {
        wide! { $($name(_m, of, n: T) { Ok(Value::Int(n.$count().into())) })* }
    };
}

of_two! {
    wide_min min wide_max max wide_saturating_add saturating_add wide_saturating_sub saturating_sub
    wide_saturating_mul saturating_mul
}
checked! { wide_checked_add checked_add wide_checked_sub checked_sub wide_checked_mul checked_mul }
bits! { wide_count_ones count_ones wide_leading_zeros leading_zeros wide_trailing_zeros trailing_zeros }

wide! {
    wide_clamp(m, of, n: T) {
        let (least, most) = (of.given[1].wide(m)? as T, of.given[2].wide(m)? as T);

        if least > most {
            return Err(m.stop(of.at, super::numbers::wrong_ends(&least.to_string(), &most.to_string())));
        }

        Ok(Value::of_wide(n.clamp(least, most) as i128))
    }
    wide_pow(m, of, n: T) {
        let power = n.checked_pow(of.given[1].int(m)? as u32);
        power.map(|n| Value::of_wide(n as i128)).ok_or_else(|| m.stop(of.at, overflow("pow", of.width.name())))
    }
    wide_rotate_left(m, of, n: T) {
        let by = of.given[1].int(m)? as u32;
        Ok(Value::of_wide(n.rotate_left(by) as i128))
    }
    wide_rotate_right(m, of, n: T) {
        let by = of.given[1].int(m)? as u32;
        Ok(Value::of_wide(n.rotate_right(by) as i128))
    }
}

/// Only an `i128` can be below zero.
pub fn wide_abs(m: &mut Machine, of: &Do) -> Gives {
    let n = of.given[0].wide(m)?;

    if of.from == Width::U128 {
        return Ok(Value::of_wide(n));
    }

    let why = || overflow("-", of.from.name());
    n.checked_abs().map(Value::of_wide).ok_or_else(|| m.stop(of.at, why()))
}

pub fn wide_isqrt(m: &mut Machine, of: &Do) -> Gives {
    let n = of.given[0].wide(m)?;

    if of.from == Width::I128 && n < 0 {
        return Err(m.stop(of.at, "`isqrt` of a negative number"));
    }

    Ok(Value::of_wide(by_sign!(of.from, T => (n as T).isqrt() as i128)))
}

fn bytes(bytes: [u8; 16]) -> Gives {
    Ok(Value::many(bytes.into_iter().map(|b| Value::Int(b.into())).collect()))
}
pub fn wide_to_le_bytes(m: &mut Machine, of: &Do) -> Gives {
    bytes(of.given[0].wide(m)?.to_le_bytes())
}
pub fn wide_to_be_bytes(m: &mut Machine, of: &Do) -> Gives {
    bytes(of.given[0].wide(m)?.to_be_bytes())
}

fn from_bytes(m: &mut Machine, of: &Do, read: fn([u8; 16]) -> i128, order: &str) -> Gives {
    let list = of.given[0].value(m)?;
    let bytes: Vec<u8> = m.with_items(&list, |items| items.iter().map(|b| b.int() as u8).collect());

    match <[u8; 16]>::try_from(bytes) {
        Ok(bytes) => Ok(Value::of_wide(read(bytes))),
        Err(bytes) => {
            let (name, found) = (of.width.name(), bytes.len());
            Err(m.stop(of.at, format!("`{name}.from_{order}_bytes` needs 16 bytes, found {found}")))
        }
    }
}
pub fn wide_from_le_bytes(m: &mut Machine, of: &Do) -> Gives {
    from_bytes(m, of, i128::from_le_bytes, "le")
}
pub fn wide_from_be_bytes(m: &mut Machine, of: &Do) -> Gives {
    from_bytes(m, of, i128::from_be_bytes, "be")
}

// ---- ranges

pub fn wide_range_start(m: &mut Machine, of: &Do) -> Gives {
    let range = of.given[0].value(m)?;
    Ok(Value::of_wide(m.wide_ends(&range).0))
}
pub fn wide_range_end(m: &mut Machine, of: &Do) -> Gives {
    let range = of.given[0].value(m)?;
    Ok(Value::of_wide(m.wide_ends(&range).1))
}
pub fn wide_range_len(m: &mut Machine, of: &Do) -> Gives {
    let range = of.given[0].value(m)?;
    let (at, end) = m.wide_ends(&range);

    match u64::try_from((Numbers { at, end, width: of.from }).count()) {
        Ok(count) => Ok(Value::Int(count as i64)),
        Err(_) => Err(m.stop(of.at, super::numbers::TOO_MANY)),
    }
}
