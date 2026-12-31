// ---- SIMD types

use registers::Register;
use std::ops::{BitAnd, BitOr, BitXor, Not};

// Any `rustc` compiles this, and a processor needs nothing that not every one of its kind has.
// The lanes are an array. The operations take a register at a time: `registers.rs`. A loop over
// the lanes is only for what has no instruction. LLVM often makes one of it, but not if the
// result goes round in another loop: then it takes the lanes apart, into pieces of 4 and 8 bytes.

/// `f32x8` is `Lanes<f32, 8>`. It fills one register or more: LLVM copies a shorter array as one
/// number, and then takes that apart. What the lanes don't need of the register is 0.
#[derive(Clone, Copy)]
pub struct Lanes<T: Fills<N>, const N: usize>(T::Array);
/// `boolx8` is `Flags<8>`. All bits of a lane that is true are set.
#[derive(Clone, Copy)]
pub struct Flags<const N: usize>(Lanes<Flag<N>, N>) where Of: Count<N>;

/// `N` numbers of this type, in an array that fills registers.
pub trait Fills<const N: usize>: Plain { type Array: Copy + AsRef<[Self]> + AsMut<[Self]>; const NONE: Self::Array; }
macro_rules! fills { ($($t:ident)*: $($n:literal in $m:literal)*) => { fills!(@ [$($t)*] $([$n $m])*); };
    (@ [$t:ident $($more:ident)*] $($n:tt)*) => { $( fills!(= $t $n); )* fills!(@ [$($more)*] $($n)*); };
    (@ [] $($n:tt)*) => {};
    (= $t:ident [$n:literal $m:literal]) => { impl Fills<$n> for $t { type Array = [$t; $m]; const NONE: [$t; $m] = [0 as $t; $m]; } };
}
fills!(i8 u8: 2 in 16 4 in 16 8 in 16 16 in 16 32 in 32 64 in 64);
fills!(i16 u16: 2 in 8 4 in 8 8 in 8 16 in 16 32 in 32);
fills!(i32 u32 f32: 2 in 4 4 in 4 8 in 8 16 in 16);
fills!(i64 u64 f64: 2 in 2 4 in 4 8 in 8);

/// How wide a flag has to be for so many of them to fill a register.
type Flag<const N: usize> = <Of as Count<N>>::Flag;
pub struct Of;
pub trait Count<const N: usize> { type Flag: Fills<N>; }
impl Count<2> for Of { type Flag = i64; }
impl Count<4> for Of { type Flag = i32; }
impl Count<8> for Of { type Flag = i16; }
impl Count<16> for Of { type Flag = i8; }
impl Count<32> for Of { type Flag = i8; }
impl Count<64> for Of { type Flag = i8; }

impl<T: Fills<N>, const N: usize> Lanes<T, N> {
    #[inline(always)]
    fn at(&self, i: usize) -> T { self.0.as_ref()[i] }
    #[inline(always)]
    fn all(&self) -> &[T] { &self.0.as_ref()[..N] }
}
/// Each lane on its own.
#[inline(always)]
fn per_lane<T: Fills<N>, const N: usize>(f: impl Fn(usize) -> T) -> Lanes<T, N> {
    let mut all = Lanes::<T, N>(T::NONE);
    for (i, x) in all.0.as_mut()[..N].iter_mut().enumerate() { *x = f(i) }
    all
}

