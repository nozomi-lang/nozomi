//! Whole numbers of 128 bits. One that fits in an `i64` is a `Value::Int`, as most of them do, and
//! only another one is a `Value::Wide`. A `u128` is the `i128` with the same bits.

use super::numbers::overflow;
use super::run::{Machine, Out};
use super::steps::{Count, Math, Step, Width};
use super::value::{another_type, Value};
use crate::Whole;
use std::cmp::Ordering;

/// `$body` with `$t` as the type of this width.
macro_rules! by_sign {
    ($width:expr, $t:ident => $body:expr) => {
        if $width == Width::U128 {
            type $t = u128;
            $body
        } else {
            type $t = i128;
            $body
        }
    };
}
pub(super) use by_sign;

impl Value {
    pub fn of_wide(n: i128) -> Value {
        match i64::try_from(n) {
            Ok(n) => Value::Int(n),
            Err(_) => Value::Wide(Box::new(n)),
        }
    }
    pub fn wide(&self) -> i128 {
        match self {
            Value::Int(n) => i128::from(*n),
            Value::Wide(n) => **n,
            _ => another_type(),
        }
    }
}

/// What is wrong with this operation on these numbers, if it gives none.
pub fn whole(math: Math, width: Width, a: i128, b: i128) -> Result<i128, String> {
    let result = by_sign!(width, T => {
        let (a, b) = (a as T, b as T);
        let shift = u32::try_from(b).ok();

        match math {
            Math::Add => a.checked_add(b),
            Math::Sub => a.checked_sub(b),
            Math::Mul => a.checked_mul(b),
            Math::Div if b == 0 => return Err("division by zero".into()),
            Math::Rem if b == 0 => return Err("remainder by zero".into()),
            Math::Div => a.checked_div(b),
            Math::Rem => a.checked_rem(b),
            Math::WrapAdd => Some(a.wrapping_add(b)),
            Math::WrapSub => Some(a.wrapping_sub(b)),
            Math::WrapMul => Some(a.wrapping_mul(b)),
            Math::Xor => Some(a ^ b),
            Math::And => Some(a & b),
            Math::Or => Some(a | b),
            // A bit that falls out is an overflow.
            Math::Shl => shift.and_then(|by| a.checked_shl(by).filter(|n| n >> by == a)),
            Math::WrapShl => shift.and_then(|by| a.checked_shl(by)),
            Math::Shr => shift.and_then(|by| a.checked_shr(by)),
        }
        .map(|n| n as i128)
    });
    result.ok_or_else(|| overflow(math, width))
}

pub fn order(width: Width, a: i128, b: i128) -> Ordering {
    by_sign!(width, T => (a as T).cmp(&(b as T)))
}

/// The next number, if the type has one.
pub fn next(width: Width, n: i128) -> Option<i128> {
    by_sign!(width, T => (n as T).checked_add(1).map(|n| n as i128))
}

/// How a number in the program looks here, if the type has it.
pub fn of_whole(width: Width, n: Whole) -> Option<i128> {
    by_sign!(width, T => T::try_from(n).ok().map(|n| n as i128))
}

/// The number that a value of this type is.
pub fn to_whole(width: Width, v: &Value) -> Whole {
    match width {
        Width::U128 => (v.wide() as u128).into(),
        Width::I128 => v.wide().into(),
        width => width.whole(v.int()).into(),
    }
}

/// The same number in the type `to`, if that has it. One of both has 128 bits.
pub fn converted(v: &Value, from: Width, to: Width) -> Option<Value> {
    let n = match v {
        Value::Char(c) => u32::from(*c).into(),
        Value::Bool(b) => u8::from(*b).into(),
        Value::Float(_) | Value::Single(_) => Whole::truncated(v.float())?,
        v => to_whole(from, v),
    };

    if to.is_wide() {
        return of_whole(to, n).map(Value::of_wide);
    }

    to.fit(i128::try_from(n).ok()?).map(Value::Int)
}

impl Step {
    /// The value of a number of 128 bits.
    pub fn wide(&self, m: &mut Machine) -> Result<i128, Out> {
        match self {
            Step::Int(n) => Ok(i128::from(*n)),
            Step::Big(n) => Ok(**n),
            Step::Copy(place) => place.read(m, Value::wide),
            Step::Widen(n) => Ok(i128::from(n.int(m)? as u64)),
            Step::Wide(math, width, of, at) => {
                let a = of[0].wide(m)?;
                let b = of[1].wide(m)?;
                whole(*math, *width, a, b).map_err(|why| m.stop(*at, why))
            }
            _ => Ok(self.value(m)?.wide()),
        }
    }

    /// `x += 1`
    pub fn change_wide(&self, m: &mut Machine) -> Result<(), Out> {
        let Step::ChangeWide(math, width, of, at) = self else { another_type() };
        let (place, by) = &**of;
        let by = by.wide(m)?;
        let changed = place.change(m, |of| whole(*math, *width, of.wide(), by).map(|n| *of = Value::of_wide(n)))?;
        changed.map_err(|why| m.stop(*at, why))
    }
}

/// The numbers of a range that somebody goes through.
#[derive(Clone)]
pub struct Numbers {
    pub at: i128,
    /// The one after the last.
    pub end: i128,
    pub width: Width,
}

impl Numbers {
    fn is_done(&self) -> bool {
        order(self.width, self.at, self.end) != Ordering::Less
    }
    pub fn next(&mut self) -> Option<Value> {
        if self.is_done() {
            return None;
        }

        self.at = self.at.wrapping_add(1);
        Some(Value::of_wide(self.at.wrapping_sub(1)))
    }
    pub fn next_back(&mut self) -> Option<Value> {
        if self.is_done() {
            return None;
        }

        self.end = self.end.wrapping_sub(1);
        Some(Value::of_wide(self.end))
    }
    /// How many of them there are.
    pub fn count(&self) -> u128 {
        if self.is_done() {
            0
        } else {
            self.end.wrapping_sub(self.at) as u128
        }
    }
    /// Goes past so many, and gives how many are missing for that.
    pub fn skip(&mut self, count: usize) -> usize {
        let gone = self.count().min(count as u128);
        self.at = self.at.wrapping_add(gone as i128);
        count - gone as usize
    }
    /// The same from the end.
    pub fn skip_back(&mut self, count: usize) -> usize {
        let gone = self.count().min(count as u128);
        self.end = self.end.wrapping_sub(gone as i128);
        count - gone as usize
    }
}

impl Count {
    pub fn run_wide(&self, m: &mut Machine) -> Result<(), Out> {
        let (mut n, end) = (self.from.wide(m)?, self.to.wide(m)?);

        loop {
            let goes = match order(self.width, n, end) {
                Ordering::Less => true,
                Ordering::Equal => self.is_inclusive,
                Ordering::Greater => false,
            };

            if !goes {
                return Ok(());
            }

            if let Some(name) = self.name {
                m.set(name, Value::of_wide(n));
            }

            // The end can be the largest number that there is.
            if !super::run::goes_on(self.body.run(m))? || n == end {
                return Ok(());
            }

            n = n.wrapping_add(1);
        }
    }
}

impl Machine<'_> {
    /// Both ends of a range, or of a borrow of one.
    pub fn wide_ends(&self, range: &Value) -> (i128, i128) {
        self.behind(range, |v| match v {
            Value::Many(ends) => (ends[0].wide(), ends[1].wide()),
            _ => another_type(),
        })
    }
}
