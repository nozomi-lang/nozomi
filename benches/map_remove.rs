use std::collections::HashMap;

fn main() {
    let (steps, size) = (1_000_000, 1000);
    let mut random = Random(42);
    let keys: Vec<u64> = (0..steps).map(|_| random.next() >> 20).collect();
    let mut map = HashMap::new();
    let mut sum = 0;
    for i in 0..steps {
        map.insert(keys[i], i);
        if i >= size {
            sum += map.remove(&keys[i - size]).unwrap_or(0);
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