/// A number: any bits are one, and it has no gaps.
///
/// # Safety
/// Only for numbers.
pub unsafe trait Plain: Copy {
    const ZERO: Self;
    const ONE: Self;
    const IS_SIGNED: bool;
    const IS_FLOAT: bool;
    /// All bits or none, in another width.
    fn flag(self) -> i64;
    fn from_flag(flag: i64) -> Self;
    fn less_of(self, o: Self) -> Self;
    fn more_of(self, o: Self) -> Self;
    fn plus_of(self, o: Self) -> Self;
    fn minus_of(self, o: Self) -> Self;
    fn times_of(self, o: Self) -> Self;
}
// SAFETY: these are the numbers.
macro_rules! plain { (|$a:ident, $b:ident| $less:expr, $more:expr, $plus:expr, $minus:expr, $times:expr; $($t:ident: $x:ident => $flag:expr, $from:expr;)*) => { $( unsafe impl Plain for $t {
    const ZERO: Self = 0 as $t;
    const ONE: Self = 1 as $t;
    const IS_SIGNED: bool = (-1.0f64) as $t != 0 as $t;
    const IS_FLOAT: bool = 0.5f64 as $t != 0 as $t;
    #[inline(always)] fn flag(self) -> i64 { let $x = self; $flag }
    #[inline(always)] fn from_flag($x: i64) -> Self { $from }
    #[inline(always)] fn less_of(self, $b: Self) -> Self { let $a = self; $less }
    #[inline(always)] fn more_of(self, $b: Self) -> Self { let $a = self; $more }
    #[inline(always)] fn plus_of(self, $b: Self) -> Self { let $a = self; $plus }
    #[inline(always)] fn minus_of(self, $b: Self) -> Self { let $a = self; $minus }
    #[inline(always)] fn times_of(self, $b: Self) -> Self { let $a = self; $times }
} )* } }
plain! { |a, b| a.min(b), a.max(b), a.wrapping_add(b), a.wrapping_sub(b), a.wrapping_mul(b);
    i8: x => x as i64, x as i8;
    i16: x => x as i64, x as i16;
    i32: x => x as i64, x as i32;
    i64: x => x, x;
    u8: x => x as i8 as i64, x as u8;
    u16: x => x as i16 as i64, x as u16;
    u32: x => x as i32 as i64, x as u32;
    u64: x => x as i64, x as u64;
}
// Minus zero is the smaller of the two zeros, on every processor. If one is NaN, the
// other one is the answer, as Rust already does.
plain! { |a, b|
    { let x = a.min(b); if a == b && a == 0.0 && (a.is_sign_negative() || b.is_sign_negative()) { -0.0 } else { x } },
    { let x = a.max(b); if a == b && a == 0.0 && (!a.is_sign_negative() || !b.is_sign_negative()) { 0.0 } else { x } },
    a + b, a - b, a * b;
    f32: x => x.to_bits() as i32 as i64, f32::from_bits(x as u32);
    f64: x => x.to_bits() as i64, f64::from_bits(x as u64);
}

/// How many registers the lanes of this type fill.
const fn count<T: Fills<N>, const N: usize>() -> usize { size_of::<T::Array>() / 16 }
#[inline(always)]
fn register<T: Fills<N>, const N: usize>(from: &Lanes<T, N>, i: usize) -> Register {
    let from = from.0.as_ref();
    assert!((i + 1) * 16 <= size_of_val(from));
    // SAFETY: the register is inside the lanes.
    unsafe { from.as_ptr().cast::<Register>().add(i).read_unaligned() }
}
/// The lanes that `f` makes: register `i` for each `i`. There are 1, 2 or 4. As a loop, LLVM would
/// keep the lanes in memory.
#[inline(always)]
fn lanes_of<T: Fills<N>, const N: usize>(f: impl Fn(usize) -> Register) -> Lanes<T, N> {
    let mut all = Lanes::<T, N>(T::NONE);
    let mut write = |i: usize| {
        let to = all.0.as_mut();
        assert!((i + 1) * 16 <= size_of_val(to));
        // SAFETY: the register is inside the lanes, and any bits are a number.
        unsafe { to.as_mut_ptr().cast::<Register>().add(i).write_unaligned(f(i)) }
    };

    write(0);
    if count::<T, N>() > 1 { write(1) }
    if count::<T, N>() > 2 { write(2); write(3) }
    all
}
#[inline(always)]
fn by_register<T: Fills<N>, const N: usize>(a: &Lanes<T, N>, b: &Lanes<T, N>, f: impl Fn(Register, Register) -> Register) -> Lanes<T, N> {
    lanes_of(|i| f(register(a, i), register(b, i)))
}
/// Does one of the registers that `f` makes for lanes like these have a bit set?
#[inline(always)]
fn any<T: Fills<N>, const N: usize>(_: &Lanes<T, N>, f: impl Fn(usize) -> Register) -> bool { registers::any(joined::<T, N>(f)) }
/// The bits of all registers that `f` makes, in one.
#[inline(always)]
fn joined<T: Fills<N>, const N: usize>(f: impl Fn(usize) -> Register) -> Register {
    let two = |i| registers::or(f(i), f(i + 1));

    match count::<T, N>() {
        1 => f(0),
        2 => two(0),
        _ => registers::or(two(0), two(2)),
    }
}
/// The answers in `f`, which are as wide as the lanes, in the width of a flag.
#[inline(always)]
fn ask<T: Fills<N>, const N: usize>(a: &Lanes<T, N>, b: &Lanes<T, N>, f: impl Fn(Register, Register) -> Register) -> Flags<N> where Of: Count<N> {
    let wide = by_register(a, b, f);
    let size = size_of::<T>();
    let two = |i| registers::narrow(size, register(&wide, i), register(&wide, i + 1));

    Flags(match count::<T, N>() / count::<Flag<N>, N>() {
        2 => lanes_of(|i| two(2 * i)),
        4 => lanes_of(|i| registers::narrow(size / 2, two(4 * i), two(4 * i + 2))),
        _ => lanes_of(|i| answers(register(&wide, i), size, size_of::<Flag<N>>())),
    })
}
/// The first answers of a register in another width. The rest of it is as before, or 0.
#[inline(always)]
fn answers(mut a: Register, mut from: usize, to: usize) -> Register {
    while from < to { (a, from) = (registers::longer(from, true, a, false), from * 2) }
    while from > to { (a, from) = (registers::narrow_one(from, a), from / 2) }
    a
}

