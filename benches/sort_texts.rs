fn main() {
    let mut random = Random(42);
    let mut names: Vec<String> = (0..300_000).map(|_| format!("name {}", (random.next() >> 20) % 1_000_000)).collect();
    names.sort();
    println!("{} {}", names[0], names[150_000]);
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0
    }
}
