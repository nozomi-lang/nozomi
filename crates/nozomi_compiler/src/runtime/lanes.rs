
// ---- SIMD types

use std::simd::cmp::{SimdOrd, SimdPartialEq, SimdPartialOrd};
use std::simd::num::{SimdFloat, SimdInt, SimdUint};
use std::simd::{Mask, MaskElement, Select, Simd, SimdElement, StdFloat};

/// `f32x8` is `Lanes<f32, 8>`.
#[derive(Clone, Copy)]
pub struct Lanes<T: SimdElement, const N: usize>(Simd<T, N>);
/// `boolx8` is `Flags<8>`.
#[derive(Clone, Copy)]
pub struct Flags<const N: usize>(Mask<i8, N>);

#[inline(always)]
pub fn lanes_all<T: SimdElement, const N: usize>(x: T) -> Lanes<T, N> { Lanes(Simd::splat(x)) }
#[inline(always)]
pub fn lanes_load<T: SimdElement, const N: usize>(items: List<'_, T>, at: usize, place: &str) -> Lanes<T, N> {
    match items.len().checked_sub(N) {
        // SAFETY: there are N items from here on.
        Some(last) if at <= last => Lanes(unsafe { items.as_ptr().add(at).cast::<Simd<T, N>>().read_unaligned() }),
        _ => out_of_bounds_part(at, N, items.len(), place),
    }
}
stops! {
    fn out_of_bounds_part(at: usize, count: usize, len: usize, place: &str) {
        trap(&format!("the {count} items from index {at} on are out of bounds for length {len}"), place)
    }
}

#[inline(always)]
pub fn lanes_store<T: SimdElement, const N: usize>(x: Lanes<T, N>, items: &mut [T], at: usize, place: &str) {
    let len = items.len();

    match items.get_mut(at..).and_then(|rest| rest.first_chunk_mut::<N>()) {
        Some(part) => *part = x.0.to_array(),
        None => out_of_bounds_part(at, N, len, place),
    }
}
#[inline(always)]
pub fn lanes_at<T: SimdElement, const N: usize>(x: Lanes<T, N>, i: usize, place: &str) -> T { x.0[index(i, N, place)] }
impl<T: SimdElement + Show, const N: usize> Show for Lanes<T, N> {
    fn debug(&self, out: &mut String) { out.push('['); list(self.0.as_array().iter(), out); out.push(']') }
}
impl<const N: usize> Show for Flags<N> {
    fn debug(&self, out: &mut String) { out.push('['); list(self.0.to_array().iter(), out); out.push(']') }
}

/// Is one of them true?
#[inline(always)]
fn any<T: MaskElement, const N: usize>(mask: Mask<T, N>) -> bool {
    // LLVM would make a bit mask first, which takes ARM many instructions.
    #[cfg(target_arch = "aarch64")]
    if size_of::<Simd<T, N>>() >= 16 {
        let lanes = mask.to_simd();
        // SAFETY: every ARM processor of 64 bits has NEON, and numbers can be
        // read as their bytes.
        return unsafe {
            let bytes = std::slice::from_raw_parts((&raw const lanes).cast::<Simd<u8, 16>>(), size_of_val(&lanes) / 16);
            std::arch::aarch64::vmaxvq_u8(bytes.iter().fold(Simd::splat(0), |any, part| any | *part).into()) != 0
        };
    }

    mask.any()
}

