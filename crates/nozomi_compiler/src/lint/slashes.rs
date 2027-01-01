//! `total // 2` is a division in Python. Here it is `total`, and a comment.

use crate::ast::{Comment, Span};

/// The comments of a file that are nothing but a number or a name, each after code on its line.
pub(crate) fn find<'a>(text: &'a str, file: &Span) -> impl Iterator<Item = Comment> + 'a {
    let (text, start) = (&text[file.clone()], file.start);
    let lines = text.lines().map(move |line| (start + line.as_ptr() as usize - text.as_ptr() as usize, line));
    lines.filter_map(|(at, line)| {
        let (code, word) = line.split_once("//")?;
        let word = word.trim();
        let is_word = !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');

        if !is_word || code.trim().is_empty() {
            return None;
        }

        // A `)` around a value isn't a part of it.
        let value = code.trim_end_matches([' ', '\t', ')']).len();
        Some(Comment { after: at + value..at + code.trim_end().len(), start: at + code.len(), word: word.to_string() })
    })
}
