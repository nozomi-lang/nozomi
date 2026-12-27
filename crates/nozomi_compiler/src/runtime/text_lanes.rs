
// ---- the SIMD types that `std/core/string.nz` searches with

// `lanes.rs` needs an unstable part of Rust. A program without SIMD types of
// its own gets this instead, which any `rustc` can compile: only `u8x8`,
// `u8x16` and `u8x64`, in one or four registers of sixteen bytes.

#[derive(Clone, Copy)]
pub struct Lanes<T, const N: usize>([sixteen::Bytes; 4], std::marker::PhantomData<T>);
/// All bits of a lane that is true are set.
#[derive(Clone, Copy)]
pub struct Flags<const N: usize>([sixteen::Bytes; 4]);

#[inline(always)]
pub fn lanes_all<T, const N: usize>(x: u8) -> Lanes<T, N> { Lanes([sixteen::all(x); 4], std::marker::PhantomData) }
#[inline(always)]
pub fn lanes_load<T, const N: usize>(items: List<'_, u8>, at: usize, place: &str) -> Lanes<T, N> {
    if items.len().checked_sub(N).is_none_or(|last| at > last) {
        trap("a search went past the end of its text", place)
    }

    let mut parts = [sixteen::all(0); 4];

    // SAFETY: there are N items from here on.
    unsafe {
        let start = items.as_ptr().add(at);
        if N == 8 { parts[0] = sixteen::load_eight(start) }
        for i in 0..N / 16 { parts[i] = start.add(16 * i).cast::<sixteen::Bytes>().read_unaligned() }
    }

    Lanes(parts, std::marker::PhantomData)
}
#[inline(always)]
pub fn lanes_equal<T: Copy, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Flags<N> {
    Flags(std::array::from_fn(|i| sixteen::equal(a.0[i], b.0[i])))
}
/// Only for bytes, without a sign.
#[inline(always)]
pub fn lanes_less<T: Copy, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Flags<N> {
    Flags(std::array::from_fn(|i| sixteen::less(a.0[i], b.0[i])))
}
impl<const N: usize> std::ops::BitOr for Flags<N> {
    type Output = Self;
    #[inline(always)]
    fn bitor(self, o: Self) -> Self { Flags(std::array::from_fn(|i| sixteen::or(self.0[i], o.0[i]))) }
}
impl<const N: usize> std::ops::BitAnd for Flags<N> {
    type Output = Self;
    #[inline(always)]
    fn bitand(self, o: Self) -> Self { Flags(std::array::from_fn(|i| sixteen::and(self.0[i], o.0[i]))) }
}
impl<const N: usize> std::ops::Not for Flags<N> {
    type Output = Self;
    #[inline(always)]
    fn not(self) -> Self { Flags(std::array::from_fn(|i| sixteen::equal(self.0[i], sixteen::all(0)))) }
}
/// Is one of them true?
#[inline(always)]
pub fn lanes_any<const N: usize>(x: Flags<N>) -> bool {
    if N == 64 { sixteen::any(x.0) } else { lanes_each_place(x).bits != 0 }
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
/// For eight or sixteen lanes.
#[inline(always)]
pub fn lanes_each_place<const N: usize>(x: Flags<N>) -> Places {
    if N == 8 {
        // The lanes are the bytes of one number.
        Places { bits: sixteen::first_eight(x.0[0]) & 0x0101_0101_0101_0101, shift: 3 }
    } else {
        Places { bits: sixteen::bits(x.0[0]), shift: sixteen::SHIFT }
    }
}

// SAFETY, for all of these: every ARM processor of 64 bits has NEON.
#[cfg(target_arch = "aarch64")]
mod sixteen {
    use std::arch::aarch64::*;
    pub type Bytes = uint8x16_t;
    pub const SHIFT: u32 = 2;
    #[inline(always)]
    pub fn all(x: u8) -> Bytes { unsafe { vdupq_n_u8(x) } }

    #[inline(always)]
    pub unsafe fn load_eight(start: *const u8) -> Bytes {
        unsafe { vcombine_u8(start.cast::<uint8x8_t>().read_unaligned(), vdup_n_u8(0)) }
    }

    #[inline(always)]
    pub fn equal(a: Bytes, b: Bytes) -> Bytes { unsafe { vceqq_u8(a, b) } }
    #[inline(always)]
    pub fn and(a: Bytes, b: Bytes) -> Bytes { unsafe { vandq_u8(a, b) } }
    #[inline(always)]
    pub fn or(a: Bytes, b: Bytes) -> Bytes { unsafe { vorrq_u8(a, b) } }
    #[inline(always)]
    pub fn less(a: Bytes, b: Bytes) -> Bytes { unsafe { vcltq_u8(a, b) } }
    #[inline(always)]
    pub fn any([a, b, c, d]: [Bytes; 4]) -> bool {
        unsafe { vmaxvq_u8(vorrq_u8(vorrq_u8(a, b), vorrq_u8(c, d))) != 0 }
    }
    #[inline(always)]
    pub fn first_eight(x: Bytes) -> u64 { unsafe { vgetq_lane_u64::<0>(vreinterpretq_u64_u8(x)) } }
    /// ARM has no instruction that takes one bit of each byte, but it can halve
    /// sixteen bytes to four bits each.
    #[inline(always)]
    pub fn bits(x: Bytes) -> u64 {
        let halves = unsafe { vshrn_n_u16::<4>(vreinterpretq_u16_u8(x)) };
        unsafe { vget_lane_u64::<0>(vreinterpret_u64_u8(halves)) & 0x1111_1111_1111_1111 }
    }
}
// SAFETY, for all of these: every x86 processor of 64 bits has SSE2.
#[cfg(target_arch = "x86_64")]
mod sixteen {
    use std::arch::x86_64::*;
    pub type Bytes = __m128i;
    pub const SHIFT: u32 = 0;
    #[inline(always)]
    pub fn all(x: u8) -> Bytes { unsafe { _mm_set1_epi8(x as i8) } }
    #[inline(always)]
    pub unsafe fn load_eight(start: *const u8) -> Bytes { unsafe { _mm_loadl_epi64(start.cast()) } }
    #[inline(always)]
    pub fn equal(a: Bytes, b: Bytes) -> Bytes { unsafe { _mm_cmpeq_epi8(a, b) } }
    #[inline(always)]
    pub fn and(a: Bytes, b: Bytes) -> Bytes { unsafe { _mm_and_si128(a, b) } }
    #[inline(always)]
    pub fn or(a: Bytes, b: Bytes) -> Bytes { unsafe { _mm_or_si128(a, b) } }
    /// x86 only compares bytes with a sign, but it knows the larger one of two.
    #[inline(always)]
    pub fn less(a: Bytes, b: Bytes) -> Bytes {
        unsafe { _mm_andnot_si128(_mm_cmpeq_epi8(_mm_max_epu8(a, b), a), _mm_set1_epi8(-1)) }
    }
    #[inline(always)]
    pub fn any([a, b, c, d]: [Bytes; 4]) -> bool {
        bits(unsafe { _mm_or_si128(_mm_or_si128(a, b), _mm_or_si128(c, d)) }) != 0
    }
    #[inline(always)]
    pub fn first_eight(x: Bytes) -> u64 { unsafe { _mm_cvtsi128_si64(x) as u64 } }
    #[inline(always)]
    pub fn bits(x: Bytes) -> u64 { unsafe { _mm_movemask_epi8(x) as u64 } }
}
#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
mod sixteen {
    pub type Bytes = [u8; 16];
    pub const SHIFT: u32 = 0;
    pub fn all(x: u8) -> Bytes { [x; 16] }

    pub unsafe fn load_eight(start: *const u8) -> Bytes {
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(unsafe { std::slice::from_raw_parts(start, 8) });
        bytes
    }

    pub fn equal(a: Bytes, b: Bytes) -> Bytes { std::array::from_fn(|i| if a[i] == b[i] { 0xff } else { 0 }) }
    pub fn and(a: Bytes, b: Bytes) -> Bytes { std::array::from_fn(|i| a[i] & b[i]) }
    pub fn or(a: Bytes, b: Bytes) -> Bytes { std::array::from_fn(|i| a[i] | b[i]) }
    pub fn less(a: Bytes, b: Bytes) -> Bytes { std::array::from_fn(|i| if a[i] < b[i] { 0xff } else { 0 }) }
    pub fn any(all: [Bytes; 4]) -> bool { all.iter().flatten().any(|x| *x != 0) }
    pub fn first_eight(x: Bytes) -> u64 { u64::from_le_bytes(std::array::from_fn(|i| x[i])) }
    pub fn bits(x: Bytes) -> u64 { x.iter().rev().fold(0, |bits, x| bits << 1 | u64::from(x & 1)) }
}
