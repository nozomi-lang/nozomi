use std::collections::HashMap;

fn main() {
    let mut random = Random(42);
    let mut keys = Vec::new();
    let mut map = HashMap::new();
    for i in 0..100_000u64 {
        let key = random.next() >> 20;
        keys.push(key);
        map.insert(key, i);
    }
    keys.sort();
    let mut sum = 0;
    for _ in 0..60 {
        for key in &keys {
            if let Some(value) = map.get(key) {
                sum += value;
            }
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
