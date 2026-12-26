//! Prints the lines of a file in the order of their bytes, as `sort` does.

use std::cmp::Ordering;
use std::error::Error;
use std::{env, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let has = |name| args.iter().any(|arg| arg == name);
    let path = args.last().ok_or("usage: sort_lines [--reverse] [--unique] [--numeric] FILE")?;
    let text = fs::read_to_string(path)?;
    if text.is_empty() {
        return Ok(());
    }
    let mut lines: Vec<&str> = text.strip_suffix('\n').unwrap_or(&text).split('\n').collect();

    if has("--numeric") {
        lines = in_order_of_numbers(&lines, has("--unique"));
    } else {
        lines.sort();
        if has("--unique") {
            lines.dedup();
        }
    }
    if has("--reverse") {
        lines.reverse();
    }
    println!("{}", lines.join("\n"));
    Ok(())
}

/// Lines with the same number are in the order of their bytes. If each number should be
/// there only once, the first line that has it stays.
fn in_order_of_numbers<'a>(lines: &[&'a str], unique: bool) -> Vec<&'a str> {
    let mut numbered: Vec<_> = lines.iter().map(|line| (Number::read(line), *line)).collect();
    if unique {
        numbered.sort_by(|a, b| a.0.cmp(&b.0));
        numbered.dedup_by(|a, b| a.0 == b.0);
    } else {
        numbered.sort();
    }
    numbered.into_iter().map(|(_, line)| line).collect()
}

/// The number at the start of a line, digit by digit, so that a long one isn't rounded.
#[derive(Default, PartialEq, Eq)]
struct Number {
    is_negative: bool,
    /// How many digits are before the point.
    size: usize,
    /// Without zeros at both ends: `size` says which number it is.
    digits: Vec<u8>,
}

impl Ord for Number {
    fn cmp(&self, other: &Self) -> Ordering {
        let order = self.size.cmp(&other.size).then_with(|| self.digits.cmp(&other.digits));
        let order = if self.is_negative { order.reverse() } else { order };
        other.is_negative.cmp(&self.is_negative).then(order)
    }
}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Number {
    /// A line without a number counts as 0.
    fn read(line: &str) -> Self {
        let mut number = Number::default();
        let mut has_point = false;
        for (i, byte) in line.trim_start_matches([' ', '\t']).bytes().enumerate() {
            match byte {
                b'-' if i == 0 => number.is_negative = true,
                b'.' if !has_point => has_point = true,
                b'0' if number.digits.is_empty() && !has_point => {}
                b'0'..=b'9' => {
                    number.digits.push(byte);
                    number.size += usize::from(!has_point);
                }
                _ => break,
            }
        }
        while number.digits.last() == Some(&b'0') {
            number.digits.pop();
        }
        number.is_negative &= !number.digits.is_empty();
        number
    }
}
