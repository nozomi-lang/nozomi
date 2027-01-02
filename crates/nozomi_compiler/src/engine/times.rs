//! The operators of a Duration, which is a struct with its nanoseconds.

use super::run::{Machine, Out};
use super::steps::{Math, Step, Width};
use super::value::{another_type, Value};
use super::wide;

/// `time + other`, `time * n`, `n * time` and so on. The type of `n` is `width`.
fn calculated(math: Math, width: Width, a: &Value, b: &Value) -> Result<Value, &'static str> {
    const TOO_LONG: &str = "a Duration can't be longer than 584 years";
    const BELOW_ZERO: &str = "a Duration can't be below zero";

    let nanos = match (math, a, b) {
        (Math::Add, ..) => nanos(a).checked_add(nanos(b)).ok_or(TOO_LONG)?,
        (Math::Sub, ..) => nanos(a).checked_sub(nanos(b)).ok_or(BELOW_ZERO)?,
        (_, time @ Value::Many(_), n) | (_, n, time) => {
            let time = u128::from(nanos(time));
            let n = u128::try_from(wide::to_whole(width, n)).map_err(|_| BELOW_ZERO)?;

            let nanos = match math {
                Math::Mul => time.checked_mul(n).ok_or(TOO_LONG)?,
                _ => time.checked_div(n).ok_or("division by zero")?,
            };
            u64::try_from(nanos).map_err(|_| TOO_LONG)?
        }
    };
    Ok(Value::many(vec![Value::Int(nanos as i64)]))
}

pub fn nanos(time: &Value) -> u64 {
    match time {
        Value::Many(fields) => fields[0].int() as u64,
        _ => another_type(),
    }
}

impl Step {
    pub fn time(&self, m: &mut Machine) -> Result<Value, Out> {
        let Step::Time(math, width, of, at) = self else { another_type() };
        let a = of[0].value(m)?;
        let b = of[1].value(m)?;
        calculated(*math, *width, &a, &b).map_err(|why| m.stop(*at, why))
    }

    /// `time += other`
    pub fn change_time(&self, m: &mut Machine) -> Result<(), Out> {
        let Step::ChangeTime(math, width, of, at) = self else { another_type() };
        let (place, by) = &**of;
        let by = by.value(m)?;
        let changed = place.change(m, |time| calculated(*math, *width, time, &by).map(|new| *time = new))?;
        changed.map_err(|why| m.stop(*at, why))
    }
}
