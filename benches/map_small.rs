use std::collections::HashMap;

fn main() {
    let mut sum = 0;
    for round in 0..400_000u64 {
        let mut map = HashMap::new();
        for i in 0..8 {
            map.insert(round + i * 977, i);
        }
        for i in 0..8 {
            sum += map.get(&(round + i * 977)).copied().unwrap_or(0);
        }
    }
    println!("{sum}");
}
