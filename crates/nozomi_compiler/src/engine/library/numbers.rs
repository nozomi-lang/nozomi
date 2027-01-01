//! Numbers, characters and ranges.

use super::super::numbers::{self, negate};
use super::super::run::Machine;
use super::super::steps::{Do, Math, Width};
use super::super::value::{another_type, Value};
use super::Gives;
use crate::check::by_int_type;

// ---- from one type to another

/// The end of a range with its last number in it.
pub fn after(m: &mut Machine, of: &Do) -> Gives {
    let last = of.given[0].int(m)?;

    match of.width.fit(of.width.whole(last) + 1) {
        Some(end) => Ok(Value::Int(end)),
        None => Err(m.stop(of.at, crate::eval::PAST_ITS_TYPE)),
    }
}

/// The same number in the type `to`, if that has it. A number with a point loses what is after it.
fn to_whole(v: &Value, from: Width, to: Width) -> Option<i64> {
    match v {
        Value::Int(n) => to.fit(from.whole(*n)),
        Value::Char(c) => to.fit(i128::from(u32::from(*c))),
        Value::Bool(b) => Some(i64::from(*b)),
        Value::Float(x) => whole_part(*x, to),
        Value::Single(x) => whole_part(f64::from(*x), to),
        _ => another_type(),
    }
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
fn shown(v: &Value, from: Width) -> String {
    match v {
        Value::Int(n) => from.whole(*n).to_string(),
        Value::Char(c) => u32::from(*c).to_string(),
        Value::Bool(b) => u8::from(*b).to_string(),
        Value::Float(x) => super::super::show::float(*x),
        Value::Single(x) => super::super::show::single(*x),
        _ => another_type(),
    }
}

/// `T.from n`
pub fn int_from(m: &mut Machine, of: &Do) -> Gives {
    let v = of.given[0].value(m)?;

    match to_whole(&v, of.from, of.width) {
        Some(n) => Ok(Value::Int(n)),
        None => {
            let (shown, name) = (shown(&v, of.from), of.width.name());
            Err(m.stop(of.at, format!("{shown} doesn't fit in {name}: use `{name}.try_from`")))
        }
    }
}
/// A whole number loses the bits that the type has no room for.
pub fn int_truncate_from(m: &mut Machine, of: &Do) -> Gives {
    let v = of.given[0].value(m)?;

    if let Value::Int(n) = v {
        return Ok(Value::Int(of.width.cut(n)));
    }

    match to_whole(&v, of.from, of.width) {
        Some(n) => Ok(Value::Int(n)),
        None => Err(m.stop(of.at, format!("{} doesn't fit in {}", shown(&v, of.from), of.width.name()))),
    }
}
pub fn int_try_from(m: &mut Machine, of: &Do) -> Gives {
    let v = of.given[0].value(m)?;
    let n = to_whole(&v, of.from, of.width).map(Value::Int);
    Ok(Value::result(n.ok_or_else(|| match of.is_quiet {
        true => String::new(),
        false => format!("{} doesn't fit in {}", shown(&v, of.from), of.width.name()),
    })))
}
fn to_char(v: &Value, from: Width) -> Option<char> {
    to_whole(v, from, Width::U32).and_then(|n| char::from_u32(n as u32))
}
pub fn char_from(m: &mut Machine, of: &Do) -> Gives {
    let v = of.given[0].value(m)?;

    match to_char(&v, of.from) {
        Some(c) => Ok(Value::Char(c)),
        None => Err(m.stop(of.at, format!("{} is not a character", shown(&v, of.from)))),
    }
}
pub fn char_try_from(m: &mut Machine, of: &Do) -> Gives {
    let v = of.given[0].value(m)?;
    let c = to_char(&v, of.from).map(Value::Char);
    Ok(Value::result(c.ok_or_else(|| match of.is_quiet {
        true => String::new(),
        false => format!("{} is not a character", shown(&v, of.from)),
    })))
}

pub fn float_from(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Float(match of.given[0].value(m)? {
        Value::Int(n) if of.from.is_unsigned() => n as u64 as f64,
        Value::Int(n) => n as f64,
        Value::Float(x) => x,
        Value::Single(x) => f64::from(x),
        Value::Char(c) => f64::from(u32::from(c)),
        Value::Bool(b) => f64::from(u8::from(b)),
        _ => another_type(),
    }))
}
pub fn single_from(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Single(match of.given[0].value(m)? {
        Value::Int(n) if of.from.is_unsigned() => n as u64 as f32,
        Value::Int(n) => n as f32,
        Value::Float(x) => x as f32,
        Value::Single(x) => x,
        Value::Char(c) => u32::from(c) as f32,
        Value::Bool(b) => f32::from(u8::from(b)),
        _ => another_type(),
    }))
}

