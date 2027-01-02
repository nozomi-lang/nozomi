// What the code that `nozomi build` makes needs at run time: traps, text, and
// the Rust stand-ins for the standard library, as `builtins.rs` has them for
// the interpreter. How it ends and prints is in `program.rs`, or in `library.rs`
// for a crate that Rust code uses.

// One in each line: a program only gets those that it needs.
use super::Items;
use super::String;
use super::Vector;
use decimals::digits_of;
pub use decimals::nearest;
use decimals::write_digits;
use decimals::Decimal;
use decimals::Fixed;
use std::cell::Cell;
use std::cmp::Ordering;
use std::hash::{BuildHasher, Hash, RandomState};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering as Order};
use std::sync::Mutex;

// ---- traps

/// Functions that stop the program. LLVM likes to make one call of several equal
/// ones, and then a crash can't tell which of them it was. It never joins code
/// that ends in assembly, so each call has an empty piece of it at its end.
macro_rules! stops { ($($v:vis fn $f:ident($($x:ident: $t:ty),*) $body:block)*) => { $(
    #[inline(always)]
    $v fn $f($($x: $t),*) -> ! {
        #[cold]
        #[inline(never)]
        fn cold($($x: $t),*) {
            // Seen as a function that may come back, or the end would be removed.
            if std::hint::black_box(true) { $body }
        }

        cold($($x),*);

        #[cfg(all(not(miri), any(target_arch = "aarch64", target_arch = "x86_64")))]
        // SAFETY: `cold` never comes back, so nothing gets here.
        unsafe { std::arch::asm!("", options(noreturn, nomem, nostack)) }
        #[cfg(not(all(not(miri), any(target_arch = "aarch64", target_arch = "x86_64"))))]
        std::process::abort()
    }
)* } }
stops! { pub fn trap(message: &str, at: &str) { stop(message, at, "") } }
stops! {
    pub fn not_true(what: &str, compared: Option<[&dyn Show; 2]>, at: &str) {
        let sides = compared.map(|sides| sides.map(debugged));
        trap(&reasons::not_true(what, sides.as_ref().map(|[left, right]| [&**left, &**right])), at)
    }
}
fn debugged(x: &dyn Show) -> String {
    let mut out = String::new();
    x.debug(&mut out);
    out
}

// ---- numbers

pub trait Num: Copy {
    fn add(self, o: Self, at: &str) -> Self;
    fn sub(self, o: Self, at: &str) -> Self;
    fn mul(self, o: Self, at: &str) -> Self;
    fn div(self, o: Self, at: &str) -> Self;
    fn rem(self, o: Self, at: &str) -> Self;
    fn neg(self, at: &str) -> Self;
    fn zero() -> Self;
    fn one() -> Self;
}
pub trait Int: Num + Ord {
    fn wrap_add(self, o: Self, at: &str) -> Self;
    fn wrap_sub(self, o: Self, at: &str) -> Self;
    fn wrap_mul(self, o: Self, at: &str) -> Self;
    fn chk_add(self, o: Self) -> Option<Self>;
    fn chk_sub(self, o: Self) -> Option<Self>;
    fn chk_mul(self, o: Self) -> Option<Self>;
    fn sat_add(self, o: Self) -> Self;
    fn sat_sub(self, o: Self) -> Self;
    fn sat_mul(self, o: Self) -> Self;
    fn shl(self, o: Self, at: &str) -> Self;
    fn wrap_shl(self, o: Self, at: &str) -> Self;
    fn shr(self, o: Self, at: &str) -> Self;
    fn abs(self, at: &str) -> Self;
    fn pow(self, e: u32, at: &str) -> Self;
    fn root(self, at: &str) -> Self;
    fn ones(self) -> u32;
    fn div_ceil(self, o: Self, at: &str) -> Self;
    fn is_power_of_two(self) -> bool;
    fn next_power_of_two(self, at: &str) -> Self;
    fn zeros(self) -> [u32; 2];
    fn turn(self, left: u32) -> Self;
    fn bytes(self, is_little: bool) -> Vector<u8>;
    fn of_bytes(bytes: &[u8], is_little: bool) -> Option<Self>;
    fn of_base(text: &str, base: u32) -> Option<Self>;
    fn narrow(n: i128) -> Option<Self>;
    fn narrow_unsigned(n: u128) -> Option<Self>;
    /// The low bits of `n`.
    fn cut(n: u128) -> Self;
    fn next(self) -> Option<Self>;
    /// How many numbers there are up to `end`, and the one after `n` of them.
    fn count_to(self, end: Self) -> u128;
    fn skip(self, n: u128) -> Self;
    /// Every number up to `end`.
    fn up_to(self, end: Self) -> impl DoubleEndedIterator<Item = Self> + Rounds + Clone;
    /// Call `f` with this number and the ones after it, `count` in all.
    fn each(self, count: u128, f: impl FnMut(Self));
    const NAME: &'static str;
}
stops! {
    fn overflow(op: &str, ty: &str, at: &str) { trap(&reasons::overflow(op, ty), at) }
}
macro_rules! checked { ($a:expr, $f:ident, $b:expr, $op:literal, $t:ty, $at:expr) => {
    match $a.$f($b) { Some(x) => x, None => overflow($op, stringify!($t), $at) }
} }
/// Arithmetic that can't overflow, which `ranges.rs` finds. A build with
/// `--debug` checks that. LLVM learns from it that the result is in range,
/// which plain wrapping doesn't tell it.
pub trait Fits: Sized {
    fn add(self, o: Self, at: &str) -> Self;
    fn sub(self, o: Self, at: &str) -> Self;
    fn mul(self, o: Self, at: &str) -> Self;
    fn shl(self, o: Self, at: &str) -> Self;
    fn wrap_shl(self, o: Self, at: &str) -> Self;
    fn shr(self, o: Self, at: &str) -> Self;
}
macro_rules! fits { ($a:expr, $checked:ident, $unchecked:ident, $b:expr, $at:expr) => {
    if cfg!(debug_assertions) {
        match $a.$checked($b) {
            Some(x) => x,
            None => trap("a bug in the compiler: this overflows", $at),
        }
    } else {
        // SAFETY: no two numbers that come here overflow.
        unsafe { $a.$unchecked($b) }
    }
} }
fn is_shift(by: i128, bits: u32, at: &str) {
    if !(0..i128::from(bits)).contains(&by) { trap("a bug in the compiler: this shifts by too much", at) }
}
macro_rules! ints { ($($t:ident)*) => { $(
    impl Num for $t {
        #[inline(always)] fn add(self, o: Self, at: &str) -> Self { checked!(self, checked_add, o, "+", $t, at) }
        #[inline(always)] fn sub(self, o: Self, at: &str) -> Self { checked!(self, checked_sub, o, "-", $t, at) }
        #[inline(always)] fn mul(self, o: Self, at: &str) -> Self { checked!(self, checked_mul, o, "*", $t, at) }
        #[inline(always)] fn div(self, o: Self, at: &str) -> Self {
            if o == 0 { trap("division by zero", at) }
            checked!(self, checked_div, o, "/", $t, at)
        }
        #[inline(always)] fn rem(self, o: Self, at: &str) -> Self {
            if o == 0 { trap("remainder by zero", at) }
            checked!(self, checked_rem, o, "%", $t, at)
        }
        #[inline(always)] fn neg(self, at: &str) -> Self {
            match self.checked_neg() { Some(x) => x, None => overflow("-", stringify!($t), at) }
        }
        #[inline(always)] fn zero() -> Self { 0 }
        #[inline(always)] fn one() -> Self { 1 }
    }
    impl Fits for $t {
        #[inline(always)] fn add(self, o: Self, at: &str) -> Self { fits!(self, checked_add, unchecked_add, o, at) }
        #[inline(always)] fn sub(self, o: Self, at: &str) -> Self { fits!(self, checked_sub, unchecked_sub, o, at) }
        #[inline(always)] fn mul(self, o: Self, at: &str) -> Self { fits!(self, checked_mul, unchecked_mul, o, at) }
        // These lose bits or shift by too much if a proof is wrong, but none reads other memory.
        #[inline(always)] fn shl(self, o: Self, at: &str) -> Self {
            if cfg!(debug_assertions) && !u32::try_from(o).is_ok_and(|n| self.checked_shl(n).is_some_and(|r| r >> n == self)) {
                trap("a bug in the compiler: this shift loses bits", at)
            }
            self.wrapping_shl(o as u32)
        }
        #[inline(always)] fn wrap_shl(self, o: Self, at: &str) -> Self {
            if cfg!(debug_assertions) { is_shift(o as i128, $t::BITS, at) }
            self.wrapping_shl(o as u32)
        }
        #[inline(always)] fn shr(self, o: Self, at: &str) -> Self {
            if cfg!(debug_assertions) { is_shift(o as i128, $t::BITS, at) }
            self.wrapping_shr(o as u32)
        }
    }
    impl Int for $t {
        #[inline(always)] fn wrap_add(self, o: Self, _: &str) -> Self { self.wrapping_add(o) }
        #[inline(always)] fn wrap_sub(self, o: Self, _: &str) -> Self { self.wrapping_sub(o) }
        #[inline(always)] fn wrap_mul(self, o: Self, _: &str) -> Self { self.wrapping_mul(o) }
        #[inline(always)] fn chk_add(self, o: Self) -> Option<Self> { self.checked_add(o) }
        #[inline(always)] fn chk_sub(self, o: Self) -> Option<Self> { self.checked_sub(o) }
        #[inline(always)] fn chk_mul(self, o: Self) -> Option<Self> { self.checked_mul(o) }
        #[inline(always)] fn sat_add(self, o: Self) -> Self { self.saturating_add(o) }
        #[inline(always)] fn sat_sub(self, o: Self) -> Self { self.saturating_sub(o) }
        #[inline(always)] fn sat_mul(self, o: Self) -> Self { self.saturating_mul(o) }
        #[inline(always)] fn shl(self, o: Self, at: &str) -> Self {
            // A bit shifted out is an overflow.
            let r = u32::try_from(o).ok().and_then(|n| self.checked_shl(n).filter(|r| r >> n == self));
            match r { Some(x) => x, None => overflow("<<", stringify!($t), at) }
        }
        #[inline(always)] fn wrap_shl(self, o: Self, at: &str) -> Self {
            match u32::try_from(o).ok().and_then(|n| self.checked_shl(n)) { Some(x) => x, None => overflow("<<%", stringify!($t), at) }
        }
        #[inline(always)] fn shr(self, o: Self, at: &str) -> Self {
            match u32::try_from(o).ok().and_then(|n| self.checked_shr(n)) { Some(x) => x, None => overflow(">>", stringify!($t), at) }
        }
        fn abs(self, at: &str) -> Self { if self < Self::zero() { Num::neg(self, at) } else { self } }
        fn pow(self, e: u32, at: &str) -> Self {
            match self.checked_pow(e) { Some(x) => x, None => overflow("pow", stringify!($t), at) }
        }
        #[inline(always)] fn root(self, at: &str) -> Self {
            if self < Self::zero() { trap("`isqrt` of a negative number", at) }
            self.isqrt()
        }
        #[inline(always)] fn ones(self) -> u32 { self.count_ones() }
        fn div_ceil(self, o: Self, at: &str) -> Self {
            if o == 0 { trap("division by zero", at) }
            if self % o != 0 && (self % o > 0) == (o > 0) { self / o + 1 } else { self / o }
        }
        #[inline(always)] fn is_power_of_two(self) -> bool { self > 0 && self.count_ones() == 1 }
        fn next_power_of_two(self, at: &str) -> Self {
            let one: $t = 1;
            let made = if self <= one { Some(one) } else { one.checked_shl($t::BITS - (self - one).leading_zeros()) };
            match made { Some(n) => n, None => overflow("next_power_of_two", stringify!($t), at) }
        }
        /// Before the first bit that is set, and after the last one.
        #[inline(always)] fn zeros(self) -> [u32; 2] { [self.leading_zeros(), self.trailing_zeros()] }
        #[inline(always)] fn turn(self, left: u32) -> Self { self.rotate_left(left) }
        fn bytes(self, is_little: bool) -> Vector<u8> {
            (if is_little { self.to_le_bytes() } else { self.to_be_bytes() }).into_iter().collect()
        }
        #[inline(always)] fn of_bytes(bytes: &[u8], is_little: bool) -> Option<Self> {
            let bytes = bytes.try_into().ok()?;
            Some(if is_little { Self::from_le_bytes(bytes) } else { Self::from_be_bytes(bytes) })
        }
        fn of_base(text: &str, base: u32) -> Option<Self> { Self::from_str_radix(text, base).ok() }
        fn narrow(n: i128) -> Option<Self> { n.try_into().ok() }
        fn narrow_unsigned(n: u128) -> Option<Self> { n.try_into().ok() }
        fn cut(n: u128) -> Self { n as $t }
        fn next(self) -> Option<Self> { self.checked_add(1) }
        fn count_to(self, end: Self) -> u128 { if self < end { (end as u128).wrapping_sub(self as u128) } else { 0 } }
        fn skip(self, n: u128) -> Self { self.wrapping_add(n as $t) }
        fn up_to(self, end: Self) -> impl DoubleEndedIterator<Item = Self> + Rounds + Clone { self..end }
        #[inline(always)] fn each(self, count: u128, mut f: impl FnMut(Self)) {
            if count > 0 {
                // The last one apart: the one after it may not fit the type.
                let last = self.skip(count - 1);
                for n in self..last { f(n) }
                f(last)
            }
        }
        const NAME: &'static str = stringify!($t);
    }
    impl Show for $t {
        #[inline]
        fn debug(&self, out: &mut String) {
            use std::fmt::Write;
            let Ok(n) = u64::try_from(self.abs_diff(0)) else { return write!(out, "{self}").unwrap() };
            if *self < 0 { out.push_str("-") }
            decimal(out, n)
        }
        fn compound(&self) -> bool { *self < 0 }
    }
)* } }
macro_rules! floats { ($($t:ident)*) => { $(
    impl Num for $t {
        #[inline(always)] fn add(self, o: Self, _: &str) -> Self { self + o }
        #[inline(always)] fn sub(self, o: Self, _: &str) -> Self { self - o }
        #[inline(always)] fn mul(self, o: Self, _: &str) -> Self { self * o }
        #[inline(always)] fn div(self, o: Self, _: &str) -> Self { self / o }
        #[inline(always)] fn rem(self, o: Self, _: &str) -> Self { self % o }
        #[inline(always)] fn neg(self, _: &str) -> Self { -self }
        #[inline(always)] fn zero() -> Self { 0.0 }
        #[inline(always)] fn one() -> Self { 1.0 }
    }
    impl Show for $t {
        #[inline]
        fn debug(&self, out: &mut String) {
            if !self.is_finite() { return out.push_str(if self.is_nan() { "NaN" } else if *self > 0.0 { "inf" } else { "-inf" }) }
            if self.is_sign_negative() { out.push_str("-") }
            if self.fract() == 0.0 && self.abs() < 1e15 {
                decimal(out, self.abs() as u64);
                return out.push_str(".0")
            }
            const SIZE: u32 = $t::MANTISSA_DIGITS - 1;
            let bits = self.to_bits() as u64;
            let (whole, power) = (bits & ((1 << SIZE) - 1), (bits >> SIZE) as i32 & (2 * $t::MAX_EXP - 1));
            // The smallest numbers have no first bit that is left out.
            let first = ((power > 0) as u64) << SIZE;
            float(out, whole | first, power.max(1) - $t::MAX_EXP + 1 - SIZE as i32, whole == 0 && power > 1)
        }
        fn compound(&self) -> bool { *self < 0.0 }
    }
)* } }
#[inline(never)]
fn float(out: &mut String, whole: u64, power: i32, is_near: bool) {
    let number = Decimal::new(whole, power, is_near);
    let (size, room) = number.size();
    write_more(out, size, room, |place| number.write(place))
}
ints!(i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 usize isize);
floats!(f32 f64);

