//! Lists and texts in a `Cow` or a `Box`, as `encoding_rs` and `quick-xml` give them.

use std::borrow::Cow;

pub struct Attribute<'a> {
    pub name: Box<str>,
    pub value: Cow<'a, [u8]>,
}

pub fn encode(text: &str) -> (Cow<'_, [u8]>, bool) {
    if text.is_ascii() {
        (Cow::Borrowed(text.as_bytes()), false)
    } else {
        (Cow::Owned(text.chars().map(|c| if c.is_ascii() { c as u8 } else { b'?' }).collect()), true)
    }
}

pub fn attribute(text: &str) -> Attribute<'_> {
    Attribute { name: text.to_uppercase().into(), value: encode(text).0 }
}

pub fn numbers() -> Box<[u32]> {
    vec![1, 2, 3].into()
}

pub fn words() -> Box<[String]> {
    vec!["green".to_string(), "black".to_string()].into()
}

pub fn title() -> Box<str> {
    "Tea".into()
}

pub fn titles() -> Vec<Box<str>> {
    vec!["Tea".into(), "Milk".into()]
}

pub fn joined(first: Cow<'_, [u8]>, second: Box<[u8]>) -> Vec<u8> {
    [&first[..], &second[..]].concat()
}

pub fn counted(words: Box<[String]>, title: Box<str>) -> String {
    format!("{title}: {}", words.join(" "))
}
