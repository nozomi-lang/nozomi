//! Arithmetic. A whole number of any type is an `i64` here; one of a `u64` has the same bits.

use super::steps::{Kind, Math, Test, Width};
use super::value::{another_type, Value};
use super::wide;
use std::cmp::Ordering;

impl Width {
    pub fn of(name: &str) -> Option<Width> {
        Some(match name {
            "i8" => Width::I8,
            "i16" => Width::I16,
            "i32" => Width::I32,
            "i64" => Width::I64,
            "u8" => Width::U8,
            "u16" => Width::U16,
            "u32" => Width::U32,
            "u64" => Width::U64,
            "isize" => Width::Isize,
            "usize" => Width::Usize,
            "i128" => Width::I128,
            "u128" => Width::U128,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Width::I8 => "i8",
            Width::I16 => "i16",
            Width::I32 => "i32",
            Width::I64 => "i64",
            Width::U8 => "u8",
            Width::U16 => "u16",
            Width::U32 => "u32",
            Width::U64 => "u64",
            Width::Isize => "isize",
            Width::Usize => "usize",
            Width::I128 => "i128",
            Width::U128 => "u128",
        }
    }
    /// Does it have 128 bits? Then `wide.rs` works with it, and not what is here.
    #[inline(always)]
    pub fn is_wide(self) -> bool {
        matches!(self, Width::I128 | Width::U128)
    }
    /// Does it need all 64 bits for numbers that are never below zero?
    #[inline(always)]
    pub fn is_unsigned(self) -> bool {
        matches!(self, Width::U64 | Width::Usize)
    }
    pub fn bits(self) -> u32 {
        match self {
            Width::I8 | Width::U8 => 8,
            Width::I16 | Width::U16 => 16,
            Width::I32 | Width::U32 => 32,
            Width::I128 | Width::U128 => 128,
            _ => 64,
        }
    }
    /// Does it have all numbers of the other type, and as the same bits?
    pub fn holds(self, other: Width) -> bool {
        if self.is_wide() || other.is_wide() {
            let is_below_64 = !other.is_wide() && !other.is_unsigned();
            return self == other || is_below_64 && (self == Width::I128 || other.ends().0 == 0);
        }

        let ((least, most), (other_least, other_most)) = (self.ends(), other.ends());
        least <= other_least && other_most <= most
    }
    /// The smallest and the largest number.
    pub fn ends(self) -> (i128, i128) {
        match self {
            Width::I128 | Width::U128 => another_type(),
            Width::U8 | Width::U16 | Width::U32 | Width::U64 | Width::Usize => (0, (1 << self.bits()) - 1),
            _ => (-(1 << (self.bits() - 1)), (1 << (self.bits() - 1)) - 1),
        }
    }
    /// The number itself.
    pub fn whole(self, n: i64) -> i128 {
        if self.is_unsigned() {
            i128::from(n as u64)
        } else {
            i128::from(n)
        }
    }
    /// How a value has this number, if the type has it.
    pub fn fit(self, n: i128) -> Option<i64> {
        let (least, most) = self.ends();
        (least <= n && n <= most).then_some(n as i64)
    }
    /// The same, without the bits that it has no room for.
    #[inline(always)]
    pub fn cut(self, n: i64) -> i64 {
        match self {
            Width::I8 => i64::from(n as i8),
            Width::I16 => i64::from(n as i16),
            Width::I32 => i64::from(n as i32),
            Width::U8 => i64::from(n as u8),
            Width::U16 => i64::from(n as u16),
            Width::U32 => i64::from(n as u32),
            _ => n,
        }
    }
    #[inline(always)]
    fn small(self, n: i64) -> Option<i64> {
        (self.cut(n) == n).then_some(n)
    }
}

/// `None` if it overflows.
#[inline(always)]
pub fn add(width: Width, a: i64, b: i64) -> Option<i64> {
    if width.is_unsigned() {
        return (a as u64).checked_add(b as u64).map(|n| n as i64);
    }

    a.checked_add(b).and_then(|n| width.small(n))
}
#[inline(always)]
pub fn sub(width: Width, a: i64, b: i64) -> Option<i64> {
    if width.is_unsigned() {
        return (a as u64).checked_sub(b as u64).map(|n| n as i64);
    }

    a.checked_sub(b).and_then(|n| width.small(n))
}
#[inline(always)]
pub fn mul(width: Width, a: i64, b: i64) -> Option<i64> {
    if width.is_unsigned() {
        return (a as u64).checked_mul(b as u64).map(|n| n as i64);
    }

    a.checked_mul(b).and_then(|n| width.small(n))
}

/// What is wrong with this operation on these numbers, if it gives none.
#[inline]
pub fn whole(math: Math, width: Width, a: i64, b: i64) -> Result<i64, String> {
    let result = match math {
        Math::Add => add(width, a, b),
        Math::Sub => sub(width, a, b),
        Math::Mul => mul(width, a, b),
        Math::Div if b == 0 => return Err("division by zero".into()),
        Math::Rem if b == 0 => return Err("remainder by zero".into()),
        Math::Div if width.is_unsigned() => Some((a as u64 / b as u64) as i64),
        Math::Rem if width.is_unsigned() => Some((a as u64 % b as u64) as i64),
        // `MIN / -1` overflows, and so does `MIN % -1`, although that would be 0.
        Math::Div | Math::Rem if b == -1 => negate(width, a).ok().map(|n| if math == Math::Div { n } else { 0 }),
        Math::Div => Some(a / b),
        Math::Rem => Some(a % b),
        Math::WrapAdd => Some(width.cut(a.wrapping_add(b))),
        Math::WrapSub => Some(width.cut(a.wrapping_sub(b))),
        Math::WrapMul => Some(width.cut(a.wrapping_mul(b))),
        Math::Xor => Some(a ^ b),
        Math::And => Some(a & b),
        Math::Or => Some(a | b),
        Math::Shl | Math::WrapShl | Math::Shr if b < 0 || b >= i64::from(width.bits()) => None,
        // A bit that falls out is an overflow.
        Math::Shl => Some(width.cut(a << b)).filter(|n| shr(width, *n, b) == a),
        Math::WrapShl => Some(width.cut(a << b)),
        Math::Shr => Some(shr(width, a, b)),
    };
    result.ok_or_else(|| overflow(math, width))
}

#[inline(always)]
fn shr(width: Width, a: i64, b: i64) -> i64 {
    if width.is_unsigned() {
        (a as u64 >> b) as i64
    } else {
        a >> b
    }
}

pub fn negate(width: Width, a: i64) -> Result<i64, String> {
    width.fit(-width.whole(a)).ok_or_else(|| crate::builtins::negation_overflow(width.name()))
}

#[cold]
pub fn overflow(math: Math, width: Width) -> String {
    let (sign, wraps) = match math {
        Math::Add => ("+", "; `+%` wraps"),
        Math::Sub => ("-", "; `-%` wraps"),
        Math::Mul => ("*", "; `*%` wraps"),
        Math::Div => ("/", ""),
        Math::Rem => ("%", ""),
        Math::Shl => ("<<", "; `<<%` lets bits fall out"),
        Math::WrapShl => ("<<%", ""),
        _ => (">>", ""),
    };
    format!("integer overflow in `{sign}` on `{}` (it traps, always{wraps})", width.name())
}

#[inline(always)]
pub fn real<T>(math: Math, a: T, b: T) -> T
where
    T: std::ops::Add<Output = T>
        + std::ops::Sub<Output = T>
        + std::ops::Mul<Output = T>
        + std::ops::Div<Output = T>
        + std::ops::Rem<Output = T>,
{
    match math {
        Math::Add => a + b,
        Math::Sub => a - b,
        Math::Mul => a * b,
        Math::Div => a / b,
        Math::Rem => a % b,
        _ => another_type(),
    }
}

/// The same number in the type `to`, if that has it. A number with a point loses what is after it.
pub fn to_whole(v: &Value, from: Width, to: Width) -> Option<Value> {
    if from.is_wide() || to.is_wide() {
        return wide::converted(v, from, to);
    }

    let n = match v {
        Value::Int(n) => to.fit(from.whole(*n)),
        Value::Char(c) => to.fit(i128::from(u32::from(*c))),
        Value::Bool(b) => Some(i64::from(*b)),
        Value::Float(x) => whole_part(*x, to),
        Value::Single(x) => whole_part(f64::from(*x), to),
        _ => another_type(),
    };
    n.map(Value::Int)
}
fn whole_part(x: f64, to: Width) -> Option<i64> {
    if x.is_nan() {
        return None;
    }

    // What needs more than 64 bits becomes the nearest number that doesn't.
    if to.bits() < 64 {
        return to.fit(i128::from(x as i64));
    }

    // And more than 128 bits become the nearest of those, which doesn't fit either.
    to.fit(x as i128)
}
/// As an error shows it.
pub fn shown(v: &Value, from: Width) -> String {
    match v {
        Value::Int(_) | Value::Wide(_) => wide::to_whole(from, v).to_string(),
        Value::Char(c) => u32::from(*c).to_string(),
        Value::Bool(b) => u8::from(*b).to_string(),
        Value::Float(x) => super::show::float(*x),
        Value::Single(x) => super::show::single(*x),
        _ => another_type(),
    }
}
/// `T.from n` has no such number.
pub fn no_room(v: &Value, from: Width, to: Width) -> String {
    format!("{} doesn't fit in {to}: use `{to}.try_from`", shown(v, from), to = to.name())
}
pub fn to_float(v: &Value, from: Width) -> f64 {
    match v {
        v if from.is_wide() => wide::to_whole(from, v).to_f64(),
        Value::Int(n) if from.is_unsigned() => *n as u64 as f64,
        Value::Int(n) => *n as f64,
        Value::Char(c) => f64::from(u32::from(*c)),
        Value::Bool(b) => f64::from(u8::from(*b)),
        v => v.float(),
    }
}
pub fn to_single(v: &Value, from: Width) -> f32 {
    match v {
        v if from.is_wide() => wide::to_whole(from, v).to_f32(),
        Value::Int(n) if from.is_unsigned() => *n as u64 as f32,
        Value::Int(n) => *n as f32,
        Value::Char(c) => u32::from(*c) as f32,
        Value::Bool(b) => f32::from(u8::from(*b)),
        v => v.float() as f32,
    }
}

/// A number of 32 bits is worked out with 64, as a built program does it.
pub fn same_size(like: &Value, x: f64) -> Value {
    match like {
        Value::Single(_) => Value::Single(x as f32),
        _ => Value::Float(x),
    }
}
/// Of two zeros, minus zero is the smaller one.
pub fn least(x: f64, y: f64) -> f64 {
    if x == y {
        f64::from_bits(x.to_bits() | y.to_bits())
    } else {
        x.min(y)
    }
}
pub fn most(x: f64, y: f64) -> f64 {
    if x == y {
        f64::from_bits(x.to_bits() & y.to_bits())
    } else {
        x.max(y)
    }
}
pub fn mul_add(x: &Value, a: &Value, b: &Value) -> Value {
    match (x, a, b) {
        (Value::Single(x), Value::Single(a), Value::Single(b)) => Value::Single(x.mul_add(*a, *b)),
        (x, a, b) => Value::Float(x.float().mul_add(a.float(), b.float())),
    }
}

impl Test {
    #[inline(always)]
    pub fn holds<T: PartialOrd>(self, a: T, b: T) -> bool {
        match self {
            Test::Same => a == b,
            Test::Differ => a != b,
            Test::Less => a < b,
            Test::AtMost => a <= b,
            Test::More => a > b,
            Test::AtLeast => a >= b,
        }
    }
    pub fn holds_for(self, order: Ordering) -> bool {
        self.holds(order, Ordering::Equal)
    }
}

impl Kind {
    pub fn of(width: Width) -> Kind {
        if width.is_wide() {
            Kind::Wide(width)
        } else if width.is_unsigned() {
            Kind::Unsigned
        } else {
            Kind::Signed
        }
    }
}

pub const NOT_IN_ORDER: &str = "a NaN can't be ordered: use `total_cmp`";
