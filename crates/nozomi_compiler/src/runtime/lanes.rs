// ---- SIMD types

use registers::Register;
use std::ops::{BitAnd, BitOr, BitXor, Not};

// Any `rustc` compiles this, and a processor needs nothing that not every one of its kind has.
// The lanes are an array. Most operations are a loop over it, of which rustc makes instructions
// for several lanes at once. Where it doesn't, they take a register at a time: `registers.rs`.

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
pub trait Count<const N: usize> { type Flag: Fills<N> + Bits; }
pub trait Bits: BitAnd<Output = Self> + BitOr<Output = Self> + BitXor<Output = Self> + Not<Output = Self> + Sized {}
impl<T: BitAnd<Output = T> + BitOr<Output = T> + BitXor<Output = T> + Not<Output = T>> Bits for T {}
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
    /// All bits or none, in another width.
    fn flag(self) -> i64;
    fn from_flag(flag: i64) -> Self;
    fn less_of(self, o: Self) -> Self;
    fn more_of(self, o: Self) -> Self;
}
// SAFETY: these are the numbers.
macro_rules! plain { ($($t:ident: $x:ident => $flag:expr, $from:expr;)*) => { $( unsafe impl Plain for $t {
    const ZERO: Self = 0 as $t;
    const ONE: Self = 1 as $t;
    #[inline(always)] fn flag(self) -> i64 { let $x = self; $flag }
    #[inline(always)] fn from_flag($x: i64) -> Self { $from }
    #[inline(always)] fn less_of(self, o: Self) -> Self { $t::min(self, o) }
    #[inline(always)] fn more_of(self, o: Self) -> Self { $t::max(self, o) }
} )* } }
plain! {
    i8: x => x as i64, x as i8;
    i16: x => x as i64, x as i16;
    i32: x => x as i64, x as i32;
    i64: x => x, x;
    u8: x => x as i8 as i64, x as u8;
    u16: x => x as i16 as i64, x as u16;
    u32: x => x as i32 as i64, x as u32;
    u64: x => x as i64, x as u64;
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
/// The lanes that `f` makes: register `i` for each `i`.
#[inline(always)]
fn lanes_of<T: Fills<N>, const N: usize>(f: impl Fn(usize) -> Register) -> Lanes<T, N> {
    let mut all = Lanes::<T, N>(T::NONE);
    let to = all.0.as_mut();

    for i in 0..count::<T, N>() {
        assert!((i + 1) * 16 <= size_of_val(to));
        // SAFETY: the register is inside the lanes, and any bits are a number.
        unsafe { to.as_mut_ptr().cast::<Register>().add(i).write_unaligned(f(i)) }
    }

    all
}
#[inline(always)]
fn by_register<T: Fills<N>, const N: usize>(a: &Lanes<T, N>, b: &Lanes<T, N>, f: impl Fn(Register, Register) -> Register) -> Lanes<T, N> {
    lanes_of(|i| f(register(a, i), register(b, i)))
}
/// Does one of the registers that `f` makes for lanes like these have a bit set?
#[inline(always)]
fn any<T: Fills<N>, const N: usize>(_: &Lanes<T, N>, f: impl Fn(usize) -> Register) -> bool {
    registers::any((1..count::<T, N>()).fold(f(0), |any, i| registers::or(any, f(i))))
}
/// The answers in `f`, which are as wide as the lanes, in the width of a flag.
#[inline(always)]
fn ask<T: Fills<N>, const N: usize>(a: &Lanes<T, N>, b: &Lanes<T, N>, f: impl Fn(Register, Register) -> Register) -> Flags<N> where Of: Count<N> {
    let wide = by_register(a, b, f);
    let two = |i| registers::narrow(register(&wide, i), register(&wide, i + 1));

    Flags(match count::<T, N>() / count::<Flag<N>, N>() {
        2 => lanes_of(|i| two(2 * i)),
        4 => lanes_of(|i| registers::narrow(two(4 * i), two(4 * i + 2))),
        _ => per_lane(|i| Flag::<N>::from_flag(wide.at(i).flag())),
    })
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
}
trait WholeLane: Lane + Whole {
    /// Has a bit set if one of the products has no room.
    #[inline(always)]
    fn is_too_large(a: Register, b: Register) -> Register { one_by_one(a, b, |a: Self, b| Self::from_flag(-(a.has_no_room(b) as i64))) }
}
/// Would the product be too large?
trait Whole: Copy { fn has_no_room(self, o: Self) -> bool; }
macro_rules! whole { ($($t:ident)*) => { $( impl Whole for $t {
    #[inline(always)] fn has_no_room(self, o: Self) -> bool { self.overflowing_mul(o).1 }
} )* } }
whole!(i8 i16 i32 i64 u8 u16 u32 u64);
/// An operation on each number of a register, one by one.
#[inline(always)]
fn one_by_one<T: Plain>(a: Register, b: Register, f: impl Fn(T, T) -> T) -> Register {
    let mut all = registers::ZERO;
    let (from, with, to) = ((&raw const a).cast::<T>(), (&raw const b).cast::<T>(), (&raw mut all).cast::<T>());
    // SAFETY: so many numbers are in a register.
    for i in 0..16 / size_of::<T>() { unsafe { to.add(i).write(f(from.add(i).read(), with.add(i).read())) } }
    all
}

/// The same number in all lanes. LLVM makes a call of `memset_pattern16` from `[x; N]`.
#[inline(always)]
pub fn lanes_all<T: Fills<N>, const N: usize>(x: T) -> Lanes<T, N> {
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
    let two = |i| registers::widen(register(&which.0, i / 2), i % 2 == 1);
    // The answers, as wide as the lanes.
    let which: Lanes<T, N> = match count::<T, N>() / count::<Flag<N>, N>() {
        2 => lanes_of(two),
        4 => lanes_of(|i| registers::widen(two(i / 2), i % 2 == 1)),
        _ => per_lane(|i| T::from_flag(which.0.at(i).flag())),
    };
    lanes_of(|i| registers::choose(register(&which, i), register(&a, i), register(&b, i)))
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
    float_registers!($t);
    impl<const N: usize> Num for Lanes<$t, N> where $t: Fills<N> {
        #[inline(always)] fn add(self, o: Self, _: &str) -> Self { per_lane(|i| self.at(i) + o.at(i)) }
        #[inline(always)] fn sub(self, o: Self, _: &str) -> Self { per_lane(|i| self.at(i) - o.at(i)) }
        #[inline(always)] fn mul(self, o: Self, _: &str) -> Self { per_lane(|i| self.at(i) * o.at(i)) }
        #[inline(always)] fn div(self, o: Self, _: &str) -> Self { per_lane(|i| self.at(i) / o.at(i)) }
        #[inline(always)] fn rem(self, o: Self, _: &str) -> Self { per_lane(|i| self.at(i) % o.at(i)) }
        #[inline(always)] fn neg(self, _: &str) -> Self { per_lane(|i| -self.at(i)) }
        #[inline(always)] fn zero() -> Self { Lanes(<$t as Fills<N>>::NONE) }
    }
    impl<const N: usize> Abs for Lanes<$t, N> where $t: Fills<N> {
        #[inline(always)] fn abs(self, _: &str) -> Self { per_lane(|i| self.at(i).abs()) }
    }
    impl<const N: usize> FloatLanes for Lanes<$t, N> where $t: Fills<N> {
        #[inline(always)] fn sqrt(self) -> Self { per_lane(|i| self.at(i).sqrt()) }
        #[inline(always)] fn mul_add(self, a: Self, b: Self) -> Self { per_lane(|i| self.at(i).mul_add(a.at(i), b.at(i))) }
    }
)* } }