/// What a type of lanes does with a register. An answer has all bits of the lanes set that it is
/// true for. A processor without an instruction for it takes one number after the other.
pub trait Lane: Plain + PartialOrd + Num {
    #[inline(always)]
    fn equal(a: Register, b: Register) -> Register { one_by_one(a, b, |a: Self, b| Self::from_flag(-((a == b) as i64))) }
    #[inline(always)]
    fn less(a: Register, b: Register) -> Register { one_by_one(a, b, |a: Self, b| Self::from_flag(-((a < b) as i64))) }
    #[inline(always)]
    fn smaller(a: Register, b: Register) -> Register { one_by_one(a, b, Self::less_of) }
    #[inline(always)]
    fn larger(a: Register, b: Register) -> Register { one_by_one(a, b, Self::more_of) }
    /// The same number in each lane.
    #[inline(always)]
    fn everywhere(x: Self) -> Register { from_each(|_| x) }
    /// These three wrap around.
    #[inline(always)]
    fn plus(a: Register, b: Register) -> Register { one_by_one(a, b, Self::plus_of) }
    #[inline(always)]
    fn minus(a: Register, b: Register) -> Register { one_by_one(a, b, Self::minus_of) }
    #[inline(always)]
    fn times(a: Register, b: Register) -> Register { one_by_one(a, b, Self::times_of) }
}
trait FloatLane: Lane + FloatNumber {
    #[inline(always)]
    fn over(a: Register, b: Register) -> Register { one_by_one(a, b, Self::over_of) }
    #[inline(always)]
    fn root(a: Register) -> Register { from_each(|i| number::<Self>(a, i).root_of()) }
    /// `a * b + c`, rounded once.
    #[inline(always)]
    fn fused(a: Register, b: Register, c: Register) -> Register { from_each(|i| number::<Self>(a, i).fused_of(number(b, i), number(c, i))) }
}
trait FloatNumber: Copy { fn over_of(self, o: Self) -> Self; fn root_of(self) -> Self; fn fused_of(self, b: Self, c: Self) -> Self; }
trait WholeLane: Lane + Whole {
    /// Shifts, by less than all bits.
    #[inline(always)]
    fn up(a: Register, by: Register) -> Register { one_by_one(a, by, Self::up_of) }
    #[inline(always)]
    fn down(a: Register, by: Register) -> Register { one_by_one(a, by, Self::down_of) }
    /// Has a bit set if one of the products has no room.
    #[inline(always)]
    fn is_too_large(a: Register, b: Register) -> Register { one_by_one(a, b, |a: Self, b| Self::from_flag(-(a.has_no_room(b) as i64))) }
}
trait Whole: Copy {
    /// Would the product be too large?
    fn has_no_room(self, o: Self) -> bool;
    fn up_of(self, by: Self) -> Self;
    fn down_of(self, by: Self) -> Self;
}
macro_rules! whole { ($($t:ident)*) => { $( impl Whole for $t {
    #[inline(always)] fn has_no_room(self, o: Self) -> bool { self.overflowing_mul(o).1 }
    #[inline(always)] fn up_of(self, by: Self) -> Self { self.wrapping_shl(by as u32) }
    #[inline(always)] fn down_of(self, by: Self) -> Self { self.wrapping_shr(by as u32) }
} )* } }
whole!(i8 i16 i32 i64 u8 u16 u32 u64);
/// An operation on each number of a register, one by one.
#[inline(always)]
fn one_by_one<T: Plain>(a: Register, b: Register, f: impl Fn(T, T) -> T) -> Register { from_each(|i| f(number(a, i), number(b, i))) }
#[inline(always)]
fn number<T: Plain>(from: Register, i: usize) -> T {
    assert!((i + 1) * size_of::<T>() <= 16);
    // SAFETY: the number is inside the register.
    unsafe { (&raw const from).cast::<T>().add(i).read() }
}
#[inline(always)]
fn from_each<T: Plain>(f: impl Fn(usize) -> T) -> Register {
    let mut all = registers::ZERO;
    let to = (&raw mut all).cast::<T>();
    // SAFETY: so many numbers are in a register.
    for i in 0..16 / size_of::<T>() { unsafe { to.add(i).write(f(i)) } }
    all
}

