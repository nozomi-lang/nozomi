//! The SIMD types of a built program, against the same operation on one number after the other:
//! each type, each lane, with the numbers where something can go wrong.

#![allow(warnings, clippy::all)]

use nz::*;
use std::fmt::Debug;
use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};

/// The two files of the runtime, with the little that they use of the rest.
#[macro_use]
mod nz {
    pub type Vector<T> = Vec<T>;
    pub type List<'a, T> = &'a [T];

    pub trait Show {
        fn debug(&self, out: &mut String);
    }
    impl<T: std::fmt::Debug> Show for T {
        fn debug(&self, out: &mut String) {
            out.push_str(&format!("{self:?}"));
        }
    }
    fn list<'a, T: Show + 'a>(items: impl Iterator<Item = &'a T>, out: &mut String) {
        items.for_each(|x| x.debug(out));
    }

    pub trait Num: Sized {
        fn add(self, o: Self, at: &str) -> Self;
        fn sub(self, o: Self, at: &str) -> Self;
        fn mul(self, o: Self, at: &str) -> Self;
        fn div(self, o: Self, at: &str) -> Self;
        fn rem(self, o: Self, at: &str) -> Self;
        fn neg(self, at: &str) -> Self;
        fn zero() -> Self;
    }
    macro_rules! whole { ($($t:ident)*) => { $( impl Num for $t {
        fn add(self, o: Self, _: &str) -> Self { self.checked_add(o).unwrap() }
        fn sub(self, o: Self, _: &str) -> Self { self.checked_sub(o).unwrap() }
        fn mul(self, o: Self, _: &str) -> Self { self.checked_mul(o).unwrap() }
        fn div(self, o: Self, _: &str) -> Self { self.checked_div(o).unwrap() }
        fn rem(self, o: Self, _: &str) -> Self { self.checked_rem(o).unwrap() }
        fn neg(self, _: &str) -> Self { unreachable!() }
        fn zero() -> Self { 0 as $t }
    } )* } }
    whole!(i8 i16 i32 i64 u8 u16 u32 u64);
    macro_rules! float { ($($t:ident)*) => { $( impl Num for $t {
        fn add(self, o: Self, _: &str) -> Self { self + o }
        fn sub(self, o: Self, _: &str) -> Self { self - o }
        fn mul(self, o: Self, _: &str) -> Self { self * o }
        fn div(self, o: Self, _: &str) -> Self { self / o }
        fn rem(self, o: Self, _: &str) -> Self { self % o }
        fn neg(self, _: &str) -> Self { unreachable!() }
        fn zero() -> Self { 0 as $t }
    } )* } }
    float!(f32 f64);

    macro_rules! stops { ($($item:tt)*) => { diverging!($($item)*); } }
    macro_rules! diverging { (fn $name:ident($($p:ident: $t:ty),*) $body:block) => { fn $name($($p: $t),*) -> ! $body } }
    fn trap(message: &str, _: &str) -> ! {
        panic!("{message}")
    }
    fn overflow(op: &str, of: &str, _: &str) -> ! {
        panic!("{op} {of}")
    }
    fn misfit<T: std::fmt::Debug>(x: T, to: &str, _: &str) -> ! {
        panic!("{x:?} {to}")
    }
    fn index(i: usize, len: usize, _: &str) -> usize {
        assert!(i < len);
        i
    }

    include!("../src/runtime/lanes.rs");
    include!("../src/runtime/registers.rs");
    signed_lanes!(i8 i16 i32 i64);
    unsigned_lanes!(u8 u16 u32 u64);
    float_lanes!(f32 f64);
    ints_from!(i8 i16 i32 i64 u8 u16 u32 u64, (i8 i16 i32 i64 u8 u16 u32 u64));
    floats_from!(f32 f64, (i8 i16 i32 i64 u8 u16 u32 u64 f32 f64));

    /// Is the part of a register that the lanes don't need still 0?
    pub fn is_rest_zero<T: Fills<N>, const N: usize>(x: Lanes<T, N>) -> bool {
        x.0.as_ref()[N..].iter().all(|x| x.flag() == 0)
    }
}

