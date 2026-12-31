//! `runtime/decimals.rs` of built programs, next to what Rust writes.

include!("runtime/decimals.rs");

fn text(x: f64, whole: u64, power: i32, is_near: bool) -> String {
    let number = Decimal::new(whole, power, is_near);
    // Not all zeros, so that a byte that nobody wrote shows.
    let (size, room) = number.size();
    let mut place = vec![MaybeUninit::new(b'?'); room];
    number.write(&mut place);
    let sign = if x < 0.0 { "-" } else { "" };
    // SAFETY: all of them have a value from the start.
    let char = |byte: &MaybeUninit<u8>| unsafe { byte.assume_init() } as char;
    sign.chars().chain(place[..size].iter().map(char)).collect()
}

fn text_64(x: f64) -> String {
    let (bits, exponent) = (x.to_bits() & ((1 << 52) - 1), (x.to_bits() >> 52 & 0x7ff) as i32);
    let first = u64::from(exponent > 0) << 52;
    text(x, bits | first, exponent.max(1) - 1075, bits == 0 && exponent > 1)
}

fn text_32(x: f32) -> String {
    let (bits, exponent) = (u64::from(x.to_bits()) & ((1 << 23) - 1), (x.to_bits() >> 23 & 0xff) as i32);
    let first = u64::from(exponent > 0) << 23;
    text(x.into(), bits | first, exponent.max(1) - 150, bits == 0 && exponent > 1)
}

fn random(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*seed ^ *seed >> 32).wrapping_mul(0xd6e8feb86659fd93)
}

/// Each power of two and its neighbors: where the numbers above and below aren't equally
/// far away, the smallest ones and the largest.
#[test]
fn powers_of_two_are_as_rust_writes_them() {
    for exponent in 0..0x7ff_u64 {
        for rest in [0, 1, 2, (1 << 51), (1 << 52) - 1] {
            let x = f64::from_bits(exponent << 52 | rest);
            assert!(x == 0.0 || text_64(x) == x.to_string(), "{x}");
        }
    }

    for exponent in 0..0xff {
        for rest in [0, 1, 2, (1 << 22), (1 << 23) - 1] {
            let x = f32::from_bits(exponent << 23 | rest);
            assert!(x == 0.0 || text_32(x) == x.to_string(), "{x}");
        }
    }
}

#[test]
fn random_decimals_are_as_rust_writes_them() {
    let mut seed = 192;

    for _ in 0..500_000 {
        let bits = random(&mut seed);
        let few = (bits % 10_000_000_000) as f64 / 10_f64.powi((bits >> 40) as i32 % 12);
        // Exactly in the middle of two decimals with a digit less.
        let tie = (1 << 52 | bits >> 12 | 1) as f64 / 4.0;

        for x in [f64::from_bits(bits), few, tie, -(bits as f64) / 1e19] {
            assert!(x == 0.0 || !x.is_finite() || text_64(x) == x.to_string(), "{x}");
        }

        let x = f32::from_bits(bits as u32);
        assert!(x == 0.0 || !x.is_finite() || text_32(x) == x.to_string(), "{x}");
    }
}

/// Is it found with one product? Then it has to be what three find.
fn is_quick(whole: u64, power: i32) -> bool {
    let found = quick(whole, power);
    assert!(found.is_none_or(|found| found == exact(whole, power, false)), "{whole} * 2^{power}");
    found.is_some()
}

#[test]
fn one_product_finds_the_digits_of_most_decimals() {
    let mut seed = 135;
    let mut found = 0;

    for n in 0..1_000_000 {
        // Of all sizes, and then only of usual ones.
        let power = if n % 2 == 0 { n % 2046 - 1074 } else { n % 100 - 100 };
        found += usize::from(is_quick(1 << 52 | random(&mut seed) >> 12, power));
    }

    // The others have few bits after the point, and are often just in the middle.
    assert!(found > 990_000, "{found}");

    // 1125899906842624.25 is, and what is read as 18014398509481988 ends at …990.
    assert!(!is_quick(1 << 52 | 1, -2) && !is_quick(1 << 52 | 1, 2));
}