#[allow(dead_code, reason = "not every processor needs it")]
#[inline(always)]
fn floats_one_by_one(size: usize, is_signed: bool, a: Register) -> Register {
    match (size, is_signed) {
        (4, true) => from_each(|i| number::<i32>(a, i) as f32),
        (4, false) => from_each(|i| number::<u32>(a, i) as f32),
        (_, true) => from_each(|i| number::<i64>(a, i) as f64),
        (_, false) => from_each(|i| number::<u64>(a, i) as f64),
    }
}

/// The same number in all lanes. LLVM makes a call of `memset_pattern16` from `[x; N]`.
#[inline(always)]
pub fn lanes_all<T: Lane + Fills<N>, const N: usize>(x: T) -> Lanes<T, N> {
    if size_of::<[T; N]>() >= 16 { return lanes_of(|_| T::everywhere(x)) }
    let mut first = Lanes::<T, N>(T::NONE);
    let in_one = N.min(16 / size_of::<T>());
    for i in 0..in_one { first.0.as_mut()[i] = if i == 0 { x } else { first.at(i / 2) } }
    lanes_of(|_| register(&first, 0))
}
#[inline(always)]
pub fn lanes_load<T: Fills<N>, const N: usize>(items: List<'_, T>, at: usize, place: &str) -> Lanes<T, N> {
    // One check for LLVM, which then drops the two below.
    match items.len().checked_sub(N) {
        Some(last) if at <= last => {
            let mut all = Lanes::<T, N>(T::NONE);
            all.0.as_mut()[..N].copy_from_slice(&items[at..][..N]);
            all
        }
        _ => out_of_bounds_part(at, N, items.len(), place),
    }
}
stops! {
    fn out_of_bounds_part(at: usize, count: usize, len: usize, place: &str) {
        trap(&format!("the {count} items from index {at} on are out of bounds for length {len}"), place)
    }
}
#[inline(always)]
pub fn lanes_store<T: Fills<N>, const N: usize>(x: Lanes<T, N>, items: &mut [T], at: usize, place: &str) {
    let len = items.len();

    match items.get_mut(at..).and_then(|rest| rest.first_chunk_mut::<N>()) {
        Some(part) => part.copy_from_slice(x.all()),
        None => out_of_bounds_part(at, N, len, place),
    }
}
#[inline(always)]
pub fn lanes_at<T: Fills<N>, const N: usize>(x: Lanes<T, N>, i: usize, place: &str) -> T { x.at(index(i, N, place)) }
impl<T: Fills<N> + Show, const N: usize> Show for Lanes<T, N> {
    fn debug(&self, out: &mut String) { out.push('['); list(self.all().iter(), out); out.push(']') }
}
impl<const N: usize> Show for Flags<N> where Of: Count<N> {
    fn debug(&self, out: &mut String) { out.push('['); for (i, x) in self.0.all().iter().enumerate() { if i > 0 { out.push_str(", ") } (x.flag() != 0).debug(out) }; out.push(']') }
}

