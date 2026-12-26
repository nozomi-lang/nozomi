use std::collections::HashMap;

fn main() {
    let mut random = Random(42);
    let mut map = HashMap::new();
    for i in 0..100_000u64 {
        map.insert(random.next() >> 20, i);
    }
    let mut sum = 0u64;
    for _ in 0..1000 {
        for (key, value) in &map {
            sum = sum.wrapping_add(key ^ value);
        }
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
