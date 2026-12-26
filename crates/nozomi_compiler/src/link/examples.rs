//! The examples in doc comments, which `nozomi test` runs. An example is the
//! part of a comment that is indented by four spaces more:
//!
//! ```text
//! /// Adds tax to a price.
//! ///
//! ///     assert add_tax 100 25 == 125
//! val add_tax : u32 -> u32 -> u32
//! ```

use crate::ast::Span;
use std::ops::Range;

/// An example, and the item it is about.
pub(super) struct Example {
    pub about: String,
    pub span: Span,
}

const START: &str = "///     ";

/// Has a file any?
pub fn has_examples(text: &str) -> bool {
    text.lines().any(|line| line.trim_start().starts_with(START))
}

pub(super) fn find(text: &str) -> Vec<Example> {
    let (mut found, mut open, mut at): (Vec<Example>, Option<Span>, usize) = (Vec::new(), None, 0);
    let (mut waiting, mut is_after_gap) = (0, true);

    for line in text.split_inclusive('\n') {
        let (range, doc) = (at..at + line.trim_end().len(), line.trim());
        at += line.len();

        if doc.starts_with(START) && (is_after_gap || open.is_some()) {
            open = Some(open.map_or(range.start, |o| o.start)..range.end);
            continue;
        }

        is_after_gap = doc == "///" || !doc.starts_with("///");

        if doc == "///" {
            continue;
        }

        if let Some(span) = open.take() {
            found.push(Example { about: String::new(), span });
            waiting += 1;
        }

        if !doc.starts_with("///") {
            let first = found.len() - waiting;
            found[first..].iter_mut().for_each(|e| e.about = name(doc));
            waiting = 0;
        }
    }

    if let Some(span) = open {
        found.push(Example { about: String::new(), span });
    }

    found
}

/// `val add_tax : …` is about `add_tax`.
fn name(item: &str) -> String {
    let words = item.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty());
    let is_name = |w: &&str| {
        !["package", "default", "unsafe", "val", "let", "async", "struct", "enum", "trait", "type", "impl"].contains(w)
    };
    words.into_iter().find(is_name).unwrap_or_default().to_lowercase()
}

/// `text` with only the code of the example in it, at the same place.
pub(super) fn alone(text: &str, example: &Range<usize>) -> String {
    let blank = |part: &str| part.bytes().map(|b| if b == b'\n' { '\n' } else { ' ' }).collect::<String>();
    let code = text[example.clone()].split_inclusive('\n').map(|line| match line.split_once("///") {
        Some((before, code)) => format!("{before}   {code}"),
        None => line.to_string(),
    });
    blank(&text[..example.start]) + &code.collect::<String>()
}
