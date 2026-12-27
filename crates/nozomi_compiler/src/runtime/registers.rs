/// Sixteen bytes that the processor works on at once.
#[cfg(all(target_arch = "aarch64", not(miri)))]
#[macro_use]
mod registers {
    // SAFETY, for everything here: every ARM processor of 64 bits has NEON, and any sixteen
    // bytes are numbers of each type.
    use std::{arch::aarch64::*, mem::transmute};

    pub type Register = uint8x16_t;
    pub const ZERO: Register = unsafe { transmute([0u8; 16]) };
    #[inline(always)] pub fn and(a: Register, b: Register) -> Register { unsafe { vandq_u8(a, b) } }
    #[inline(always)] pub fn or(a: Register, b: Register) -> Register { unsafe { vorrq_u8(a, b) } }
    #[inline(always)] pub fn xor(a: Register, b: Register) -> Register { unsafe { veorq_u8(a, b) } }
    #[inline(always)] pub fn choose(which: Register, a: Register, b: Register) -> Register { unsafe { vbslq_u8(which, a, b) } }
    #[inline(always)] pub fn any(a: Register) -> bool { unsafe { vmaxvq_u8(a) != 0 } }
    /// Two registers of answers as one with answers that are half as wide.
    #[inline(always)] pub fn narrow(a: Register, b: Register) -> Register { unsafe { vuzp1q_u8(a, b) } }
    /// Half of the answers in a register, twice as wide.
    #[inline(always)] pub fn widen(a: Register, upper: bool) -> Register { unsafe { if upper { vzip2q_u8(a, a) } else { vzip1q_u8(a, a) } } }

    /// ARM has no instruction that takes one bit of each byte, but it can halve them to four
    /// bits each.
    #[inline(always)] pub fn places(a: Register) -> Option<super::Places> {
        let bits = unsafe { vget_lane_u64::<0>(vreinterpret_u64_u8(vshrn_n_u16::<4>(vreinterpretq_u16_u8(a)))) };
        Some(super::Places { bits: bits & 0x1111_1111_1111_1111, shift: 2 })
    }

    macro_rules! lane { ($t:ident $($name:ident $does:ident)*) => { impl Lane for $t { $(
        #[inline(always)] fn $name(a: Register, b: Register) -> Register {
            unsafe { std::mem::transmute(std::arch::aarch64::$does(std::mem::transmute(a), std::mem::transmute(b))) }
        }
    )* } } }
    macro_rules! float_registers {
        (f32) => { lane!(f32 equal vceqq_f32 less vcltq_f32 smaller vminnmq_f32 larger vmaxnmq_f32); };
        (f64) => { lane!(f64 equal vceqq_f64 less vcltq_f64 smaller vminnmq_f64 larger vmaxnmq_f64); };
    }
    macro_rules! whole_registers {
        (i8) => { lane!(i8 equal vceqq_s8 less vcltq_s8 smaller vminq_s8 larger vmaxq_s8); too_large!(i8 vget_low_s8 vmull_s8 vmull_high_s8 vuzp2q_s8); };
        (i16) => { lane!(i16 equal vceqq_s16 less vcltq_s16 smaller vminq_s16 larger vmaxq_s16); too_large!(i16 vget_low_s16 vmull_s16 vmull_high_s16 vuzp2q_s16); };
        (i32) => { lane!(i32 equal vceqq_s32 less vcltq_s32 smaller vminq_s32 larger vmaxq_s32); too_large!(i32 vget_low_s32 vmull_s32 vmull_high_s32 vuzp2q_s32); };
        (i64) => { lane!(i64 equal vceqq_s64 less vcltq_s64); too_large!(i64); };
        (u8) => { lane!(u8 equal vceqq_u8 less vcltq_u8 smaller vminq_u8 larger vmaxq_u8); too_large!(u8 vget_low_u8 vmull_u8 vmull_high_u8 vuzp2q_u8); };
        (u16) => { lane!(u16 equal vceqq_u16 less vcltq_u16 smaller vminq_u16 larger vmaxq_u16); too_large!(u16 vget_low_u16 vmull_u16 vmull_high_u16 vuzp2q_u16); };
        (u32) => { lane!(u32 equal vceqq_u32 less vcltq_u32 smaller vminq_u32 larger vmaxq_u32); too_large!(u32 vget_low_u32 vmull_u32 vmull_high_u32 vuzp2q_u32); };
        (u64) => { lane!(u64 equal vceqq_u64 less vcltq_u64); too_large!(u64); };
    }
    /// The upper halves of the products have to be like the first bit of the lower ones, and
    /// 0 without a sign.
    macro_rules! too_large {
        ($t:ident) => { impl WholeLane for $t {} };
        ($t:ident $half:ident $low:ident $high:ident $upper:ident) => { impl WholeLane for $t {
            #[inline(always)] fn is_too_large(a: Register, b: Register) -> Register {
                let upper = unsafe {
                    use std::{arch::aarch64::*, mem::transmute};
                    let low = $low($half(transmute(a)), $half(transmute(b)));
                    transmute($upper(transmute(low), transmute($high(transmute(a), transmute(b)))))
                };
                if $t::MIN == 0 { return upper }
                registers::xor(upper, <$t>::less(one_by_one(a, b, <$t>::wrapping_mul), registers::ZERO))
            }
        } };
    }
}