#[inline(always)]
pub fn lanes_equal<T: Lane + Fills<N>, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Flags<N> where Of: Count<N> { ask(&a, &b, T::equal) }
#[inline(always)]
pub fn lanes_less<T: Lane + Fills<N>, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Flags<N> where Of: Count<N> { ask(&a, &b, T::less) }
#[inline(always)]
pub fn lanes_greater<T: Lane + Fills<N>, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Flags<N> where Of: Count<N> { lanes_less(b, a) }
#[inline(always)]
pub fn lanes_min<T: Lane + Fills<N>, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Lanes<T, N> { by_register(&a, &b, T::smaller) }
#[inline(always)]
pub fn lanes_max<T: Lane + Fills<N>, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Lanes<T, N> { by_register(&a, &b, T::larger) }
#[inline(always)]
pub fn lanes_largest<T: Lane + Fills<N>, const N: usize>(a: Lanes<T, N>) -> T { in_halves(a, T::larger) }
#[inline(always)]
pub fn lanes_smallest<T: Lane + Fills<N>, const N: usize>(a: Lanes<T, N>) -> T { in_halves(a, T::smaller) }
/// One half with the other until a lane is left.
#[inline(always)]
fn in_halves<T: Lane + Fills<N>, const N: usize>(mut a: Lanes<T, N>, f: impl Fn(Register, Register) -> Register) -> T {
    let mut half = N / 2;

    while half > 0 {
        a = by_register(&a, &per_lane(|i| a.at((i + half) % N)), &f);
        half /= 2;
    }

    a.at(0)
}
#[inline(always)]
pub fn lanes_choose<T: Lane + Fills<N>, const N: usize>(which: Flags<N>, a: Lanes<T, N>, b: Lanes<T, N>) -> Lanes<T, N> where Of: Count<N> {
    let size = size_of::<Flag<N>>();
    let two = |i| registers::widen(size, register(&which.0, i / 2), i % 2 == 1);
    // The answers, as wide as the lanes.
    let which: Lanes<T, N> = match count::<T, N>() / count::<Flag<N>, N>() {
        2 => lanes_of(two),
        4 => lanes_of(|i| registers::widen(2 * size, two(i / 2), i % 2 == 1)),
        _ => lanes_of(|i| answers(register(&which.0, i), size, size_of::<T>())),
    };
    lanes_of(|i| registers::choose(size_of::<T>(), register(&which, i), register(&a, i), register(&b, i)))
}
/// First to last, as a sum of the same numbers in a Vector.
#[inline(always)]
pub fn lanes_sum<T: Lane + Fills<N>, const N: usize>(a: Lanes<T, N>, at: &str) -> T {
    a.all()[1..].iter().fold(a.at(0), |sum, x| sum.add(*x, at))
}

pub trait Abs { fn abs(self, at: &str) -> Self; }
/// What only floats have.
pub trait FloatLanes { fn sqrt(self) -> Self; fn mul_add(self, a: Self, b: Self) -> Self; }
#[inline(always)]
pub fn lanes_abs<T: Abs>(x: T, at: &str) -> T { x.abs(at) }
#[inline(always)]
pub fn lanes_sqrt<T: FloatLanes>(x: T) -> T { x.sqrt() }
#[inline(always)]
pub fn lanes_mul_add<T: FloatLanes>(x: T, a: T, b: T) -> T { x.mul_add(a, b) }

macro_rules! float_lanes { ($($t:ident)*) => { $(
    impl FloatNumber for $t {
        #[inline(always)] fn over_of(self, o: Self) -> Self { self / o }
        #[inline(always)] fn root_of(self) -> Self { self.sqrt() }
        #[inline(always)] fn fused_of(self, b: Self, c: Self) -> Self { self.mul_add(b, c) }
    }
    float_registers!($t);
    impl<const N: usize> Num for Lanes<$t, N> where $t: Fills<N> {
        #[inline(always)] fn add(self, o: Self, _: &str) -> Self { by_register(&self, &o, <$t>::plus) }
        #[inline(always)] fn sub(self, o: Self, _: &str) -> Self { by_register(&self, &o, <$t>::minus) }
        #[inline(always)] fn mul(self, o: Self, _: &str) -> Self { by_register(&self, &o, <$t>::times) }
        #[inline(always)] fn div(self, o: Self, _: &str) -> Self {
            // What the lanes don't need of a register stays 0, and 0 / 0 isn't.
            if size_of::<[$t; N]>() < 16 { return per_lane(|i| self.at(i) / o.at(i)) }
            by_register(&self, &o, <$t>::over)
        }
        #[inline(always)] fn rem(self, o: Self, _: &str) -> Self { per_lane(|i| self.at(i) % o.at(i)) }
        #[inline(always)] fn neg(self, _: &str) -> Self { by_register(&self, &lanes_all(-0.0), registers::xor) }
        #[inline(always)] fn zero() -> Self { Lanes(<$t as Fills<N>>::NONE) }
        #[inline(always)] fn one() -> Self { lanes_all(1.0) }
    }
    impl<const N: usize> Abs for Lanes<$t, N> where $t: Fills<N> {
        #[inline(always)] fn abs(self, _: &str) -> Self {
            let sign = lanes_all(-0.0);
            by_register(&by_register(&self, &sign, registers::or), &sign, registers::xor)
        }
    }
    impl<const N: usize> FloatLanes for Lanes<$t, N> where $t: Fills<N> {
        #[inline(always)] fn sqrt(self) -> Self { lanes_of(|i| <$t>::root(register(&self, i))) }
        #[inline(always)] fn mul_add(self, a: Self, b: Self) -> Self { lanes_of(|i| <$t>::fused(register(&self, i), register(&a, i), register(&b, i))) }
    }
)* } }