/// Anything `u32.from` or `f64.from` takes.
pub trait Number: Copy {
    fn to_int<T: Int>(self) -> Option<T>;
    fn truncate<T: Int>(self) -> Option<T> { self.to_int() }
    fn to_f32(self) -> f32;
    fn to_f64(self) -> f64;
    fn text(self) -> std::string::String;
}
macro_rules! numbers { ($($t:ident)*) => { $(
    impl Number for $t {
        fn truncate<T: Int>(self) -> Option<T> { Some(T::cut(self as u128)) }
        fn to_int<T: Int>(self) -> Option<T> { T::narrow(self as i128) }
        fn to_f32(self) -> f32 { self as f32 }
        fn to_f64(self) -> f64 { self as f64 }
        fn text(self) -> std::string::String { reasons::digits(self as i128) }
    }
)* } }
numbers!(i8 i16 i32 i64 i128 u8 u16 u32 u64 usize isize);
macro_rules! float_numbers { ($($t:ident)*) => { $(
    impl Number for $t {
        fn to_int<T: Int>(self) -> Option<T> { self.truncate() }
        fn truncate<T: Int>(self) -> Option<T> {
            // What doesn't fit in 64 bits becomes the nearest number that does, which is too
            // large for a smaller type.
            if size_of::<T>() < 8 { return if self.is_nan() { None } else { T::narrow(i128::from(self as i64)) } }
            let n = self.trunc() as f64;
            // Up to 2^63, which is much faster than with 128 bits.
            if n.abs() < 9223372036854775808.0 { T::narrow(i128::from(n as i64)) }
            else if n >= 0.0 && n < u128::MAX as f64 { T::narrow_unsigned(n as u128) }
            else if n < 0.0 && n >= i128::MIN as f64 { T::narrow(n as i128) }
            else { None }
        }
        fn to_f32(self) -> f32 { self as f32 }
        fn to_f64(self) -> f64 { self as f64 }
        fn text(self) -> std::string::String {
            let mut out = String::new();
            self.debug(&mut out);
            out.to_string()
        }
    }
)* } }
float_numbers!(f32 f64);
impl Number for u128 {
    fn truncate<T: Int>(self) -> Option<T> { Some(T::cut(self)) }
    fn to_int<T: Int>(self) -> Option<T> { T::narrow_unsigned(self) }
    fn to_f32(self) -> f32 { self as f32 }
    fn to_f64(self) -> f64 { self as f64 }
    fn text(self) -> std::string::String { self.to_string() }
}
impl Number for char {
    fn to_int<T: Int>(self) -> Option<T> { T::narrow(self as i128) }
    fn to_f32(self) -> f32 { self as u32 as f32 }
    fn to_f64(self) -> f64 { self as u32 as f64 }
    fn text(self) -> std::string::String { reasons::digits(self as i128) }
}
impl Number for bool {
    fn to_int<T: Int>(self) -> Option<T> { T::narrow(self as i128) }
    fn to_f32(self) -> f32 { self as u8 as f32 }
    fn to_f64(self) -> f64 { self as u8 as f64 }
    fn text(self) -> std::string::String { reasons::digits(self as i128) }
}
#[inline(always)]
pub fn int_from<T: Int>(x: impl Number, at: &str) -> T {
    match x.to_int() {
        Some(x) => x,
        None => misfit(x, T::NAME, at),
    }
}
#[inline(always)]
pub fn int_truncate_from<T: Int>(x: impl Number, at: &str) -> T {
    match x.truncate() { Some(x) => x, None => trap(&reasons::no_fit(&x.text(), T::NAME), at) }
}
#[inline(always)]
pub fn int_try_from<T: Int>(x: impl Number) -> Result<T, String> {
    match x.to_int() { Some(x) => Ok(x), None => Err(no_fit(x, T::NAME)) }
}
#[inline(always)]
pub fn int_try_from_quiet<T: Int>(x: impl Number) -> Result<T, String> { x.to_int().ok_or(text("")) }
#[cold]
#[inline(never)]
fn no_fit(x: impl Number, name: &str) -> String { reasons::no_fit(&x.text(), name).into() }
stops! {
    fn misfit(x: impl Number, name: &str, at: &str) {
        trap(&reasons::misfit(&x.text(), name), at)
    }
}
stops! { fn not_a_char(x: impl Number, at: &str) { trap(&format!("{} is not a character", x.text()), at) } }
#[inline(always)]
fn to_char(x: impl Number) -> Option<char> { x.to_int().and_then(char::from_u32) }
#[inline(always)]
pub fn char_from(x: impl Number, at: &str) -> char {
    match to_char(x) { Some(c) => c, None => not_a_char(x, at) }
}
pub fn char_try_from_quiet(x: impl Number) -> Result<char, String> { to_char(x).ok_or(text("")) }
pub fn char_try_from(x: impl Number) -> Result<char, String> {
    to_char(x).ok_or_else(|| format!("{} is not a character", x.text()).into())
}
pub fn int_abs<T: Int>(x: T, at: &str) -> T { x.abs(at) }
pub fn int_pow<T: Int>(x: T, e: u32, at: &str) -> T { x.pow(e, at) }
#[inline(always)] pub fn int_checked_add<T: Int>(x: T, o: T) -> Option<T> { x.chk_add(o) }
#[inline(always)] pub fn int_checked_sub<T: Int>(x: T, o: T) -> Option<T> { x.chk_sub(o) }
#[inline(always)] pub fn int_checked_mul<T: Int>(x: T, o: T) -> Option<T> { x.chk_mul(o) }
#[inline(always)] pub fn int_saturating_add<T: Int>(x: T, o: T) -> T { x.sat_add(o) }
#[inline(always)] pub fn int_saturating_sub<T: Int>(x: T, o: T) -> T { x.sat_sub(o) }
#[inline(always)] pub fn int_saturating_mul<T: Int>(x: T, o: T) -> T { x.sat_mul(o) }
pub fn int_isqrt<T: Int>(x: T, at: &str) -> T { x.root(at) }
pub fn int_count_ones<T: Int>(x: T) -> u32 { x.ones() }
pub fn int_div_ceil<T: Int>(x: T, o: T, at: &str) -> T { x.div_ceil(o, at) }
pub fn int_is_power_of_two<T: Int>(x: T) -> bool { x.is_power_of_two() }
pub fn int_next_power_of_two<T: Int>(x: T, at: &str) -> T { x.next_power_of_two(at) }
pub fn int_leading_zeros<T: Int>(x: T) -> u32 { x.zeros()[0] }
pub fn int_trailing_zeros<T: Int>(x: T) -> u32 { x.zeros()[1] }
pub fn int_rotate_left<T: Int>(x: T, n: u32) -> T { x.turn(n) }
/// Every number of bits is a power of 2, so a turn to the left by `-n` is one to the right.
pub fn int_rotate_right<T: Int>(x: T, n: u32) -> T { x.turn(n.wrapping_neg()) }
pub fn int_to_le_bytes<T: Int>(x: T) -> Vector<u8> { x.bytes(true) }
pub fn int_to_be_bytes<T: Int>(x: T) -> Vector<u8> { x.bytes(false) }
#[inline(always)]
pub fn int_from_le_bytes<T: Int>(bytes: List<'_, u8>, at: &str) -> T { of_bytes(bytes.0, "le", at) }
#[inline(always)]
pub fn int_from_be_bytes<T: Int>(bytes: List<'_, u8>, at: &str) -> T { of_bytes(bytes.0, "be", at) }
#[inline(always)]
fn of_bytes<T: Int>(bytes: &[u8], order: &str, at: &str) -> T {
    match T::of_bytes(bytes, order == "le") {
        Some(x) => x,
        None => wrong_size(T::NAME, size_of::<T>(), order, bytes.len(), at),
    }
}
stops! {
    fn wrong_size(name: &str, size: usize, order: &str, found: usize, at: &str) {
        trap(&reasons::wrong_size(name, size, order, found), at)
    }
}
pub fn int_min<T: Ord>(a: T, b: T) -> T { a.min(b) }
pub fn int_max<T: Ord>(a: T, b: T) -> T { a.max(b) }
pub fn int_clamp<T: Ord + Copy + Show>(x: T, lo: T, hi: T, at: &str) -> T {
    if lo > hi { clamp_ends(&lo, &hi, at) }
    x.max(lo).min(hi)
}
stops! {
    fn clamp_ends(lo: &dyn Show, hi: &dyn Show, at: &str) {
        let (mut lo_text, mut hi_text) = (String::new(), String::new());
        lo.debug(&mut lo_text);
        hi.debug(&mut hi_text);
        trap(&format!("`clamp` needs its lower end at or below its upper end, found {} and {}", &*lo_text, &*hi_text), at)
    }
}
macro_rules! float_fns { ($($name:ident $f:ident)*) => { $(pub fn $name<T: Float>(x: T) -> T { T::of(x.f64().$f()) })* } }
pub trait Float: Copy { fn f64(self) -> f64; fn of(x: f64) -> Self; fn mul_add(self, a: Self, b: Self) -> Self; }
impl Float for f64 { fn f64(self) -> f64 { self } fn of(x: f64) -> f64 { x } fn mul_add(self, a: f64, b: f64) -> f64 { f64::mul_add(self, a, b) } }
impl Float for f32 { fn f64(self) -> f64 { self as f64 } fn of(x: f64) -> f32 { x as f32 } fn mul_add(self, a: f32, b: f32) -> f32 { f32::mul_add(self, a, b) } }
float_fns!(float_sqrt sqrt float_abs abs float_floor floor float_ceil ceil float_round round float_trunc trunc float_fract fract);
float_fns!(float_sin sin float_cos cos float_tan tan float_asin asin float_acos acos float_atan atan);
float_fns!(float_exp exp float_ln ln float_log2 log2 float_log10 log10);
pub fn float_atan2<T: Float>(a: T, b: T) -> T { T::of(a.f64().atan2(b.f64())) }
/// A square is `x * x` here and in `nozomi run`. LLVM would do that only for some, and the
/// last digit can be another one.
#[inline(always)]
pub fn float_pow<T: Float>(a: T, b: T) -> T {
    use std::hint::black_box;
    let (a, b) = (a.f64(), b.f64());
    T::of(if b == 2.0 { a * a } else { black_box(a).powf(black_box(b)) })
}
pub fn float_is_nan<T: Float>(x: T) -> bool { x.f64().is_nan() }
pub fn float_is_infinite<T: Float>(x: T) -> bool { x.f64().is_infinite() }
pub fn float_is_finite<T: Float>(x: T) -> bool { x.f64().is_finite() }
/// Of two zeros, minus zero is the smaller one. Rust leaves that open, but ARM does it by itself.
/// If one is NaN, Rust gives the other one.
pub fn float_min<T: Float>(a: T, b: T) -> T {
    let (a, b) = (a.f64(), b.f64());
    T::of(if ZEROS_ARE_OPEN && a == b { f64::from_bits(a.to_bits() | b.to_bits()) } else { a.min(b) })
}
pub fn float_max<T: Float>(a: T, b: T) -> T {
    let (a, b) = (a.f64(), b.f64());
    T::of(if ZEROS_ARE_OPEN && a == b { f64::from_bits(a.to_bits() & b.to_bits()) } else { a.max(b) })
}
/// Then equal numbers are joined: only the signs of two zeros can differ in them.
const ZEROS_ARE_OPEN: bool = cfg!(any(miri, not(target_arch = "aarch64")));
pub fn float_clamp<T: Float + Show>(x: T, lo: T, hi: T, at: &str) -> T {
    // An end that is NaN isn't in order either.
    if !(lo.f64() <= hi.f64()) { clamp_ends(&lo, &hi, at) }
    if x.f64().is_nan() { x } else { float_max(float_min(x, hi), lo) }
}
pub fn float_mul_add<T: Float>(x: T, a: T, b: T) -> T { x.mul_add(a, b) }
pub fn float_ieee_eq<T: Float>(a: T, b: T) -> bool { a.f64() == b.f64() }
pub fn float_total_cmp<T: Float>(a: T, b: T) -> i32 { a.f64().total_cmp(&b.f64()) as i32 }
#[inline(always)]
pub fn order<T: PartialOrd>(a: T, b: T, at: &str) -> Ordering {
    match a.partial_cmp(&b) {
        Some(o) => o,
        None => trap("a NaN can't be ordered: use `total_cmp`", at),
    }
}

/// `a < b` and the like for floats. Both are looked at first: with a third way out of the comparison
/// itself, `rustc` can't use its answer without a jump.
macro_rules! in_order { ($($name:ident $op:tt),*) => { $(
    #[inline(always)]
    pub fn $name<T: Float + PartialOrd>(a: T, b: T, at: &str) -> bool {
        if a.f64().is_nan() | b.f64().is_nan() { trap("a NaN can't be ordered: use `total_cmp`", at) }
        a $op b
    }
)* } }
in_order! { is_lt <, is_le <=, is_gt >, is_ge >= }

pub fn cmp<T: PartialOrd + ?Sized>(a: &T, b: &T) -> i32 { a.partial_cmp(b).map_or(0, |o| o as i32) }

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Range<T> { pub start: T, pub end: T }
impl<T: Int> Range<T> {
    pub fn new(start: T, end: T, inclusive: bool, at: &str) -> Self {
        let end = match if inclusive { end.next() } else { Some(end) } {
            Some(end) => end,
            None => trap("this range ends past the largest value of its type: only a `for` loop can go that far", at),
        };

        Range { start, end }
    }
    pub fn iter(self) -> impl DoubleEndedIterator<Item = T> + Rounds + Clone {
        self.start.up_to(self.end)
    }
}

// ---- text

/// The text of a value: `display` for `#{x}`, `debug` for `#{x:?}`.
pub trait Show {
    fn debug(&self, out: &mut String);
    fn display(&self, out: &mut String) { self.debug(out) }
    /// Needs parentheses inside a variant: `Some (Some 1)`.
    fn compound(&self) -> bool { false }
}
/// A value from Rust, to be shown. An `Rc<T>` has a text if its `T` has one:
/// Rust picks `RustDisplay` and `RustDebug` where they hold, and `RustName`
/// everywhere else, because that needs one more borrow.
pub struct Rusty<'a, T: ?Sized>(pub &'a T);
pub trait RustDisplay {
    fn displayed(&self, name: &str, out: &mut String);
}
impl<T: std::fmt::Display + ?Sized> RustDisplay for Rusty<'_, T> {
    fn displayed(&self, _: &str, out: &mut String) { by_rust(out, format_args!("{}", self.0)) }
}
pub trait RustDebug {
    fn debugged(&self, name: &str, out: &mut String);
}
impl<T: std::fmt::Debug + ?Sized> RustDebug for Rusty<'_, T> {
    fn debugged(&self, _: &str, out: &mut String) { by_rust(out, format_args!("{:?}", self.0)) }
}
pub trait RustName {
    fn displayed(&self, name: &str, out: &mut String) { out.push_str(name) }
    fn debugged(&self, name: &str, out: &mut String) { out.push_str(name) }
}
impl<T: ?Sized> RustName for &Rusty<'_, T> {}
/// A part of a value that Rust has, and whether it needs parentheses inside a variant.
pub struct Seen<'a, T: ?Sized>(pub &'a T, pub bool);
impl<T: std::fmt::Debug + ?Sized> Show for Seen<'_, T> {
    fn debug(&self, out: &mut String) { by_rust(out, format_args!("{:?}", self.0)) }
    fn compound(&self) -> bool { self.1 }
}
pub fn payload(x: &impl Show, out: &mut String) {
    out.push(' ');

    if x.compound() {
        out.push('(');
        x.debug(out);
        out.push(')');
    } else {
        x.debug(out);
    }
}
impl<T: Show + ?Sized> Show for &T {
    fn debug(&self, out: &mut String) { (**self).debug(out) }
    fn display(&self, out: &mut String) { (**self).display(out) }
    fn compound(&self) -> bool { (**self).compound() }
}
impl<T: Show + ?Sized> Show for &mut T {
    fn debug(&self, out: &mut String) { (**self).debug(out) }
    fn display(&self, out: &mut String) { (**self).display(out) }
    fn compound(&self) -> bool { (**self).compound() }
}
pub struct Stored<F: ?Sized>(pub Box<F>);
impl<F: ?Sized> std::ops::Deref for Stored<F> {
    type Target = F;
    fn deref(&self) -> &F { &self.0 }
}
impl<F: ?Sized> std::ops::DerefMut for Stored<F> {
    fn deref_mut(&mut self) -> &mut F { &mut self.0 }
}
impl<F: ?Sized> Show for Stored<F> {
    fn debug(&self, out: &mut String) { out.push_str("<function>") }
}
impl<T: Show + ?Sized> Show for Box<T> {
    fn debug(&self, out: &mut String) { (**self).debug(out) }
    fn display(&self, out: &mut String) { (**self).display(out) }
    fn compound(&self) -> bool { (**self).compound() }
}
impl Show for () { fn debug(&self, out: &mut String) { out.push_str("()") } }
impl Show for bool { fn debug(&self, out: &mut String) { out.push_str(if *self { "true" } else { "false" }) } }
impl Show for char {
    fn debug(&self, out: &mut String) { by_rust(out, format_args!("{self:?}")) }
    fn display(&self, out: &mut String) { out.push(*self) }
}
impl Show for String {
    fn debug(&self, out: &mut String) { by_rust(out, format_args!("{:?}", &**self)) }
    fn display(&self, out: &mut String) { super::string_push_str(out, Str(self)) }
}
fn list<T: Show>(items: impl Iterator<Item = T>, out: &mut String) {
    for (i, x) in items.enumerate() {
        if i > 0 { out.push_str(", ") }
        x.debug(out);
    }
}
impl<T: Show> Show for Vector<T> {
    fn debug(&self, out: &mut String) { show_list(self.iter(), out) }
}
pub fn show_list<T: Show>(items: impl Iterator<Item = T>, out: &mut String) {
    out.push('[');
    list(items, out);
    out.push(']')
}
pub fn show_set<T: Show>(items: impl Iterator<Item = T>, out: &mut String) {
    out.push('{');
    list(items, out);
    out.push('}')
}
/// The entries of a node of a `SortedMap`: those before each key are in a node of their own,
/// and so are those after the last one.
pub fn show_node<K: Show, V: Show, N: Show>(keys: &[K], values: &[V], nodes: &[N], out: &mut String) {
    for i in 0..keys.len().max(nodes.len()) {
        if i > 0 { out.push_str(", ") }

        if let Some(node) = nodes.get(i) {
            node.debug(out);
            if i < keys.len() { out.push_str(", ") }
        }

        if let (Some(k), Some(v)) = (keys.get(i), values.get(i)) {
            k.debug(out);
            out.push_str(": ");
            v.debug(out);
        }
    }
}
/// What `{:?}` shows of a `Map`.
pub fn show_map<K: Show, V: Show>(entries: impl Iterator<Item = (K, V)>, out: &mut String) {
    out.push('{');

    for (i, (k, v)) in entries.enumerate() {
        if i > 0 { out.push_str(", ") }
        k.debug(out);
        out.push_str(": ");
        v.debug(out);
    }

    out.push('}')
}
impl<T: AtomicValue + Show> Show for Atomic<T> {
    fn debug(&self, out: &mut String) { out.push_str("Atomic"); payload(&T::load(&self.0, Order::Relaxed), out) }
    fn compound(&self) -> bool { true }
}
impl<T: Show> Show for Range<T> {
    fn debug(&self, out: &mut String) { self.start.debug(out); out.push_str(".."); self.end.debug(out) }
}
impl<T: Show> Show for Option<T> {
    fn debug(&self, out: &mut String) {
        match self { Some(x) => { out.push_str("Some"); payload(x, out) } None => out.push_str("None") }
    }
    fn compound(&self) -> bool { self.is_some() }
}
impl<T: Show, E: Show> Show for Result<T, E> {
    fn debug(&self, out: &mut String) {
        match self { Ok(x) => { out.push_str("Ok"); payload(x, out) } Err(x) => { out.push_str("Err"); payload(x, out) } }
    }
    fn compound(&self) -> bool { true }
}
macro_rules! tuples { ($(($($t:ident $i:tt)*))*) => { $(impl<$($t: Show),*> Show for ($($t,)*) {
    fn debug(&self, out: &mut String) {
        out.push('(');
        $( if $i > 0 { out.push_str(", ") } self.$i.debug(out); )*
        out.push(')')
    }
})* } }
tuples!(
    (A 0)
    (A 0 B 1)
    (A 0 B 1 C 2)
    (A 0 B 1 C 2 D 3)
    (A 0 B 1 C 2 D 3 E 4)
    (A 0 B 1 C 2 D 3 E 4 F 5)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8 J 9)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8 J 9 K 10)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8 J 9 K 10 L 11)
);

/// Fills up what is in the text from `start` on, until it has `width` characters.
#[inline(never)]
pub fn pad(start: usize, out: &mut String, align: char, width: usize) {
    let shown = &out[start..];
    let sign = usize::from(align == '0' && shown.starts_with('-'));
    let gap = width.saturating_sub(shown.chars().count());
    let end = out.len();
    (0..gap).for_each(|_| out.push(if align == '0' { '0' } else { ' ' }));
    let left = match align { '<' => 0, '^' => gap / 2, _ => gap };

    // All of it is after the text now, and `left` characters of it have to be before.
    if left > 0 { out.f_utf8[start + sign..end + left].rotate_right(left) }
}
/// Text that Rust writes.
#[inline(never)]
pub fn by_rust(out: &mut String, text: std::fmt::Arguments<'_>) {
    use std::fmt::Write;
    out.write_fmt(text).expect("a `Display` or a `Debug` doesn't fail when there is room")
}
/// `#{x:.2}`
#[inline(never)]
pub fn fixed(out: &mut String, x: f64, places: usize) {
    let Some(number) = Fixed::new(x, places) else { return by_rust(out, format_args!("{x:.places$}")) };
    if x.is_sign_negative() { out.push_str("-") }
    let size = number.size();
    write_more(out, size, size, |place| number.write(place))
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Error(String);
impl Show for Error {
    fn debug(&self, out: &mut String) { self.0.debug(out) }
    fn display(&self, out: &mut String) { out.push_str(&self.0) }
}
pub fn error_new(text: String) -> Error { Error(text) }
// A crate such as `anyhow` takes any error.
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.pad(&self.0) }
}
impl std::fmt::Debug for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{:?}", &*self.0) }
}
impl std::error::Error for Error {}

