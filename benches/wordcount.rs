use std::collections::HashMap;

fn sample(size: usize) -> String {
    let words = ["the", "river", "runs", "past", "a", "small", "wooden", "house", "and", "never", "stops", "café"];
    let mut state = 7u32;
    let mut text = String::new();
    for i in 0..size {
        state = state.wrapping_mul(1103515245).wrapping_add(12345);
        text.push_str(words[((state >> 16) % 12) as usize]);
        if state % 5 == 0 {
            text.push_str(&format!("{}", i % 1000));
        }
        text.push(' ');
    }
    text
}

fn main() {
    let text = sample(200_000);
    let mut total = 0;
    let mut counts: HashMap<String, u32> = HashMap::new();
    for _ in 0..10 {
        counts = HashMap::new();
        for word in text.split_whitespace() {
            match counts.get_mut(word) {
                Some(count) => *count += 1,
                None => _ = counts.insert(word.to_string(), 1),
            }
        }
        total += counts.len();
    }
    println!("{total} {}", counts["river"]);
}