/// The operators that only whole numbers have.
pub trait WholeLanes: Sized {
    fn wrap_add(self, o: Self, at: &str) -> Self;
    fn wrap_sub(self, o: Self, at: &str) -> Self;
    fn wrap_mul(self, o: Self, at: &str) -> Self;
    fn shl(self, o: Self, at: &str) -> Self;
    fn wrap_shl(self, o: Self, at: &str) -> Self;
    fn shr(self, o: Self, at: &str) -> Self;
}
/// `$add` and `$sub` tell in which lanes the result `r` of `a` and `b` is wrong.
macro_rules! int_lanes { ($t:ident, |$a:ident, $b:ident, $r:ident| $add:expr, $sub:expr) => {
    whole_registers!($t);
    impl<const N: usize> Num for Lanes<$t, N> where $t: Fills<N> {
        #[inline(always)] fn add(self, o: Self, at: &str) -> Self {
            let r = self.wrap_add(o, at);
            if any(&r, |i| { let ($a, $b, $r) = (register(&self, i), register(&o, i), register(&r, i)); $add }) { overflow("+", stringify!($t), at) }
            r
        }
        #[inline(always)] fn sub(self, o: Self, at: &str) -> Self {
            let r = self.wrap_sub(o, at);
            if any(&r, |i| { let ($a, $b, $r) = (register(&self, i), register(&o, i), register(&r, i)); $sub }) { overflow("-", stringify!($t), at) }
            r
        }
        #[inline(always)] fn mul(self, o: Self, at: &str) -> Self {
            if any(&self, |i| <$t>::is_too_large(register(&self, i), register(&o, i))) { overflow("*", stringify!($t), at) }
            self.wrap_mul(o, at)
        }
        fn div(self, _: Self, _: &str) -> Self { unreachable!("the checker refuses it") }
        fn rem(self, _: Self, _: &str) -> Self { unreachable!("the checker refuses it") }
        #[inline(always)] fn neg(self, at: &str) -> Self { Num::sub(Self::zero(), self, at) }
        #[inline(always)] fn zero() -> Self { Lanes(<$t as Fills<N>>::NONE) }
        #[inline(always)] fn one() -> Self { lanes_all(1) }
    }
    impl<const N: usize> Abs for Lanes<$t, N> where $t: Fills<N> {
        #[inline(always)] fn abs(self, at: &str) -> Self {
            lanes_max(self, Num::neg(lanes_min(self, Self::zero()), at))
        }
    }
    impl<const N: usize> WholeLanes for Lanes<$t, N> where $t: Fills<N> {
        #[inline(always)] fn wrap_add(self, o: Self, _: &str) -> Self { by_register(&self, &o, <$t>::plus) }
        #[inline(always)] fn wrap_sub(self, o: Self, _: &str) -> Self { by_register(&self, &o, <$t>::minus) }
        #[inline(always)] fn wrap_mul(self, o: Self, _: &str) -> Self { by_register(&self, &o, <$t>::times) }
        #[inline(always)] fn shl(self, o: Self, at: &str) -> Self {
            // A bit shifted out is an overflow.
            let r = by_register(&self, &o, <$t>::up);
            let back = by_register(&r, &o, <$t>::down);
            if too_far(&o, <$t>::BITS as $t) || any(&r, |i| registers::xor(register(&back, i), register(&self, i))) { overflow("<<", stringify!($t), at) }
            r
        }
        #[inline(always)] fn wrap_shl(self, o: Self, at: &str) -> Self {
            if too_far(&o, <$t>::BITS as $t) { overflow("<<%", stringify!($t), at) }
            by_register(&self, &o, <$t>::up)
        }
        #[inline(always)] fn shr(self, o: Self, at: &str) -> Self {
            if too_far(&o, <$t>::BITS as $t) { overflow(">>", stringify!($t), at) }
            by_register(&self, &o, <$t>::down)
        }
    }
    impl<const N: usize> BitAnd for Lanes<$t, N> where $t: Fills<N> {
        type Output = Self;
        #[inline(always)] fn bitand(self, o: Self) -> Self { by_register(&self, &o, registers::and) }
    }
    impl<const N: usize> BitOr for Lanes<$t, N> where $t: Fills<N> {
        type Output = Self;
        #[inline(always)] fn bitor(self, o: Self) -> Self { by_register(&self, &o, registers::or) }
    }
    impl<const N: usize> BitXor for Lanes<$t, N> where $t: Fills<N> {
        type Output = Self;
        #[inline(always)] fn bitxor(self, o: Self) -> Self { by_register(&self, &o, registers::xor) }
    }
    impl<const N: usize> Not for Lanes<$t, N> where $t: Fills<N> {
        type Output = Self;
        #[inline(always)] fn not(self) -> Self { self ^ lanes_all(!<$t>::ZERO) }
    }
} }
/// Is one of them below `low` or above `high`? 0 never is, so the rest of a register doesn't matter.
#[inline(always)]
fn outside<T: Lane + Fills<N>, const N: usize>(x: &Lanes<T, N>, low: T, high: T) -> bool {
    any(x, |i| registers::or(T::less(register(x, i), T::everywhere(low)), T::less(T::everywhere(high), register(x, i))))
}
/// It gets a copy: a reference would keep the lanes in memory, also where all of them fit.
#[cold]
#[inline(never)]
fn first_outside<T: Lane + Fills<N>, const N: usize>(x: Lanes<T, N>, low: T, high: T) -> T { *x.all().iter().find(|x| !(low..=high).contains(x)).unwrap() }
/// By less than 0, or by all bits of the number or more?
#[inline(always)]
fn too_far<T: Lane + Fills<N>, const N: usize>(by: &Lanes<T, N>, bits: T) -> bool { outside(by, T::ZERO, bits.sub(T::ONE, "")) }
macro_rules! signed_lanes { ($($t:ident)*) => { $(
    int_lanes!($t, |a, b, r| <$t>::less(registers::and(registers::xor(a, r), registers::xor(b, r)), registers::ZERO),
        <$t>::less(registers::and(registers::xor(a, b), registers::xor(a, r)), registers::ZERO));
)* } }
macro_rules! unsigned_lanes { ($($t:ident)*) => { $( int_lanes!($t, |a, b, r| <$t>::less(r, a), <$t>::less(a, b)); )* } }

