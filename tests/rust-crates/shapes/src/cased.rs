//! Functions that change a text, or its letters where they are.

/// Adds a mark at the end, and gives back the text before it.
pub fn marked(text: &mut String) -> &str {
    text.push('.');
    &text[..text.len() - 1]
}

pub fn longest(texts: &mut Vec<String>) -> Option<&String> {
    texts.sort();
    texts.iter().max_by_key(|text| text.len())
}