/// The operators that only whole numbers have.
pub trait WholeLanes: Sized {
    fn wrap_add(self, o: Self, at: &str) -> Self;
    fn wrap_sub(self, o: Self, at: &str) -> Self;
    fn wrap_mul(self, o: Self, at: &str) -> Self;
    fn shl(self, o: Self, at: &str) -> Self;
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
    }
    impl<const N: usize> Abs for Lanes<$t, N> where $t: Fills<N> {
        #[inline(always)] fn abs(self, at: &str) -> Self {
            lanes_max(self, Num::neg(lanes_min(self, Self::zero()), at))
        }
    }
    impl<const N: usize> WholeLanes for Lanes<$t, N> where $t: Fills<N> {
        #[inline(always)] fn wrap_add(self, o: Self, _: &str) -> Self { per_lane(|i| self.at(i).wrapping_add(o.at(i))) }
        #[inline(always)] fn wrap_sub(self, o: Self, _: &str) -> Self { per_lane(|i| self.at(i).wrapping_sub(o.at(i))) }
        #[inline(always)] fn wrap_mul(self, o: Self, _: &str) -> Self { per_lane(|i| self.at(i).wrapping_mul(o.at(i))) }
        #[inline(always)] fn shl(self, o: Self, at: &str) -> Self {
            // A bit shifted out is an overflow.
            let r: Self = per_lane(|i| self.at(i).wrapping_shl(o.at(i) as u32));
            let back: Self = per_lane(|i| r.at(i).wrapping_shr(o.at(i) as u32));
            if too_far(&o, <$t>::BITS as $t) || any(&r, |i| registers::xor(register(&back, i), register(&self, i))) { overflow("<<", stringify!($t), at) }
            r
        }
        #[inline(always)] fn shr(self, o: Self, at: &str) -> Self {
            if too_far(&o, <$t>::BITS as $t) { overflow(">>", stringify!($t), at) }
            per_lane(|i| self.at(i).wrapping_shr(o.at(i) as u32))
        }
    }
    impl<const N: usize> BitAnd for Lanes<$t, N> where $t: Fills<N> {
        type Output = Self;
        #[inline(always)] fn bitand(self, o: Self) -> Self { per_lane(|i| self.at(i) & o.at(i)) }
    }
    impl<const N: usize> BitOr for Lanes<$t, N> where $t: Fills<N> {
        type Output = Self;
        #[inline(always)] fn bitor(self, o: Self) -> Self { per_lane(|i| self.at(i) | o.at(i)) }
    }
    impl<const N: usize> BitXor for Lanes<$t, N> where $t: Fills<N> {
        type Output = Self;
        #[inline(always)] fn bitxor(self, o: Self) -> Self { per_lane(|i| self.at(i) ^ o.at(i)) }
    }
    impl<const N: usize> Not for Lanes<$t, N> where $t: Fills<N> {
        type Output = Self;
        #[inline(always)] fn not(self) -> Self { per_lane(|i| !self.at(i)) }
    }
} }
/// Is one of them below `low` or above `high`?
#[inline(always)]
fn outside<T: Lane + Fills<N>, const N: usize>(x: &Lanes<T, N>, low: T, high: T) -> bool {
    let (low, high) = (lanes_all::<T, N>(low), lanes_all::<T, N>(high));
    any(x, |i| registers::or(T::less(register(x, i), register(&low, i)), T::less(register(&high, i), register(x, i))))
}
/// By less than 0, or by all bits of the number or more?
#[inline(always)]
fn too_far<T: Lane + Fills<N>, const N: usize>(by: &Lanes<T, N>, bits: T) -> bool { outside(by, T::ZERO, bits.sub(T::ONE, "")) }
macro_rules! signed_lanes { ($($t:ident)*) => { $(
    int_lanes!($t, |a, b, r| <$t>::less(registers::and(registers::xor(a, r), registers::xor(b, r)), registers::ZERO),
        <$t>::less(registers::and(registers::xor(a, b), registers::xor(a, r)), registers::ZERO));
)* } }
macro_rules! unsigned_lanes { ($($t:ident)*) => { $( int_lanes!($t, |a, b, r| <$t>::less(r, a), <$t>::less(a, b)); )* } }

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

                if outside(&x, LOW, HIGH) {
                    misfit(*x.all().iter().find(|x| !(LOW..=HIGH).contains(x)).unwrap(), stringify!($u), at)
                }

                per_lane(|i| x.at(i) as $u)
            }
        }
    )* } }