// ---- Map: loops over `std/core/entries.nz`

/// The bits of a table that say which entries are gaps, or nothing if there are none.
/// `std/core/table.nz` says where they are.
pub fn gaps(words: &[u64], last_group: u32) -> &[u64] {
    match words.get((last_group as usize + 1) * 5..) {
        Some([count, bits @ ..]) if *count > 0 => bits,
        _ => &[],
    }
}
/// What goes through something borrowed and owns nothing itself. Rust knows of this type that nothing
/// happens at its end, so a loop can change what it went through right before a `break`.
#[derive(Clone)]
pub struct Through<I>(std::mem::ManuallyDrop<I>);
#[inline(always)]
pub fn through<I: Iterator>(items: I) -> Through<I> { Through(std::mem::ManuallyDrop::new(items)) }
impl<I: Iterator> Iterator for Through<I> {
    type Item = I::Item;
    #[inline(always)]
    fn next(&mut self) -> Option<I::Item> { self.0.next() }
    #[inline(always)]
    fn size_hint(&self) -> (usize, Option<usize>) { self.0.size_hint() }
    #[inline(always)]
    fn fold<A, F: FnMut(A, I::Item) -> A>(self, first: A, f: F) -> A { std::mem::ManuallyDrop::into_inner(self.0).fold(first, f) }
}
/// The places of the entries, without the gaps.
pub fn places(end: usize, gaps: &[u64]) -> impl Iterator<Item = usize> + '_ {
    (0..end).filter(move |i| gaps.is_empty() || gaps[i / 64] >> (i % 64) & 1 == 0)
}
/// Moves the entries out. The memory from `start` on is no longer the caller's.
pub unsafe fn together<T>(start: *mut T, size: usize, end: usize, gaps: &[u64]) -> Items<T> {
    let mut items: Vector<T> = Vector::default();
    (items.f_block.f_start, items.f_block.f_size) = (start_of(start), size);

    for i in places(end, gaps) {
        // SAFETY: the entry is there, and it stays or moves into a gap.
        unsafe { start.add(items.f_count).copy_from(start.add(i), 1) }
        items.f_count += 1;
    }

    items.into_iter()
}
/// The entries of a Map that has borrows in it, as `Borrows` is for a Vector:
/// `T` has a destructor of its own, which only drops the items `I`. So this
/// drops it as `E`, where the borrows last forever, and the markers keep what
/// `I` itself needs then and how long the borrows in `T` last.
pub struct Kept<T, E, I>(E, std::marker::PhantomData<(fn() -> T, I)>);
impl<T, E, I> From<T> for Kept<T, E, I> {
    // SAFETY: the types only differ in how long their borrows last.
    #[inline(always)]
    fn from(x: T) -> Self { Kept(unsafe { same(x) }, std::marker::PhantomData) }
}
impl<T, E, I> std::ops::Deref for Kept<T, E, I> {
    type Target = T;
    // SAFETY: as in `from`.
    #[inline(always)]
    fn deref(&self) -> &T { unsafe { &*std::ptr::from_ref(&self.0).cast() } }
}
impl<T, E, I> std::ops::DerefMut for Kept<T, E, I> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut T { unsafe { &mut *std::ptr::from_mut(&mut self.0).cast() } }
}
impl<T: Clone, E, I> Clone for Kept<T, E, I> { fn clone(&self) -> Self { T::clone(self).into() } }
impl<T: Show, E, I> Show for Kept<T, E, I> { fn debug(&self, out: &mut String) { T::debug(self, out) } }

// ---- Vector: what Rust needs to know about `std/core/vector.nz`

impl<T> std::ops::Deref for Vector<T> {
    type Target = [T];
    #[inline(always)]
    fn deref(&self) -> &[T] { unsafe { std::slice::from_raw_parts(self.f_block.f_start.as_ptr(), self.f_count) } }
}
impl<T> std::ops::DerefMut for Vector<T> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [T] {
        is_its_own(self);
        unsafe { std::slice::from_raw_parts_mut(self.f_block.f_start.as_ptr(), self.f_count) }
    }
}
/// The bytes of a literal belong to the program, so nobody may change or free them. Their block
/// has the size 0.
#[inline(always)]
fn is_its_own<T>(items: &Vector<T>) {
    if cfg!(debug_assertions) { debug_check(items.f_count <= items.f_block.f_size, "a list") }
}
/// It owns its items, so it is as safe to send and to share as they are.
unsafe impl<T: Send> Send for Vector<T> {}
unsafe impl<T: Sync> Sync for Vector<T> {}

impl<T: PartialEq> PartialEq for Vector<T> { fn eq(&self, o: &Self) -> bool { **self == **o } }
impl<T: Eq> Eq for Vector<T> {}
impl<T: PartialOrd> PartialOrd for Vector<T> { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { (**self).partial_cmp(&**o) } }
impl<T: Ord> Ord for Vector<T> { fn cmp(&self, o: &Self) -> Ordering { (**self).cmp(&**o) } }
impl<T: Hash> Hash for Vector<T> { fn hash<H: std::hash::Hasher>(&self, h: &mut H) { (**self).hash(h) } }
impl<T> Default for Vector<T> { fn default() -> Self { super::vector_new() } }
/// For a crate that keeps a `&mut Vector<u8>` and writes into it.
impl std::io::Write for Vector<u8> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let mut own = rust_vec(std::mem::take(self));
        own.extend_from_slice(bytes);
        *self = vector_from(own);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

/// A Vector in a list of constants. It is only read, and never dropped.
pub const fn constant<T>(items: &'static [T]) -> Vector<T> {
    use std::marker::PhantomData as P;
    let block = super::Block { f_start: start_of(items.as_ptr().cast_mut()), f_size: items.len(), items: P };
    Vector { f_block: block, f_count: items.len(), items: P }
}
/// An item in a list of constants, for someone who keeps it.
pub fn constant_item<T>(item: &'static T) -> T {
    // SAFETY: `constants.rs` only does this for numbers and literal texts, which don't own the
    // memory that they point to.
    unsafe { std::ptr::read(item) }
}
/// The Vector a literal makes.
pub fn vector<T, const N: usize>(items: [T; N]) -> Vector<T> {
    let mut v: Vector<T> = super::vector_with_capacity(N);
    unsafe { v.f_block.f_start.cast::<[T; N]>().write(items) }
    v.f_count = N;
    v
}
impl<T> FromIterator<T> for Vector<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        let items = items.into_iter();
        let mut v = super::vector_with_capacity(items.size_hint().0);
        vector_extend(&mut v, items);
        v
    }
}
/// What a loop or a chain goes over, if it is known how many rounds it has.
///
/// # Safety
/// There are never more rounds than this.
pub unsafe trait Rounds { fn rounds(&self) -> usize; }
unsafe impl<T: Int> Rounds for std::ops::Range<T> where Self: Iterator { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<T: Int> Rounds for std::ops::RangeInclusive<T> where Self: Iterator { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<T> Rounds for std::slice::Iter<'_, T> { fn rounds(&self) -> usize { self.len() } }
unsafe impl<T> Rounds for std::slice::IterMut<'_, T> { fn rounds(&self) -> usize { self.len() } }
unsafe impl<T, const N: usize> Rounds for std::array::IntoIter<T, N> { fn rounds(&self) -> usize { self.len() } }
unsafe impl<T> Rounds for Items<T> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<T, E> Rounds for BorrowsLeft<T, E> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<'a, T: Copy + 'a, I: Iterator<Item = &'a T> + Rounds> Rounds for std::iter::Copied<I> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<I: Iterator + Rounds, U, F: FnMut(I::Item) -> U> Rounds for Mapped<I, F> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<I: Iterator + Rounds> Rounds for Enumerate<I> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<I: DoubleEndedIterator + Rounds> Rounds for std::iter::Rev<I> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<I: Iterator + Rounds> Rounds for Take<I> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<I: Iterator + Rounds> Rounds for Skip<I> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<A: Iterator + Rounds, B: Iterator + Rounds> Rounds for Zip<A, B> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<A: Iterator + Rounds, B: Iterator + Rounds> Rounds for InTurn<A, B> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<A: Iterator + Rounds, B: Iterator<Item = A::Item> + Rounds> Rounds for Chain<A, B> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<I: Iterator + Rounds, F> Rounds for Inspect<I, F> where Self: Iterator { fn rounds(&self) -> usize { self.0.rounds() } }
unsafe impl<I: Iterator + Rounds, A, F> Rounds for Scan<I, A, F> where Self: Iterator { fn rounds(&self) -> usize { self.0.rounds() } }
unsafe impl<T> Rounds for ChunksOf<'_, T> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<T> Rounds for WindowsOf<'_, T> { fn rounds(&self) -> usize { self.size_hint().0 } }
/// A Vector that a loop pushes one item to in each round. It gets the memory for all rounds
/// before the first one, and the number of its items after the last one.
pub struct Room<'a, T> { v: &'a mut Vector<T>, start: *mut T, count: usize, end: usize }
impl<'a, T> Room<'a, T> {
    #[inline]
    pub fn new(v: &'a mut Vector<T>, items: &impl Rounds) -> Self {
        let rounds = items.rounds();
        // Before the call: what is known about the length would end there.
        let count = v.f_count;
        super::vector_reserve(v, rounds);
        let start = v.f_block.f_start.as_ptr();
        Room { v, start, count, end: count + rounds }
    }
    #[inline(always)]
    pub fn push(&mut self, x: T) {
        debug_assert!(self.count < self.end);
        // SAFETY: `rust/rooms.rs` only makes one push for each round, and there is room for that.
        unsafe { self.start.add(self.count).write(x) };
        self.count += 1;
    }
}
impl<T> Drop for Room<'_, T> {
    #[inline(always)]
    fn drop(&mut self) { self.v.f_count = self.count }
}
/// `xs.extend (ys.map f)`: without a Vector in between.
pub fn vector_extend<T>(v: &mut Vector<T>, items: impl IntoIterator<Item = T>) {
    let mut items = items.into_iter();
    let known = items.size_hint().0;
    let mut count = v.f_count;
    super::vector_reserve(v, known);
    // There is room for the ones that were announced, so they need no check.
    let start = v.f_block.f_start.as_ptr();
    items.by_ref().take(known).for_each(|x| {
        unsafe { start.add(count).write(x) }
        count += 1;
    });
    v.f_count = count;
    items.for_each(|x| super::vector_push(v, x));
}
/// The same for a chain of a known length: each item goes straight to its place.
pub fn vector_extend_counted<T>(v: &mut Vector<T>, items: impl Iterator<Item = T> + Rounds) {
    let count = v.f_count;
    super::vector_reserve(v, items.rounds());
    // SAFETY: its items end inside of its block.
    let end = unsafe { v.f_block.f_start.as_ptr().add(count) };
    v.f_count = count + write_all(end, items);
}
pub fn items_collect_counted<T>(items: impl Iterator<Item = T> + Rounds) -> Vector<T> {
    let mut v: Vector<T> = super::vector_with_capacity(items.rounds());
    v.f_count = write_all(v.f_block.f_start.as_ptr(), items);
    v
}
/// Gives the number of items.
#[inline(always)]
fn write_all<T>(start: *mut T, items: impl Iterator<Item = T> + Rounds) -> usize {
    items.fold(0, |i, x| {
        // SAFETY: the caller made room for all rounds.
        unsafe { start.add(i).write(x) };
        i + 1
    })
}
impl<T> IntoIterator for Vector<T> {
    type Item = T;
    type IntoIter = Items<T>;
    fn into_iter(mut self) -> Items<T> { super::vector_items(&mut self) }
}
impl<T> Iterator for Items<T> {
    type Item = T;
    #[inline]
    fn next(&mut self) -> Option<T> { super::items_next(self) }
    fn size_hint(&self) -> (usize, Option<usize>) { let n = self.f_end - self.f_start; (n, Some(n)) }
}
impl<T> DoubleEndedIterator for Items<T> {
    #[inline]
    fn next_back(&mut self) -> Option<T> { super::items_next_back(self) }
}

/// A Vector whose items have borrows in them. Dropping it doesn't use them, so
/// what they borrow from may already be gone, as with Rust's own `Vec`. Rust
/// only allows that where the destructor's type has no such borrow. So this
/// owns a Vector of `E`, which is `T` as if every borrow in it lasted forever,
/// and only `Deref` lends it, as the Vector of `T` that it is. The marker keeps
/// what `T` itself needs when it is dropped.
#[repr(transparent)]
pub(super) struct Borrows<T, E>(Vector<E>, std::marker::PhantomData<T>);
/// What is left of one that a loop takes apart.
pub(super) struct BorrowsLeft<T, E>(Items<E>, std::marker::PhantomData<T>);

/// The compiler writes the `E` that belongs to `T`.
#[inline(always)]
pub(super) fn borrows<T, E>(items: impl Into<Vector<T>>) -> Borrows<T, E> {
    // SAFETY: the types only differ in how long their borrows last.
    Borrows(unsafe { same(items.into()) }, std::marker::PhantomData)
}
pub(super) fn both_borrow<T, E>((a, b): (Vector<T>, Vector<T>)) -> (Borrows<T, E>, Borrows<T, E>) { (borrows(a), borrows(b)) }
/// The same value as another type.
#[inline(always)]
unsafe fn same<A, B>(x: A) -> B {
    let x = std::mem::ManuallyDrop::new(x);
    unsafe { std::ptr::from_ref(&x).cast::<B>().read() }
}
impl<T, E> std::ops::Deref for Borrows<T, E> {
    type Target = Vector<T>;
    #[inline(always)]
    fn deref(&self) -> &Vector<T> { unsafe { &*std::ptr::from_ref(self).cast() } }
}
impl<T, E> std::ops::DerefMut for Borrows<T, E> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut Vector<T> { unsafe { &mut *std::ptr::from_mut(self).cast() } }
}
impl<T, E> From<Borrows<T, E>> for Vector<T> {
    #[inline(always)]
    fn from(items: Borrows<T, E>) -> Self { unsafe { same(items.0) } }
}
impl<T, E> IntoIterator for Borrows<T, E> {
    type Item = T;
    type IntoIter = BorrowsLeft<T, E>;
    fn into_iter(self) -> Self::IntoIter { BorrowsLeft(self.0.into_iter(), self.1) }
}
impl<T, E> Iterator for BorrowsLeft<T, E> {
    type Item = T;
    #[inline]
    fn next(&mut self) -> Option<T> { self.0.next().map(|x| unsafe { same(x) }) }
    fn size_hint(&self) -> (usize, Option<usize>) { self.0.size_hint() }
}
impl<T, E> DoubleEndedIterator for BorrowsLeft<T, E> {
    #[inline]
    fn next_back(&mut self) -> Option<T> { self.0.next_back().map(|x| unsafe { same(x) }) }
}
impl<T, E> FromIterator<T> for Borrows<T, E> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self { borrows(items.into_iter().collect::<Vector<T>>()) }
}
impl<T, E> Default for Borrows<T, E> { fn default() -> Self { borrows(Vector::default()) } }
impl<T: Clone, E> Clone for Borrows<T, E> { fn clone(&self) -> Self { borrows((**self).clone()) } }
impl<T: PartialEq, E> PartialEq for Borrows<T, E> { fn eq(&self, o: &Self) -> bool { **self == **o } }
impl<T: Eq, E> Eq for Borrows<T, E> {}
impl<T: PartialOrd, E> PartialOrd for Borrows<T, E> { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { (**self).partial_cmp(&**o) } }
impl<T: Ord, E> Ord for Borrows<T, E> { fn cmp(&self, o: &Self) -> Ordering { (**self).cmp(&**o) } }
impl<T: Hash, E> Hash for Borrows<T, E> { fn hash<H: std::hash::Hasher>(&self, h: &mut H) { (**self).hash(h) } }
impl<T: Show, E> Show for Borrows<T, E> { fn debug(&self, out: &mut String) { (**self).debug(out) } }

// ---- borrows of a String and a Vector