/// What a type of lanes can do. The standard library of Rust has it apart for
/// each type.
pub trait Lane: SimdElement + Num {
    fn equal<const N: usize>(a: Simd<Self, N>, b: Simd<Self, N>) -> Mask<i8, N>;
    fn less<const N: usize>(a: Simd<Self, N>, b: Simd<Self, N>) -> Mask<i8, N>;
    fn min<const N: usize>(a: Simd<Self, N>, b: Simd<Self, N>) -> Simd<Self, N>;
    fn max<const N: usize>(a: Simd<Self, N>, b: Simd<Self, N>) -> Simd<Self, N>;
    fn largest<const N: usize>(a: Simd<Self, N>) -> Self;
    fn smallest<const N: usize>(a: Simd<Self, N>) -> Self;
    fn choose<const N: usize>(which: Mask<i8, N>, a: Simd<Self, N>, b: Simd<Self, N>) -> Simd<Self, N>;
}
/// One half with the other until a lane is left. For floats, `reduce_min` takes one lane after
/// the other.
macro_rules! in_halves { ($a:ident $min:ident) => { {
    let a = if N > 32 { $a.$min($a.rotate_elements_left::<32>()) } else { $a };
    let a = if N > 16 { a.$min(a.rotate_elements_left::<16>()) } else { a };
    let a = if N > 8 { a.$min(a.rotate_elements_left::<8>()) } else { a };
    let a = if N > 4 { a.$min(a.rotate_elements_left::<4>()) } else { a };
    let a = if N > 2 { a.$min(a.rotate_elements_left::<2>()) } else { a };
    a.$min(a.rotate_elements_left::<1>())[0]
} } }
macro_rules! lane { ($t:ident $min:ident $max:ident) => {
    impl Lane for $t {
        #[inline(always)] fn equal<const N: usize>(a: Simd<$t, N>, b: Simd<$t, N>) -> Mask<i8, N> { a.simd_eq(b).cast() }
        #[inline(always)] fn less<const N: usize>(a: Simd<$t, N>, b: Simd<$t, N>) -> Mask<i8, N> { a.simd_lt(b).cast() }
        #[inline(always)] fn min<const N: usize>(a: Simd<$t, N>, b: Simd<$t, N>) -> Simd<$t, N> { a.$min(b) }
        #[inline(always)] fn max<const N: usize>(a: Simd<$t, N>, b: Simd<$t, N>) -> Simd<$t, N> { a.$max(b) }
        #[inline(always)] fn largest<const N: usize>(a: Simd<$t, N>) -> $t { in_halves!(a $max) }
        #[inline(always)] fn smallest<const N: usize>(a: Simd<$t, N>) -> $t { in_halves!(a $min) }
        #[inline(always)] fn choose<const N: usize>(which: Mask<i8, N>, a: Simd<$t, N>, b: Simd<$t, N>) -> Simd<$t, N> {
            which.cast::<<$t as SimdElement>::Mask>().select(a, b)
        }
    }
} }
#[inline(always)]
pub fn lanes_equal<T: Lane, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Flags<N> { Flags(T::equal(a.0, b.0)) }
#[inline(always)]
pub fn lanes_less<T: Lane, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Flags<N> { Flags(T::less(a.0, b.0)) }
#[inline(always)]
pub fn lanes_greater<T: Lane, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Flags<N> { Flags(T::less(b.0, a.0)) }
#[inline(always)]
pub fn lanes_min<T: Lane, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Lanes<T, N> { Lanes(T::min(a.0, b.0)) }
#[inline(always)]
pub fn lanes_max<T: Lane, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Lanes<T, N> { Lanes(T::max(a.0, b.0)) }
#[inline(always)]
pub fn lanes_largest<T: Lane, const N: usize>(a: Lanes<T, N>) -> T { T::largest(a.0) }
#[inline(always)]
pub fn lanes_smallest<T: Lane, const N: usize>(a: Lanes<T, N>) -> T { T::smallest(a.0) }
#[inline(always)]
pub fn lanes_choose<T: Lane, const N: usize>(which: Flags<N>, a: Lanes<T, N>, b: Lanes<T, N>) -> Lanes<T, N> {
    Lanes(T::choose(which.0, a.0, b.0))
}
/// First to last, as a sum of the same numbers in a Vector.
#[inline(always)]
pub fn lanes_sum<T: Lane, const N: usize>(a: Lanes<T, N>, at: &str) -> T {
    let [first, rest @ ..] = a.0.as_array().as_slice() else { unreachable!() };
    rest.iter().fold(*first, |sum, x| sum.add(*x, at))
}

macro_rules! float_lanes { ($($t:ident)*) => { $(
    lane!($t simd_min simd_max);
    impl<const N: usize> Num for Lanes<$t, N> {
        #[inline(always)] fn add(self, o: Self, _: &str) -> Self { Lanes(self.0 + o.0) }
        #[inline(always)] fn sub(self, o: Self, _: &str) -> Self { Lanes(self.0 - o.0) }
        #[inline(always)] fn mul(self, o: Self, _: &str) -> Self { Lanes(self.0 * o.0) }
        #[inline(always)] fn div(self, o: Self, _: &str) -> Self { Lanes(self.0 / o.0) }
        #[inline(always)] fn rem(self, o: Self, _: &str) -> Self { Lanes(self.0 % o.0) }
        #[inline(always)] fn neg(self, _: &str) -> Self { Lanes(-self.0) }
        #[inline(always)] fn zero() -> Self { Lanes(Simd::splat(0.0)) }
    }
    impl<const N: usize> Abs for Lanes<$t, N> {
        #[inline(always)] fn abs(self, _: &str) -> Self { Lanes(self.0.abs()) }
    }
    impl<const N: usize> FloatLanes for Lanes<$t, N> {
        #[inline(always)] fn sqrt(self) -> Self { Lanes(self.0.sqrt()) }
        #[inline(always)] fn mul_add(self, a: Self, b: Self) -> Self { Lanes(self.0.mul_add(a.0, b.0)) }
    }
)* } }
pub trait Abs { fn abs(self, at: &str) -> Self; }
/// What only floats have.
pub trait FloatLanes { fn sqrt(self) -> Self; fn mul_add(self, a: Self, b: Self) -> Self; }
#[inline(always)]
pub fn lanes_abs<T: Abs>(x: T, at: &str) -> T { x.abs(at) }
#[inline(always)]
pub fn lanes_sqrt<T: FloatLanes>(x: T) -> T { x.sqrt() }
#[inline(always)]
pub fn lanes_mul_add<T: FloatLanes>(x: T, a: T, b: T) -> T { x.mul_add(a, b) }