/// Whole numbers in more or fewer bits. Only the lowest ones stay if there are fewer.
#[inline(always)]
fn resized<T: Lane + Fills<N>, U: Fills<N>, const N: usize>(x: &Lanes<T, N>) -> Lanes<U, N> {
    let (from, to) = (size_of::<T>(), size_of::<U>());
    let x = |i| if i < count::<T, N>() { register(x, i) } else { registers::ZERO };
    let longer_2 = |i| registers::longer(from, T::IS_SIGNED, x(i / 2), i % 2 == 1);
    let longer_4 = |i| registers::longer(2 * from, T::IS_SIGNED, longer_2(i / 2), i % 2 == 1);
    let shorter_2 = |i| registers::shorter(from, x(2 * i), x(2 * i + 1));
    let shorter_4 = |i| registers::shorter(from / 2, shorter_2(2 * i), shorter_2(2 * i + 1));

    if to <= from {
        match from / to {
            1 => lanes_of(x),
            2 => lanes_of(shorter_2),
            4 => lanes_of(shorter_4),
            _ => lanes_of(|i| registers::shorter(from / 4, shorter_4(2 * i), shorter_4(2 * i + 1))),
        }
    } else {
        match to / from {
            2 => lanes_of(longer_2),
            4 => lanes_of(longer_4),
            _ => lanes_of(|i| registers::longer(4 * from, T::IS_SIGNED, longer_4(i / 2), i % 2 == 1)),
        }
    }
}
/// `one` does it for one number.
#[inline(always)]
fn to_floats<T: Lane + Fills<N>, U: Lane + Fills<N>, const N: usize>(x: &Lanes<T, N>, one: impl Fn(T) -> U) -> Lanes<U, N> {
    let size = size_of::<U>();

    match (T::IS_FLOAT, size_of::<T>()) {
        (true, 4) if size == 8 => lanes_of(|i| registers::longer_floats(register(x, i / 2), i % 2 == 1)),
        (_, 8) if size == 4 => per_lane(|i| one(x.at(i))),
        (true, _) => lanes_of(|i| register(x, i)),
        (false, from) if from == size => lanes_of(|i| registers::to_floats(size, T::IS_SIGNED, register(x, i))),
        _ => {
            // As whole numbers that are as wide as the floats. Then all of them fit with a sign.
            let x: Lanes<U, N> = resized(x);
            lanes_of(|i| registers::to_floats(size, true, register(&x, i)))
        }
    }
}

