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
