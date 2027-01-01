//! What is still lent when an `await` is over is what the result's type says.

use std::future::Future;

pub struct Line<'a> {
    pub text: &'a str,
}

impl Line<'_> {
    pub fn size(&self) -> usize {
        self.text.len()
    }
}

/// The line that has the word. The word is free again.
pub async fn line_with<'a>(text: &'a str, word: &str) -> Line<'a> {
    Line { text: text.lines().find(|l| l.contains(word)).unwrap_or("") }
}

pub fn first_line<'a>(text: &'a str, skips: &mut Vec<u32>) -> impl Future<Output = Line<'a>> {
    skips.push(1);
    let skip = skips.len();
    async move { Line { text: text.lines().nth(skip).unwrap_or("") } }
}

pub struct Shelf {
    pub names: Vec<String>,
}

impl Shelf {
    pub async fn longest<'a>(&mut self, line: &Line<'a>) -> Line<'a> {
        self.names.push(line.text.to_string());
        Line { text: line.text }
    }
}

/// Adds to the text and gives a copy of it.
pub async fn with_end(text: &mut String, end: &str) -> String {
    text.push_str(end);
    text.clone()
}
