// Writes numbers as text. For a decimal that is the shortest one that is the same number
// when it is read again, digit by digit what Rust writes. Raffaello Giulietti's Schubfach
// finds the digits. And it reads most of them back, the way of Daniel Lemire.

use std::mem::MaybeUninit;

// Programs get this from a crate, and LLVM knows nothing of what is in the `static` of another
// crate. These two are in small loops, so they are constants.

/// The digits of 0 to 99.
const PAIRS: &[[u8; 2]; 100] = &{
    let mut pairs = [[0; 2]; 100];
    let mut n = 0;

    while n < 100 {
        pairs[n] = [b'0' + n as u8 / 10, b'0' + n as u8 % 10];
        n += 1;
    }

    pairs
};

/// 10^0 to 10^19.
const TENS: &[u64; 20] = &{
    let mut tens = [1; 20];
    let mut n = 1;

    while n < 20 {
        tens[n] = 10 * tens[n - 1];
        n += 1;
    }

    tens
};

/// How many digits a number has.
#[inline]
pub fn digits_of(n: u64) -> usize {
    // It has as many as the next odd one, and 0 has one too.
    let n = n | 1;
    // The logarithm: 1233 / 4096 is a bit less than log10(2).
    let about = ((64 - n.leading_zeros()) * 1233 >> 12) as usize;
    about + usize::from(n >= TENS[about])
}

/// Rust has `write_copy_of_slice` for this, but not yet in 1.85.
#[inline(always)]
fn copy(place: &mut [MaybeUninit<u8>], text: &[u8]) {
    for (place, byte) in place.iter_mut().zip(text) {
        place.write(*byte);
    }
}

/// Fills all of `place` with the digits of a number, two at a time.
#[inline]
pub fn write_digits(place: &mut [MaybeUninit<u8>], mut n: u64) {
    let mut pairs = place.rchunks_exact_mut(2);

    for pair in &mut pairs {
        copy(pair, &PAIRS[(n % 100) as usize]);
        n /= 100;
    }

    if let [first] = pairs.into_remainder() {
        first.write(b'0' + n as u8);
    }
}

/// The most digits that a decimal needs.
const DIGITS: usize = 17;
/// So many zeros can be before them.
const ZEROS: usize = 4;
const ROOM: usize = 40;

/// A decimal that isn't 0, as text.
pub struct Decimal {
    /// `ZEROS` zeros, `DIGITS` digits, and zeros again.
    text: [u8; ROOM],
    /// How many digits there are without the zeros at the end.
    shown: usize,
    /// How many digits are before the point. Below 0, so many zeros come after it.
    before: i32,
}

impl Decimal {
    /// The shortest one that is read as `whole * 2^power`. `is_near` says that the next
    /// smaller number is only half as far away as the next larger one.
    #[inline]
    pub fn new(whole: u64, power: i32, is_near: bool) -> Decimal {
        let quick = if is_near { None } else { quick(whole, power) };
        let (digits, before) = quick.unwrap_or_else(|| exact(whole, power, is_near));
        let (start, right) = (digits / TENS[8], eight_digits(digits % TENS[8]));
        let (first, left) = (start / TENS[8], eight_digits(start % TENS[8]));
        let zeros = (u128::from(right) << 64 | u128::from(left)).leading_zeros() / 8;

        let mut text = [b'0'; ROOM];
        text[ZEROS] += first as u8;
        text[ZEROS + 1..ZEROS + 9].copy_from_slice(&(left + AS_TEXT).to_le_bytes());
        text[ZEROS + 9..ZEROS + 17].copy_from_slice(&(right + AS_TEXT).to_le_bytes());
        Decimal { text, shown: DIGITS - zeros as usize, before }
    }

    /// How many bytes the text has, and how many `write` needs.
    #[inline]
    pub fn size(&self) -> (usize, usize) {
        let size = match usize::try_from(self.before) {
            Ok(before) if before >= self.shown && before > 0 => before,
            Ok(before) if before > 0 => self.shown + 1,
            _ => 2 + self.before.unsigned_abs() as usize + self.shown,
        };
        (size, size.max(ROOM))
    }

