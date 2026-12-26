use std::collections::HashMap;

fn main() {
    let size = 3_000_000u64;
    let mut map = HashMap::new();
    let mut random = Random(42);
    for i in 0..size {
        map.insert(random.next() >> 20, i);
    }
    let mut sum = 0;
    random = Random(42);
    for _ in 0..size {
        let state = random.next();
        if let Some(value) = map.get(&(state >> 20)) {
            sum += value;
        }
        if map.contains_key(&(state >> 19)) {
            sum += 1;
        }
    }
    println!("{sum} {}", map.len());
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0
    }
}