macro_rules! floats_from { ($($u:ident)*, $ts:tt) => { $( floats_from!(@ $u $ts); )* };
    (@ $u:ident ($($t:ident)*)) => { $(
        impl LanesFrom<$t> for $u {
            #[inline(always)] fn from<const N: usize>(x: Lanes<$t, N>, _: &str) -> Lanes<$u, N> where $t: Fills<N>, $u: Fills<N> { per_lane(|i| x.at(i) as $u) }
        }
    )* } }

impl<const N: usize> BitAnd for Flags<N> where Of: Count<N> {
    type Output = Self;
    #[inline(always)] fn bitand(self, o: Self) -> Self { Flags(per_lane(|i| self.0.at(i) & o.0.at(i))) }
}
impl<const N: usize> BitOr for Flags<N> where Of: Count<N> {
    type Output = Self;
    #[inline(always)] fn bitor(self, o: Self) -> Self { Flags(per_lane(|i| self.0.at(i) | o.0.at(i))) }
}
impl<const N: usize> BitXor for Flags<N> where Of: Count<N> {
    type Output = Self;
    #[inline(always)] fn bitxor(self, o: Self) -> Self { Flags(per_lane(|i| self.0.at(i) ^ o.0.at(i))) }
}
impl<const N: usize> Not for Flags<N> where Of: Count<N> {
    type Output = Self;
    #[inline(always)] fn not(self) -> Self { Flags(per_lane(|i| !self.0.at(i))) }
}
#[inline(always)]
pub fn lanes_any<const N: usize>(x: Flags<N>) -> bool where Of: Count<N> { any(&x.0, |i| register(&x.0, i)) }
#[inline(always)]
pub fn lanes_every<const N: usize>(x: Flags<N>) -> bool where Of: Count<N> { !lanes_any(!x) }
#[inline(always)]
pub fn lanes_count<const N: usize>(x: Flags<N>) -> usize where Of: Count<N> {
    // In the width that they have: a sum of others takes them apart.
    if N <= 8 { return -x.0.all().iter().fold(0, |sum: i16, x| sum.wrapping_add(x.flag() as i16)) as usize }
    -x.0.all().iter().fold(0, |sum: i8, x| sum.wrapping_add(x.flag() as i8)) as usize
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
