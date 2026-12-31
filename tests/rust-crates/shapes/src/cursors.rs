//! Functions that move what they get on in a text or in a list, as parsers do.

pub fn skip_spaces(input: &mut &str) {
    *input = input.trim_start();
}

/// The letters up to the next space, which `input` then starts with.
pub fn word<'a>(input: &mut &'a str) -> &'a str {
    let end = input.find(' ').unwrap_or(input.len());
    let (word, rest) = input.split_at(end);
    *input = rest;
    word
}

pub fn number(input: &mut &str) -> Result<u32, String> {
    let end = input.find(|c: char| !c.is_ascii_digit()).unwrap_or(input.len());
    let (digits, rest) = input.split_at(end);
    let number = digits.parse().map_err(|e| format!("{digits:?}: {e}"))?;
    *input = rest;
    Ok(number)
}

pub fn byte(input: &mut &[u8]) -> Option<u8> {
    let (first, rest) = input.split_first()?;
    *input = rest;
    Some(*first)
}

/// The first `count` items.
pub fn take<'a, T>(input: &mut &'a [T], count: usize) -> &'a [T] {
    let (taken, rest) = input.split_at(count.min(input.len()));
    *input = rest;
    taken
}

/// Goes on in another text.
pub fn go_on_in<'a>(input: &mut &'a str, other: &'a str) {
    *input = other;
}

pub struct Lines {
    pub seen: usize,
}

impl Lines {
    pub fn new() -> Self {
        Self { seen: 0 }
    }

    pub fn next<'a>(&mut self, input: &mut &'a str) -> Option<&'a str> {
        if input.is_empty() {
            return None;
        }

        let (line, rest) = input.split_once('\n').unwrap_or((*input, ""));
        *input = rest;
        self.seen += 1;
        Some(line)
    }
}
