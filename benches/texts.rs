use std::fmt::Write;

fn main() {
    let mut text = String::new();
    let mut ends = Vec::new();
    for i in 0..2_000_000u32 {
        write!(text, "word {}", i % 1000).unwrap();
        ends.push(u32::try_from(text.len()).unwrap());
    }
    let word = |i: usize| {
        let start = if i == 0 { 0 } else { ends[i - 1] };
        &text[start as usize..ends[i] as usize]
    };
    let bytes: usize = (0..ends.len()).map(|i| word(i).len()).sum();
    println!("{} {} {}", ends.len(), bytes, word(ends.len() - 1));
}
