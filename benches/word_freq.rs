use std::collections::HashMap;
use std::io::{self, BufWriter, Write};

fn main() {
    let path = std::env::args().nth(1).expect("expected input file path");
    let text = std::fs::read_to_string(&path).expect("failed to read input").to_lowercase();
    let mut counts: HashMap<&str, u32> = HashMap::new();
    for word in text.split_whitespace() {
        *counts.entry(word).or_insert(0) += 1;
    }
    let mut pairs: Vec<(&str, u32)> = counts.into_iter().collect();
    pairs.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let mut out = BufWriter::new(io::stdout().lock());
    for (word, n) in pairs.into_iter().take(20) {
        writeln!(out, "{n:>7}  {word}").unwrap();
    }
}