/// `&String`: where the text is and how long. So a part of a text is one too,
/// and Rust checks how long it lasts.
#[derive(Clone, Copy, Eq, PartialOrd, Ord)]
pub struct Str<'a>(pub &'a str);
/// `&Vector<T>`, the same for items.
#[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct List<'a, T>(pub &'a [T]);
impl<T> Clone for List<'_, T> { #[inline(always)] fn clone(&self) -> Self { *self } }
impl<T> Copy for List<'_, T> {}
impl PartialEq for Str<'_> {
    #[inline(always)]
    fn eq(&self, o: &Self) -> bool { same_bytes(self.0.as_bytes(), o.0.as_bytes()) }
}
impl std::ops::Deref for Str<'_> { type Target = str; #[inline(always)] fn deref(&self) -> &str { self.0 } }
impl<'a, T> IntoIterator for List<'a, T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    #[inline(always)]
    fn into_iter(self) -> Self::IntoIter { self.0.iter() }
}
impl<T> std::ops::Deref for List<'_, T> { type Target = [T]; #[inline(always)] fn deref(&self) -> &[T] { self.0 } }
impl Hash for Str<'_> { #[inline(always)] fn hash<H: std::hash::Hasher>(&self, h: &mut H) { h.write(self.0.as_bytes()) } }
impl Show for Str<'_> {
    fn debug(&self, out: &mut String) { out.push_str(&format!("{:?}", self.0)) }
    fn display(&self, out: &mut String) { super::string_push_str(out, *self) }
}
impl<T: Show> Show for List<'_, T> {
    fn debug(&self, out: &mut String) { out.push('['); list(self.0.iter(), out); out.push(']') }
}
impl<'a> Str<'a> {
    #[inline(always)]
    pub fn as_str(self) -> &'a str { self.0 }
    #[inline(always)]
    pub fn bytes(self) -> List<'a, u8> { List(self.0.as_bytes()) }
    /// For generic code, which only knows a `&T`.
    #[inline(always)]
    pub fn whole(self) -> Lent<'a, String> { lend_text(self.0) }
    #[inline(always)]
    pub fn own(self) -> String { super::string_clone(self) }
}
impl<'a, T> List<'a, T> {
    #[inline(always)]
    pub fn whole(self) -> Lent<'a, Vector<T>> { lend_list(self.0) }
    #[inline(always)]
    pub fn own(self) -> Vector<T> where T: Clone { super::vector_clone(self) }
}
/// Rust's own borrow of a String or a Vector as one of these, which stay as they are.
pub trait Lend { type To; fn lend(self) -> Self::To; }
impl<'a> Lend for &'a String { type To = Str<'a>; #[inline(always)] fn lend(self) -> Str<'a> { Str(self) } }
impl<'a> Lend for &'a mut String { type To = Str<'a>; #[inline(always)] fn lend(self) -> Str<'a> { Str(self) } }
// What is inside a Rust value stays as it is.
impl<'a> Lend for &'a std::string::String { type To = Self; #[inline(always)] fn lend(self) -> Self { self } }
impl<'a, T> Lend for &'a Vec<T> { type To = Self; #[inline(always)] fn lend(self) -> Self { self } }
impl<'a, T> Lend for &'a [T] { type To = Self; #[inline(always)] fn lend(self) -> Self { self } }
impl<'a, T, const N: usize> Lend for &'a [T; N] { type To = Self; #[inline(always)] fn lend(self) -> Self { self } }
impl<'a> Lend for &'a str { type To = Self; #[inline(always)] fn lend(self) -> Self { self } }
impl<'b, 'a> Lend for &'b Str<'a> { type To = Str<'a>; #[inline(always)] fn lend(self) -> Str<'a> { *self } }
impl<'a> Lend for Str<'a> { type To = Str<'a>; #[inline(always)] fn lend(self) -> Str<'a> { self } }
impl<'a, T> Lend for &'a Vector<T> { type To = List<'a, T>; #[inline(always)] fn lend(self) -> List<'a, T> { List(self) } }
impl<'a, T> Lend for &'a mut Vector<T> { type To = List<'a, T>; #[inline(always)] fn lend(self) -> List<'a, T> { List(self) } }
impl<'a, T, E> Lend for &'a Borrows<T, E> { type To = List<'a, T>; #[inline(always)] fn lend(self) -> List<'a, T> { List(self) } }
impl<'a, T, E> Lend for &'a mut Borrows<T, E> { type To = List<'a, T>; #[inline(always)] fn lend(self) -> List<'a, T> { List(self) } }
impl<'a, T> Lend for List<'a, T> { type To = List<'a, T>; #[inline(always)] fn lend(self) -> List<'a, T> { self } }
#[inline(always)]
pub fn lend<L: Lend>(x: L) -> L::To { x.lend() }
/// The borrow behind a borrow.
pub trait Behind { type To; fn behind(self) -> Self::To; }
impl<'b, 'a, T: ?Sized> Behind for &'b &'a T { type To = &'a T; #[inline(always)] fn behind(self) -> &'a T { self } }
impl<'b, 'a, T: ?Sized> Behind for &'b &'a mut T { type To = &'b T; #[inline(always)] fn behind(self) -> &'b T { self } }
impl<'b, 'a> Behind for &'b Str<'a> { type To = Str<'a>; #[inline(always)] fn behind(self) -> Str<'a> { *self } }
impl<'b, 'a, T> Behind for &'b List<'a, T> { type To = List<'a, T>; #[inline(always)] fn behind(self) -> List<'a, T> { *self } }
#[inline(always)]
pub fn behind<B: Behind>(x: B) -> B::To { x.behind() }

// ---- String: what Rust needs to know about `std/core/string.nz`

impl std::ops::Deref for String {
    type Target = str;
    #[inline(always)]
    fn deref(&self) -> &str { unsafe { std::str::from_utf8_unchecked(&self.f_utf8) } }
}
impl Default for String { fn default() -> Self { String::new() } }
impl PartialEq for String {
    #[inline]
    fn eq(&self, o: &Self) -> bool { same_bytes(self.as_bytes(), o.as_bytes()) }
}
impl Eq for String {}
/// `Folded` counts the length in, so nothing has to mark the end.
impl Hash for String { fn hash<H: std::hash::Hasher>(&self, h: &mut H) { h.write(self.as_bytes()) } }

/// A String that points at text it doesn't own. It has no room, so it
/// never writes to the text or frees it.
#[inline(always)]
pub const fn text(text: &str) -> String { with_room(text.as_ptr().cast_mut(), text.len(), 0) }
/// Takes over the memory of Rust's String. That of its Vec is all of it, and that of its
/// `str` is only what is in use.
impl From<std::string::String> for String {
    fn from(text: std::string::String) -> Self { String { f_utf8: vector_from(text.into_bytes()) } }
}
#[inline(always)]
const fn with_room(start: *mut u8, len: usize, room: usize) -> String {
    use std::marker::PhantomData as P;
    let block = super::Block { f_start: start_of(start), f_size: room, items: P };
    String { f_utf8: Vector { f_block: block, f_count: len, items: P } }
}

/// The parts of a String for a loop, which come one at a time and stay where
/// they are.
pub fn string_each_char(text: Str<'_>) -> impl DoubleEndedIterator<Item = char> + Clone + '_ { text.0.chars() }
pub fn string_each_word(text: Str<'_>) -> Through<impl Iterator<Item = Str<'_>> + Clone> {
    let mut at = 0;
    through(std::iter::from_fn(move || {
        let (start, end) = super::string_next_word(text, at)?;
        at = end;
        Some(string_part_of(text, start, end))
    }))
}
pub fn string_each_line(text: Str<'_>) -> Through<impl Iterator<Item = Str<'_>> + Clone> {
    let mut start = 0;
    through(std::iter::from_fn(move || {
        let (end, after) = super::string_next_line(text, start, Str("\n"))?;
        Some(string_part_of(text, std::mem::replace(&mut start, after), end))
    }))
}
/// Only the lines with a word in them.
pub fn string_each_line_with<'a>(text: Str<'a>, word: Str<'_>) -> Through<impl Iterator<Item = Str<'a>> + Clone> {
    let mut start = 0;
    through(std::iter::from_fn(move || {
        while start < text.len() {
            let place = super::string_find_from(text, start, word)?;
            let before = text.as_bytes()[start..place].iter().rposition(|byte| *byte == b'\n');
            let line = before.map_or(start, |i| start + i + 1);
            let (end, after) = super::string_next_line(text, place, Str("\n"))?;
            start = after;
            // Not if it goes on after the line, or is a part of its end.
            if place + word.len() <= end { return Some(string_part_of(text, line, end)) }
        }
        None
    }))
}
pub fn string_each_part<'a>(text: Str<'a>, separator: Str<'_>) -> Through<impl Iterator<Item = Str<'a>> + Clone> {
    let places = match separator.as_bytes() { [byte] => Some(BytePlaces::of(*byte)), _ => None };
    through(Parts { text, separator, start: 0, from: Some(0), places })
}
/// The next part begins at `start`, and the search for its end goes on at `from`.
#[derive(Clone)]
struct Parts<'a, 's> { text: Str<'a>, separator: Str<'s>, start: usize, from: Option<usize>, places: Option<BytePlaces> }
impl<'a> Iterator for Parts<'a, '_> {
    type Item = Str<'a>;
    #[inline]
    fn next(&mut self) -> Option<Str<'a>> {
        self.from?;
        let Some(places) = &mut self.places else { return self.next_after_text() };
        let found = places.next(self.text, self.separator);

        let end = found.unwrap_or_else(|| {
            self.from = None;
            self.text.len()
        });
        Some(string_part_of(self.text, std::mem::replace(&mut self.start, end + 1), end))
    }
}
impl<'a> Parts<'a, '_> {
    fn next_after_text(&mut self) -> Option<Str<'a>> {
        let Parts { text, separator, start, .. } = *self;
        let found = super::string_find_from(text, self.from?, separator);
        let end = found.unwrap_or(text.len());
        self.start = end + separator.len();
        // Empty text is around every character, so the next one is after it.
        let skipped = if !separator.is_empty() { 0 } else { text.0[end..].chars().next().map_or(1, char::len_utf8) };
        self.from = found.map(|_| self.start + skipped);
        Some(string_part_of(text, start, end))
    }
}
/// The places of a byte in a text. It looks at eight bytes at a time, which is best for
/// short parts: those that it finds in them don't have to be looked for again.
#[derive(Clone)]
struct BytePlaces {
    /// The byte, eight times.
    byte: u64,
    at: usize,
    /// The top bit of each of the eight bytes before `at` that is the byte.
    found: u64,
}
impl BytePlaces {
    fn of(byte: u8) -> Self { BytePlaces { byte: byte as u64 * 0x0101_0101_0101_0101, at: 0, found: 0 } }
    #[inline(always)]
    fn next(&mut self, text: Str<'_>, byte: Str<'_>) -> Option<usize> {
        const LOW: u64 = 0x7f7f_7f7f_7f7f_7f7f;
        let long = self.at + 64;

        while self.found == 0 {
            if self.at >= long {
                self.at = super::string_find_from(text, self.at, byte)?;
            }

            let rest = text.as_bytes().get(self.at..).filter(|rest| !rest.is_empty())?;
            let other = match rest.first_chunk() {
                Some(eight) => u64::from_le_bytes(*eight) ^ self.byte,
                None => last_bytes(text.as_bytes(), rest.len(), self.byte),
            };
            // Bytes that are zero now.
            self.found = !(((other & LOW) + LOW) | other | LOW);
            self.at += 8;
        }

        let place = self.at - 8 + self.found.trailing_zeros() as usize / 8;
        self.found &= self.found - 1;
        Some(place)
    }
}
/// The last `count` bytes with `mask` changed in them, and then ones. There are fewer than eight.
#[inline(always)]
fn last_bytes(bytes: &[u8], count: usize, mask: u64) -> u64 {
    let last = match bytes.last_chunk() {
        Some(eight) => u64::from_le_bytes(*eight) >> (64 - count * 8),
        None => bytes[bytes.len() - count..].iter().rev().fold(0, |all, byte| all << 8 | *byte as u64),
    };
    (last ^ mask) | !0 << (count * 8)
}
/// What `index_text` of the library found, or the index and the length.
pub type Found<'a> = Result<(Str<'a>, usize, usize), (usize, usize)>;
#[inline(always)]
pub fn string_part<'a>(found: Found<'a>, at: &str) -> Str<'a> {
    let (text, start, end) = found.unwrap_or_else(|(i, len)| out_of_bounds(i, len, at));
    Str(&text.0[start..end])
}
#[inline(always)]
pub fn string_part_of(text: Str<'_>, start: usize, end: usize) -> Str<'_> {
    // SAFETY: both are where a character starts, or the end.
    Str(unsafe { text.0.get_unchecked(start..end) })
}

/// Makes the text longer by `size` bytes. `write` has to fill them, and gets a place with
/// `room` for more.
#[inline]
fn write_more(out: &mut String, size: usize, room: usize, write: impl FnOnce(&mut [std::mem::MaybeUninit<u8>])) {
    let start = out.len();

    if start + room > out.f_utf8.f_block.f_size {
        vector_grow(&mut out.f_utf8, room, "decimal");
    }

    // SAFETY: there is room for this many bytes after the text.
    write(unsafe {
        let place = out.f_utf8.f_block.f_start.as_ptr().add(start);
        std::slice::from_raw_parts_mut(place.cast(), room)
    });
    out.f_utf8.f_count = start + size;
}
#[inline]
fn decimal(out: &mut String, n: u64) {
    let size = digits_of(n);
    write_more(out, size, size, |place| write_digits(place, n))
}

/// So that the text of a value can be written as Rust's own is.
impl String {
    pub fn new() -> Self { text("") }
    pub fn as_str(&self) -> &str { self }
    #[inline]
    pub fn push_str(&mut self, more: &str) { super::string_push_str(self, Str(more)) }
    pub fn push(&mut self, c: char) { super::string_push(self, c) }
}
impl std::fmt::Write for String {
    fn write_str(&mut self, more: &str) -> std::fmt::Result { Ok(self.push_str(more)) }
}

// ---- values that go to Rust crates and come back

/// Says what type `x` has.
pub fn typed<T>(x: T) -> T { x }
/// A String or a Vector around something that Rust owns, for a program that
/// only borrows it. It is behind a `&`, so nothing changes or frees it.
pub struct Lent<'a, T>(std::mem::ManuallyDrop<T>, std::marker::PhantomData<&'a T>);
impl<T> std::ops::Deref for Lent<'_, T> {
    type Target = T;
    #[inline(always)]
    fn deref(&self) -> &T { &self.0 }
}
#[inline(always)]
pub fn lend_text(x: &str) -> Lent<'_, String> { Lent(std::mem::ManuallyDrop::new(text(x)), std::marker::PhantomData) }
#[inline(always)]
pub fn lend_list<T>(x: &[T]) -> Lent<'_, Vector<T>> {
    use std::marker::PhantomData as P;
    let block = super::Block { f_start: start_of(x.as_ptr().cast_mut()), f_size: x.len(), items: P };
    Lent(std::mem::ManuallyDrop::new(Vector { f_block: block, f_count: x.len(), items: P }), P)
}
// Rust and Nozomi get memory from the same place and describe it to it the
// same way, so text and lists change hands without a copy.
pub fn text_from(text: std::string::String) -> String { text.into() }
/// What isn't UTF-8 in it becomes `�`, and only then is this a copy.
pub fn text_from_path(path: impl Into<std::ffi::OsString>) -> String {
    text_from(path.into().into_string().unwrap_or_else(|path| path.to_string_lossy().into_owned()))
}
pub fn rust_text(text: String) -> std::string::String {
    // The bytes of a literal belong to the program.
    if text.f_utf8.f_block.f_size == 0 { return std::string::String::from(&*text) }
    let mut text = text;
    // SAFETY: a Nozomi String is UTF-8.
    unsafe { std::string::String::from_utf8_unchecked(rust_vec(std::mem::take(&mut text.f_utf8))) }
}
pub fn vector_from<T>(items: Vec<T>) -> Vector<T> {
    use std::marker::PhantomData as P;
    let mut items = std::mem::ManuallyDrop::new(items);
    let block = super::Block { f_start: start_of(items.as_mut_ptr()), f_size: items.capacity(), items: P };
    Vector { f_block: block, f_count: items.len(), items: P }
}
pub fn rust_vec<T>(items: impl Into<Vector<T>>) -> Vec<T> {
    let items = std::mem::ManuallyDrop::new(items.into());
    is_its_own(&*items);
    // SAFETY: the memory is from the same allocator, with this many slots.
    unsafe { Vec::from_raw_parts(items.f_block.f_start.as_ptr(), items.f_count, items.f_block.f_size) }
}
/// Text or a list that was taken out of a Rust value to change it. It goes
/// back however the change ends, also with a `return`.
pub struct PutBack<'a, T, R, F: FnMut(T) -> R> { value: Option<T>, place: &'a mut R, back: F }
impl<'a, T, R, F: FnMut(T) -> R> PutBack<'a, T, R, F> {
    pub fn new(value: T, place: &'a mut R, back: F) -> Self { PutBack { value: Some(value), place, back } }
    pub fn lent(place: &'a mut R, out: impl FnOnce(&mut R) -> T, back: F) -> Self { Self::new(out(place), place, back) }
    pub fn value(&mut self) -> &mut T {
        match &mut self.value {
            Some(x) => x,
            None => trap("a bug in the compiler: this value is gone", ""),
        }
    }
}
impl<T, R, F: FnMut(T) -> R> Drop for PutBack<'_, T, R, F> {
    fn drop(&mut self) {
        if let Some(x) = self.value.take() { *self.place = (self.back)(x); }
    }
}
/// A slice that a Rust value leads to, copied into a Vector to change it, and
/// written back when the change is done. A slice can't change length.
pub struct SliceBack<'a, R, N, F: FnMut(N) -> R> {
    value: Option<Vector<N>>,
    slice: &'a mut [R],
    back: F,
}
impl<'a, R, N, F: FnMut(N) -> R> SliceBack<'a, R, N, F> {
    pub fn new(value: impl Into<Vector<N>>, slice: &'a mut [R], back: F) -> Self {
        SliceBack { value: Some(value.into()), slice, back }
    }
    pub fn lent(slice: &'a mut [R], mut out: impl FnMut(&mut R) -> N, back: F) -> Self {
        let value: Vec<N> = slice.iter_mut().map(|x| out(x)).collect();
        Self::new(vector_from(value), slice, back)
    }
    pub fn value(&mut self) -> &mut Vector<N> {
        match &mut self.value {
            Some(x) => x,
            None => trap("a bug in the compiler: this value is gone", ""),
        }
    }
}
impl<R, N, F: FnMut(N) -> R> Drop for SliceBack<'_, R, N, F> {
    fn drop(&mut self) {
        let Some(items) = self.value.take() else { return };
        let (count, len) = (items.len(), self.slice.len());
        if count != len {
            trap(&format!("a change through a slice cannot change its length from {len} to {count}"), "");
        }
        for (slot, x) in self.slice.iter_mut().zip(items.into_iter()) {
            *slot = (self.back)(x);
        }
    }
}
pub fn rust_array<T, const N: usize>(items: Vec<T>) -> [T; N] {
    let count = items.len();
    items.try_into().unwrap_or_else(|_| trap(&format!("this Rust function takes {N} items, not {count}"), ""))
}
/// The same for a comparison: a list of another length isn't equal.
pub fn rust_array_if<T, const N: usize>(items: Vec<T>) -> Option<[T; N]> { items.try_into().ok() }
/// An item of a list inside a Rust value.
pub fn rust_at_mut<'a, T>(v: &'a mut [T], i: usize, at: &str) -> &'a mut T { let i = index(i, v.len(), at); &mut v[i] }
pub fn rust_duration(time: impl Length) -> std::time::Duration { std::time::Duration::from_nanos(time.nanos()) }
/// Rust's own can be 584 billion years long.
pub fn duration_from<T: Length>(time: std::time::Duration) -> T {
    let nanos = time.as_nanos().try_into();
    T::of(nanos.unwrap_or_else(|_| trap(&format!("{} seconds from Rust are too long: a Duration can't be longer than 584 years", time.as_secs()), "")))
}
pub fn rust_range<T>(r: Range<T>) -> std::ops::Range<T> { r.start..r.end }
pub fn rust_text_range<'a>(from: &'a str, to: &'a str, is_through: bool) -> impl std::ops::RangeBounds<str> + 'a {
    use std::ops::Bound::{Excluded, Included};
    (Included(from), if is_through { Included(to) } else { Excluded(to) })
}
pub fn range_from<T>(r: std::ops::Range<T>) -> Range<T> { Range { start: r.start, end: r.end } }
pub fn rust_parse<T: std::str::FromStr>(s: Str<'_>) -> Result<T, String> where T::Err: std::fmt::Display {
    rust_parsed(s.0.parse())
}
pub fn rust_parsed<T, E: std::fmt::Display>(made: Result<T, E>) -> Result<T, String> {
    made.map_err(|e| e.to_string().into())
}
pub fn rust_debug<T: Show>(x: &T, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    let mut out = String::new();
    x.debug(&mut out);
    f.pad(&rust_text(out))
}
pub fn rust_error(e: Error) -> Box<dyn std::error::Error + Send + Sync> { rust_text(e.0).into() }

