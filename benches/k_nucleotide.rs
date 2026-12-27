use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

const LETTERS: [char; 4] = ['A', 'C', 'T', 'G'];

/// Much faster for a number than the hash function that Rust comes with.
#[derive(Default)]
struct NumberHasher(u64);

impl Hasher for NumberHasher {
    fn write(&mut self, _: &[u8]) {
        unreachable!("the keys are numbers")
    }

    fn write_u64(&mut self, key: u64) {
        self.0 = key.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 32
    }
}

type Counts = HashMap<u64, u32, BuildHasherDefault<NumberHasher>>;

/// The number of a letter in `LETTERS`: two of its bits, also of a small letter.
fn number(letter: u8) -> u8 {
    letter >> 1 & 3
}

/// The letters of the sequence `THREE`, as numbers.
fn sequence(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut is_inside = false;

    for line in text.lines() {
        if line.starts_with('>') {
            is_inside = line.starts_with(">THREE");
        } else if is_inside {
            out.extend(line.bytes().map(number));
        }
    }

    out
}

/// How often each part of so many letters is there. A key has two bits for each letter.
fn count(sequence: &[u8], size: usize) -> Counts {
    let mut counts = Counts::default();
    let mask = (1 << (2 * size)) - 1;
    let mut key = 0;
    let mut left = size;

    for &letter in sequence {
        key = (key << 2 | letter as u64) & mask;

        if left > 1 {
            left -= 1;
        } else {
            *counts.entry(key).or_insert(0) += 1;
        }
    }

    counts
}

fn name(key: u64, size: usize) -> String {
    (1..=size).map(|i| LETTERS[(key >> (2 * (size - i)) & 3) as usize]).collect()
}

fn print_all(sequence: &[u8], size: usize) {
    let mut rows: Vec<(u32, String)> = count(sequence, size).iter().map(|(&key, &n)| (n, name(key, size))).collect();
    let total = sequence.len() + 1 - size;
    rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    for (n, name) in rows {
        println!("{name} {:.3}", 100.0 * n as f64 / total as f64);
    }

    println!();
}

fn print_one(sequence: &[u8], part: &str) {
    let key = part.bytes().fold(0, |key, letter| key << 2 | number(letter) as u64);
    let counts = count(sequence, part.len());
    println!("{}\t{part}", counts.get(&key).unwrap_or(&0));
}

fn main() {
    let path = std::env::args().nth(1).expect("expected input file path");
    let text = std::fs::read_to_string(&path).expect("failed to read input");
    let sequence = sequence(&text);
    print_all(&sequence, 1);
    print_all(&sequence, 2);

    for part in ["GGT", "GGTA", "GGTATT", "GGTATTTTAATT", "GGTATTTTAATTTATAGT"] {
        print_one(&sequence, part);
    }
}