// ---- whole numbers

/// The first two values, as the numbers that they are.
fn two(m: &mut Machine, of: &Do) -> Result<(i128, i128), super::super::run::Out> {
    let (a, b) = (of.given[0].int(m)?, of.given[1].int(m)?);
    Ok((of.width.whole(a), of.width.whole(b)))
}

pub fn int_abs(m: &mut Machine, of: &Do) -> Gives {
    let n = of.given[0].int(m)?;

    if n >= 0 || of.width.is_unsigned() {
        return Ok(Value::Int(n));
    }

    negate(of.width, n).map(Value::Int).map_err(|why| m.stop(of.at, why))
}
pub fn int_min(m: &mut Machine, of: &Do) -> Gives {
    let (a, b) = (of.given[0].int(m)?, of.given[1].int(m)?);
    Ok(Value::Int(if of.width.is_unsigned() { (a as u64).min(b as u64) as i64 } else { a.min(b) }))
}
pub fn int_max(m: &mut Machine, of: &Do) -> Gives {
    let (a, b) = (of.given[0].int(m)?, of.given[1].int(m)?);
    Ok(Value::Int(if of.width.is_unsigned() { (a as u64).max(b as u64) as i64 } else { a.max(b) }))
}
pub fn int_clamp(m: &mut Machine, of: &Do) -> Gives {
    let (n, least) = two(m, of)?;
    let most = of.given[2].int(m)?;
    let most = of.width.whole(most);

    if least > most {
        return Err(m.stop(of.at, wrong_ends(&least.to_string(), &most.to_string())));
    }

    Ok(Value::Int(n.clamp(least, most) as i64))
}
fn wrong_ends(least: &str, most: &str) -> String {
    format!("`clamp` needs its lower end at or below its upper end, found {least} and {most}")
}
pub fn int_pow(m: &mut Machine, of: &Do) -> Gives {
    let (n, by) = (of.given[0].int(m)?, of.given[1].int(m)?);
    let power = of.width.whole(n).checked_pow(by as u32).and_then(|n| of.width.fit(n));
    power.map(Value::Int).ok_or_else(|| m.stop(of.at, "integer overflow in `pow`"))
}
pub fn int_isqrt(m: &mut Machine, of: &Do) -> Gives {
    let n = of.given[0].int(m)?;
    let n = of.width.whole(n);

    if n < 0 {
        return Err(m.stop(of.at, "`isqrt` of a negative number"));
    }

    Ok(Value::Int(n.isqrt() as i64))
}
pub fn int_div_ceil(m: &mut Machine, of: &Do) -> Gives {
    let (a, b) = (of.given[0].int(m)?, of.given[1].int(m)?);
    let down = numbers::whole(Math::Div, of.width, a, b).map_err(|why| m.stop(of.at, why))?;
    let left = numbers::whole(Math::Rem, of.width, a, b).map_err(|why| m.stop(of.at, why))?;
    let is_up = left != 0 && (of.width.whole(left) > 0) == (of.width.whole(b) > 0);
    Ok(Value::Int(if is_up { down.wrapping_add(1) } else { down }))
}
pub fn int_checked(m: &mut Machine, of: &Do, math: fn(i128, i128) -> Option<i128>) -> Gives {
    let (a, b) = two(m, of)?;
    let n = math(a, b).and_then(|n| of.width.fit(n));
    Ok(Value::option(n.map(Value::Int), of.is_bare))
}
pub fn int_checked_add(m: &mut Machine, of: &Do) -> Gives {
    int_checked(m, of, i128::checked_add)
}
pub fn int_checked_sub(m: &mut Machine, of: &Do) -> Gives {
    int_checked(m, of, i128::checked_sub)
}
pub fn int_checked_mul(m: &mut Machine, of: &Do) -> Gives {
    int_checked(m, of, i128::checked_mul)
}
fn int_saturating(m: &mut Machine, of: &Do, math: fn(i128, i128) -> i128) -> Gives {
    let (a, b) = two(m, of)?;
    let (least, most) = of.width.ends();
    Ok(Value::Int(math(a, b).clamp(least, most) as i64))
}
pub fn int_saturating_add(m: &mut Machine, of: &Do) -> Gives {
    int_saturating(m, of, i128::saturating_add)
}
pub fn int_saturating_sub(m: &mut Machine, of: &Do) -> Gives {
    int_saturating(m, of, i128::saturating_sub)
}
pub fn int_saturating_mul(m: &mut Machine, of: &Do) -> Gives {
    int_saturating(m, of, i128::saturating_mul)
}

