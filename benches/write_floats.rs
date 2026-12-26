use std::fmt::Write;

fn main() {
    let half = 500_000;
    let mut numbers: Vec<f64> = Vec::new();
    let mut random = 157u64;
    for i in 0..half * 2 {
        random = random.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let size = if i < half {
            (10_000_001 + (random >> 20) % 1_790_000_000) as f64 / 10_000_000.0
        } else {
            (35_184_372_088_833 + (random >> 11) % 8_972_000_000_000_000) as f64 / 35_184_372_088_832.0
        };
        numbers.push(if i % 2 == 0 { -size } else { size });
    }
    let mut text = String::new();
    for number in &numbers {
        writeln!(text, "{number}").unwrap();
    }
    println!("{text}");
}