// ---- standard library stand-ins

pub fn clone<T: Clone>(x: &T) -> T { x.clone() }
pub fn alike<A, B>(a: A, b: B, test: impl FnOnce(A, B) -> bool) -> bool { test(a, b) }
pub fn drop<T>(_: T) {}

pub fn string_from_utf8(bytes: List<'_, u8>) -> Option<String> {
    // SAFETY: it was checked right here.
    is_utf8(bytes.0).then(|| Str(unsafe { std::str::from_utf8_unchecked(bytes.0) }).own())
}
pub fn string_lower(s: Str<'_>) -> String { s.to_lowercase().into() }
pub fn string_upper(s: Str<'_>) -> String { s.to_uppercase().into() }
#[inline]
pub fn string_parse<T: std::str::FromStr>(s: Str<'_>) -> Result<T, String> {
    without_spaces(&s).parse().map_err(|_| not_a_number(s.0, std::any::type_name::<T>()))
}
#[inline]
pub fn string_parse_quiet<T: std::str::FromStr>(s: Str<'_>) -> Result<T, String> {
    without_spaces(&s).parse().map_err(|_| unread())
}
#[inline(always)]
fn without_spaces<'a>(s: &Str<'a>) -> &'a str {
    // Looking for spaces takes longer than reading the number, so only when an
    // end isn't a visible ASCII character.
    let may_be_space = |end: Option<&u8>| end.is_some_and(|b| !b.is_ascii_graphic());
    let bytes = s.as_bytes();
    if may_be_space(bytes.first()) || may_be_space(bytes.last()) { s.0.trim() } else { s.0 }
}
pub fn string_parse_base<T: Int>(s: Str<'_>, base: u32, at: &str) -> Result<T, String> {
    to_number_of(s, base, at).ok_or_else(|| not_of_base(s.0, base, T::NAME))
}
pub fn string_parse_base_quiet<T: Int>(s: Str<'_>, base: u32, at: &str) -> Result<T, String> {
    to_number_of(s, base, at).ok_or(text(""))
}
fn to_number_of<T: Int>(s: Str<'_>, base: u32, at: &str) -> Option<T> {
    if !(2..=36).contains(&base) { trap("a base is a number from 2 to 36", at) }
    T::of_base(s.0.trim(), base)
}
/// The text of an error that nobody reads. In a call of its own, it doesn't get in the way of
/// what comes when all is well.
#[cold]
#[inline(never)]
fn unread() -> String { text("") }
#[cold]
fn not_a_number(s: &str, of: &str) -> String {
    reasons::unfit(s, 10, of).unwrap_or_else(|| format!("`{s}` is not a number")).into()
}
#[cold]
fn not_of_base(s: &str, base: u32, of: &str) -> String {
    reasons::unfit(s, base, of).unwrap_or_else(|| format!("`{s}` is not a number with base {base}")).into()
}

pub fn char_is_digit(c: char) -> bool { c.is_ascii_digit() }
pub fn char_is_alphabetic(c: char) -> bool { c.is_alphabetic() }
pub fn char_is_alphanumeric(c: char) -> bool { c.is_alphanumeric() }
pub fn char_is_whitespace(c: char) -> bool { c.is_whitespace() }
pub fn char_is_uppercase(c: char) -> bool { c.is_uppercase() }
pub fn char_is_lowercase(c: char) -> bool { c.is_lowercase() }
pub fn char_is_punctuation(c: char) -> bool { c.is_ascii_punctuation() }
pub fn char_to_digit(c: char) -> Option<u32> { c.to_digit(10) }
pub fn char_lower(c: char) -> char { only(c.to_lowercase()).unwrap_or(c) }
pub fn char_upper(c: char) -> char { only(c.to_uppercase()).unwrap_or(c) }
/// `ß` in upper case is two characters, which isn't a `char`.
fn only(mut chars: impl Iterator<Item = char>) -> Option<char> { chars.next().filter(|_| chars.next().is_none()) }

