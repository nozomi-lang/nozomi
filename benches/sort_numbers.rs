fn main() {
    let mut random = Random(42);
    let mut sum = 0u64;
    for _ in 0..10 {
        let mut numbers = Vec::new();
        for _ in 0..1_000_000 {
            numbers.push(random.next());
        }
        numbers.sort_unstable();
        sum = sum.wrapping_add(numbers[500_000]);
    }
    println!("{sum}");
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0
    }
}