/// The operators that only whole numbers have.
pub trait WholeLanes: Sized {
    fn wrap_add(self, o: Self, at: &str) -> Self;
    fn wrap_sub(self, o: Self, at: &str) -> Self;
    fn wrap_mul(self, o: Self, at: &str) -> Self;
    fn shl(self, o: Self, at: &str) -> Self;
    fn shr(self, o: Self, at: &str) -> Self;
}
/// A type that has room for every product.
macro_rules! wider {
    (i8) => { i16 }; (i16) => { i32 }; (i32) => { i64 }; (i64) => { i64 };
    (u8) => { u16 }; (u16) => { u32 }; (u32) => { u64 }; (u64) => { u64 };
}
/// `$add` and `$sub` tell in which lanes the result `r` of `a` and `b` is
/// wrong.
macro_rules! int_lanes { ($t:ident, |$a:ident, $b:ident, $r:ident| $add:expr, $sub:expr) => {
    lane!($t simd_min simd_max);
    impl<const N: usize> Num for Lanes<$t, N> {
        #[inline(always)] fn add(self, o: Self, at: &str) -> Self {
            let ($a, $b, $r) = (self.0, o.0, self.0 + o.0);
            if any($add) { overflow("+", stringify!($t), at) }
            Lanes($r)
        }
        #[inline(always)] fn sub(self, o: Self, at: &str) -> Self {
            let ($a, $b, $r) = (self.0, o.0, self.0 - o.0);
            if any($sub) { overflow("-", stringify!($t), at) }
            Lanes($r)
        }
        #[inline(always)] fn mul(self, o: Self, at: &str) -> Self {
            let product = self.0 * o.0;

            if size_of::<$t>() < 8 {
                let whole = self.0.cast::<wider!($t)>() * o.0.cast::<wider!($t)>();
                if any(whole.simd_ne(product.cast())) { overflow("*", stringify!($t), at) }
            } else {
                for (a, b) in self.0.as_array().iter().zip(o.0.as_array()) { Num::mul(*a, *b, at); }
            }

            Lanes(product)
        }
        fn div(self, _: Self, _: &str) -> Self { unreachable!("the checker refuses it") }
        fn rem(self, _: Self, _: &str) -> Self { unreachable!("the checker refuses it") }
        #[inline(always)] fn neg(self, at: &str) -> Self { Num::sub(Self::zero(), self, at) }
        #[inline(always)] fn zero() -> Self { Lanes(Simd::splat(0)) }
    }
    impl<const N: usize> Abs for Lanes<$t, N> {
        #[inline(always)] fn abs(self, at: &str) -> Self {
            lanes_choose(lanes_less(self, Self::zero()), Num::neg(lanes_min(self, Self::zero()), at), self)
        }
    }
    impl<const N: usize> WholeLanes for Lanes<$t, N> {
        #[inline(always)] fn wrap_add(self, o: Self, _: &str) -> Self { Lanes(self.0 + o.0) }
        #[inline(always)] fn wrap_sub(self, o: Self, _: &str) -> Self { Lanes(self.0 - o.0) }
        #[inline(always)] fn wrap_mul(self, o: Self, _: &str) -> Self { Lanes(self.0 * o.0) }
        #[inline(always)] fn shl(self, o: Self, at: &str) -> Self {
            // A bit shifted out is an overflow.
            let r = self.0 << o.0;
            if too_far(o, <$t>::BITS as $t) || any((r >> o.0).simd_ne(self.0)) { overflow("<<", stringify!($t), at) }
            Lanes(r)
        }
        #[inline(always)] fn shr(self, o: Self, at: &str) -> Self {
            if too_far(o, <$t>::BITS as $t) { overflow(">>", stringify!($t), at) }
            Lanes(self.0 >> o.0)
        }
    }
    whole_ops!($t);
} }
#[inline(always)]
fn too_far<T: Lane, const N: usize>(shift: Lanes<T, N>, bits: T) -> bool {
    any(T::less(shift.0, Simd::splat(T::zero())) | !T::less(shift.0, Simd::splat(bits)))
}
macro_rules! whole_ops { ($t:ident) => {
    impl<const N: usize> std::ops::BitAnd for Lanes<$t, N> {
        type Output = Self;
        #[inline(always)] fn bitand(self, o: Self) -> Self { Lanes(self.0 & o.0) }
    }
    impl<const N: usize> std::ops::BitOr for Lanes<$t, N> {
        type Output = Self;
        #[inline(always)] fn bitor(self, o: Self) -> Self { Lanes(self.0 | o.0) }
    }
    impl<const N: usize> std::ops::BitXor for Lanes<$t, N> {
        type Output = Self;
        #[inline(always)] fn bitxor(self, o: Self) -> Self { Lanes(self.0 ^ o.0) }
    }
    impl<const N: usize> std::ops::Not for Lanes<$t, N> {
        type Output = Self;
        #[inline(always)] fn not(self) -> Self { Lanes(!self.0) }
    }
} }
macro_rules! signed_lanes { ($($t:ident)*) => { $(
    int_lanes!($t, |a, b, r| ((a ^ r) & (b ^ r)).is_negative(), ((a ^ b) & (a ^ r)).is_negative());
)* } }
macro_rules! unsigned_lanes { ($($t:ident)*) => { $( int_lanes!($t, |a, b, r| r.simd_lt(a), a.simd_lt(b)); )* } }

