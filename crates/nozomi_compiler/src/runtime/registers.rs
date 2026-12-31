/// Sixteen bytes that the processor works on at once.
#[cfg(all(target_arch = "aarch64", not(miri)))]
#[macro_use]
mod registers {
    // SAFETY, for everything here: every ARM processor of 64 bits has NEON, and any sixteen
    // bytes are numbers of each type.
    use std::{arch::aarch64::*, mem::transmute};

    pub type Register = uint8x16_t;
    pub const ZERO: Register = unsafe { transmute([0u8; 16]) };
    /// Every bit is set.
    pub const ALL: Register = unsafe { transmute([255u8; 16]) };
    #[inline(always)] pub fn and(a: Register, b: Register) -> Register { unsafe { vandq_u8(a, b) } }
    #[inline(always)] pub fn or(a: Register, b: Register) -> Register { unsafe { vorrq_u8(a, b) } }
    #[inline(always)] pub fn xor(a: Register, b: Register) -> Register { unsafe { veorq_u8(a, b) } }
    /// The answers have `size` bytes. LLVM makes a better choice if it knows that.
    #[inline(always)] pub fn choose(size: usize, which: Register, a: Register, b: Register) -> Register { unsafe { match size {
        1 => vbslq_u8(which, a, b),
        2 => transmute(vbslq_u16(transmute(which), transmute(a), transmute(b))),
        4 => transmute(vbslq_u32(transmute(which), transmute(a), transmute(b))),
        _ => transmute(vbslq_u64(transmute(which), transmute(a), transmute(b))),
    } } }
    #[inline(always)] pub fn any(a: Register) -> bool { unsafe { vmaxvq_u8(a) != 0 } }
    /// Is one of the answers true? The sum of two halves with answers is only 0 if both are.
    #[inline(always)] pub fn any_true(a: Register) -> bool { unsafe { vpaddd_u64(transmute(a)) != 0 } }
    /// The same for eight answers. Those for numbers of 64 bits come from four registers, and LLVM
    /// looks them up in a table of all four, unless it sees that two halves are enough.
    #[inline(always)] pub fn any_of_eight(a: Register) -> bool { unsafe {
        let a: uint16x8_t = transmute(a);
        vget_lane_u64::<0>(transmute(vorr_u16(vget_low_u16(a), vget_high_u16(a)))) != 0
    } }
    /// Two registers of answers, which have `size` bytes, as one with answers that are half as wide.
    /// LLVM sees that this and `widen` undo each other, which it doesn't for bytes that change places.
    #[inline(always)] pub fn narrow(size: usize, a: Register, b: Register) -> Register { unsafe { match size {
        2 => transmute(vcombine_s8(vmovn_s16(transmute(a)), vmovn_s16(transmute(b)))),
        4 => transmute(vcombine_s16(vmovn_s32(transmute(a)), vmovn_s32(transmute(b)))),
        _ => transmute(vcombine_s32(vmovn_s64(transmute(a)), vmovn_s64(transmute(b)))),
    } } }
    /// The answers of one register in the first half of another, which are half as wide.
    #[inline(always)] pub fn narrow_one(size: usize, a: Register) -> Register { unsafe {
        let half: uint32x2_t = match size {
            2 => transmute(vmovn_s16(transmute(a))),
            4 => transmute(vmovn_s32(transmute(a))),
            _ => transmute(vmovn_s64(transmute(a))),
        };
        transmute(vcombine_u32(half, vdup_n_u32(0)))
    } }
    /// Half of the answers in a register, twice as wide.
    #[inline(always)] pub fn widen(size: usize, a: Register, upper: bool) -> Register { unsafe { match (size, upper) {
        (1, false) => transmute(vmovl_s8(vget_low_s8(transmute(a)))),
        (1, true) => transmute(vmovl_high_s8(transmute(a))),
        (2, false) => transmute(vmovl_s16(vget_low_s16(transmute(a)))),
        (2, true) => transmute(vmovl_high_s16(transmute(a))),
        (_, false) => transmute(vmovl_s32(vget_low_s32(transmute(a)))),
        (_, true) => transmute(vmovl_high_s32(transmute(a))),
    } } }

    /// ARM has no instruction that takes one bit of each byte, but it can halve them to four
    /// bits each.
    #[inline(always)] pub fn places(a: Register) -> Option<super::Places> {
        let bits = unsafe { vget_lane_u64::<0>(vreinterpret_u64_u8(vshrn_n_u16::<4>(vreinterpretq_u16_u8(a)))) };
        Some(super::Places { bits: bits & 0x1111_1111_1111_1111, shift: 2 })
    }

    /// Whole numbers of `size` bytes, 4 or 8, as floats.
    #[inline(always)] pub fn to_floats(size: usize, is_signed: bool, a: Register) -> Register { unsafe { match (size, is_signed) {
        (4, true) => transmute(vcvtq_f32_s32(transmute(a))),
        (4, false) => transmute(vcvtq_f32_u32(transmute(a))),
        (_, true) => transmute(vcvtq_f64_s64(transmute(a))),
        (_, false) => transmute(vcvtq_f64_u64(transmute(a))),
    } } }
    /// Half of the `f32` in a register as `f64`.
    #[inline(always)] pub fn longer_floats(a: Register, upper: bool) -> Register { unsafe {
        transmute(if upper { vcvt_high_f64_f32(transmute(a)) } else { vcvt_f64_f32(vget_low_f32(transmute(a))) })
    } }
    /// How many bytes of the answers are true?
    #[inline(always)] pub fn count(a: Register) -> usize { unsafe { -vaddvq_s8(transmute(a)) as usize } }
    /// Half of the numbers, which have `size` bytes, twice as wide.
    /// Half a register is two numbers of 32 bits here: LLVM makes more instructions of two steps if
    /// it sees them as one.
    #[inline(always)] pub fn longer(size: usize, is_signed: bool, a: Register, upper: bool) -> Register { unsafe {
        let a: uint32x4_t = transmute(a);
        let half = if upper { vget_high_u32(a) } else { vget_low_u32(a) };
        match (size, is_signed) {
            (1, false) => transmute(vmovl_u8(transmute(half))),
            (1, true) => transmute(vmovl_s8(transmute(half))),
            (2, false) => transmute(vmovl_u16(transmute(half))),
            (2, true) => transmute(vmovl_s16(transmute(half))),
            (_, false) => transmute(vmovl_u32(half)),
            (_, true) => transmute(vmovl_s32(transmute(half))),
        }
    } }
    /// The lower halves of the numbers in two registers, which have `size` bytes.
    #[inline(always)] pub fn shorter(size: usize, a: Register, b: Register) -> Register { narrow(size, a, b) }

    macro_rules! lane { ($t:ident $all:ident $($name:ident $does:ident)*) => { impl Lane for $t {
        #[inline(always)] fn everywhere(x: $t) -> Register { unsafe { std::mem::transmute(std::arch::aarch64::$all(x)) } }
        $( two!($name $does); )*
    } } }
    macro_rules! two { ($name:ident $does:ident) => {
        #[inline(always)] fn $name(a: Register, b: Register) -> Register {
            unsafe { std::mem::transmute(std::arch::aarch64::$does(std::mem::transmute(a), std::mem::transmute(b))) }
        }
    } }
    macro_rules! float_lane { ($t:ident $over:ident $root:ident $fused:ident) => { impl FloatLane for $t {
        two!(over $over);
        #[inline(always)] fn root(a: Register) -> Register { unsafe { std::mem::transmute(std::arch::aarch64::$root(std::mem::transmute(a))) } }
        #[inline(always)] fn fused(a: Register, b: Register, c: Register) -> Register {
            unsafe { use std::mem::transmute; transmute(std::arch::aarch64::$fused(transmute(c), transmute(a), transmute(b))) }
        }
    } } }
    macro_rules! float_registers {
        (f32) => { lane!(f32 vdupq_n_f32 equal vceqq_f32 less vcltq_f32 smaller vminnmq_f32 larger vmaxnmq_f32 plus vaddq_f32 minus vsubq_f32 times vmulq_f32); float_lane!(f32 vdivq_f32 vsqrtq_f32 vfmaq_f32); };
        (f64) => { lane!(f64 vdupq_n_f64 equal vceqq_f64 less vcltq_f64 smaller vminnmq_f64 larger vmaxnmq_f64 plus vaddq_f64 minus vsubq_f64 times vmulq_f64); float_lane!(f64 vdivq_f64 vsqrtq_f64 vfmaq_f64); };
    }
    macro_rules! whole_registers {
        (i8) => { lane!(i8 vdupq_n_s8 equal vceqq_s8 less vcltq_s8 smaller vminq_s8 larger vmaxq_s8 plus vaddq_s8 minus vsubq_s8 times vmulq_s8); too_large!(i8 vshlq_s8 vget_low_s8 vmull_s8 vmull_high_s8 vuzp2q_s8); };
        (i16) => { lane!(i16 vdupq_n_s16 equal vceqq_s16 less vcltq_s16 smaller vminq_s16 larger vmaxq_s16 plus vaddq_s16 minus vsubq_s16 times vmulq_s16); too_large!(i16 vshlq_s16 vget_low_s16 vmull_s16 vmull_high_s16 vuzp2q_s16); };
        (i32) => { lane!(i32 vdupq_n_s32 equal vceqq_s32 less vcltq_s32 smaller vminq_s32 larger vmaxq_s32 plus vaddq_s32 minus vsubq_s32 times vmulq_s32); too_large!(i32 vshlq_s32 vget_low_s32 vmull_s32 vmull_high_s32 vuzp2q_s32); };
        (i64) => { lane!(i64 vdupq_n_s64 equal vceqq_s64 less vcltq_s64 plus vaddq_s64 minus vsubq_s64); too_large!(i64 vshlq_s64); };
        (u8) => { lane!(u8 vdupq_n_u8 equal vceqq_u8 less vcltq_u8 smaller vminq_u8 larger vmaxq_u8 plus vaddq_u8 minus vsubq_u8 times vmulq_u8); too_large!(u8 vshlq_u8 vget_low_u8 vmull_u8 vmull_high_u8 vuzp2q_u8); };
        (u16) => { lane!(u16 vdupq_n_u16 equal vceqq_u16 less vcltq_u16 smaller vminq_u16 larger vmaxq_u16 plus vaddq_u16 minus vsubq_u16 times vmulq_u16); too_large!(u16 vshlq_u16 vget_low_u16 vmull_u16 vmull_high_u16 vuzp2q_u16); };
        (u32) => { lane!(u32 vdupq_n_u32 equal vceqq_u32 less vcltq_u32 smaller vminq_u32 larger vmaxq_u32 plus vaddq_u32 minus vsubq_u32 times vmulq_u32); too_large!(u32 vshlq_u32 vget_low_u32 vmull_u32 vmull_high_u32 vuzp2q_u32); };
        (u64) => { lane!(u64 vdupq_n_u64 equal vceqq_u64 less vcltq_u64 plus vaddq_u64 minus vsubq_u64); too_large!(u64 vshlq_u64); };
    }
    /// The processor shifts down by less than nothing.
    macro_rules! shifts { ($up:ident) => {
        two!(up $up);
        #[inline(always)] fn down(a: Register, by: Register) -> Register { Self::up(a, Self::minus(registers::ZERO, by)) }
    } }
    /// The upper halves of the products have to be like the first bit of the lower ones, and
    /// 0 without a sign.
    macro_rules! too_large {
        ($t:ident $up:ident) => { impl WholeLane for $t { shifts!($up); } };
        ($t:ident $up:ident $half:ident $low:ident $high:ident $upper:ident) => { impl WholeLane for $t {
            shifts!($up);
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
    /// Every bit is set.
    pub const ALL: Register = unsafe { transmute([255u8; 16]) };
    #[inline(always)] pub fn and(a: Register, b: Register) -> Register { unsafe { _mm_and_si128(a, b) } }
    #[inline(always)] pub fn or(a: Register, b: Register) -> Register { unsafe { _mm_or_si128(a, b) } }
    #[inline(always)] pub fn xor(a: Register, b: Register) -> Register { unsafe { _mm_xor_si128(a, b) } }
    #[inline(always)] pub fn choose(_: usize, which: Register, a: Register, b: Register) -> Register { unsafe { _mm_or_si128(_mm_and_si128(which, a), _mm_andnot_si128(which, b)) } }
    #[inline(always)] pub fn any(a: Register) -> bool { unsafe { _mm_movemask_epi8(_mm_cmpeq_epi8(a, ZERO)) != 0xffff } }
    /// Is one of the answers true?
    #[inline(always)] pub fn any_true(a: Register) -> bool { unsafe { _mm_movemask_epi8(a) != 0 } }
    #[inline(always)] pub fn any_of_eight(a: Register) -> bool { any_true(a) }
    #[inline(always)] pub fn narrow(_: usize, a: Register, b: Register) -> Register { unsafe { _mm_packs_epi16(a, b) } }
    #[inline(always)] pub fn narrow_one(size: usize, a: Register) -> Register { narrow(size, a, ZERO) }
    #[inline(always)] pub fn widen(_: usize, a: Register, upper: bool) -> Register { unsafe { if upper { _mm_unpackhi_epi8(a, a) } else { _mm_unpacklo_epi8(a, a) } } }
    #[inline(always)] pub fn places(a: Register) -> Option<super::Places> {
        Some(super::Places { bits: unsafe { _mm_movemask_epi8(a) } as u64, shift: 0 })
    }
    /// Whole numbers of `size` bytes, 4 or 8, as floats.
    #[inline(always)] pub fn to_floats(size: usize, is_signed: bool, a: Register) -> Register {
        if size == 4 && is_signed { return unsafe { transmute(_mm_cvtepi32_ps(a)) } }
        super::floats_one_by_one(size, is_signed, a)
    }
    /// Half of the `f32` in a register as `f64`.
    #[inline(always)] pub fn longer_floats(a: Register, upper: bool) -> Register {
        unsafe { transmute(_mm_cvtps_pd(transmute(if upper { _mm_unpackhi_epi64(a, a) } else { a }))) }
    }
    /// How many bytes of the answers are true?
    #[inline(always)] pub fn count(a: Register) -> usize { unsafe { _mm_movemask_epi8(a) }.count_ones() as usize }
    /// Half of the numbers, which have `size` bytes, twice as wide.
    #[inline(always)] pub fn longer(size: usize, is_signed: bool, a: Register, upper: bool) -> Register { unsafe {
        let before = match size {
            _ if !is_signed => ZERO,
            1 => _mm_cmplt_epi8(a, ZERO),
            2 => _mm_srai_epi16::<15>(a),
            _ => _mm_srai_epi32::<31>(a),
        };

        match (size, upper) {
            (1, false) => _mm_unpacklo_epi8(a, before),
            (1, true) => _mm_unpackhi_epi8(a, before),
            (2, false) => _mm_unpacklo_epi16(a, before),
            (2, true) => _mm_unpackhi_epi16(a, before),
            (_, false) => _mm_unpacklo_epi32(a, before),
            (_, true) => _mm_unpackhi_epi32(a, before),
        }
    } }
    /// The lower halves of the numbers in two registers, which have `size` bytes.
    #[inline(always)] pub fn shorter(size: usize, a: Register, b: Register) -> Register { unsafe { match size {
        // These two take a number that is too large as the largest one, so it can't be.
        2 => { let low = _mm_set1_epi16(0xff); _mm_packus_epi16(and(a, low), and(b, low)) }
        4 => { let low = |x| _mm_srai_epi32::<16>(_mm_slli_epi32::<16>(x)); _mm_packs_epi32(low(a), low(b)) }
        _ => transmute(_mm_shuffle_ps::<0b10_00_10_00>(transmute(a), transmute(b))),
    } } }

    macro_rules! lane { ($t:ident $all:ident $as:ident $($name:ident $does:ident)* $(, $rest:ident)?) => { impl Lane for $t {
        #[inline(always)] fn everywhere(x: $t) -> Register { unsafe { std::arch::x86_64::$all(x as $as) } }
        $(
        #[inline(always)] fn $name(a: Register, b: Register) -> Register {
            unsafe { std::mem::transmute(std::arch::x86_64::$does(std::mem::transmute(a), std::mem::transmute(b))) }
        }
    )* $( $rest!(); )? } } }
    macro_rules! by_choosing { () => {
        #[inline(always)] fn smaller(a: Register, b: Register) -> Register { registers::choose(size_of::<Self>(), Self::less(b, a), b, a) }
        #[inline(always)] fn larger(a: Register, b: Register) -> Register { registers::choose(size_of::<Self>(), Self::less(a, b), b, a) }
    } }
    /// `min` gives the second number if one is NaN, but it should be the other one. Of two
    /// zeros it is also the second, but minus zero is always the smaller one, as on ARM.
    /// Taking both orders and joining them with `or` or `and` settles the zeros. NaN is
    /// taken care of for both numbers first, or the joining would mix its bits in.
    macro_rules! float_lane { ($t:ident $all:ident $equal:ident $less:ident $min:ident $max:ident $unordered:ident $add:ident $sub:ident $mul:ident $div:ident $root:ident) => { impl Lane for $t {
        #[inline(always)] fn everywhere(x: $t) -> Register { unsafe { std::mem::transmute(std::arch::x86_64::$all(x)) } }
        #[inline(always)] fn equal(a: Register, b: Register) -> Register { with!($equal a b) }
        #[inline(always)] fn less(a: Register, b: Register) -> Register { with!($less a b) }
        #[inline(always)] fn smaller(a: Register, b: Register) -> Register {
            registers::choose(size_of::<Self>(), with!($unordered a a), b,
                registers::choose(size_of::<Self>(), with!($unordered b b), a,
                    registers::or(with!($min a b), with!($min b a))))
        }
        #[inline(always)] fn larger(a: Register, b: Register) -> Register {
            registers::choose(size_of::<Self>(), with!($unordered a a), b,
                registers::choose(size_of::<Self>(), with!($unordered b b), a,
                    registers::and(with!($max a b), with!($max b a))))
        }
        #[inline(always)] fn plus(a: Register, b: Register) -> Register { with!($add a b) }
        #[inline(always)] fn minus(a: Register, b: Register) -> Register { with!($sub a b) }
        #[inline(always)] fn times(a: Register, b: Register) -> Register { with!($mul a b) }
    }
    impl FloatLane for $t {
        #[inline(always)] fn over(a: Register, b: Register) -> Register { with!($div a b) }
        #[inline(always)] fn root(a: Register) -> Register { with!($root a) }
    } } }
    macro_rules! with { ($name:ident $($a:ident)*) => {
        unsafe { std::mem::transmute::<_, Register>(std::arch::x86_64::$name($(std::mem::transmute($a)),*)) }
    } }
    macro_rules! float_registers {
        (f32) => { float_lane!(f32 _mm_set1_ps _mm_cmpeq_ps _mm_cmplt_ps _mm_min_ps _mm_max_ps _mm_cmpunord_ps _mm_add_ps _mm_sub_ps _mm_mul_ps _mm_div_ps _mm_sqrt_ps); };
        (f64) => { float_lane!(f64 _mm_set1_pd _mm_cmpeq_pd _mm_cmplt_pd _mm_min_pd _mm_max_pd _mm_cmpunord_pd _mm_add_pd _mm_sub_pd _mm_mul_pd _mm_div_pd _mm_sqrt_pd); };
    }
    macro_rules! whole_registers {
        (i8) => { lane!(i8 _mm_set1_epi8 i8 equal _mm_cmpeq_epi8 less _mm_cmplt_epi8 plus _mm_add_epi8 minus _mm_sub_epi8, by_choosing); too_large!(i8 |a, b| {
            let low = _mm_mullo_epi16(_mm_srai_epi16::<8>(_mm_unpacklo_epi8(a, a)), _mm_srai_epi16::<8>(_mm_unpacklo_epi8(b, b)));
            let high = _mm_mullo_epi16(_mm_srai_epi16::<8>(_mm_unpackhi_epi8(a, a)), _mm_srai_epi16::<8>(_mm_unpackhi_epi8(b, b)));
            // Each product has to be like its lower half alone.
            let wrong = |product| _mm_xor_si128(product, _mm_srai_epi16::<8>(_mm_slli_epi16::<8>(product)));
            _mm_or_si128(wrong(low), wrong(high))
        }); };
        (i16) => { lane!(i16 _mm_set1_epi16 i16 equal _mm_cmpeq_epi16 less _mm_cmplt_epi16 smaller _mm_min_epi16 larger _mm_max_epi16 plus _mm_add_epi16 minus _mm_sub_epi16 times _mm_mullo_epi16); too_large!(i16 |a, b|
            _mm_xor_si128(_mm_mulhi_epi16(a, b), _mm_srai_epi16::<15>(_mm_mullo_epi16(a, b)))); };
        (i32) => { lane!(i32 _mm_set1_epi32 i32 equal _mm_cmpeq_epi32 less _mm_cmplt_epi32 plus _mm_add_epi32 minus _mm_sub_epi32, by_choosing); too_large!(i32 |a, b| {
            // SSE2 only has this without a sign. A negative number counts as 2^32 too much there.
            let (even, odd) = (_mm_mul_epu32(a, b), _mm_mul_epu32(_mm_srli_epi64::<32>(a), _mm_srli_epi64::<32>(b)));
            let lower = _mm_set1_epi64x(0xffff_ffff);
            let high = _mm_or_si128(_mm_srli_epi64::<32>(even), _mm_andnot_si128(lower, odd));
            let too_much = _mm_add_epi32(_mm_and_si128(_mm_srai_epi32::<31>(a), b), _mm_and_si128(_mm_srai_epi32::<31>(b), a));
            let low = _mm_or_si128(_mm_and_si128(even, lower), _mm_slli_epi64::<32>(odd));
            _mm_xor_si128(_mm_sub_epi32(high, too_much), _mm_srai_epi32::<31>(low))
        }); };
        (i64) => { lane!(i64 _mm_set1_epi64x i64 plus _mm_add_epi64 minus _mm_sub_epi64); too_large!(i64); };
        (u8) => { lane!(u8 _mm_set1_epi8 i8 equal _mm_cmpeq_epi8 smaller _mm_min_epu8 larger _mm_max_epu8 plus _mm_add_epi8 minus _mm_sub_epi8); too_large!(u8 |a, b| {
            let low = _mm_mullo_epi16(_mm_unpacklo_epi8(a, registers::ZERO), _mm_unpacklo_epi8(b, registers::ZERO));
            let high = _mm_mullo_epi16(_mm_unpackhi_epi8(a, registers::ZERO), _mm_unpackhi_epi8(b, registers::ZERO));
            _mm_srli_epi16::<8>(_mm_or_si128(low, high))
        }); };
        (u16) => { lane!(u16 _mm_set1_epi16 i16 equal _mm_cmpeq_epi16 plus _mm_add_epi16 minus _mm_sub_epi16 times _mm_mullo_epi16); too_large!(u16 |a, b| _mm_mulhi_epu16(a, b)); };
        (u32) => { lane!(u32 _mm_set1_epi32 i32 equal _mm_cmpeq_epi32 plus _mm_add_epi32 minus _mm_sub_epi32); too_large!(u32 |a, b| {
            let other = _mm_mul_epu32(_mm_srli_epi64::<32>(a), _mm_srli_epi64::<32>(b));
            _mm_or_si128(_mm_srli_epi64::<32>(_mm_mul_epu32(a, b)), _mm_srli_epi64::<32>(other))
        }); };
        (u64) => { lane!(u64 _mm_set1_epi64x i64 plus _mm_add_epi64 minus _mm_sub_epi64); too_large!(u64); };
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
    pub const ALL: Register = Register::MAX;
    #[inline(always)] pub fn and(a: Register, b: Register) -> Register { a & b }
    #[inline(always)] pub fn or(a: Register, b: Register) -> Register { a | b }
    #[inline(always)] pub fn xor(a: Register, b: Register) -> Register { a ^ b }
    #[inline(always)] pub fn choose(_: usize, which: Register, a: Register, b: Register) -> Register { which & a | !which & b }
    #[inline(always)] pub fn any(a: Register) -> bool { a != 0 }
    #[inline(always)] pub fn any_true(a: Register) -> bool { a != 0 }
    #[inline(always)] pub fn any_of_eight(a: Register) -> bool { any_true(a) }
    #[inline(always)] pub fn narrow(_: usize, a: Register, b: Register) -> Register {
        let (a, b) = (a.to_ne_bytes(), b.to_ne_bytes());
        Register::from_ne_bytes(std::array::from_fn(|i| if i < 8 { a[2 * i] } else { b[2 * i - 16] }))
    }
    #[inline(always)] pub fn narrow_one(size: usize, a: Register) -> Register { narrow(size, a, ZERO) }
    #[inline(always)] pub fn widen(_: usize, a: Register, upper: bool) -> Register {
        let a = a.to_ne_bytes();
        Register::from_ne_bytes(std::array::from_fn(|i| a[8 * upper as usize + i / 2]))
    }
    #[inline(always)] pub fn to_floats(size: usize, is_signed: bool, a: Register) -> Register { super::floats_one_by_one(size, is_signed, a) }
    #[inline(always)] pub fn longer_floats(a: Register, upper: bool) -> Register {
        super::from_each(|i| super::number::<f32>(a, i + 2 * upper as usize) as f64)
    }
    #[inline(always)] pub fn count(a: Register) -> usize { a.count_ones() as usize / 8 }
    #[inline(always)] pub fn longer(size: usize, is_signed: bool, a: Register, upper: bool) -> Register {
        let a = &a.to_ne_bytes()[8 * upper as usize..][..8];
        let is_little = cfg!(target_endian = "little");

        Register::from_ne_bytes(std::array::from_fn(|i| {
            let number = &a[i / (2 * size) * size..][..size];
            let is_negative = is_signed && number[if is_little { size - 1 } else { 0 }] > 127;
            // The number is in the first half if a processor has the lowest byte first.
            match (i / size % 2 == 0) == is_little {
                true => number[i % size],
                false => if is_negative { 255 } else { 0 },
            }
        }))
    }
    #[inline(always)] pub fn shorter(size: usize, a: Register, b: Register) -> Register {
        let (a, b) = (a.to_ne_bytes(), b.to_ne_bytes());
        let first = if cfg!(target_endian = "little") { 0 } else { size / 2 };
        Register::from_ne_bytes(std::array::from_fn(|i| {
            let at = i % 8 / (size / 2) * size + first + i % (size / 2);
            if i < 8 { a[at] } else { b[at] }
        }))
    }
    #[inline(always)] pub fn places(_: Register) -> Option<super::Places> { None }

    /// The smaller and the larger of two numbers are the ones of `less_of` and `more_of`,
    /// which give minus zero as the smaller zero and NaN as the other number, Miri too.
    macro_rules! float_registers { ($t:ident) => { impl Lane for $t {} impl FloatLane for $t {} } }
    macro_rules! whole_registers { ($t:ident) => { impl Lane for $t {} impl WholeLane for $t {} } }
}