// ---- their bits

/// Only as many bits as the type has.
fn bits(width: Width, n: i64) -> u64 {
    n as u64 & (u64::MAX >> (64 - width.bits()))
}
pub fn int_count_ones(m: &mut Machine, of: &Do) -> Gives {
    let n = of.given[0].int(m)?;
    Ok(Value::Int(bits(of.from, n).count_ones().into()))
}
pub fn int_leading_zeros(m: &mut Machine, of: &Do) -> Gives {
    let n = of.given[0].int(m)?;
    Ok(Value::Int((bits(of.from, n).leading_zeros() + of.from.bits() - 64).into()))
}
pub fn int_trailing_zeros(m: &mut Machine, of: &Do) -> Gives {
    let n = of.given[0].int(m)?;
    Ok(Value::Int(bits(of.from, n).trailing_zeros().min(of.from.bits()).into()))
}
pub fn int_is_power_of_two(m: &mut Machine, of: &Do) -> Gives {
    let n = of.given[0].int(m)?;
    let n = of.from.whole(n);
    Ok(Value::Bool(n > 0 && n.count_ones() == 1))
}
pub fn int_next_power_of_two(m: &mut Machine, of: &Do) -> Gives {
    let n = of.given[0].int(m)?;
    let n = of.width.whole(n).max(1) as u64;

    // For a signed type, the largest one of these is its sign.
    match n.checked_next_power_of_two().filter(|n| *n <= bits(of.width, -1)) {
        Some(n) => Ok(Value::Int(of.width.cut(n as i64))),
        None => Err(m.stop(of.at, "integer overflow in `next_power_of_two`")),
    }
}
fn turned(width: Width, n: i64, left: u32) -> Value {
    let (n, size) = (bits(width, n), width.bits());
    let left = left % size;
    let turned = if left == 0 { n } else { n << left | n >> (size - left) };
    Value::Int(width.cut(turned as i64))
}
pub fn int_rotate_left(m: &mut Machine, of: &Do) -> Gives {
    let (n, by) = (of.given[0].int(m)?, of.given[1].int(m)?);
    Ok(turned(of.width, n, by as u32))
}
pub fn int_rotate_right(m: &mut Machine, of: &Do) -> Gives {
    let (n, by) = (of.given[0].int(m)?, of.given[1].int(m)?);
    Ok(turned(of.width, n, (by as u32).wrapping_neg()))
}

