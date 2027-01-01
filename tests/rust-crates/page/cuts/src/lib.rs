//! The parser that an example in `docs/rust-crates.md` uses.

pub fn word<'a>(input: &mut &'a str) -> &'a str {
    let (word, rest) = input.split_at(input.find(' ').unwrap_or(input.len()));
    *input = rest;
    word
}