/// The bits of a number, where one NaN is as good as another.
trait Same: Copy + Debug + PartialOrd + 'static {
    const ALL: &[Self];
    fn is_same(self, o: Self) -> bool;
}
macro_rules! same { ($($t:ident: $all:expr;)*) => { $( impl Same for $t {
    const ALL: &[Self] = &$all;
    #[allow(unused_comparisons)]
    fn is_same(self, o: Self) -> bool {
        // Which zero is less than the other is up to Rust, and Miri takes either.
        let is_bitwise = self.to_ne_bytes() == o.to_ne_bytes() || cfg!(miri) && self == o;
        is_bitwise || self != self && o != o
    }
} )* } }
macro_rules! signed {
    ($t:ident) => {
        [0, 1, -1, 2, -2, 7, -7, $t::MAX, $t::MIN, $t::MAX - 1, $t::MIN + 1, $t::MAX / 2, $t::MIN / 2, 100]
    };
}
macro_rules! unsigned {
    ($t:ident) => {
        [0, 1, 2, 7, 8, 100, $t::MAX, $t::MAX - 1, $t::MAX / 2, $t::MAX / 2 + 1, 15, 16, 31]
    };
}
macro_rules! float {
    ($t:ident) => {
        [
            0.0,
            -0.0,
            1.0,
            -1.0,
            0.1,
            $t::NAN,
            $t::INFINITY,
            $t::NEG_INFINITY,
            $t::MAX,
            $t::MIN,
            $t::MIN_POSITIVE,
            5e-324_f64 as $t,
            1e-45_f64 as $t,
            3.5,
            -2.25,
            1e9,
        ]
    };
}
same! {
    i8: signed!(i8); i16: signed!(i16); i32: signed!(i32); i64: signed!(i64);
    u8: unsigned!(u8); u16: unsigned!(u16); u32: unsigned!(u32); u64: unsigned!(u64);
    f32: float!(f32); f64: float!(f64);
}

fn items<T: Fills<N> + Same, const N: usize>(x: Lanes<T, N>) -> [T; N] {
    let mut out = [T::ALL[0]; N];
    lanes_store(x, &mut out, 0, "");
    assert!(is_rest_zero(x), "more than {out:?}");
    out
}
fn flags<const N: usize>(x: Flags<N>) -> [bool; N]
where
    Of: Count<N>,
    i8: Fills<N>,
{
    let mut out = [false; N];
    lanes_places(x).into_iter().for_each(|i| out[i] = true);
    out
}
#[track_caller]
fn same<T: Same, const N: usize>(what: &str, inputs: &dyn Debug, got: [T; N], expected: [T; N]) {
    let is_right = got.iter().zip(&expected).all(|(a, b)| a.is_same(*b));
    assert!(is_right, "{what} of {inputs:?}: {got:?} instead of {expected:?}");
}
/// The result, or `None` if the operation stops the program.
fn tried<T>(f: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).ok()
}
/// All of the results, if there is one for each lane.
fn whole<T: Copy, const N: usize>(f: impl Fn(usize) -> Option<T>) -> Option<[T; N]> {
    let all: Option<Vec<T>> = (0..N).map(f).collect();
    Some(all?.try_into().ok().unwrap())
}
#[track_caller]
fn same_or_stop<T: Fills<N> + Same, const N: usize>(
    what: &str,
    inputs: &dyn Debug,
    got: impl FnOnce() -> Lanes<T, N>,
    expected: Option<[T; N]>,
) {
    match (tried(|| items(got())), expected) {
        (None, None) => {}
        (Some(got), Some(expected)) => same(what, inputs, got, expected),
        (got, expected) => panic!("{what} of {inputs:?}: {got:?} instead of {expected:?}"),
    }
}

/// Lanes with the numbers of `ALL`, in many orders.
fn inputs<T: Same, const N: usize>() -> Vec<([T; N], [T; N])> {
    let n = T::ALL.len();
    let at = |i: usize| T::ALL[i % n];
    let step = if cfg!(miri) { 5 } else { 1 };
    let mixed = (0..n).step_by(step).map(|k| (std::array::from_fn(at), std::array::from_fn(|i| at(i * (k + 1) + k))));
    // One lane that is different from the others, which nearly never stop the program.
    let places = [0, N / 2, N - 1];
    let one = (0..n * n).step_by(step * 7 / 5).flat_map(|k| {
        places.map(|p| {
            let only = |x: T| std::array::from_fn(|i| if i == p { x } else { T::ALL[1] });
            (only(at(k)), only(at(k / n)))
        })
    });
    mixed.chain(one).collect()
}