    /// Writes the text at the start of `place`. What comes after it doesn't matter, so
    /// for a usual number it is always the same few steps, however long it is.
    #[inline]
    pub fn write(&self, place: &mut [MaybeUninit<u8>]) {
        let digits = &self.text[ZEROS..];
        let point = self.before.max(1) as usize;

        if (1..=DIGITS as i32).contains(&self.before) {
            copy(&mut place[..24], &digits[..24]);

            if self.shown > point {
                place[point].write(b'.');
                copy(&mut place[point + 1..point + 17], &digits[point..point + 16]);
            }
        } else if self.before > 0 {
            let (start, zeros) = place.split_at_mut(DIGITS);
            copy(start, &digits[..DIGITS]);
            zeros.fill(MaybeUninit::new(b'0'));
        } else {
            let zeros = self.before.unsigned_abs() as usize;
            place[0].write(b'0');
            place[1].write(b'.');

            if zeros <= ZEROS {
                copy(&mut place[2..26], &self.text[ZEROS - zeros..][..24]);
            } else {
                place[2..2 + zeros].fill(MaybeUninit::new(b'0'));
                copy(&mut place[2 + zeros..][..self.shown], &digits[..self.shown]);
            }
        }
    }
}

/// A decimal with a certain number of digits after the point, as Rust's `{:.2}` writes it.
pub struct Fixed { whole: u64, rest: u64, places: usize }
impl Fixed {
    /// `None` if the number is so large, or has so many places, that it needs more than 64 bits.
    #[inline]
    pub fn new(x: f64, places: usize) -> Option<Fixed> {
        let bits = x.to_bits();
        let power = (bits >> 52) as i32 & 0x7ff;
        // `x` is `whole / 2^down`, and here exactly.
        let whole = bits & ((1 << 52) - 1) | ((power > 0) as u64) << 52;
        let down = 1075 - power.max(1);
        let ten = *TENS.get(places)?;

        if down <= 0 {
            // A number this large has nothing after the point.
            let whole = if down > -11 { whole << -down } else { return None };
            return Some(Fixed { whole, rest: 0, places });
        }

        // It has at most 53 + 64 bits. So nothing but 0 is left if more than that go.
        let scaled = whole as u128 * ten as u128;
        let (kept, cut) = if down < 118 { (scaled >> down, scaled << (128 - down)) } else { (0, 0) };
        // Just in the middle, it is the even one.
        let is_more = cut > 1 << 127 || cut == 1 << 127 && kept & 1 == 1;
        let kept = u64::try_from(kept + is_more as u128).ok()?;
        Some(Fixed { whole: kept / ten, rest: kept % ten, places })
    }
    #[inline]
    pub fn size(&self) -> usize { digits_of(self.whole) + if self.places > 0 { 1 + self.places } else { 0 } }
    /// Fills all of `place`.
    #[inline]
    pub fn write(&self, place: &mut [MaybeUninit<u8>]) {
        let (whole, rest) = place.split_at_mut(digits_of(self.whole));
        write_digits(whole, self.whole);

        if let [point, rest @ ..] = rest {
            point.write(b'.');
            write_digits(rest, self.rest);
        }
    }
}

/// What makes eight digits text.
const AS_TEXT: u64 = u64::from_ne_bytes([b'0'; 8]);

/// The digits of a number below 10^8, each in a byte of its own, and the first one in the
/// lowest. It takes all of them apart at the same time: into two numbers of four digits,
/// then four of two, then eight of one. A division is a multiplication and a shift.
#[inline]
fn eight_digits(n: u64) -> u64 {
    let fours = n / 10_000 | n % 10_000 << 32;
    let hundreds = (fours * 10_486 >> 20) & 0x7f_0000_007f;
    let twos = hundreds | (fours - 100 * hundreds) << 16;
    let tens = (twos * 103 >> 10) & 0x000f_000f_000f_000f;
    tens | (twos - 10 * tens) << 8
}