/// Is it known? Then it has to be right.
fn is_fixed(x: f64, places: usize) -> bool {
    let Some(number) = Fixed::new(x, places) else { return false };
    let mut place = vec![MaybeUninit::new(b'?'); number.size()];
    number.write(&mut place);
    // SAFETY: as above.
    let text: String = place.iter().map(|byte| unsafe { byte.assume_init() } as char).collect();
    assert_eq!(text, format!("{:.places$}", x.abs()), "{x:?} with {places}");
    true
}

#[test]
fn decimals_of_a_certain_length_are_as_rust_writes_them() {
    let mut seed = 153;
    let mut known = 0;

    for n in 0..300_000 {
        let bits = random(&mut seed);
        let places = n % 20;
        let usual = (bits % 1_000_000_000) as f64 / 10_f64.powi((bits >> 40) as i32 % 8);
        // Exactly in the middle of two decimals: a few eighths, and a half of all sizes.
        let tie = (bits % 100_000) as f64 / 8.0;
        let half = ((bits >> 12 >> (bits % 50)) as f64) + 0.5;
        known += usize::from(is_fixed(usual, n % 7));
        _ = is_fixed(tie, n % 4) && is_fixed(half, n % 2) && is_fixed(f64::from_bits(bits), places);
        _ = is_fixed(-usual, places);
    }

    assert_eq!(known, 300_000, "the usual ones aren't left to Rust");

    for exponent in 0..0x7ff_u64 {
        for rest in [0, 1, (1 << 51), (1 << 52) - 1] {
            (0..=20).for_each(|places| _ = is_fixed(f64::from_bits(exponent << 52 | rest), places));
        }
    }

    assert!([f64::NAN, f64::INFINITY, 1e300].iter().all(|x| !is_fixed(*x, 2)) && !is_fixed(0.5, 20));
}

#[test]
fn whole_numbers_have_the_right_digits() {
    let tens = (0..20).map(|n| 10_u64.pow(n));

    for n in tens.flat_map(|n| [n - 1, n, n + 1, 9 * (n / 10)]).chain([u64::MAX]) {
        let mut place = vec![MaybeUninit::new(b'?'); digits_of(n)];
        write_digits(&mut place, n);
        // SAFETY: as above.
        let text: String = place.iter().map(|byte| unsafe { byte.assume_init() } as char).collect();
        assert_eq!(text, n.to_string());
    }
}

/// Is it known? Then it has to be right.
fn is_read(digits: u64, decimals: usize) -> bool {
    let expected: f64 = format!("{digits}e-{decimals}").parse().unwrap();
    let found = nearest(digits, decimals);
    assert!(found.is_none_or(|x| x.to_bits() == expected.to_bits()), "{digits}e-{decimals}: {found:?}");
    found.is_some()
}

#[test]
fn digits_are_read_as_rust_reads_them() {
    let mut seed = 132;
    let mut known = 0;

    for _ in 0..500_000 {
        let bits = random(&mut seed);
        // As long as a `u64`, and as long as a decimal in a file.
        known += usize::from(is_read(bits, 1 + bits as usize % 250));
        known += usize::from(is_read(bits % 100_000_000_000_000_000, 1 + (bits >> 32) as usize % 20));
        // Exactly in the middle of two numbers.
        assert!(!is_read(1 << 53 | bits >> 11 | 1, 0));
    }

    // Leaving many to Rust would be right too, but slow. These here are whole: `250.0`.
    assert!(known > 990_000, "{known}");

    for digits in [0, 1, 5, 9007199254740993, 9007199254740995, 90071992547409930, 1 << 63, u64::MAX] {
        (0..=260).for_each(|decimals| _ = is_read(digits, decimals));
    }
}