fn any_number<T, const N: usize>(least: fn(T, T) -> T, most: fn(T, T) -> T)
where
    T: Lane + Fills<N> + Same,
    Of: Count<N>,
    i8: Fills<N>,
{
    let zero = lanes_all::<T, N>(T::ALL[0]);
    same("all", &0, items(zero), [T::ALL[0]; N]);

    for (a, b) in inputs::<T, N>() {
        let (x, y) = (lanes_load(&a[..], 0, ""), lanes_load(&b[..], 0, ""));
        let i = &(a, b);
        let each = |f: &dyn Fn(T, T) -> T| std::array::from_fn(|i| f(a[i], b[i]));
        let ask = |f: &dyn Fn(T, T) -> bool| -> [bool; N] { std::array::from_fn(|i| f(a[i], b[i])) };
        same("load", i, items(x), a);
        same("all", i, items(lanes_all::<T, N>(a[0])), [a[0]; N]);
        same("min", i, items(lanes_min(x, y)), each(&least));
        same("max", i, items(lanes_max(x, y)), each(&most));

        let (equal, less) = (ask(&|a, b| a == b), ask(&|a, b| a < b));
        assert_eq!(flags(lanes_equal(x, y)), equal, "equal of {i:?}");
        assert_eq!(flags(lanes_less(x, y)), less, "less of {i:?}");
        assert_eq!(flags(lanes_greater(y, x)), less, "greater of {i:?}");
        let (e, l) = (lanes_equal(x, y), lanes_less(x, y));
        assert_eq!(flags(!e), equal.map(|x| !x));
        assert_eq!(flags(e | l), ask(&|a, b| a <= b));
        assert_eq!(flags(e ^ l), ask(&|a, b| a <= b));
        assert_eq!(flags(e & l), [false; N]);

        for (f, all) in [(e, equal), (l, less), (!e, equal.map(|x| !x)), (e | l, ask(&|a, b| a <= b))] {
            assert_eq!(lanes_any(f), all.contains(&true), "any of {all:?}");
            assert_eq!(lanes_every(f), !all.contains(&false), "all of {all:?}");
            assert_eq!(lanes_count(f), all.iter().filter(|x| **x).count(), "count of {all:?}");
            same("choose", i, items(lanes_choose(f, x, y)), std::array::from_fn(|i| if all[i] { a[i] } else { b[i] }));
        }

        let halves = |f: fn(T, T) -> T| {
            let (mut all, mut half) = (a, N / 2);
            while half > 0 {
                all = std::array::from_fn(|i| f(all[i], all[(i + half) % N]));
                half /= 2;
            }
            [all[0]]
        };
        same("smallest", i, [lanes_smallest(x)], halves(least));
        same("largest", i, [lanes_largest(x)], halves(most));
    }

    let mut long = vec![T::ALL[0]; N + 3];
    lanes_store(lanes_all::<T, N>(T::ALL[1]), &mut long, 3, "");
    assert!(long[..3].iter().all(|x| *x == T::ALL[0]) && long[3..].iter().all(|x| *x == T::ALL[1]));
    assert!(tried(|| lanes_load::<T, N>(&long[..], 4, "")).is_none());
    assert!(tried(|| lanes_load::<T, N>(&long[..], usize::MAX, "")).is_none());
    assert!(tried(|| lanes_store(zero, &mut long, 4, "")).is_none());
    assert!(tried(|| lanes_store(zero, &mut long, usize::MAX, "")).is_none());
}

