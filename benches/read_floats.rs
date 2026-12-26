fn main() {
    let path = std::env::args().nth(1).expect("expected input file path");
    let text = std::fs::read_to_string(&path).expect("failed to read input");
    let mut numbers: Vec<f64> = Vec::new();
    for line in text.lines() {
        numbers.push(line.parse().unwrap());
    }
    println!("{} {}", numbers.len(), fingerprint(&numbers));
}

fn fingerprint(numbers: &[f64]) -> i64 {
    let mut all = 0i64;
    for number in numbers {
        all = all.wrapping_mul(1_000_003).wrapping_add((number * 4503599627370496.0) as i64);
    }
    all
}