/// 10^-297, 10^-270 … 10^324: the first 192 bits of each, rounded up. All the powers
/// between them follow from these, exactly enough.
static POWERS: [[u64; 3]; 24] = [
    [0xa76c582338ed2621, 0xaf2af2b80af6f24e, 0x657c8f4d43323a37],
    [0x873e4f75e2224e68, 0x5a7744a6e804a291, 0xcc35eddfcf0996d8],
    [0xda7f5bf590966848, 0xaf39a475506a899e, 0xa30294cc2934e663],
    [0xb080392cc4349dec, 0xbd8d794d96aacfb3, 0xfe13a5c86af64419],
    [0x8e938662882af53e, 0x547eb47b7282ee9c, 0x41b0230e1421487e],
    [0xe65829b3046b0afa, 0x0cb4a5a3112a5112, 0xa3b561b1cb208397],
    [0xba121a4650e4ddeb, 0x92f34d62616ce413, 0x21a0183e10583cd4],
    [0x964e858c91ba2655, 0x3a6a07f8d510f86f, 0xe9082f25e9c5e9ed],
    [0xf2d56790ab41c2a2, 0xfae27299423fb9c3, 0x3695dad7e8858902],
    [0xc428d05aa4751e4c, 0xaa97e14c3c26b886, 0x96842dc95323f5a9],
    [0x9e74d1b791e07e48, 0x775ea264cf55347d, 0xca49f1c05120c9c8],
    [0x8000000000000000, 0x0000000000000000, 0x0000000000000000],
    [0xcecb8f27f4200f3a, 0x0000000000000000, 0x0000000000000000],
    [0xa70c3c40a64e6c51, 0x999090b65f67d924, 0x0000000000000000],
    [0x86f0ac99b4e8dafd, 0x69a028bb3ded71a3, 0xdf9f915627c04e28],
    [0xda01ee641a708de9, 0xe80e6f4820cc9495, 0xd74baad03bc1d8d4],
    [0xb01ae745b101e9e4, 0x5ec05dcff72e7f8f, 0xc04c79ffe3243020],
    [0x8e41ade9fbebc27d, 0x14588f13be847307, 0x23bd6a2059c002f6],
    [0xe5d3ef282a242e81, 0x8f1668c8a86da5fa, 0xf0b5ccf5176ecc7d],
    [0xb9a74a0637ce2ee1, 0x6d953e2bd7173692, 0x88efb0037ac08bdf],
    [0x95f83d0a1fb69cd9, 0x4abdaf101564f98e, 0x0d5a4af7b3a98e48],
    [0xf24a01a73cf2dccf, 0xbc633b39673c8cec, 0x3d9c44cd2f36917d],
    [0xc3b8358109e84f07, 0x0a862f80ec4700c8, 0x02606ea01029dc38],
    [0x9e19db92b4e31ba9, 0x6c07a2c26a8346d1, 0x4944d9f52cd0dec3],
];
const FIRST_POWER: i32 = -297;

/// 5^0 to 5^26, each moved to the left until its first bit is set.
static FIVES: [u64; 27] = {
    let mut fives = [0; 27];
    let mut n = 0;

    while n < 27 {
        let five = 5u64.pow(n as u32);
        fives[n] = five << five.leading_zeros();
        n += 1;
    }

    fives
};

/// The first 128 bits of 10^k, rounded up.
#[inline]
fn power_of_10(k: i32) -> (u64, u64) {
    // Most numbers need one of these, which has only zeros after its first 64 bits.
    if let Some(five) = usize::try_from(k).ok().and_then(|k| FIVES.get(k)) {
        return (*five, 0);
    }

    let place = (k - FIRST_POWER) as u32;
    let [a, b, c] = POWERS[(place / 27) as usize];
    let factor = u128::from(FIVES[(place % 27) as usize]);
    let low = u128::from(c) * factor;
    let middle = u128::from(b) * factor + (low >> 64);
    let high = u128::from(a) * factor + (middle >> 64);
    let (mut top, mut rest) = (high, middle as u64);

    // Both factors have their first bit set, so at most one is missing.
    if top >> 127 == 0 {
        top = top << 1 | u128::from(rest >> 63);
        rest <<= 1;
    }

    let top = top + u128::from(rest != 0 || low as u64 != 0);
    ((top >> 64) as u64, top as u64)
}

/// The number that is nearest to the digits with a point before the last `decimals` of them.
/// `None` if this isn't exact enough to tell, or too close to the middle of two numbers.
#[inline]
pub fn nearest(digits: u64, decimals: usize) -> Option<f64> {
    if digits == 0 || decimals > 250 {
        return None;
    }

    // Both factors have their first bit set now, and are whole numbers times a power of two.
    let k = -(decimals as i32);
    let (high, low) = power_of_10(k);
    let zeros = digits.leading_zeros();
    let digits = u128::from(digits << zeros);
    let product = digits * u128::from(high) + (digits * u128::from(low) >> 64);
    let (top, rest) = ((product >> 64) as u64, product as u64);

    // The power was rounded up, so the last bit of the product can be one too large. That only
    // matters if all bits after `top` are 0.
    if rest == 0 {
        return None;
    }

    // 53 bits are the number, and the next one says whether to round it up.
    let extra = 11 - top.leading_zeros();
    let whole = (top >> extra) + (top >> (extra - 1) & 1);
    let power = (k * 1_741_647 >> 19) + 1 + extra as i32 - zeros as i32;
    Some(whole as f64 * f64::from_bits(((power + 1023) as u64) << 52))
}

