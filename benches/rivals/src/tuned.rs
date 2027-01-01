//! The programs in `benches/` as one would write them in Rust if their speed matters.

use crate::{ArgRace, Race, Random, graph_arena};
use compact_str::{CompactString, format_compact};
use memchr::memmem;
use std::collections::BinaryHeap;
use std::fmt::Write;

pub fn races() -> Vec<Race> {
    vec![
        ("characters", "with_capacity", characters),
        ("fannkuch", "clone_from", fannkuch),
        ("format", "itoa", format_numbers),
        ("graph_arena", "itoa", graph_arena::itoa),
        ("heap_text", "compact_str", heap_text),
        ("many_texts", "compact_str", many_texts),
        ("search", "memchr", search),
        ("texts", "itoa", texts),
        ("trees", "bumpalo", trees),
        ("vector_push", "one Vec", vector_push),
        ("write_floats", "zmij", write_floats),
    ]
}

pub fn arg_races() -> Vec<ArgRace> {
    vec![("read_floats", "fast-float2", read_floats)]
}

fn characters() {
    let text = "Ada wrote the first program. Žofia read it, über-carefully. ".repeat(10_000);
    let mut vowels = 0;
    let mut out = String::with_capacity(text.len());
    for _ in 0..30 {
        out.clear();
        for c in text.chars() {
            if matches!(c, 'a' | 'e' | 'i' | 'o' | 'u') {
                vowels += 1;
                out.push('*');
            } else {
                out.push(c);
            }
        }
    }
    println!("{vowels} {}", out.len());
}

/// The plain program, and the cards are one list that is used again.
fn fannkuch() {
    const SIZE: usize = 10;
    let mut order: Vec<usize> = (0..SIZE).collect();
    let mut cards = order.clone();
    let mut count = [0; SIZE];
    let (mut most, mut sum, mut round, mut left) = (0, 0i64, 0usize, SIZE);
    'all: loop {
        while left != 1 {
            count[left - 1] = left;
            left -= 1;
        }
        cards.clone_from(&order);
        let mut flips = 0;
        while cards[0] != 0 {
            let (mut low, mut high) = (0, cards[0]);
            while low < high {
                cards.swap(low, high);
                low += 1;
                high -= 1;
            }
            flips += 1;
        }
        most = most.max(flips);
        sum += if round % 2 == 0 { flips as i64 } else { -(flips as i64) };
        loop {
            if left == SIZE {
                break 'all;
            }
            order[..=left].rotate_left(1);
            count[left] -= 1;
            if count[left] > 0 {
                break;
            }
            left += 1;
        }
        round += 1;
    }
    println!("{sum} {most}");
}

fn format_numbers() {
    let (mut first, mut second) = (itoa::Buffer::new(), itoa::Buffer::new());
    let mut row = String::new();
    let (mut length, mut sum) = (0, 0);
    for i in 0..2_000_000u32 {
        row.clear();
        row.push_str(first.format(i));
        row.push(',');
        row.push_str(second.format(i * 7 % 1000));
        write!(row, ",{:.2}", i as f64 / 8.0).unwrap();
        length += row.len();
        sum += first.format(i).parse::<u64>().unwrap_or(0);
    }
    println!("{length} {sum}");
}

/// The texts have at most 21 bytes, and up to 24 fit without a piece of memory.
fn heap_text() {
    let mut random = Random(42);
    let mut total = 0;
    for _ in 0..10 {
        let texts = (0..50_000).map(|_| format_compact!("order number {}", random.next() >> 40));
        let mut heap: BinaryHeap<CompactString> = texts.collect();
        let mut place = 0;
        while let Some(text) = heap.pop() {
            place += 1;
            total += text.len() * place;
        }
    }
    println!("{total}");
}

fn many_texts() {
    let words: Vec<CompactString> = (0..2_000_000).map(|i| format_compact!("word {}", i % 1000)).collect();
    println!("{}", words.iter().map(|word| word.len()).sum::<usize>());
}

