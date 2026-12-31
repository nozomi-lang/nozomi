//! Functions that change a text, or its letters where they are.

pub fn shout(text: &mut str) {
    text.make_ascii_uppercase();
}

/// Changes the first letter, and says what it was.
pub fn capitalize(text: &mut str) -> Option<char> {
    let first = text.chars().next()?;

    if let Some(letter) = text.get_mut(..1) {
        letter.make_ascii_uppercase();
    }

    Some(first)
}

/// Gives back a part of what it changed.
pub fn quiet_word(text: &mut str) -> &str {
    text.make_ascii_lowercase();
    text.split(' ').next().unwrap_or_default()
}

pub fn shout_both(first: &mut str, second: &mut str) -> usize {
    first.make_ascii_uppercase();
    second.make_ascii_uppercase();
    first.len() + second.len()
}

pub async fn shout_later(text: &mut str) -> usize {
    text.make_ascii_uppercase();
    text.len()
}

#[derive(Default)]
pub struct Loud {
    pub times: u32,
}

impl Loud {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply(&mut self, text: &mut str) {
        self.times += 1;
        text.make_ascii_uppercase();
    }
}

/// Adds a mark at the end, and gives back the text before it.
pub fn marked(text: &mut String) -> &str {
    text.push('.');
    &text[..text.len() - 1]
}

pub fn longest(texts: &mut Vec<String>) -> Option<&String> {
    texts.sort();
    texts.iter().max_by_key(|text| text.len())
}
