use std::collections::HashMap;

fn main() {
    let (mut keys, mut others) = (Vec::new(), Vec::new());
    for i in 0..50_000u32 {
        let n = i.wrapping_mul(2654435761) % 1000003;
        keys.push(format!("user-{n}"));
        others.push(format!("guest-{n}"));
    }
    let mut map = HashMap::new();
    for (i, key) in keys.iter().enumerate() {
        map.insert(key.clone(), i as u32);
    }
    let mut sum = 0;
    for _ in 0..40 {
        for key in &keys {
            if let Some(value) = map.get(key) {
                sum += *value as usize;
            }
        }
        for key in &others {
            if map.contains_key(key) {
                sum += 1;
            }
        }
    }
    println!("{sum} {}", map.len());
}