fn search() {
    let mut text = "2026-12-24 10:15:03 request served in 12 ms, 200 OK\n".repeat(80_000);
    text.push_str("2026-12-24 10:15:04 disk full\n");
    let bytes = text.as_bytes();
    let [full, panicked, served] = ["disk full", "panicked", "served"].map(memmem::Finder::new);
    let mut sum = 0;
    for _ in 0..12 {
        sum += full.find(bytes).unwrap_or(0);
        sum += memchr::memchr_iter(b'\n', bytes).count();
        let (mut replaced, mut last) = (String::with_capacity(text.len()), 0);
        for at in served.find_iter(bytes) {
            replaced.push_str(&text[last..at]);
            replaced.push_str("done");
            last = at + "served".len();
        }
        replaced.push_str(&text[last..]);
        sum += replaced.len();
        sum += panicked.find(bytes).is_some() as usize;
    }
    println!("{sum} {}", memchr::memchr_iter(b' ', bytes).count() + 1);
}

fn texts() {
    let mut text = String::new();
    let mut ends: Vec<u32> = Vec::with_capacity(2_000_000);
    let mut digits = itoa::Buffer::new();
    for i in 0..2_000_000u32 {
        text.push_str("word ");
        text.push_str(digits.format(i % 1000));
        ends.push(text.len().try_into().unwrap());
    }
    let word = |i: usize| {
        let start = if i == 0 { 0 } else { ends[i - 1] };
        &text[start as usize..ends[i] as usize]
    };
    let bytes: usize = (0..ends.len()).map(|i| word(i).len()).sum();
    println!("{} {} {}", ends.len(), bytes, word(ends.len() - 1));
}

enum Tree<'a> {
    Leaf,
    Node(&'a Tree<'a>, &'a Tree<'a>),
}

/// All trees of a round are in one piece of memory, which goes away at once.
fn trees() {
    fn grow(memory: &bumpalo::Bump, depth: u32) -> &Tree<'_> {
        memory.alloc(if depth == 0 { Tree::Leaf } else { Tree::Node(grow(memory, depth - 1), grow(memory, depth - 1)) })
    }
    fn count(tree: &Tree) -> u64 {
        match tree {
            Tree::Leaf => 1,
            Tree::Node(left, right) => 1 + count(left) + count(right),
        }
    }
    let long = bumpalo::Bump::new();
    let kept = grow(&long, 18);
    let mut short = bumpalo::Bump::new();
    let mut sum = 0;
    for _ in 0..40 {
        sum += count(grow(&short, 14));
        short.reset();
    }
    println!("{sum} {}", count(kept));
}

/// The memory of the list stays for the next round.
fn vector_push() {
    let mut items = Vec::new();
    let mut sum = 0;
    for round in 0..100u64 {
        items.clear();
        items.extend((0..1_000_000).map(|i| i ^ round));
        sum += items[items.len() - 1];
    }
    println!("{sum}");
}

fn write_floats() {
    let half = 500_000;
    let mut random = Random(157);
    let number = |i: usize| {
        let random = random.next();
        let size = if i < half {
            (10_000_001 + (random >> 20) % 1_790_000_000) as f64 / 10_000_000.0
        } else {
            (35_184_372_088_833 + (random >> 11) % 8_972_000_000_000_000) as f64 / 35_184_372_088_832.0
        };
        if i % 2 == 0 { -size } else { size }
    };
    let numbers: Vec<f64> = (0..half * 2).map(number).collect();
    let mut text = String::new();
    let mut digits = zmij::Buffer::new();
    for number in &numbers {
        let digits = digits.format_finite(*number);
        text.push_str(digits.strip_suffix(".0").unwrap_or(digits));
        text.push('\n');
    }
    println!("{text}");
}

fn read_floats(args: &[String]) {
    let text = std::fs::read(&args[0]).expect("failed to read input");
    let lines = text.strip_suffix(b"\n").unwrap_or(&text).split(|byte| *byte == b'\n');
    let numbers: Vec<f64> = lines.map(|line| fast_float2::parse(line).unwrap()).collect();
    let all = numbers
        .iter()
        .fold(0i64, |all, number| all.wrapping_mul(1_000_003).wrapping_add((number * 4503599627370496.0) as i64));
    println!("{} {all}", numbers.len());
}