fn int_to_bytes(m: &mut Machine, of: &Do, is_little: bool) -> Gives {
    let n = of.given[0].int(m)?;
    let mut bytes = n.to_le_bytes()[..of.from.bits() as usize / 8].to_vec();

    if !is_little {
        bytes.reverse();
    }

    Ok(Value::many(bytes.into_iter().map(|b| Value::Int(b.into())).collect()))
}
pub fn int_to_le_bytes(m: &mut Machine, of: &Do) -> Gives {
    int_to_bytes(m, of, true)
}
pub fn int_to_be_bytes(m: &mut Machine, of: &Do) -> Gives {
    int_to_bytes(m, of, false)
}
fn int_from_bytes(m: &mut Machine, of: &Do, is_little: bool) -> Gives {
    let list = of.given[0].value(m)?;
    let (size, found) = (of.width.bits() as usize / 8, m.length(&list));

    if size != found {
        let (name, order) = (of.width.name(), if is_little { "le" } else { "be" });
        let s = if size == 1 { "" } else { "s" };
        return Err(m.stop(of.at, format!("`{name}.from_{order}_bytes` needs {size} byte{s}, found {found}")));
    }

    let n = m.with_items(&list, |items| {
        let add = |n: u64, byte: &Value| n << 8 | byte.int() as u64;
        if is_little {
            items.iter().rfold(0, add)
        } else {
            items.iter().fold(0, add)
        }
    });
    Ok(Value::Int(of.width.cut(n as i64)))
}
pub fn int_from_le_bytes(m: &mut Machine, of: &Do) -> Gives {
    int_from_bytes(m, of, true)
}
pub fn int_from_be_bytes(m: &mut Machine, of: &Do) -> Gives {
    int_from_bytes(m, of, false)
}

// ---- numbers with a point

/// A number of 32 bits is worked out with 64, as a built program does it.
fn same_size(like: &Value, x: f64) -> Value {
    match like {
        Value::Single(_) => Value::Single(x as f32),
        _ => Value::Float(x),
    }
}
macro_rules! floats {
    ($($name:ident $of:ident)*) => { $(
        pub fn $name(m: &mut Machine, of: &Do) -> Gives {
            let x = of.given[0].value(m)?;
            Ok(same_size(&x, x.float().$of()))
        }
    )* };
}
floats! {
    float_sqrt sqrt float_abs abs float_floor floor float_ceil ceil float_round round float_trunc trunc
    float_fract fract float_sin sin float_cos cos float_tan tan float_asin asin float_acos acos
    float_atan atan float_exp exp float_ln ln float_log2 log2 float_log10 log10
}
macro_rules! pairs_of_floats {
    ($($name:ident $math:expr;)*) => { $(
        pub fn $name(m: &mut Machine, of: &Do) -> Gives {
            let (x, y) = (of.given[0].value(m)?, of.given[1].value(m)?);
            Ok(same_size(&x, $math(x.float(), y.float())))
        }
    )* };
}
pairs_of_floats! {
    float_atan2 f64::atan2;
    float_pow |x: f64, y: f64| if y == 2.0 { x * x } else { x.powf(y) };
    float_min least;
    float_max most;
}
/// Of two zeros, minus zero is the smaller one.
fn least(x: f64, y: f64) -> f64 {
    if x == y {
        f64::from_bits(x.to_bits() | y.to_bits())
    } else {
        x.min(y)
    }
}
fn most(x: f64, y: f64) -> f64 {
    if x == y {
        f64::from_bits(x.to_bits() & y.to_bits())
    } else {
        x.max(y)
    }
}
pub fn float_clamp(m: &mut Machine, of: &Do) -> Gives {
    let [x, low, high] = [of.given[0].value(m)?, of.given[1].value(m)?, of.given[2].value(m)?];

    // An end that is NaN isn't in order either.
    if !(low.float() <= high.float()) {
        return Err(m.stop(of.at, wrong_ends(&shown(&low, of.from), &shown(&high, of.from))));
    }

    let clamped = if x.float().is_nan() { x.float() } else { most(least(x.float(), high.float()), low.float()) };
    Ok(same_size(&x, clamped))
}
pub fn float_mul_add(m: &mut Machine, of: &Do) -> Gives {
    let all = [of.given[0].value(m)?, of.given[1].value(m)?, of.given[2].value(m)?];

    Ok(match all {
        [Value::Single(x), Value::Single(a), Value::Single(b)] => Value::Single(x.mul_add(a, b)),
        [x, a, b] => Value::Float(x.float().mul_add(a.float(), b.float())),
    })
}
pub fn float_is_nan(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(of.given[0].float(m)?.is_nan()))
}
pub fn float_is_infinite(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(of.given[0].float(m)?.is_infinite()))
}
pub fn float_is_finite(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(of.given[0].float(m)?.is_finite()))
}
pub fn float_ieee_eq(m: &mut Machine, of: &Do) -> Gives {
    let (x, y) = (of.given[0].float(m)?, of.given[1].float(m)?);
    Ok(Value::Bool(x == y))
}
pub fn float_total_cmp(m: &mut Machine, of: &Do) -> Gives {
    let (x, y) = (of.given[0].float(m)?, of.given[1].float(m)?);
    Ok(Value::Int(x.total_cmp(&y) as i64))
}