/// Every number in another type.
pub trait LanesFrom<T: Plain>: Plain { fn from<const N: usize>(x: Lanes<T, N>, at: &str) -> Lanes<Self, N> where T: Fills<N>, Self: Fills<N>; }
#[inline(always)]
pub fn lanes_from<U: LanesFrom<T> + Fills<N>, T: Fills<N>, const N: usize>(x: Lanes<T, N>, at: &str) -> Lanes<U, N> { U::from(x, at) }
macro_rules! ints_from { ($($u:ident)*, $ts:tt) => { $( ints_from!(@ $u $ts); )* };
    (@ $u:ident ($($t:ident)*)) => { $(
        impl LanesFrom<$t> for $u {
            #[inline(always)] fn from<const N: usize>(x: Lanes<$t, N>, at: &str) -> Lanes<$u, N> where $t: Fills<N>, $u: Fills<N> {
                const LOW: $t = if ($u::MIN as i128) > ($t::MIN as i128) { $u::MIN as $t } else { $t::MIN };
                const HIGH: $t = if ($u::MAX as i128) < ($t::MAX as i128) { $u::MAX as $t } else { $t::MAX };

                if outside(&x, LOW, HIGH) { misfit(first_outside(x, LOW, HIGH), stringify!($u), at) }

                resized(&x)
            }
        }
    )* } }
macro_rules! floats_from { ($($u:ident)*, $ts:tt) => { $( floats_from!(@ $u $ts); )* };
    (@ $u:ident ($($t:ident)*)) => { $(
        impl LanesFrom<$t> for $u {
            #[inline(always)] fn from<const N: usize>(x: Lanes<$t, N>, _: &str) -> Lanes<$u, N> where $t: Fills<N>, $u: Fills<N> { to_floats(&x, |x| x as $u) }
        }
    )* } }

impl<const N: usize> BitAnd for Flags<N> where Of: Count<N> {
    type Output = Self;
    #[inline(always)] fn bitand(self, o: Self) -> Self { Flags(by_register(&self.0, &o.0, registers::and)) }
}
impl<const N: usize> BitOr for Flags<N> where Of: Count<N> {
    type Output = Self;
    #[inline(always)] fn bitor(self, o: Self) -> Self { Flags(by_register(&self.0, &o.0, registers::or)) }
}
impl<const N: usize> BitXor for Flags<N> where Of: Count<N> {
    type Output = Self;
    #[inline(always)] fn bitxor(self, o: Self) -> Self { Flags(by_register(&self.0, &o.0, registers::xor)) }
}
impl<const N: usize> Not for Flags<N> where Of: Count<N> {
    type Output = Self;
    #[inline(always)] fn not(self) -> Self { Flags(lanes_of(|i| registers::xor(register(&self.0, i), registers::ALL))) }
}
#[inline(always)]
pub fn lanes_any<const N: usize>(x: Flags<N>) -> bool where Of: Count<N> {
    let all = joined::<Flag<N>, N>(|i| register(&x.0, i));
    if N == 8 { registers::any_of_eight(all) } else { registers::any_true(all) }
}
#[inline(always)]
pub fn lanes_every<const N: usize>(x: Flags<N>) -> bool where Of: Count<N> { !lanes_any(!x) }
#[inline(always)]
pub fn lanes_count<const N: usize>(x: Flags<N>) -> usize where Of: Count<N> {
    (0..count::<Flag<N>, N>()).map(|i| registers::count(register(&x.0, i))).sum::<usize>() / size_of::<Flag<N>>()
}

/// The places that are true: one bit for each lane, `1 << shift` bits apart.
pub struct Places { bits: u64, shift: u32 }
impl Iterator for Places {
    type Item = usize;
    #[inline(always)]
    fn next(&mut self) -> Option<usize> {
        if self.bits == 0 { return None }
        let place = self.bits.trailing_zeros() >> self.shift;
        self.bits &= self.bits - 1;
        Some(place as usize)
    }
}
#[inline(always)]
pub fn lanes_each_place<const N: usize>(x: Flags<N>) -> Places where Of: Count<N>, i8: Fills<N> {
    let x: Lanes<i8, N> = per_lane(|i| x.0.at(i).flag() as i8);
    if N <= 16 { if let Some(bits) = registers::places(register(&x, 0)) { return bits } }
    Places { bits: (0..N).fold(0, |bits, i| bits | ((x.at(i) != 0) as u64) << i), shift: 0 }
}
#[inline(always)]
pub fn lanes_places<const N: usize>(x: Flags<N>) -> Vector<usize> where Of: Count<N>, i8: Fills<N> { lanes_each_place(x).collect() }