/// Every number in another type.
pub trait LanesFrom<T: SimdElement> : SimdElement {
    fn from<const N: usize>(x: Simd<T, N>, at: &str) -> Simd<Self, N>;
}
#[inline(always)]
pub fn lanes_from<U: LanesFrom<T>, T: SimdElement, const N: usize>(x: Lanes<T, N>, at: &str) -> Lanes<U, N> { Lanes(U::from(x.0, at)) }
macro_rules! ints_from { ($($u:ident)*, $ts:tt) => { $( ints_from!(@ $u $ts); )* };
    (@ $u:ident ($($t:ident)*)) => { $(
        impl LanesFrom<$t> for $u {
            #[inline(always)] fn from<const N: usize>(x: Simd<$t, N>, at: &str) -> Simd<$u, N> {
                let r = x.cast::<$u>();
                let sign = x.simd_lt(Simd::splat(0)).cast::<i8>() ^ r.simd_lt(Simd::splat(0)).cast::<i8>();
                let wrong = r.cast::<$t>().simd_ne(x).cast::<i8>() | sign;
                if any(wrong) { misfit(x[wrong.first_set().unwrap()], stringify!($u), at) }
                r
            }
        }
    )* } }
macro_rules! floats_from { ($($u:ident)*, $ts:tt) => { $( floats_from!(@ $u $ts); )* };
    (@ $u:ident ($($t:ident)*)) => { $(
        impl LanesFrom<$t> for $u {
            #[inline(always)] fn from<const N: usize>(x: Simd<$t, N>, _: &str) -> Simd<$u, N> { x.cast() }
        }
    )* } }

impl<const N: usize> std::ops::BitAnd for Flags<N> {
    type Output = Self;
    #[inline(always)] fn bitand(self, o: Self) -> Self { Flags(self.0 & o.0) }
}
impl<const N: usize> std::ops::BitOr for Flags<N> {
    type Output = Self;
    #[inline(always)] fn bitor(self, o: Self) -> Self { Flags(self.0 | o.0) }
}
impl<const N: usize> std::ops::Not for Flags<N> {
    type Output = Self;
    #[inline(always)] fn not(self) -> Self { Flags(!self.0) }
}
impl<const N: usize> std::ops::BitXor for Flags<N> {
    type Output = Self;
    #[inline(always)] fn bitxor(self, o: Self) -> Self { Flags(self.0 ^ o.0) }
}
#[inline(always)]
pub fn lanes_any<const N: usize>(x: Flags<N>) -> bool { any(x.0) }
#[inline(always)]
pub fn lanes_every<const N: usize>(x: Flags<N>) -> bool { !any(!x.0) }
/// A true lane is -1.
#[inline(always)]
pub fn lanes_count<const N: usize>(x: Flags<N>) -> usize { x.0.to_simd().reduce_sum().unsigned_abs() as usize }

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
pub fn lanes_each_place<const N: usize>(x: Flags<N>) -> Places {
    // ARM has no instruction that takes one bit of each byte, but it can halve
    // sixteen bytes to four bits each.
    #[cfg(target_arch = "aarch64")]
    if N == 16 {
        use std::arch::aarch64::*;

        // SAFETY: every ARM processor of 64 bits has NEON, and both types are
        // 16 bytes.
        let bits = unsafe {
            let bytes: uint16x8_t = std::mem::transmute_copy(&x.0.to_simd());
            vget_lane_u64::<0>(vreinterpret_u64_u8(vshrn_n_u16::<4>(bytes)))
        };

        return Places { bits: bits & 0x1111_1111_1111_1111, shift: 2 };
    }

    Places { bits: x.0.to_bitmask(), shift: 0 }
}
#[inline(always)]
pub fn lanes_places<const N: usize>(x: Flags<N>) -> Vector<usize> { lanes_each_place(x).collect() }
