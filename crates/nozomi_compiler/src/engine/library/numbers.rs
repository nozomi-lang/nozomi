//! Numbers, characters and ranges.

use super::super::numbers::{
    self, least, most, mul_add, negate, no_room, same_size, shown, to_float, to_single, to_whole,
};
use super::super::run::Machine;
use super::super::steps::{Do, Math, Width};
use super::super::value::{another_type, Value};
use super::super::wide;
use super::Gives;
use crate::builtins::overflow;
use crate::check::by_int_type;

// ---- from one type to another

/// The end of a range with its last number in it.
pub fn after(m: &mut Machine, of: &Do) -> Gives {
    let end = if of.width.is_wide() {
        let last = of.given[0].wide(m)?;
        wide::next(of.width, last).map(Value::of_wide)
    } else {
        let last = of.given[0].int(m)?;
        of.width.fit(of.width.whole(last) + 1).map(Value::Int)
    };

    match end {
        Some(end) => Ok(end),
        None => Err(m.stop(of.at, crate::eval::PAST_ITS_TYPE)),
    }
}

/// `T.from n`
pub fn int_from(m: &mut Machine, of: &Do) -> Gives {
    let v = of.given[0].value(m)?;

    match to_whole(&v, of.from, of.width) {
        Some(n) => Ok(n),
        None => Err(m.stop(of.at, no_room(&v, of.from, of.width))),
    }
}
/// A whole number loses the bits that the type has no room for.
pub fn int_truncate_from(m: &mut Machine, of: &Do) -> Gives {
    let v = of.given[0].value(m)?;

    if let Value::Int(_) | Value::Wide(_) = v {
        // The `i128` has the same lowest bits.
        let n = if of.from.is_wide() { v.wide() } else { of.from.whole(v.int()) };
        return Ok(if of.width.is_wide() { Value::of_wide(n) } else { Value::Int(of.width.cut(n as i64)) });
    }

    match to_whole(&v, of.from, of.width) {
        Some(n) => Ok(n),
        None => Err(m.stop(of.at, format!("{} doesn't fit in {}", shown(&v, of.from), of.width.name()))),
    }
}
pub fn int_try_from(m: &mut Machine, of: &Do) -> Gives {
    let v = of.given[0].value(m)?;
    let n = to_whole(&v, of.from, of.width);
    Ok(Value::result(n.ok_or_else(|| match of.is_quiet {
        true => String::new(),
        false => format!("{} doesn't fit in {}", shown(&v, of.from), of.width.name()),
    })))
}
fn to_char(v: &Value, from: Width) -> Option<char> {
    to_whole(v, from, Width::U32).and_then(|n| char::from_u32(n.int() as u32))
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
    Ok(Value::Float(to_float(&of.given[0].value(m)?, of.from)))
}
pub fn single_from(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Single(to_single(&of.given[0].value(m)?, of.from)))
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
pub(super) fn wrong_ends(least: &str, most: &str) -> String {
    format!("`clamp` needs its lower end at or below its upper end, found {least} and {most}")
}
pub fn int_pow(m: &mut Machine, of: &Do) -> Gives {
    let (n, by) = (of.given[0].int(m)?, of.given[1].int(m)?);
    let power = of.width.whole(n).checked_pow(by as u32).and_then(|n| of.width.fit(n));
    power.map(Value::Int).ok_or_else(|| m.stop(of.at, overflow("pow", of.width.name())))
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
        None => Err(m.stop(of.at, overflow("next_power_of_two", of.width.name()))),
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
    let [x, a, b] = [of.given[0].value(m)?, of.given[1].value(m)?, of.given[2].value(m)?];
    Ok(mul_add(&x, &a, &b))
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
pub(super) const TOO_MANY: &str = "this range has too many numbers to count";
pub fn range_len(m: &mut Machine, of: &Do) -> Gives {
    let range = of.given[0].value(m)?;
    let (start, end) = m.ends(&range);
    let count = (of.from.whole(end) - of.from.whole(start)).max(0);

    match u64::try_from(count) {
        Ok(count) => Ok(Value::Int(count as i64)),
        Err(_) => Err(m.stop(of.at, TOO_MANY)),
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
pub fn read_int(text: &str, width: Width) -> Option<Value> {
    by_int_type!(width.name(), T => text.parse::<T>().ok().map(|n| read(n as i128, width)))
}
pub fn read_int_of(text: &str, base: u32, width: Width) -> Option<Value> {
    by_int_type!(width.name(), T => T::from_str_radix(text, base).ok().map(|n| read(n as i128, width)))
}
fn read(n: i128, width: Width) -> Value {
    if width.is_wide() {
        Value::of_wide(n)
    } else {
        Value::Int(n as i64)
    }
}

/// The number with these digits, and a point before the last `decimals` of them.
pub fn nearest(m: &mut Machine, of: &Do) -> Gives {
    let (digits, decimals) = (of.given[0].int(m)? as u64, of.given[1].int(m)? as u64);
    let number = format!("{digits}e-{decimals}").parse().ok().map(Value::Float);
    Ok(Value::option(number, of.is_bare))
}
pub fn trailing_zeros(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Int(of.given[0].int(m)?.trailing_zeros().into()))
}
/// Eight bytes of a Vector as one number.
pub fn eight_bytes(m: &mut Machine, of: &Do) -> Gives {
    let bytes = of.given[0].value(m)?;
    let at = of.given[1].int(m)? as u64;
    let eight = m.with_some(&bytes, at, 8, |bytes| bytes.iter().rev().fold(0, |all, b| all << 8 | b.int()));
    Ok(Value::Int(eight.unwrap_or_else(|_| another_type())))
}
pub fn cores(_: &mut Machine, _: &Do) -> Gives {
    Ok(Value::size(std::thread::available_parallelism().map_or(1, |n| n.get())))
}