macro_rules! whole_numbers { ($($t:ident: $($n:literal)*;)*) => { $( $( {
    const N: usize = $n;
    any_number::<$t, N>(Ord::min, Ord::max);

    for (a, b) in inputs::<$t, N>() {
        let (x, y) = (lanes_load::<$t, N>(&a[..], 0, ""), lanes_load::<$t, N>(&b[..], 0, ""));
        let i = &(a, b);
        let bits = |i: usize| u32::try_from(b[i]).ok().filter(|by| *by < <$t>::BITS);
        same_or_stop("+", i, || Num::add(x, y, ""), whole(|i| a[i].checked_add(b[i])));
        same_or_stop("-", i, || Num::sub(x, y, ""), whole(|i| a[i].checked_sub(b[i])));
        same_or_stop("*", i, || Num::mul(x, y, ""), whole(|i| a[i].checked_mul(b[i])));
        same_or_stop("neg", i, || Num::neg(x, ""), whole(|i| a[i].checked_neg()));
        same_or_stop("abs", i, || lanes_abs(x, ""), whole(|i| if a[i] >= 0 { Some(a[i]) } else { a[i].checked_neg() }));
        same_or_stop(">>", i, || x.shr(y, ""), whole(|i| Some(a[i] >> bits(i)?)));
        same_or_stop("<<", i, || x.shl(y, ""), whole(|i| Some(a[i] << bits(i)?).filter(|r| *r >> bits(i).unwrap() == a[i])));
        same("+%", i, items(x.wrap_add(y, "")), std::array::from_fn(|i| a[i].wrapping_add(b[i])));
        same("-%", i, items(x.wrap_sub(y, "")), std::array::from_fn(|i| a[i].wrapping_sub(b[i])));
        same("*%", i, items(x.wrap_mul(y, "")), std::array::from_fn(|i| a[i].wrapping_mul(b[i])));
        same("&&", i, items(x & y), std::array::from_fn(|i| a[i] & b[i]));
        same("||", i, items(x | y), std::array::from_fn(|i| a[i] | b[i]));
        same("^", i, items(x ^ y), std::array::from_fn(|i| a[i] ^ b[i]));
        same("!", i, items(!x), std::array::from_fn(|i| !a[i]));
        let sum = a[1..].iter().try_fold(a[0], |sum, x| sum.checked_add(*x));
        assert_eq!(tried(|| lanes_sum(x, "")), sum, "sum of {a:?}");
    }
} )* )* } }
macro_rules! floats { ($($t:ident: $($n:literal)*;)*) => { $( $( {
    const N: usize = $n;
    any_number::<$t, N>($t::min, $t::max);

    for (a, b) in inputs::<$t, N>() {
        let (x, y) = (lanes_load::<$t, N>(&a[..], 0, ""), lanes_load::<$t, N>(&b[..], 0, ""));
        let i = &(a, b);
        same("+", i, items(Num::add(x, y, "")), std::array::from_fn(|i| a[i] + b[i]));
        same("-", i, items(Num::sub(x, y, "")), std::array::from_fn(|i| a[i] - b[i]));
        same("*", i, items(Num::mul(x, y, "")), std::array::from_fn(|i| a[i] * b[i]));
        same("/", i, items(Num::div(x, y, "")), std::array::from_fn(|i| a[i] / b[i]));
        same("%", i, items(Num::rem(x, y, "")), std::array::from_fn(|i| a[i] % b[i]));
        same("neg", i, items(Num::neg(x, "")), a.map(|a| -a));
        same("abs", i, items(lanes_abs(x, "")), a.map(|a| a.abs()));
        same("sqrt", i, items(lanes_sqrt(x)), a.map(|a| a.sqrt()));
        same("mul_add", i, items(lanes_mul_add(x, y, x)), std::array::from_fn(|i| a[i].mul_add(b[i], a[i])));
        same("sum", i, [lanes_sum(x, "")], [a[1..].iter().fold(a[0], |sum, x| sum + x)]);
    }
} )* )* } }
/// To each of the types that has room for so many lanes.
macro_rules! conversions {
    ($($n:literal: $ints:tt $floats:tt;)*) => { $( conversions!(@ $n $ints $ints $floats); )* };
    (@ $n:literal ($($t:ident)*) $ints:tt $floats:tt) => { $( conversions!(= $n $t $ints $floats); )* conversions!(+ $n $floats $floats); };
    (= $n:literal $t:ident ($($u:ident)*) ($($f:ident)*)) => { for (a, _) in inputs::<$t, $n>() {
        let x = lanes_load::<$t, $n>(&a[..], 0, "");
        $( same_or_stop(stringify!($u), &a, || lanes_from::<$u, $t, $n>(x, ""), whole(|i| $u::try_from(a[i]).ok())); )*
        $( same(stringify!($f), &a, items(lanes_from::<$f, $t, $n>(x, "")), a.map(|a| a as $f)); )*
    } };
    (+ $n:literal ($($t:ident)*) $floats:tt) => { $( conversions!(- $n $t $floats); )* };
    (- $n:literal $t:ident ($($f:ident)*)) => { for (a, _) in inputs::<$t, $n>() {
        let x = lanes_load::<$t, $n>(&a[..], 0, "");
        $( same(stringify!($f), &a, items(lanes_from::<$f, $t, $n>(x, "")), a.map(|a| a as $f)); )*
    } };
}

/// The panics are expected, so nothing says where they are.
fn quietly(f: impl FnOnce()) {
    let hook = take_hook();
    set_hook(Box::new(|_| {}));
    let result = catch_unwind(AssertUnwindSafe(f));
    set_hook(hook);

    if let Err(e) = result {
        panic!("{}", e.downcast_ref::<String>().map_or("no message", |m| m));
    }
}

#[test]
fn whole_numbers() {
    quietly(|| {
        whole_numbers! {
            i8: 2 4 8 16 32 64; i16: 2 4 8 16 32; i32: 2 4 8 16; i64: 2 4 8;
            u8: 2 4 8 16 32 64; u16: 2 4 8 16 32; u32: 2 4 8 16; u64: 2 4 8;
        }
    });
}
#[test]
fn floats() {
    quietly(|| {
        floats! { f32: 2 4 8 16; f64: 2 4 8; }
    });
}
#[test]
fn to_other_types() {
    quietly(|| {
        conversions! {
            2: (i8 i32 u16 u64) (f32 f64);
            8: (i8 i16 i32 i64 u8 u16 u32 u64) (f32 f64);
            16: (i8 i32 u8 u32) (f32);
            64: (i8 u8) ();
        }
    });
}