/// What `exact` finds, for a number of 53 bits that isn't near to the next smaller one. Both
/// ends of what is read as it are equally far away then, so one product is enough, not three.
/// `None` if the last bits, which can be wrong, would matter. They seldom do.
#[inline]
fn quick(whole: u64, power: i32) -> Option<(u64, i32)> {
    if whole < 1 << 52 {
        return None;
    }

    let k = (power * 1_262_611) >> 22;
    let shift = power + ((-k * 1_741_647) >> 19) + 1;
    let (high, low) = power_of_10(-k);
    let x = u128::from(whole << shift);
    let product = u128::from(high) * x + (u128::from(low) * x >> 64);
    let (digits, after) = ((product >> 64) as u64, product as u64);

    // How far it is from the last number that ends with a 0, and from both ends, in steps of
    // 2^-60. No sum of them is wrong by more than three steps.
    const ONE: u64 = 1 << 60;
    let last = digits % 10;
    let rest = last * ONE + (after >> 4);
    let to_end = high >> (5 - shift);
    let is_close = |a: u64, b: u64| a.wrapping_sub(b).wrapping_add(4) <= 8;

    if is_close(rest, to_end) || is_close(rest + to_end, 10 * ONE) || is_close(after >> 4, ONE / 2) {
        return None;
    }

    // One digit less is enough if a number that ends with a 0 is between the ends.
    let digits = if rest < to_end {
        digits - last
    } else if rest + to_end > 10 * ONE {
        digits - last + 10
    } else {
        digits + (after >> 63)
    };
    // It has 16 digits or 17.
    Some(if digits < TENS[16] { (10 * digits, k + 16) } else { (digits, k + 17) })
}

/// The shortest digits for `whole * 2^power`, with zeros behind them up to `DIGITS`, and how
/// many of them are before the point.
#[cold]
#[inline(never)]
fn exact(whole: u64, power: i32, is_near: bool) -> (u64, i32) {
    let (digits, power) = shortest(whole, power, is_near);
    let size = digits_of(digits);
    (digits * TENS[DIGITS - size], size as i32 + power)
}

/// The shortest digits, and the power of 10 of the last one, for `whole * 2^power`.
/// `is_near` says that the next smaller number is only half as far away as the next
/// larger one.
#[inline]
fn shortest(whole: u64, power: i32, is_near: bool) -> (u64, i32) {
    // floor(log10(2^power)), or of three quarters of that.
    let k = (power * 1_262_611 - if is_near { 524_031 } else { 0 }) >> 22;
    let shift = power + ((-k * 1_741_647) >> 19) + 1;
    let (high, low) = power_of_10(-k);

    // Four times the number, and both ends of what is read as it, divided by 10^k. The
    // last bit says whether something was cut off.
    let scaled = |x: u64| {
        let x = u128::from(x << shift);
        let y = u128::from(high) * x + ((u128::from(low) * x) >> 64);
        (y >> 64) as u64 | u64::from(y as u64 > 1)
    };
    let is_odd = whole & 1;
    let number = scaled(4 * whole);
    let from = scaled(4 * whole - 2 + u64::from(is_near)) + is_odd;
    let to = scaled(4 * whole + 2) - is_odd;
    let digits = number / 4;

    // Is there one with a digit less?
    if digits >= 10 {
        let fewer = digits / 10;
        let (is_below, is_above) = (from <= 40 * fewer, 40 * fewer + 40 <= to);

        if is_below != is_above {
            return (fewer + u64::from(is_above), k + 1);
        }
    }

    let (is_below, is_above) = (from <= 4 * digits, 4 * digits + 4 <= to);
    let is_up = if is_below != is_above { is_above } else { number >= 4 * digits + 2 };
    (digits + u64::from(is_up), k)
}