#[inline(always)]
pub fn index(i: usize, len: usize, at: &str) -> usize {
    if i >= len { out_of_bounds(i, len, at) }
    i
}
stops! {
    fn out_of_bounds(i: usize, len: usize, at: &str) {
        trap(&reasons::out_of_bounds(i, len), at)
    }
}
#[inline(always)]
pub unsafe fn item<'a, C, K, T>(c: &'a C, k: K, place: impl Fn(&C, K) -> *mut T, at: &str) -> &'a T {
    // SAFETY: the library gives null or a slot that stays live while `c` is borrowed.
    unsafe { place(c, k).as_ref() }.unwrap_or_else(|| no_item(at))
}
#[inline(always)]
pub unsafe fn item_mut<'a, C, K, T>(c: &'a mut C, k: K, place: impl Fn(&C, K) -> *mut T, at: &str) -> &'a mut T {
    // SAFETY: as above, with exclusive access to the collection.
    unsafe { place(c, k).as_mut() }.unwrap_or_else(|| no_item(at))
}
stops! { fn no_item(at: &str) { trap("this pool has no item with this id", at) } }
#[inline(always)]
pub fn at<'a, T>(v: &'a [T], i: usize, at: &str) -> &'a T { &v[index(i, v.len(), at)] }
#[inline(always)]
pub fn at_mut<'a, T>(v: &'a mut Vector<T>, i: usize, at: &str) -> &'a mut T { let i = index(i, v.len(), at); &mut v[i] }
/// A place in what a call gives. That comes before its indices, and lives until the end of the
/// statement if it is a value, as the guard of a lock.
#[inline(always)]
pub fn place_in<'a, V: ?Sized, I, T: ?Sized>(value: &'a mut V, indices: I, place: impl FnOnce(&'a mut V, I) -> &'a mut T) -> &'a mut T { place(value, indices) }
/// An index that is always inside, which `ranges.rs` finds. A build with
/// `--debug` checks that, as `fits!` does.
#[inline(always)]
pub fn inside<'a, T>(v: &'a [T], i: usize, at: &str) -> &'a T {
    if cfg!(debug_assertions) && i >= v.len() { wrong_proof(i, v.len(), at) }
    // SAFETY: `i` is less than the length.
    unsafe { &*v.as_ptr().add(i) }
}
#[inline(always)]
pub fn inside_mut<'a, T>(v: &'a mut Vector<T>, i: usize, at: &str) -> &'a mut T {
    if cfg!(debug_assertions) && i >= v.len() { wrong_proof(i, v.len(), at) }
    // SAFETY: `i` is less than the length.
    unsafe { &mut *v.as_mut_ptr().add(i) }
}
stops! {
    fn wrong_proof(i: usize, len: usize, at: &str) {
        trap(&format!("a bug in the compiler: index {i} is out of bounds for length {len}"), at)
    }
}
/// Only in tests of the compiler, see `ranges/claims.rs`.
pub fn claimed<T: Copy + PartialOrd + std::fmt::Display>(n: T, least: T, most: T, at: &str) -> T {
    if n < least || n > most { trap(&format!("a bug in the compiler: {n} should be {least} to {most}"), at) }
    n
}
pub fn vector_insert<T>(v: &mut Vector<T>, i: usize, x: T, at: &str) {
    if i > v.len() { trap(&format!("insert index {i} is out of bounds for length {}", v.len()), at) }
    super::vector_insert(v, i, x)
}
pub fn vector_remove<T>(v: &mut Vector<T>, i: usize, at: &str) -> T { let i = index(i, v.len(), at); super::vector_remove(v, i) }
pub fn vector_swap<T>(v: &mut Vector<T>, i: usize, j: usize, at: &str) {
    let (i, j) = (index(i, v.len(), at), index(j, v.len(), at));
    super::vector_swap(v, i, j)
}
/// What the last item borrows.
pub fn vector_last_held<'a, T: ?Sized>(v: &'a mut Vector<&mut T>) -> Option<&'a mut T> { v.last_mut().map(|item| &mut **item) }
pub fn vector_split_off<T>(v: &mut Vector<T>, i: usize, at: &str) -> Vector<T> {
    if i > v.len() { trap(&format!("index {i} is out of bounds for length {}", v.len()), at) }
    super::vector_split_off(v, i)
}
#[inline(always)]
fn is_inside(r: &Range<usize>, len: usize, at: &str) {
    if r.start > r.end || r.end > len {
        trap(&reasons::not_inside(r.start, r.end, len), at)
    }
}
pub fn vector_cut<T>(v: impl Into<Vector<T>>, r: Range<usize>, at: &str) -> Vector<T> {
    let mut v = v.into();
    is_inside(&r, v.len(), at);
    drop(super::vector_split_off(&mut v, r.end));
    if r.start == 0 { v } else { super::vector_split_off(&mut v, r.start) }
}
pub fn vector_cut_from<T>(v: impl Into<Vector<T>>, start: usize, at: &str) -> Vector<T> {
    let v = v.into();
    let end = v.len();
    vector_cut(v, Range { start, end }, at)
}
pub fn vector_slice<T: Copy>(v: List<'_, T>, r: Range<usize>, at: &str) -> Vector<T> {
    is_inside(&r, v.len(), at);
    super::vector_slice(v, r.start, r.end)
}
pub fn vector_slice_from<T: Copy>(v: List<'_, T>, start: usize, at: &str) -> Vector<T> {
    vector_slice(v, Range { start, end: v.len() }, at)
}
#[inline(always)]
pub fn vector_part<'a, T>(v: List<'a, T>, r: Range<usize>, at: &str) -> List<'a, T> {
    is_inside(&r, v.0.len(), at);
    // SAFETY: checked just now.
    List(unsafe { v.0.get_unchecked(r.start..r.end) })
}
/// The same for a range that is always inside, as `inside` for an index.
#[inline(always)]
pub fn vector_part_inside<'a, T>(v: List<'a, T>, r: Range<usize>, at: &str) -> List<'a, T> {
    if cfg!(debug_assertions) && v.0.get(r.start..r.end).is_none() {
        trap("a bug in the compiler: this part is out of bounds", at)
    }
    // SAFETY: `r.start <= r.end`, and that is at most the length.
    List(unsafe { v.0.get_unchecked(r.start..r.end) })
}
#[inline(always)]
pub fn vector_part_from<'a, T>(v: List<'a, T>, start: usize, at: &str) -> List<'a, T> {
    vector_part(v, Range { start, end: v.0.len() }, at)
}
pub fn vector_append<T: Copy>(v: &mut Vector<T>, from: List<'_, T>, start: usize, end: usize, at: &str) {
    let items = from.get(start..end).unwrap_or_else(|| trap("these items aren't in the Vector", at));
    super::vector_append(v, items.as_ptr().cast_mut(), items.len())
}
/// `2..5`, or `2..` as a place in a Vector with `len` items.
pub trait InVector: Copy { fn within(self, len: usize) -> Range<usize>; }
impl InVector for Range<usize> { #[inline(always)] fn within(self, _: usize) -> Self { self } }
#[derive(Clone, Copy)]
pub struct ToEnd(usize);
impl InVector for ToEnd { #[inline(always)] fn within(self, len: usize) -> Range<usize> { Range { start: self.0, end: len } } }
#[inline(always)]
pub fn places_from(start: usize) -> ToEnd { ToEnd(start) }
/// `xs[2..5]`, before it is changed.
#[inline(always)]
pub fn part<'a, T>(v: &'a [T], places: impl InVector, at: &str) -> &'a [T] {
    let r = places.within(v.len());
    is_inside(&r, v.len(), at);
    &v[r.start..r.end]
}
#[inline(always)]
pub fn part_mut<'a, T>(v: &'a mut [T], places: impl InVector, at: &str) -> &'a mut [T] {
    let r = places.within(v.len());
    is_inside(&r, v.len(), at);
    &mut v[r.start..r.end]
}
pub fn part_swap<T>(v: &mut [T], i: usize, j: usize, at: &str) {
    let (i, j) = (index(i, v.len(), at), index(j, v.len(), at));
    v.swap(i, j)
}
/// Rust has changed the items of a part, and gives as many back.
pub fn part_back<T>(v: &mut [T], items: Vector<T>) { v.iter_mut().zip(items.into_iter()).for_each(|(old, item)| *old = item) }
pub fn part_reverse<T>(v: &mut [T]) { v.reverse() }
pub fn part_fill<T: Clone>(v: &mut [T], item: T) { v.iter_mut().for_each(|old| *old = item.clone()) }
/// Gives a text room for this many more bytes. A call that gets a borrow of the text
/// would keep its length in memory, which makes a loop that adds to it slower.
#[inline(always)]
pub fn vector_grow(text: &mut Vector<u8>, more: usize, at: &str) {
    let block = &mut text.f_block;
    let (start, size) = grown(block.f_start.as_ptr(), block.f_size, text.f_count, more, at);
    block.f_start = start_of(start);
    block.f_size = size;
}
/// The size at least doubles, so adding a little at a time stays cheap. A size of 0 is
/// that of a literal, whose memory isn't its own.
#[cold]
#[inline(never)]
fn grown(start: *mut u8, size: usize, count: usize, more: usize, at: &str) -> (*mut u8, usize) {
    let new = Num::add(count, more, at).max(size.max(count) * 2).max(16);
    if size > 0 { return (resize(start, size, new), new) }
    let own = alloc(new);
    // SAFETY: the text has `count` bytes, and `own` has room for more.
    unsafe { std::ptr::copy_nonoverlapping(start, own, count) };
    (own, new)
}
/// `has_borrows` is about the items.
pub fn vector_sort<T: Ord>(v: &mut [T], has_borrows: bool) {
    if !sort_in_groups(v, &mut T::cmp, |group, _| group.sort(), has_borrows) {
        v.sort()
    }
}
/// Equal numbers can't be told apart, so their order doesn't matter. The sort
/// that keeps it is only faster for numbers that are mostly in order.
pub fn vector_sort_numbers<T: Ord + Copy>(v: &mut [T]) {
    let falls = v.windows(2).filter(|w| w[0] > w[1]).count();
    if falls < v.len() / 8 { v.sort() } else { v.sort_unstable() }
}
/// Keeps the order of items with equal keys. `is_cheap` is about the key: if it is only read from the
/// item, small items can move at once. Else it is worked out once for each item, and the items move
/// when their places are known.
pub fn vector_sort_by<T, K: Ord>(v: &mut [T], mut key: impl FnMut(&T) -> K, is_cheap: bool) {
    if is_cheap && size_of::<T>() <= 24 { return v.sort_by_key(key) }

    // Rust asks for no key here, but the function may do more than give one.
    if v.len() < 2 { return v.iter().for_each(|item| drop(key(item))) }

    // Many equal keys take a stable sort half as long, but it loses for many texts.
    let Ok(count) = u32::try_from(v.len()) else { return v.sort_by_cached_key(key) };
    if std::mem::needs_drop::<K>() { return v.sort_by_cached_key(key) }

    let mut keys: Vec<(K, u32)> = v.iter().zip(0..count).map(|(item, i)| (key(item), i)).collect();
    keys.sort_by(|a, b| a.0.cmp(&b.0));

    for i in 0..keys.len() {
        // Whatever belongs here went to where the earlier swaps say.
        let mut from = keys[i].1;
        while (from as usize) < i { from = keys[from as usize].1 }
        keys[i].1 = from;
        v.swap(i, from as usize);
    }
}
/// The same for keys of at most 32 bits. In a short list, each key and the place of its item are one
/// number: no two of them are equal, so any sort keeps the order of items with equal keys.
pub fn vector_sort_by_small<T, K: Ord + Into<i64>>(v: &mut [T], mut key: impl FnMut(&T) -> K, is_cheap: bool) {
    const SHORT: usize = 256;
    if is_cheap && size_of::<T>() <= 24 || v.len() > SHORT { return vector_sort_by(v, key, is_cheap) }

    let mut room = [0; SHORT];
    let keys = &mut room[..v.len()];

    for (i, (to, item)) in keys.iter_mut().zip(&*v).enumerate() {
        *to = key(item).into() * SHORT as i64 + i as i64;
    }

    keys.sort_unstable();

    for i in 0..keys.len() {
        let mut from = keys[i] as usize % SHORT;
        while from < i { from = keys[from] as usize % SHORT }
        keys[i] = from as i64;
        v.swap(i, from);
    }
}
/// The key of each item, and its place. The keys can borrow from the items, which stay until the
/// new places are known.
pub fn keyed<'a, T, K>(items: &'a [T], mut key: impl FnMut(&'a T) -> K) -> Vec<(K, usize)> {
    items.iter().enumerate().map(|(i, item)| (key(item), i)).collect()
}
pub fn keyed_lent<'a, T, K>(items: &'a [T], mut key: impl FnMut(<&'a T as Lend>::To) -> K) -> Vec<(K, usize)> where &'a T: Lend {
    keyed(items, |item| key(lend(item)))
}
pub fn places_in_order<K: Ord>(mut keys: Vec<(K, usize)>) -> Vec<usize> {
    keys.sort_by(|a, b| a.0.cmp(&b.0));
    keys.into_iter().map(|key| key.1).collect()
}
pub fn place_of_max<K: Ord>(keys: Vec<(K, usize)>) -> Option<usize> { place_of_best(keys, Ordering::Greater) }
pub fn place_of_min<K: Ord>(keys: Vec<(K, usize)>) -> Option<usize> { place_of_best(keys, Ordering::Less) }
fn place_of_best<K: Ord>(keys: Vec<(K, usize)>, better: Ordering) -> Option<usize> {
    keys.into_iter().reduce(|best, new| if new.0.cmp(&best.0) == better { new } else { best }).map(|best| best.1)
}
pub fn places_of_top<K: Ord>(keys: Vec<(K, usize)>, count: usize) -> Vec<usize> {
    best_of(keys.into_iter(), count).into_iter().map(|key| key.1).collect()
}
/// Item `places[0]` comes first, and so on.
pub fn vector_put<T>(v: &mut [T], mut places: Vec<usize>) {
    for i in 0..places.len() {
        // Whatever belongs here went to where the earlier swaps say.
        let mut from = places[i];
        while from < i { from = places[from] }
        places[i] = from;
        v.swap(i, from);
    }
}
/// The items stay here while their keys are compared.
pub fn items_kept<T>(items: impl Iterator<Item = T>) -> Vec<T> { items.collect() }
/// Only the items at these places, in this order.
pub fn items_at<T>(items: Vec<T>, places: Vec<usize>) -> Vector<T> {
    let mut items: Vec<Option<T>> = items.into_iter().map(Some).collect();
    places.into_iter().filter_map(|place| items[place].take()).collect()
}
pub fn vector_sort_with<T>(v: &mut [T], mut order: impl FnMut(&T, &T) -> i32, has_borrows: bool) {
    let mut order = |a: &T, b: &T| order(a, b).cmp(&0);
    if !sort_in_groups(v, &mut order, sort_as, has_borrows) {
        sort_as(v, &mut order)
    }
}
fn sort_as<T>(v: &mut [T], order: &mut impl FnMut(&T, &T) -> Ordering) {
    v.sort_by(|a, b| order(a, b))
}
pub fn range_len<T: Int>(r: Range<T>, at: &str) -> usize {
    usize::try_from(r.start.count_to(r.end)).unwrap_or_else(|_| trap("this range has too many numbers to count", at))
}
pub fn range_to_vector<T: Int>(r: &Range<T>) -> Vector<T> { r.iter().collect() }

pub fn items_count(it: impl Iterator) -> usize { it.count() }
/// Up to 255 of them can be counted in a byte, and Rust adds up many bytes at a time.
pub fn items_count_bytes<T: Copy>(items: std::slice::Iter<T>, mut test: impl FnMut(T) -> bool) -> usize {
    let parts = items.as_slice().chunks(255);
    parts.map(|part| part.iter().map(|x| test(*x) as u8).sum::<u8>() as usize).sum()
}
pub fn items_sum<T: Num>(it: impl Iterator<Item = T>, at: &str) -> T { it.fold(T::zero(), |a, x| a.add(x, at)) }
pub fn items_product<T: Num>(it: impl Iterator<Item = T>, at: &str) -> T { it.fold(T::one(), |a, x| a.mul(x, at)) }
/// `sum += item(x)` for each of the items, for an `item` that only reads and never stops the
/// program, see `ranges/sums.rs`. The size of what it gives is at most `most`.
///
/// It adds a block of items without checks, which a processor does many at a time, and looks at
/// how large they are. When there was no room for that many of this size, a sum on the way may have
/// been too large, so it adds the same ones again with checks. If `most` says enough, it looks only
/// once for many blocks, since a look at each takes some 5% of the time.
#[inline(always)]
pub fn add_all<T: Addable, B: InBlocks>(mut sum: T, mut items: B, item: impl Fn(B::Item) -> T, most: T, at: &str) -> T {
    if items.has_block() { (sum, items) = add_blocks(sum, items, &item, most, at) }

    // For the few at the end, a block takes longer than what it saves.
    let last = items.last();
    for x in items.rest() { sum = sum.add(item(x), at) }
    match last { Some(x) => sum.add(item(x), at), None => sum }
}
/// Not inlined, so that a loop with few items stays as fast as without blocks.
#[inline(never)]
fn add_blocks<T: Addable, B: InBlocks>(mut sum: T, mut items: B, item: &impl Fn(B::Item) -> T, most: T, at: &str) -> (T, B) {
    let is_known = most <= T::SMALL;

    // A debug build adds all of them both ways, below.
    while is_known && !cfg!(debug_assertions) && sum.has_room_for_many(most) {
        let Some(many) = items.many() else { break };
        for x in many { sum = sum.wrap_add(item(x), at) }
    }

    while let Some(block) = items.block() {
        let (mut whole, mut size) = (sum, if is_known { most } else { T::zero() });

        for x in block.clone() {
            let x = item(x);
            whole = whole.wrap_add(x, at);
            if !is_known { size = size.or(x.size()) }
        }

        let has_room = sum.has_room(size);

        if has_room && !cfg!(debug_assertions) {
            sum = whole;
        } else {
            for x in block { sum = sum.add(item(x), at) }
            if has_room && sum != whole { trap("a bug in the compiler: this sum is wrong", at) }
        }
    }

    (sum, items)
}
const BLOCK: usize = 256;
const MANY: usize = BLOCK * BLOCK;
/// `x = checked(x)` for each of the items. `quick` does the same without checks, for an item and
/// `others` whose size is at most `most`, see `ranges/changes.rs`. Neither does anything else.
///
/// It looks at a whole block first. So a block with an item that stops the program is still as it
/// was, and changes one by one up to that item. After a block with large numbers there are often
/// more, so it doesn't look at the next ones.
#[inline(always)]
pub fn change_all<T: HasSize>(
    items: std::slice::IterMut<T>, quick: impl Fn(T) -> T, checked: impl Fn(T) -> T, most: T, others: &[T], at: &str,
) {
    let mut items = items.into_slice();
    if items.len() >= BLOCK { items = change_blocks(items, &quick, &checked, most, others, at) }
    for x in items { *x = checked(*x) }
}
/// Not inlined, for the same reason as `add_blocks`. It gives back the few at the end.
#[inline(never)]
fn change_blocks<'a, T: HasSize>(
    mut items: &'a mut [T], quick: &impl Fn(T) -> T, checked: &impl Fn(T) -> T, most: T, others: &[T], at: &str,
) -> &'a mut [T] {
    let of_others = others.iter().fold(T::zero(), |size, x| size.or(x.size()));

    while items.len() >= BLOCK {
        let is_large = items[..BLOCK].iter().fold(of_others, |size, x| size.or(x.size())) > most;
        let count = if is_large { items.len().min(16 * BLOCK) } else { BLOCK };
        let (block, rest) = items.split_at_mut(count);
        items = rest;

        if is_large {
            for x in block { *x = checked(*x) }
        } else if cfg!(debug_assertions) {
            for x in block {
                let new = checked(*x);
                if quick(*x) != new { trap("a bug in the compiler: this change is wrong", at) }
                *x = new;
            }
        } else {
            for x in block { *x = quick(*x) }
        }
    }

    items
}
pub trait HasSize: Int {
    /// At least as far from 0 as the number is, or one less for a negative one.
    fn size(self) -> Self;
    fn or(self, o: Self) -> Self;
}
macro_rules! has_size { ($($t:ident)*) => { $(
    impl HasSize for $t {
        #[inline(always)] fn size(self) -> $t { if $t::MIN == 0 { self } else { self ^ (self >> ($t::BITS - 1)) } }
        #[inline(always)] fn or(self, o: $t) -> $t { self | o }
    }
)* } }
has_size! { i8 i16 i32 i64 isize u8 u16 u32 u64 usize }
pub trait Addable: HasSize {
    /// A sum with room for a block of numbers of this size has room for each sum on the way.
    const SMALL: Self;
    fn has_room(self, size: Self) -> bool;
    /// The same for `MANY` numbers that are at most this far from 0. Here a negative one isn't one less.
    fn has_room_for_many(self, most: Self) -> bool;
}
pub trait InBlocks {
    type Item;
    fn has_block(&self) -> bool;
    /// The next `BLOCK` ones, if there are so many.
    fn block(&mut self) -> Option<impl Iterator<Item = Self::Item> + Clone>;
    /// The next `MANY` ones at most, if there is at least a block of them.
    fn many(&mut self) -> Option<impl Iterator<Item = Self::Item>>;
    /// The others, and one that comes after them.
    fn rest(self) -> impl Iterator<Item = Self::Item>;
    fn last(&self) -> Option<Self::Item>;
}
impl<'a, T> InBlocks for &'a [T] {
    type Item = &'a T;
    #[inline(always)]
    fn has_block(&self) -> bool { self.len() >= BLOCK }
    #[inline(always)]
    fn block(&mut self) -> Option<impl Iterator<Item = &'a T> + Clone> {
        let (block, rest) = self.split_at_checked(BLOCK)?;
        *self = rest;
        Some(block.iter())
    }
    #[inline(always)]
    fn many(&mut self) -> Option<impl Iterator<Item = &'a T>> {
        if self.len() < BLOCK { return None }
        let (many, rest) = self.split_at(self.len().min(MANY));
        *self = rest;
        Some(many.iter())
    }
    #[inline(always)]
    fn rest(self) -> impl Iterator<Item = &'a T> { self.iter() }
    #[inline(always)]
    fn last(&self) -> Option<&'a T> { None }
}
/// The numbers of a range. The last one may be the largest of its type, so no range ends after it.
#[derive(Clone)]
pub struct SumRange<T> { next: T, end: T, last: Option<T> }
impl<T: Int> SumRange<T> {
    #[inline(always)]
    pub fn new(next: T, end: T, inclusive: bool) -> Self {
        SumRange { next, end, last: if inclusive && next <= end { Some(end) } else { None } }
    }
}
macro_rules! in_blocks { ($($t:ident)*) => { $(
    impl Addable for $t {
        const SMALL: $t = $t::MAX / (4 * BLOCK as $t);
        #[inline(always)]
        fn has_room(self, size: $t) -> bool {
            if size > <$t as Addable>::SMALL { return false }
            let room = (size + 1) * BLOCK as $t;
            self <= $t::MAX - room && ($t::MIN == 0 || self >= $t::MIN + room)
        }
        #[inline(always)]
        fn has_room_for_many(self, most: $t) -> bool {
            let Some(room) = most.checked_mul(MANY as $t) else { return false };
            self <= $t::MAX - room && ($t::MIN == 0 || self >= $t::MIN + room)
        }
    }
)* } }
in_blocks! { i32 i64 isize u32 u64 usize }
macro_rules! numbers_in_blocks { ($($t:ident)*) => { $(
    impl InBlocks for SumRange<$t> {
        type Item = $t;
        #[inline(always)]
        fn has_block(&self) -> bool { self.clone().block().is_some() }
        #[inline(always)]
        fn block(&mut self) -> Option<impl Iterator<Item = $t> + Clone> {
            let end = self.next.checked_add($t::try_from(BLOCK).ok()?).filter(|end| *end <= self.end)?;
            let block = self.next..end;
            self.next = end;
            Some(block)
        }
        /// A number of a range can be as large as its type, so nobody knows that many have room.
        #[inline(always)]
        fn many(&mut self) -> Option<impl Iterator<Item = $t>> { None::<std::iter::Empty<$t>> }
        #[inline(always)]
        fn rest(self) -> impl Iterator<Item = $t> { self.next..self.end }
        #[inline(always)]
        fn last(&self) -> Option<$t> { self.last }
    }
)* } }
numbers_in_blocks! { i8 i16 i32 i64 isize u8 u16 u32 u64 usize }
pub fn items_sum_fits<T: Num + Fits>(it: impl Iterator<Item = T>, at: &str) -> T { it.fold(T::zero(), |a, x| Fits::add(a, x, at)) }
pub fn items_max<T: PartialOrd>(it: impl Iterator<Item = T>, at: &str) -> Option<T> {
    it.reduce(|a, x| if order(&x, &a, at).is_gt() { x } else { a })
}
pub fn items_min<T: PartialOrd>(it: impl Iterator<Item = T>, at: &str) -> Option<T> {
    it.reduce(|a, x| if order(&x, &a, at).is_lt() { x } else { a })
}
pub fn items_is_empty<T>(mut it: impl Iterator<Item = T>) -> bool { it.next().is_none() }
pub fn items_contains<T: PartialEq>(mut it: impl Iterator<Item = T>, x: &T) -> bool { it.any(|y| y == *x) }
pub fn items_first<T>(mut it: impl Iterator<Item = T>) -> Option<T> { it.next() }
pub fn items_last<T>(mut it: impl DoubleEndedIterator<Item = T>) -> Option<T> { it.next_back() }
pub fn items_get<T>(mut it: impl Iterator<Item = T>, i: usize) -> Option<T> { it.nth(i) }
// The steps of a chain. They do nothing until something asks for an item. Their
// types have a name, so Rust knows that dropping one doesn't use what it borrows.
use std::iter::{Chain, Copied, Enumerate, Filter, FilterMap, FlatMap, Map as Mapped, Skip, StepBy, Take, Zip};
pub fn steps_map<I: Iterator, U, F: FnMut(I::Item) -> U>(it: I, f: F) -> Mapped<I, F> { it.map(f) }
pub fn steps_filter<I: Iterator, F: FnMut(&I::Item) -> bool>(it: I, f: F) -> Filter<I, F> { it.filter(f) }
pub fn steps_filter_copied<I: Iterator<Item: Copy>, F: FnMut(I::Item) -> bool>(it: I, f: F) -> FilterCopied<I, F> { FilterCopied(it, f) }
pub fn steps_enumerate<I: Iterator>(it: I) -> Enumerate<I> { it.enumerate() }
pub fn steps_reversed<I: DoubleEndedIterator>(it: I) -> std::iter::Rev<I> { it.rev() }
pub fn steps_reversed_later<I: Iterator>(it: I) -> ReversedLater<I> { ReversedLater(Some(it), None) }
pub fn steps_take<I: Iterator>(it: I, n: usize) -> Take<I> { it.take(n) }
pub fn steps_skip<I: Iterator>(it: I, n: usize) -> Skip<I> { it.skip(n) }
pub fn steps_step_by<I: Iterator>(it: I, n: usize, at: &str) -> StepBy<I> {
    if n == 0 { trap("`step_by` needs a step of at least 1", at) }
    it.step_by(n)
}
pub fn steps_zip<A: Iterator, B: Iterator>(a: A, b: B) -> Zip<A, B> { a.zip(b) }
pub fn steps_zip_in_turn<A: Iterator, B: Iterator>(a: A, b: B) -> InTurn<A, B> { InTurn(a, b) }
pub fn steps_next<W, T, F: FnMut(&mut W) -> Option<T>>(walk: W, next: F) -> Next<W, F> { Next(walk, next) }
pub struct Next<W, F>(W, F);
impl<W, T, F: FnMut(&mut W) -> Option<T>> Iterator for Next<W, F> {
    type Item = T;
    #[inline]
    fn next(&mut self) -> Option<T> { (self.1)(&mut self.0) }
}
pub fn steps_filter_map<I: Iterator, U, F: FnMut(I::Item) -> Option<U>>(it: I, f: F) -> FilterMap<I, F> { it.filter_map(f) }
pub fn steps_flat_map<I: Iterator, U: IntoIterator, F: FnMut(I::Item) -> U>(it: I, f: F) -> FlatMap<I, U, F> { it.flat_map(f) }
pub fn steps_flat_map_lent<'a, I: Iterator, T: 'a, F: FnMut(I::Item) -> List<'a, T>>(it: I, f: F) -> FlatMap<I, List<'a, T>, F> { it.flat_map(f) }
pub fn steps_flat_map_copied<'a, I: Iterator, T: Copy + 'a, F: FnMut(I::Item) -> List<'a, T>>(it: I, f: F) -> Copied<FlatMap<I, List<'a, T>, F>> { it.flat_map(f).copied() }
pub fn steps_take_while<I: Iterator, F: FnMut(&I::Item) -> bool>(it: I, f: F) -> TakeWhile<I, ByBorrow<F>> { TakeWhile(Some(it), ByBorrow(f)) }
pub fn steps_take_while_copied<I: Iterator<Item: Copy>, F: FnMut(I::Item) -> bool>(it: I, f: F) -> TakeWhile<I, ByCopy<F>> { TakeWhile(Some(it), ByCopy(f)) }
pub fn steps_skip_while<I: Iterator, F: FnMut(&I::Item) -> bool>(it: I, f: F) -> SkipWhile<I, ByBorrow<F>> { SkipWhile(it, ByBorrow(f), true) }
pub fn steps_skip_while_copied<I: Iterator<Item: Copy>, F: FnMut(I::Item) -> bool>(it: I, f: F) -> SkipWhile<I, ByCopy<F>> { SkipWhile(it, ByCopy(f), true) }
pub fn steps_inspect<I: Iterator, F: FnMut(&I::Item) -> ()>(it: I, f: F) -> Inspect<I, ByBorrow<F>> { Inspect(it, ByBorrow(f)) }
pub fn steps_inspect_copied<I: Iterator<Item: Copy>, F: FnMut(I::Item) -> ()>(it: I, f: F) -> Inspect<I, ByCopy<F>> { Inspect(it, ByCopy(f)) }
pub fn steps_scan<I: Iterator, A, P: Pair<First = A>, F: FnMut(A, I::Item) -> P>(it: I, start: A, f: F) -> Scan<I, A, F> { Scan(it, Some(start), f) }
pub fn steps_chain<A: Iterator, B: Iterator<Item = A::Item>>(a: A, b: B) -> Chain<A, B> { a.chain(b) }
fn group_size(name: &str, size: usize, at: &str) -> usize {
    if size == 0 { trap(&format!("`{name}` needs at least 1 item in a group"), at) }
    size
}
pub(super) fn steps_chunks<I: Iterator>(it: I, size: usize, at: &str) -> Chunks<I> { Chunks(Some(it), group_size("chunks", size, at)) }
pub(super) fn steps_windows<I: Iterator<Item: Clone>>(it: I, size: usize, at: &str) -> Windows<I> { Windows(it, group_size("windows", size, at), None) }
pub fn steps_chunks_of<'a, T>(items: List<'a, T>, size: usize, at: &str) -> ChunksOf<'a, T> { ChunksOf(items.0, group_size("chunks", size, at)) }
pub fn steps_windows_of<'a, T>(items: List<'a, T>, size: usize, at: &str) -> WindowsOf<'a, T> { WindowsOf(items.0, group_size("windows", size, at)) }
pub(super) fn steps_chunk_by<I: Iterator, F: FnMut(&I::Item, &I::Item) -> bool>(it: I, same: F) -> ChunkBy<I, F> {
    ChunkBy(Some(it), None, same)
}
pub fn steps_chunk_by_of<'a, T, F: FnMut(&T, &T) -> bool>(items: List<'a, T>, same: F) -> ChunkByOf<'a, T, F> {
    ChunkByOf(items.0, same)
}
pub fn items_collect<T>(it: impl Iterator<Item = T>) -> Vector<T> { it.collect() }