#[cfg(all(target_arch = "x86_64", not(miri)))]
#[macro_use]
mod registers {
    // SAFETY, for everything here: every processor of this kind has SSE2, and any sixteen bytes
    // are numbers of each type.
    use std::{arch::x86_64::*, mem::transmute};

    pub type Register = __m128i;
    pub const ZERO: Register = unsafe { transmute([0u8; 16]) };
    #[inline(always)] pub fn and(a: Register, b: Register) -> Register { unsafe { _mm_and_si128(a, b) } }
    #[inline(always)] pub fn or(a: Register, b: Register) -> Register { unsafe { _mm_or_si128(a, b) } }
    #[inline(always)] pub fn xor(a: Register, b: Register) -> Register { unsafe { _mm_xor_si128(a, b) } }
    #[inline(always)] pub fn choose(which: Register, a: Register, b: Register) -> Register { unsafe { _mm_or_si128(_mm_and_si128(which, a), _mm_andnot_si128(which, b)) } }
    #[inline(always)] pub fn any(a: Register) -> bool { unsafe { _mm_movemask_epi8(_mm_cmpeq_epi8(a, ZERO)) != 0xffff } }
    #[inline(always)] pub fn narrow(a: Register, b: Register) -> Register { unsafe { _mm_packs_epi16(a, b) } }
    #[inline(always)] pub fn widen(a: Register, upper: bool) -> Register { unsafe { if upper { _mm_unpackhi_epi8(a, a) } else { _mm_unpacklo_epi8(a, a) } } }
    #[inline(always)] pub fn places(a: Register) -> Option<super::Places> {
        Some(super::Places { bits: unsafe { _mm_movemask_epi8(a) } as u64, shift: 0 })
    }

    macro_rules! lane { ($t:ident $($name:ident $does:ident)* $(, $rest:ident)?) => { impl Lane for $t { $(
        #[inline(always)] fn $name(a: Register, b: Register) -> Register {
            unsafe { std::mem::transmute(std::arch::x86_64::$does(std::mem::transmute(a), std::mem::transmute(b))) }
        }
    )* $( $rest!(); )? } } }
    macro_rules! by_choosing { () => {
        #[inline(always)] fn smaller(a: Register, b: Register) -> Register { registers::choose(Self::less(b, a), b, a) }
        #[inline(always)] fn larger(a: Register, b: Register) -> Register { registers::choose(Self::less(a, b), b, a) }
    } }
    /// `min` gives the second number if one is NaN, but it should be the other one. Of two zeros
    /// it is the second, as for one number.
    macro_rules! float_lane { ($t:ident $equal:ident $less:ident $min:ident $max:ident $unordered:ident) => { impl Lane for $t {
        #[inline(always)] fn equal(a: Register, b: Register) -> Register { with!($equal a b) }
        #[inline(always)] fn less(a: Register, b: Register) -> Register { with!($less a b) }
        #[inline(always)] fn smaller(a: Register, b: Register) -> Register { registers::choose(with!($unordered b b), a, with!($min a b)) }
        #[inline(always)] fn larger(a: Register, b: Register) -> Register { registers::choose(with!($unordered b b), a, with!($max a b)) }
    } } }
    macro_rules! with { ($name:ident $a:ident $b:ident) => {
        unsafe { std::mem::transmute::<_, Register>(std::arch::x86_64::$name(std::mem::transmute($a), std::mem::transmute($b))) }
    } }
    macro_rules! float_registers {
        (f32) => { float_lane!(f32 _mm_cmpeq_ps _mm_cmplt_ps _mm_min_ps _mm_max_ps _mm_cmpunord_ps); };
        (f64) => { float_lane!(f64 _mm_cmpeq_pd _mm_cmplt_pd _mm_min_pd _mm_max_pd _mm_cmpunord_pd); };
    }
    macro_rules! whole_registers {
        (i8) => { lane!(i8 equal _mm_cmpeq_epi8 less _mm_cmplt_epi8, by_choosing); too_large!(i8 |a, b| {
            let low = _mm_mullo_epi16(_mm_srai_epi16::<8>(_mm_unpacklo_epi8(a, a)), _mm_srai_epi16::<8>(_mm_unpacklo_epi8(b, b)));
            let high = _mm_mullo_epi16(_mm_srai_epi16::<8>(_mm_unpackhi_epi8(a, a)), _mm_srai_epi16::<8>(_mm_unpackhi_epi8(b, b)));
            // Each product has to be like its lower half alone.
            let wrong = |product| _mm_xor_si128(product, _mm_srai_epi16::<8>(_mm_slli_epi16::<8>(product)));
            _mm_or_si128(wrong(low), wrong(high))
        }); };
        (i16) => { lane!(i16 equal _mm_cmpeq_epi16 less _mm_cmplt_epi16 smaller _mm_min_epi16 larger _mm_max_epi16); too_large!(i16 |a, b|
            _mm_xor_si128(_mm_mulhi_epi16(a, b), _mm_srai_epi16::<15>(_mm_mullo_epi16(a, b)))); };
        (i32) => { lane!(i32 equal _mm_cmpeq_epi32 less _mm_cmplt_epi32, by_choosing); too_large!(i32 |a, b| {
            // SSE2 only has this without a sign. A negative number counts as 2^32 too much there.
            let (even, odd) = (_mm_mul_epu32(a, b), _mm_mul_epu32(_mm_srli_epi64::<32>(a), _mm_srli_epi64::<32>(b)));
            let lower = _mm_set1_epi64x(0xffff_ffff);
            let high = _mm_or_si128(_mm_srli_epi64::<32>(even), _mm_andnot_si128(lower, odd));
            let too_much = _mm_add_epi32(_mm_and_si128(_mm_srai_epi32::<31>(a), b), _mm_and_si128(_mm_srai_epi32::<31>(b), a));
            let low = _mm_or_si128(_mm_and_si128(even, lower), _mm_slli_epi64::<32>(odd));
            _mm_xor_si128(_mm_sub_epi32(high, too_much), _mm_srai_epi32::<31>(low))
        }); };
        (i64) => { lane!(i64); too_large!(i64); };
        (u8) => { lane!(u8 equal _mm_cmpeq_epi8 smaller _mm_min_epu8 larger _mm_max_epu8); too_large!(u8 |a, b| {
            let low = _mm_mullo_epi16(_mm_unpacklo_epi8(a, registers::ZERO), _mm_unpacklo_epi8(b, registers::ZERO));
            let high = _mm_mullo_epi16(_mm_unpackhi_epi8(a, registers::ZERO), _mm_unpackhi_epi8(b, registers::ZERO));
            _mm_srli_epi16::<8>(_mm_or_si128(low, high))
        }); };
        (u16) => { lane!(u16 equal _mm_cmpeq_epi16); too_large!(u16 |a, b| _mm_mulhi_epu16(a, b)); };
        (u32) => { lane!(u32 equal _mm_cmpeq_epi32); too_large!(u32 |a, b| {
            let other = _mm_mul_epu32(_mm_srli_epi64::<32>(a), _mm_srli_epi64::<32>(b));
            _mm_or_si128(_mm_srli_epi64::<32>(_mm_mul_epu32(a, b)), _mm_srli_epi64::<32>(other))
        }); };
        (u64) => { lane!(u64); too_large!(u64); };
    }
    macro_rules! too_large {
        ($t:ident) => { impl WholeLane for $t {} };
        ($t:ident |$a:ident, $b:ident| $wrong:expr) => { impl WholeLane for $t {
            #[inline(always)] fn is_too_large($a: Register, $b: Register) -> Register {
                unsafe { use std::arch::x86_64::*; $wrong }
            }
        } };
    }
}
/// For other processors, and for Miri, which doesn't know all of the ones above.
#[cfg(any(miri, not(any(target_arch = "aarch64", target_arch = "x86_64"))))]
#[macro_use]
mod registers {
    pub type Register = u128;
    pub const ZERO: Register = 0;
    #[inline(always)] pub fn and(a: Register, b: Register) -> Register { a & b }
    #[inline(always)] pub fn or(a: Register, b: Register) -> Register { a | b }
    #[inline(always)] pub fn xor(a: Register, b: Register) -> Register { a ^ b }
    #[inline(always)] pub fn choose(which: Register, a: Register, b: Register) -> Register { which & a | !which & b }
    #[inline(always)] pub fn any(a: Register) -> bool { a != 0 }
    #[inline(always)] pub fn narrow(a: Register, b: Register) -> Register {
        let (a, b) = (a.to_ne_bytes(), b.to_ne_bytes());
        Register::from_ne_bytes(std::array::from_fn(|i| if i < 8 { a[2 * i] } else { b[2 * i - 16] }))
    }
    #[inline(always)] pub fn widen(a: Register, upper: bool) -> Register {
        let a = a.to_ne_bytes();
        Register::from_ne_bytes(std::array::from_fn(|i| a[8 * upper as usize + i / 2]))
    }
    #[inline(always)] pub fn places(_: Register) -> Option<super::Places> { None }

    /// Miri takes any of two equal zeros. Here it is the one that the processor takes.
    macro_rules! float_registers { ($t:ident) => { impl Lane for $t {
        #[cfg(miri)]
        fn smaller(a: Register, b: Register) -> Register { one_by_one(a, b, |a: $t, b: $t| match a == b {
            true => if cfg!(target_arch = "x86_64") || b.is_sign_negative() { b } else { a },
            false => a.less_of(b),
        }) }
        #[cfg(miri)]
        fn larger(a: Register, b: Register) -> Register { one_by_one(a, b, |a: $t, b: $t| match a == b {
            true => if cfg!(target_arch = "x86_64") || a.is_sign_negative() { b } else { a },
            false => a.more_of(b),
        }) }
    } } }
    macro_rules! whole_registers { ($t:ident) => { impl Lane for $t {} impl WholeLane for $t {} } }
}