// ---- characters

macro_rules! kinds_of_chars {
    ($($name:ident $is:ident)*) => { $(
        pub fn $name(m: &mut Machine, of: &Do) -> Gives {
            Ok(Value::Bool(of.given[0].value(m)?.char().$is()))
        }
    )* };
}
kinds_of_chars! {
    char_is_digit is_ascii_digit char_is_alphabetic is_alphabetic char_is_alphanumeric is_alphanumeric
    char_is_whitespace is_whitespace char_is_uppercase is_uppercase char_is_lowercase is_lowercase
    char_is_punctuation is_ascii_punctuation
}
pub fn char_to_digit(m: &mut Machine, of: &Do) -> Gives {
    let digit = of.given[0].value(m)?.char().to_digit(10);
    Ok(Value::option(digit.map(|n| Value::Int(n.into())), of.is_bare))
}
/// `ß` in upper case is two characters, which isn't a `char`.
fn only(c: char, mut changed: impl Iterator<Item = char>) -> Value {
    Value::Char(changed.next().filter(|_| changed.next().is_none()).unwrap_or(c))
}
pub fn char_lower(m: &mut Machine, of: &Do) -> Gives {
    let c = of.given[0].value(m)?.char();
    Ok(only(c, c.to_lowercase()))
}
pub fn char_upper(m: &mut Machine, of: &Do) -> Gives {
    let c = of.given[0].value(m)?.char();
    Ok(only(c, c.to_uppercase()))
}
pub fn char_as_text(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::text(of.given[0].value(m)?.char()))
}

// ---- ranges

pub fn range_start(m: &mut Machine, of: &Do) -> Gives {
    let range = of.given[0].value(m)?;
    Ok(Value::Int(m.ends(&range).0))
}
pub fn range_end(m: &mut Machine, of: &Do) -> Gives {
    let range = of.given[0].value(m)?;
    Ok(Value::Int(m.ends(&range).1))
}
pub fn range_len(m: &mut Machine, of: &Do) -> Gives {
    let range = of.given[0].value(m)?;
    let (start, end) = m.ends(&range);
    let count = (of.from.whole(end) - of.from.whole(start)).max(0);

    match u64::try_from(count) {
        Ok(count) => Ok(Value::Int(count as i64)),
        Err(_) => Err(m.stop(of.at, "this range has too many numbers to count")),
    }
}

impl Machine<'_> {
    /// Both ends of a range, or of a borrow of one.
    pub fn ends(&self, range: &Value) -> (i64, i64) {
        self.behind(range, |v| match v {
            Value::Many(ends) => (ends[0].int(), ends[1].int()),
            _ => another_type(),
        })
    }
}

// ---- numbers in a text

/// A number of this type, as Rust reads it.
pub fn read_int(text: &str, width: Width) -> Option<i64> {
    by_int_type!(width.name(), T => text.parse::<T>().ok().map(|n| n as i64))
}
pub fn read_int_of(text: &str, base: u32, width: Width) -> Option<i64> {
    by_int_type!(width.name(), T => T::from_str_radix(text, base).ok().map(|n| n as i64))
}