#[derive(Clone)]
pub struct FilterCopied<I, F>(I, F);
impl<I: Iterator<Item: Copy>, F: FnMut(I::Item) -> bool> Iterator for FilterCopied<I, F> {
    type Item = I::Item;
    #[inline]
    fn next(&mut self) -> Option<I::Item> { let f = &mut self.1; self.0.find(|x| f(*x)) }
    #[inline]
    fn fold<A, G: FnMut(A, I::Item) -> A>(mut self, start: A, mut add: G) -> A {
        self.0.fold(start, |all, x| if (self.1)(x) { add(all, x) } else { all })
    }
}
/// The same, but an item is only copied for good after the test.
#[derive(Clone)]
pub struct FilterLate<'a, T, F>(std::slice::Iter<'a, T>, F);
pub fn steps_filter_late<T: Copy, F: FnMut(T) -> bool>(items: std::slice::Iter<'_, T>, f: F) -> FilterLate<'_, T, F> { FilterLate(items, f) }
impl<T: Copy, F: FnMut(T) -> bool> Iterator for FilterLate<'_, T, F> {
    type Item = T;
    #[inline]
    fn next(&mut self) -> Option<T> { let f = &mut self.1; self.0.find(|x| f(**x)).copied() }
    #[inline]
    fn fold<A, G: FnMut(A, T) -> A>(mut self, start: A, mut add: G) -> A {
        self.0.fold(start, |all, x| if (self.1)(*x) { add(all, *x) } else { all })
    }
}
/// A function that looks at an item: it gets a borrow, or a copy if that is as cheap.
pub trait Look<T, R> {
    fn at(&mut self, x: &T) -> R;
}
#[derive(Clone)]
pub struct ByBorrow<F>(F);
#[derive(Clone)]
pub struct ByCopy<F>(F);
impl<T, R, F: FnMut(&T) -> R> Look<T, R> for ByBorrow<F> {
    #[inline(always)]
    fn at(&mut self, x: &T) -> R { (self.0)(x) }
}
impl<T: Copy, R, F: FnMut(T) -> R> Look<T, R> for ByCopy<F> {
    #[inline(always)]
    fn at(&mut self, x: &T) -> R { (self.0)(*x) }
}
/// Shows each item to a function as it passes.
#[derive(Clone)]
pub struct Inspect<I, F>(I, F);
impl<I: Iterator, F: Look<I::Item, ()>> Iterator for Inspect<I, F> {
    type Item = I::Item;
    #[inline]
    fn next(&mut self) -> Option<I::Item> {
        let x = self.0.next()?;
        self.1.at(&x);
        Some(x)
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) { self.0.size_hint() }
    #[inline]
    fn fold<A, G: FnMut(A, I::Item) -> A>(mut self, start: A, mut add: G) -> A {
        self.0.fold(start, |all, x| { self.1.at(&x); add(all, x) })
    }
}
/// Two values. `Tuple2` is the other kind of pair.
pub trait Pair { type First; type Second; fn parts(self) -> (Self::First, Self::Second); }
impl<A, B> Pair for (A, B) {
    type First = A;
    type Second = B;
    #[inline(always)]
    fn parts(self) -> (A, B) { self }
}
/// The steps before it until they have run, and their items.
pub struct ReversedLater<I: Iterator>(Option<I>, Option<std::iter::Rev<Items<I::Item>>>);
impl<I: Iterator + Clone> Clone for ReversedLater<I> where Items<I::Item>: Clone {
    fn clone(&self) -> Self { ReversedLater(self.0.clone(), self.1.clone()) }
}
impl<I: Iterator> Iterator for ReversedLater<I> {
    type Item = I::Item;
    fn next(&mut self) -> Option<I::Item> {
        if let Some(steps) = self.0.take() {
            self.1 = Some(items_collect(steps).into_iter().rev());
        }

        self.1.as_mut()?.next()
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        match (&self.0, &self.1) {
            (Some(steps), _) => steps.size_hint(),
            (None, Some(items)) => items.size_hint(),
            (None, None) => (0, Some(0)),
        }
    }
}
/// With the state after the last item. It is only `None` while the function has it.
#[derive(Clone)]
pub struct Scan<I, A, F>(I, Option<A>, F);
impl<I: Iterator, A, P: Pair<First = A>, F: FnMut(A, I::Item) -> P> Iterator for Scan<I, A, F> {
    type Item = P::Second;
    #[inline]
    fn next(&mut self) -> Option<P::Second> {
        let x = self.0.next()?;
        let (state, made) = (self.2)(self.1.take()?, x).parts();
        self.1 = Some(state);
        Some(made)
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) { self.0.size_hint() }
    #[inline]
    fn fold<B, G: FnMut(B, P::Second) -> B>(self, start: B, mut add: G) -> B {
        let Scan(items, state, mut f) = self;
        let Some(state) = state else { return start };
        let next = |(all, state): (B, A), x| {
            let (state, made) = f(state, x).parts();
            (add(all, made), state)
        };
        items.fold((start, state), next).0
    }
}
/// Without the items when one didn't pass the test.
#[derive(Clone)]
pub struct TakeWhile<I, F>(Option<I>, F);
impl<I: Iterator, F: Look<I::Item, bool>> Iterator for TakeWhile<I, F> {
    type Item = I::Item;
    #[inline]
    fn next(&mut self) -> Option<I::Item> {
        let x = self.0.as_mut()?.next()?;
        if self.1.at(&x) { return Some(x) }
        self.0 = None;
        None
    }
}
/// With `true` as long as all items passed the test.
#[derive(Clone)]
pub struct SkipWhile<I, F>(I, F, bool);
impl<I: Iterator, F: Look<I::Item, bool>> Iterator for SkipWhile<I, F> {
    type Item = I::Item;
    #[inline]
    fn next(&mut self) -> Option<I::Item> {
        while self.2 {
            let x = self.0.next()?;
            if !self.1.at(&x) {
                self.2 = false;
                return Some(x);
            }
        }
        self.0.next()
    }
}
/// Without the items when there are no more.
#[derive(Clone)]
pub(super) struct Chunks<I>(Option<I>, usize);
impl<I: Iterator> Iterator for Chunks<I> {
    type Item = Vector<I::Item>;
    fn next(&mut self) -> Option<Vector<I::Item>> {
        let mut chunk = Vector::default();

        while let Some(items) = &mut self.0 {
            match items.next() {
                Some(x) => super::vector_push(&mut chunk, x),
                None => self.0 = None,
            }
            if chunk.len() == self.1 { break }
        }

        (!chunk.is_empty()).then_some(chunk)
    }
}
/// With the window before.
#[derive(Clone)]
pub(super) struct Windows<I: Iterator>(I, usize, Option<std::collections::VecDeque<I::Item>>);
impl<I: Iterator<Item: Clone>> Iterator for Windows<I> {
    type Item = Vector<I::Item>;
    fn next(&mut self) -> Option<Vector<I::Item>> {
        let is_first = self.2.is_none();
        let window = self.2.get_or_insert_default();

        for _ in 0..if is_first { self.1 } else { 1 } {
            window.push_back(self.0.next()?);
        }
        if !is_first {
            window.pop_front();
        }

        Some(window.iter().cloned().collect())
    }
}
/// Parts of a list that stays, with the items that are left.
pub struct ChunksOf<'a, T>(&'a [T], usize);
impl<T> Clone for ChunksOf<'_, T> { fn clone(&self) -> Self { ChunksOf(self.0, self.1) } }
impl<'a, T> Iterator for ChunksOf<'a, T> {
    type Item = List<'a, T>;
    #[inline]
    fn next(&mut self) -> Option<List<'a, T>> {
        if self.0.is_empty() { return None }
        let size = if self.1 == 0 { self.0.len() } else { self.1.min(self.0.len()) };
        let (chunk, rest) = self.0.split_at(size);
        self.0 = rest;
        Some(List(chunk))
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let count = if self.1 == 0 { self.0.len().min(1) } else { self.0.len().div_ceil(self.1) };
        (count, Some(count))
    }
}
/// Neighbours that belong together, with the first item of the next run.
#[derive(Clone)]
pub(super) struct ChunkBy<I: Iterator, F>(Option<I>, Option<I::Item>, F);
impl<I: Iterator, F: FnMut(&I::Item, &I::Item) -> bool> Iterator for ChunkBy<I, F> {
    type Item = Vector<I::Item>;
    fn next(&mut self) -> Option<Vector<I::Item>> {
        let first = match self.1.take() {
            Some(x) => x,
            None => self.0.as_mut()?.next()?,
        };
        let mut run = Vector::default();
        super::vector_push(&mut run, first);

        while let Some(items) = &mut self.0 {
            let Some(x) = items.next() else {
                self.0 = None;
                break;
            };

            if (self.2)(run.last().expect("a run has an item"), &x) {
                super::vector_push(&mut run, x);
            } else {
                self.1 = Some(x);
                break;
            }
        }

        Some(run)
    }
}
/// Parts of a list that stays, with the items that are left.
pub struct ChunkByOf<'a, T, F>(&'a [T], F);
impl<T, F: Clone> Clone for ChunkByOf<'_, T, F> { fn clone(&self) -> Self { ChunkByOf(self.0, self.1.clone()) } }
impl<'a, T, F: FnMut(&T, &T) -> bool> Iterator for ChunkByOf<'a, T, F> {
    type Item = List<'a, T>;
    #[inline]
    fn next(&mut self) -> Option<List<'a, T>> {
        let mut end = 1;

        while end < self.0.len() && (self.1)(&self.0[end - 1], &self.0[end]) {
            end += 1;
        }
        if self.0.is_empty() {
            return None;
        }
        let (run, rest) = self.0.split_at(end);
        self.0 = rest;
        Some(List(run))
    }
}
pub struct WindowsOf<'a, T>(&'a [T], usize);
impl<T> Clone for WindowsOf<'_, T> { fn clone(&self) -> Self { WindowsOf(self.0, self.1) } }
impl<'a, T> Iterator for WindowsOf<'a, T> {
    type Item = List<'a, T>;
    #[inline]
    fn next(&mut self) -> Option<List<'a, T>> {
        let window = self.0.get(..self.1)?;
        match self.0.split_first() {
            Some((_, rest)) => self.0 = rest,
            // No other window of none of the items.
            None => self.1 = 1,
        }
        Some(List(window))
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let count = (self.0.len() + 1).saturating_sub(self.1);
        (count, Some(count))
    }
}
/// Rust's `zip` may leave out the last `next` of the longer one, and the steps
/// before it can print.
#[derive(Clone)]
pub struct InTurn<A, B>(A, B);
impl<A: Iterator, B: Iterator> Iterator for InTurn<A, B> {
    type Item = (A::Item, B::Item);
    #[inline]
    fn next(&mut self) -> Option<Self::Item> { Some((self.0.next()?, self.1.next()?)) }
    fn size_hint(&self) -> (usize, Option<usize>) { (self.0.size_hint().0.min(self.1.size_hint().0), None) }
}
/// All the steps run for every item, where `items_last` starts at the end.
pub fn steps_last<T>(it: impl Iterator<Item = T>) -> Option<T> { it.last() }
pub fn items_join<T: Show>(it: impl Iterator<Item = T>, sep: Str<'_>) -> String {
    let mut s = String::new();

    for (i, x) in it.enumerate() {
        if i > 0 { s.push_str(sep.0) }
        x.display(&mut s);
    }

    s
}
pub fn items_find<T>(mut it: impl Iterator<Item = T>, f: impl FnMut(&T) -> bool) -> Option<T> { it.find(f) }
pub fn items_find_copied<T: Copy>(mut it: impl Iterator<Item = T>, mut f: impl FnMut(T) -> bool) -> Option<T> { it.find(|x| f(*x)) }
pub fn items_position<T>(it: impl Iterator<Item = T>, f: impl FnMut(&T) -> bool) -> Option<usize> { position(it, ByBorrow(f)) }
pub fn items_position_copied<T: Copy>(it: impl Iterator<Item = T>, f: impl FnMut(T) -> bool) -> Option<usize> { position(it, ByCopy(f)) }
fn position<T>(mut it: impl Iterator<Item = T>, mut f: impl Look<T, bool>) -> Option<usize> { it.position(|x| f.at(&x)) }
pub fn items_partition<T>(it: impl Iterator<Item = T>, f: impl FnMut(&T) -> bool) -> (Vector<T>, Vector<T>) { partition(it, ByBorrow(f)) }
pub fn items_partition_copied<T: Copy>(it: impl Iterator<Item = T>, f: impl FnMut(T) -> bool) -> (Vector<T>, Vector<T>) { partition(it, ByCopy(f)) }
fn partition<T>(it: impl Iterator<Item = T>, mut f: impl Look<T, bool>) -> (Vector<T>, Vector<T>) {
    let (mut passed, mut failed) = (Vector::default(), Vector::default());
    it.for_each(|x| super::vector_push(if f.at(&x) { &mut passed } else { &mut failed }, x));
    (passed, failed)
}
pub fn items_max_by<T, K: Ord>(it: impl Iterator<Item = T>, key: impl FnMut(&T) -> K) -> Option<T> { best_by(it, ByBorrow(key), Ordering::Greater) }
pub fn items_max_by_copied<T: Copy, K: Ord>(it: impl Iterator<Item = T>, key: impl FnMut(T) -> K) -> Option<T> { best_by(it, ByCopy(key), Ordering::Greater) }
pub fn items_min_by<T, K: Ord>(it: impl Iterator<Item = T>, key: impl FnMut(&T) -> K) -> Option<T> { best_by(it, ByBorrow(key), Ordering::Less) }
pub fn items_min_by_copied<T: Copy, K: Ord>(it: impl Iterator<Item = T>, key: impl FnMut(T) -> K) -> Option<T> { best_by(it, ByCopy(key), Ordering::Less) }
fn best_by<T, K: Ord>(it: impl Iterator<Item = T>, mut key: impl Look<T, K>, better: Ordering) -> Option<T> {
    let keyed = it.map(|x| (key.at(&x), x));
    keyed.reduce(|best, new| if new.0.cmp(&best.0) == better { new } else { best }).map(|best| best.1)
}
pub fn items_top_by<T, K: Ord>(it: impl Iterator<Item = T>, count: usize, key: impl FnMut(&T) -> K) -> Vector<T> { top_by(it, count, ByBorrow(key)) }
pub fn items_top_by_copied<T: Copy, K: Ord>(it: impl Iterator<Item = T>, count: usize, key: impl FnMut(T) -> K) -> Vector<T> { top_by(it, count, ByCopy(key)) }
/// As `top_by` in `std/vector.nz` does it.
fn top_by<T, K: Ord>(it: impl Iterator<Item = T>, count: usize, mut key: impl Look<T, K>) -> Vector<T> {
    best_of(it.map(|x| (key.at(&x), x)), count).into_iter().map(|(_, x)| x).collect()
}
/// `counts.top 3`: the entries of a Map with the largest values.
pub fn items_top_values<K, V: Ord>(it: impl Iterator<Item = (K, V)>, count: usize) -> Vector<(K, V)> {
    best_of(it.map(|(key, value)| (value, key)), count).into_iter().map(|(value, key)| (key, value)).collect()
}
fn best_of<K: Ord, T>(it: impl Iterator<Item = (K, T)>, count: usize) -> Vec<(K, T)> {
    let mut best: Vec<(K, T)> = Vec::new();
    it.for_each(|(new, x)| {
        // Most items aren't among the best.
        if best.len() >= count && best.last().is_none_or(|last| new <= last.0) {
            return;
        }

        let place = best.iter().rposition(|old| new <= old.0).map_or(0, |at| at + 1);
        best.insert(place, (new, x));
        best.truncate(count);
    });
    best
}
pub fn items_max_with<T>(it: impl Iterator<Item = T>, mut order: impl FnMut(&T, &T) -> i32) -> Option<T> {
    it.reduce(|best, x| if order(&x, &best) > 0 { x } else { best })
}
pub fn items_max_with_copied<T: Copy>(it: impl Iterator<Item = T>, mut order: impl FnMut(T, T) -> i32) -> Option<T> {
    items_max_with(it, |a, b| order(*a, *b))
}
pub fn items_min_with<T>(it: impl Iterator<Item = T>, mut order: impl FnMut(&T, &T) -> i32) -> Option<T> {
    items_max_with(it, |a, b| order(b, a))
}
pub fn items_min_with_copied<T: Copy>(it: impl Iterator<Item = T>, mut order: impl FnMut(T, T) -> i32) -> Option<T> {
    items_max_with(it, |a, b| order(*b, *a))
}
pub fn items_any<T>(mut it: impl Iterator<Item = T>, f: impl FnMut(T) -> bool) -> bool { it.any(f) }
pub fn items_all<T>(mut it: impl Iterator<Item = T>, f: impl FnMut(T) -> bool) -> bool { it.all(f) }
pub fn items_fold<T, A>(it: impl Iterator<Item = T>, a: A, f: impl FnMut(A, T) -> A) -> A { it.fold(a, f) }
/// The same for a value that stays where it is, and is only changed.
pub fn items_fold_in_place<T, A>(it: impl Iterator<Item = T>, mut a: A, mut f: impl FnMut(&mut A, T)) -> A {
    it.for_each(|x| f(&mut a, x));
    a
}
pub fn items_reduce<T>(mut it: impl Iterator<Item = T>, mut f: impl FnMut(T, T) -> T) -> Option<T> {
    let first = it.next()?;
    Some(it.fold(first, |a, x| f(a, x)))
}
pub fn items_unzip<P: Pair>(it: impl Iterator<Item = P>) -> (Vector<P::First>, Vector<P::Second>) {
    let count = it.size_hint().0;
    let (mut first, mut second) = (super::vector_with_capacity(count), super::vector_with_capacity(count));

    it.for_each(|pair| {
        let (a, b) = pair.parts();
        super::vector_push(&mut first, a);
        super::vector_push(&mut second, b);
    });

    (first, second)
}
/// The same for steps that say how many items they give.
pub fn items_unzip_counted<P: Pair>(it: impl Iterator<Item = P> + Rounds) -> (Vector<P::First>, Vector<P::Second>) {
    let count = it.rounds();
    let mut first: Vector<P::First> = super::vector_with_capacity(count);
    let mut second: Vector<P::Second> = super::vector_with_capacity(count);
    let (to_first, to_second) = (first.f_block.f_start.as_ptr(), second.f_block.f_start.as_ptr());

    let count = it.fold(0, |i, pair| {
        let (a, b) = pair.parts();
        // SAFETY: both have room for all rounds.
        unsafe {
            to_first.add(i).write(a);
            to_second.add(i).write(b);
        }
        i + 1
    });
    (first.f_count, second.f_count) = (count, count);
    (first, second)
}
pub fn items_all_ok<T, E>(it: impl Iterator<Item = Result<T, E>>) -> Result<Vector<T>, E> {
    let mut values = Vector::default();

    for item in it {
        match item {
            Ok(value) => super::vector_push(&mut values, value),
            Err(error) => return Err(error),
        }
    }

    Ok(values)
}
pub fn items_all_some<T>(it: impl Iterator<Item = Option<T>>) -> Option<Vector<T>> {
    let mut values = Vector::default();

    for item in it {
        match item {
            Some(value) => super::vector_push(&mut values, value),
            None => return None,
        }
    }

    Some(values)
}

pub fn option_is_some<T>(x: &Option<T>) -> bool { x.is_some() }
pub fn option_is_none<T>(x: &Option<T>) -> bool { x.is_none() }
pub fn option_unwrap<T>(x: Option<T>, at: &str) -> T { x.unwrap_or_else(|| trap("called `unwrap` on None", at)) }
pub fn option_expect<T>(x: Option<T>, m: Str<'_>, at: &str) -> T { x.unwrap_or_else(|| trap(m.0, at)) }
pub fn option_unwrap_or<T>(x: Option<T>, d: T) -> T { x.unwrap_or(d) }
pub fn option_unwrap_or_else<T>(x: Option<T>, f: impl FnOnce() -> T) -> T { x.unwrap_or_else(f) }
pub fn option_map<T, U>(x: Option<T>, f: impl FnOnce(T) -> U) -> Option<U> { x.map(f) }
pub fn result_is_ok<T, E>(x: &Result<T, E>) -> bool { x.is_ok() }
pub fn result_is_err<T, E>(x: &Result<T, E>) -> bool { x.is_err() }
#[inline(always)]
pub fn result_unwrap<T, E: Show>(x: Result<T, E>, at: &str) -> T {
    match x { Ok(x) => x, Err(e) => unwrap_err(&e, at) }
}
#[cold]
#[inline(never)]
fn unwrap_err(e: &impl Show, at: &str) -> ! {
    let mut s = text("called `unwrap` on Err");
    payload(e, &mut s);
    trap(&s, at)
}
pub fn result_expect<T, E>(x: Result<T, E>, m: Str<'_>, at: &str) -> T { x.unwrap_or_else(|_| trap(m.0, at)) }
pub fn result_unwrap_or<T, E>(x: Result<T, E>, d: T) -> T { x.unwrap_or(d) }
pub fn result_unwrap_or_else<T, E>(x: Result<T, E>, f: impl FnOnce(E) -> T) -> T { x.unwrap_or_else(f) }
pub fn result_map<T, U, E>(x: Result<T, E>, f: impl FnOnce(T) -> U) -> Result<U, E> { x.map(f) }
pub fn result_map_err<T, E, F>(x: Result<T, E>, f: impl FnOnce(E) -> F) -> Result<T, F> { x.map_err(f) }

// ---- raw memory: `unsafe` is checked in the Nozomi code

pub fn debug_check(ok: bool, at: &str) {
    if !ok { trap("an unsafe operation was used outside its rules", at) }
}

/// The place of an error about memory. `crash.rs` shows the call that led there instead.
const MEMORY: &str = "std/core";

pub fn alloc<T>(count: usize) -> *mut T {
    let layout = std::alloc::Layout::array::<T>(count).unwrap_or_else(|_| trap("this is too much memory", MEMORY));
    if layout.size() == 0 { return std::ptr::dangling_mut() }
    let p = unsafe { std::alloc::alloc(layout) };
    if p.is_null() { trap("this is too much memory", MEMORY) }
    p.cast()
}
/// Do so many of an item fill a page of memory, without anything to drop? Then `alloc_filled`
/// is worth a call.
#[inline(always)]
pub fn fills_page<T>(_: &T, count: usize) -> bool {
    !std::mem::needs_drop::<T>() && count.saturating_mul(size_of::<T>()) >= 4096
}
/// Memory with `count` copies of an item. For the 0 of a number, `vec!` asks for memory that
/// is 0 already, which the system gives without writing to it.
#[inline(never)]
pub fn alloc_filled<T: Clone>(count: usize, item: T) -> *mut T {
    // `vec!` ends the program with a message of Rust if the system refuses the memory. Asking
    // twice takes no time next to filling a gigabyte.
    let is_large = count.saturating_mul(size_of::<T>()) >> 30 > 0;
    if is_large && Vec::<T>::new().try_reserve_exact(count).is_err() { trap("this is too much memory", MEMORY) }
    // `vec!` promises room for exactly `count` items, so `free` gives back all of it.
    std::mem::ManuallyDrop::new(vec![item; count]).as_mut_ptr()
}
/// For the start of a `Block`: `alloc` never gives a null pointer. So Rust can
/// use null for the `None` of a `String?`.
#[inline(always)]
pub const fn start_of<T>(p: *mut T) -> std::ptr::NonNull<T> {
    unsafe { std::ptr::NonNull::new_unchecked(p) }
}
const _: () = assert!(size_of::<Option<String>>() == size_of::<String>());
pub fn free<T>(p: *mut T, count: usize) {
    let Ok(layout) = std::alloc::Layout::array::<T>(count) else { return };
    if layout.size() > 0 { unsafe { std::alloc::dealloc(p.cast(), layout) } }
}
/// Moves the first items to memory for `count` of them, or gives the same memory
/// another size.
pub fn resize<T>(p: *mut T, old: usize, count: usize) -> *mut T {
    let layout = |n| std::alloc::Layout::array::<T>(n).unwrap_or_else(|_| trap("this is too much memory", MEMORY));
    let (before, after) = (layout(old), layout(count));
    if before.size() == 0 { return alloc(count) }

    if after.size() == 0 {
        free(p, old);
        return std::ptr::dangling_mut();
    }

    // SAFETY: the caller got `p` from `alloc` with `old`, and neither size is 0.
    let p = unsafe { std::alloc::realloc(p.cast(), before, after.size()) };
    if p.is_null() { trap("this is too much memory", MEMORY) }
    p.cast()
}
pub trait Pointer: Copy { type To; fn at(self) -> *const Self::To; fn add(self, n: usize) -> Self; }
impl<T> Pointer for *mut T { type To = T; fn at(self) -> *const T { self } fn add(self, n: usize) -> Self { unsafe { self.add(n) } } }
impl<T> Pointer for *const T { type To = T; fn at(self) -> *const T { self } fn add(self, n: usize) -> Self { unsafe { self.add(n) } } }
pub fn ptr_null<T>() -> *const T { std::ptr::null() }
pub fn ptr_null_mut<T>() -> *mut T { std::ptr::null_mut() }
pub fn ptr_from_mut<T>(x: &mut T) -> *mut T { x }
pub fn ptr_from_ref<T>(x: &T) -> *const T { x }
pub fn ptr_as_const<T>(p: *mut T) -> *const T { p }
/// A Table keeps its places, which are smaller, in a block of words.
pub fn ptr_cast<T, U>(p: *mut T) -> *mut U { p.cast() }
#[inline(always)]
pub fn c_start<T>(items: List<'_, T>) -> *const T { items.0.as_ptr() }
#[inline(always)]
pub fn c_start_mut<T>(items: &mut Vector<T>) -> *mut T { items.as_mut_ptr() }
/// `count` can be 0 where the pointer is null.
#[inline(always)]
pub fn c_list<'a, T>(start: *const T, count: usize) -> List<'a, T> {
    // SAFETY: only `unsafe` code calls this, and it vouches for the items.
    List(if start.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(start, count) } })
}
pub fn ptr_is_null<P: Pointer>(p: P) -> bool { p.at().is_null() }
pub fn ptr_add<P: Pointer>(p: P, n: usize) -> P { p.add(n) }
pub fn ptr_read<P: Pointer>(p: P) -> P::To { unsafe { p.at().read() } }
pub fn ptr_write<T>(p: *mut T, x: T) { unsafe { p.write(x) } }
pub fn ptr_drop_in_place<T>(p: *mut T) { unsafe { p.drop_in_place() } }
pub fn ptr_copy_from<T>(to: *mut T, from: *mut T, count: usize) {
    if size_of::<T>() == 1 && count <= 16 { return unsafe { copy_few(to.cast(), from.cast(), count) } }
    unsafe { std::ptr::copy(from, to, count) }
}
/// Copies up to 16 bytes. Most texts are this short, and a call to `memmove`
/// takes longer than the copy.
#[inline(always)]
unsafe fn copy_few(to: *mut u8, from: *const u8, count: usize) {
    /// The first `N` bytes and the last `N`, which may overlap. All are read
    /// before any is written.
    #[inline(always)]
    unsafe fn both_ends<const N: usize>(to: *mut u8, from: *const u8, count: usize) {
        type Bytes<const N: usize> = [std::mem::MaybeUninit<u8>; N];

        unsafe {
            let first = from.cast::<Bytes<N>>().read();
            let last = from.add(count - N).cast::<Bytes<N>>().read();
            to.cast::<Bytes<N>>().write(first);
            to.add(count - N).cast::<Bytes<N>>().write(last);
        }
    }

    unsafe {
        match count {
            8.. => both_ends::<8>(to, from, count),
            4.. => both_ends::<4>(to, from, count),
            2.. => both_ends::<2>(to, from, count),
            1 => both_ends::<1>(to, from, count),
            0 => {}
        }
    }
}
pub fn ptr_place<'a, T>(p: *const T) -> &'a T { unsafe { &*p } }
pub fn ptr_place_mut<'a, T>(p: *mut T) -> &'a mut T { unsafe { &mut *p } }
impl<T> Show for *mut T { fn debug(&self, out: &mut String) { out.push_str("*mut") } }
impl<T> Show for *const T { fn debug(&self, out: &mut String) { out.push_str("*mut") } }

pub fn default<T: Default>() -> T { T::default() }
pub fn replace<T>(place: &mut T, new: T) -> T { std::mem::replace(place, new) }

pub fn io_write_bytes(bytes: List<'_, u8>) { print_bytes(bytes.0) }
pub fn io_read_all() -> String {
    flush();
    std::io::read_to_string(std::io::stdin()).unwrap_or_else(|e| trap(&e.to_string(), "standard input")).into()
}
/// A line without `\n` or `\r\n` at its end, as in `lines`.
pub fn without_end(line: &str) -> &str {
    let Some(text) = line.strip_suffix('\n') else { return line };
    text.strip_suffix('\r').unwrap_or(text)
}
pub fn io_read_line() -> Option<String> {
    flush();
    let mut line = std::string::String::new();

    match std::io::stdin().read_line(&mut line) {
        Ok(0) => None,
        Ok(_) => {
            line.truncate(without_end(&line).len());
            Some(line.into())
        }
        Err(e) => trap(&e.to_string(), "standard input"),
    }
}

// ---- atomics

/// What an `Atomic` can hold.
pub trait AtomicValue: Copy {
    type Cell: Send + Sync;
    fn cell(self) -> Self::Cell;
    fn load(c: &Self::Cell, o: Order) -> Self;
    fn store(c: &Self::Cell, x: Self, o: Order);
    fn swap(c: &Self::Cell, x: Self, o: Order) -> Self;
}
pub trait AtomicInt: AtomicValue + Int {
    fn add_to(c: &Self::Cell, x: Self, o: Order) -> Self;
    fn sub_from(c: &Self::Cell, x: Self, o: Order) -> Self;
}
macro_rules! atomic_value { ($t:ty, $a:ty) => { impl AtomicValue for $t {
    type Cell = $a;
    fn cell(self) -> $a { <$a>::new(self) }
    #[inline(always)] fn load(c: &$a, o: Order) -> $t { c.load(o) }
    #[inline(always)] fn store(c: &$a, x: $t, o: Order) { c.store(x, o) }
    #[inline(always)] fn swap(c: &$a, x: $t, o: Order) -> $t { c.swap(x, o) }
} } }
macro_rules! atomic_ints { ($($t:ident $a:ident)*) => { $(
    atomic_value!($t, std::sync::atomic::$a);
    impl AtomicInt for $t {
        #[inline(always)] fn add_to(c: &Self::Cell, x: $t, o: Order) -> $t { c.fetch_add(x, o) }
        #[inline(always)] fn sub_from(c: &Self::Cell, x: $t, o: Order) -> $t { c.fetch_sub(x, o) }
    }
)* } }
atomic_value!(bool, AtomicBool);
atomic_ints!(i8 AtomicI8 i16 AtomicI16 i32 AtomicI32 i64 AtomicI64 isize AtomicIsize);
atomic_ints!(u8 AtomicU8 u16 AtomicU16 u32 AtomicU32 u64 AtomicU64 usize AtomicUsize);

pub struct Atomic<T: AtomicValue>(T::Cell);
/// For a struct that holds one: the copy starts at the value of this moment.
impl<T: AtomicValue> Clone for Atomic<T> {
    fn clone(&self) -> Self { Atomic(T::load(&self.0, Order::SeqCst).cell()) }
}
pub fn atomic_new<T: AtomicValue>(x: T) -> Atomic<T> { Atomic(x.cell()) }
#[inline(always)]
pub fn atomic_load<T: AtomicValue>(a: &Atomic<T>, o: Order) -> T { T::load(&a.0, o) }
#[inline(always)]
pub fn atomic_store<T: AtomicValue>(a: &Atomic<T>, x: T, o: Order) { T::store(&a.0, x, o) }
#[inline(always)]
pub fn atomic_swap<T: AtomicValue>(a: &Atomic<T>, x: T, o: Order) -> T { T::swap(&a.0, x, o) }
/// Traps on overflow like `+`. The hardware has already wrapped by then, but
/// the program ends here.
#[inline(always)]
pub fn atomic_fetch_add<T: AtomicInt>(a: &Atomic<T>, x: T, o: Order, at: &str) -> T {
    let old = T::add_to(&a.0, x, o);
    old.add(x, at);
    old
}
#[inline(always)]
pub fn atomic_fetch_sub<T: AtomicInt>(a: &Atomic<T>, x: T, o: Order, at: &str) -> T {
    let old = T::sub_from(&a.0, x, o);
    old.sub(x, at);
    old
}

/// The hash of a map's key: each word is folded into a 128-bit product, as
/// foldhash and wyhash do.
pub fn hash<K: Hash>(key: &K, seed: u64) -> u64 {
    let mut h = Folded(seed);
    key.hash(&mut h);
    h.0
}
/// The 8 bytes from `at` on, the first one in the lowest place.
#[inline(always)]
pub fn eight_bytes(bytes: List<'_, u8>, at: usize) -> u64 { u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) }
pub fn trailing_zeros(x: u64) -> u32 { x.trailing_zeros() }
/// Fewer than eight bytes as a number. For so few, a call of `memcpy` takes longer than the
/// rest of a hash.
#[inline(always)]
fn few_bytes(bytes: &[u8]) -> u64 {
    let n = bytes.len();
    let four = |bytes: &[u8; 4]| u32::from_le_bytes(*bytes) as u64;

    match (bytes.first_chunk(), bytes.last_chunk()) {
        (Some(first), Some(last)) => four(first) | four(last) << ((n - 4) * 8),
        _ if n == 0 => 0,
        // All three are there also if there are only one or two.
        _ => bytes[0] as u64 | (bytes[n / 2] as u64) << (n / 2 * 8) | (bytes[n - 1] as u64) << ((n - 1) * 8),
    }
}
/// Are the bytes the same? Up to 32 are compared without a call of `memcmp`.
#[inline(always)]
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();

    match n {
        _ if n != b.len() => false,
        0..8 => few_bytes(a) == few_bytes(b),
        8..=16 => {
            let differs = |at| eight_bytes(List(a), at) ^ eight_bytes(List(b), at);
            differs(0) | differs(n - 8) == 0
        }
        17..=32 => {
            let ends = |x: &[u8]| (x.first_chunk().map(sixteen_bytes), x.last_chunk().map(sixteen_bytes));
            ends(a) == ends(b)
        }
        _ => a == b,
    }
}
fn sixteen_bytes(bytes: &[u8; 16]) -> u128 { u128::from_le_bytes(*bytes) }
struct Folded(u64);
impl Folded {
    #[inline(always)]
    fn word(&mut self, x: u64) { self.words(x, 0x9E37_79B9_7F4A_7C15) }
    #[inline(always)]
    fn words(&mut self, x: u64, y: u64) {
        let product = (self.0 ^ x) as u128 * y as u128;
        self.0 = product as u64 ^ (product >> 64) as u64;
    }
}
impl std::hash::Hasher for Folded {
    /// Sixteen bytes at a time, where the last ones may overlap those before
    /// them. Texts below 8 bytes all go the same way: words of different
    /// lengths would make the processor guess wrong.
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let n = bytes.len();
        let mixed = self.0.rotate_left(32) ^ 0x9E37_79B9_7F4A_7C15 ^ n as u64;
        let mut sixteen = |bytes: &[u8; 16]| {
            let both = sixteen_bytes(bytes);
            self.words(both as u64, (both >> 64) as u64 ^ mixed);
        };

        if let Some(last) = bytes.last_chunk() {
            for block in bytes[..n - 1].chunks_exact(16) { sixteen(block.try_into().unwrap()) }
            return sixteen(last);
        }

        match (bytes.first_chunk(), bytes.last_chunk()) {
            (Some(first), Some(last)) => self.words(u64::from_le_bytes(*first), u64::from_le_bytes(*last) ^ mixed),
            _ => self.words(few_bytes(bytes), mixed),
        }
    }
    fn write_u8(&mut self, x: u8) { self.word(x as u64) }
    fn write_u32(&mut self, x: u32) { self.word(x as u64) }
    fn write_u64(&mut self, x: u64) { self.word(x) }
    fn write_usize(&mut self, x: usize) { self.word(x as u64) }
    fn finish(&self) -> u64 { self.0 }
}
/// What comes after this seldom runs. So `rustc` keeps it apart from what often does, which then
/// saves fewer registers. Inlined, this would be gone before `rustc` looks at it.
#[cold]
#[inline(never)]
pub fn rare() {}
/// 32 bits nobody can predict, for seeding `Random`.
pub fn entropy() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish() as u32
}

/// The milliseconds since 1970, which are below zero for a clock that is before it.
pub fn time_unix_millis() -> i64 {
    match std::time::UNIX_EPOCH.elapsed() {
        Ok(time) => time.as_millis() as i64,
        Err(before) => -(before.duration().as_millis() as i64),
    }
}
/// `Time.Duration`, for its operators.
pub trait Length: Copy {
    fn nanos(self) -> u64;
    fn of(nanos: u64) -> Self;
    fn add(self, o: Self, at: &str) -> Self {
        match self.nanos().checked_add(o.nanos()) { Some(n) => Self::of(n), None => trap("a Duration can't be longer than 584 years", at) }
    }
    fn sub(self, o: Self, at: &str) -> Self {
        match self.nanos().checked_sub(o.nanos()) { Some(n) => Self::of(n), None => trap("a Duration can't be below zero", at) }
    }
    fn mul(self, n: impl TryInto<u128>, at: &str) -> Self {
        let nanos = factor(n, at).checked_mul(self.nanos() as u128).and_then(|n| u64::try_from(n).ok());
        match nanos { Some(n) => Self::of(n), None => trap("a Duration can't be longer than 584 years", at) }
    }
    /// `2 * time`
    fn times(n: impl TryInto<u128>, time: Self, at: &str) -> Self { time.mul(n, at) }
    fn div(self, n: impl TryInto<u128>, at: &str) -> Self {
        match factor(n, at) { 0 => trap("division by zero", at), n => Self::of((self.nanos() as u128 / n) as u64) }
    }
    /// The text of its `Display`, for `#{time:?}`.
    fn debug(self, out: &mut String) {
        let nanos = self.nanos();
        let units = [(1_000_000_000, "s"), (1_000_000, "ms"), (1000, "us"), (1, "ns")];
        let (size, unit) = units.into_iter().find(|unit| nanos >= unit.0).unwrap_or((1, "ns"));

        out.push_str(&match nanos % size {
            0 => format!("{}{unit}", nanos / size),
            _ => format!("{:.2}{unit}", nanos as f64 / size as f64),
        });
    }
}
fn factor(n: impl TryInto<u128>, at: &str) -> u128 {
    match n.try_into() { Ok(n) => n, Err(_) => trap("a Duration can't be below zero", at) }
}
/// The nanoseconds since the first time that a program asked.
pub fn time_now() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64
}
/// What a round of a function gives that calls itself as its last step.
pub enum Round<A, R> { Again(A), End(R) }
/// `rustc` knows more about the parameters of `f` than about variables.
#[inline(always)]
pub fn round<T, A, R>(given: T, f: impl FnOnce(T) -> Round<A, R>) -> Round<A, R> { f(given) }
