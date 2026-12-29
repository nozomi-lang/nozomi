//! What a letter has in lists, and what can be done with those.

/// It has no `Clone`.
#[derive(Debug, PartialEq)]
pub struct Line<'a> {
    pub name: &'a str,
    pub value: &'a str,
}
#[derive(Debug)]
pub struct Letter<'a> {
    pub lines: Vec<Line<'a>>,
    pub stamps: Vec<Stamp>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Stamp(pub u8);

pub fn letter(text: &str) -> Letter<'_> {
    let lines = text.lines().filter_map(|l| l.split_once(": ")).map(|(name, value)| Line { name, value });
    Letter { lines: lines.collect(), stamps: vec![Stamp(3), Stamp(4)] }
}

/// It is there for the list itself.
pub trait Lines {
    fn first_of(&self, name: &str) -> Option<String>;
}
impl Lines for [Line<'_>] {
    fn first_of(&self, name: &str) -> Option<String> {
        self.iter().find(|l| l.name == name).map(|l| l.value.to_string())
    }
}
pub fn longest<'a>(lines: &[Line<'a>]) -> &'a str {
    lines.iter().map(|l| l.value).max_by_key(|v| v.len()).unwrap_or("")
}
pub fn price(stamps: &[Stamp]) -> u32 {
    stamps.iter().map(|s| s.0 as u32).sum()
}
pub fn all_stamps(stamps: &Vec<Stamp>) -> usize {
    stamps.len()
}

/// Text that is lent or owned, as `MaybeString` of lettre.
#[derive(Debug, Clone, PartialEq)]
pub struct Content(Vec<u8>);
impl From<String> for Content {
    fn from(text: String) -> Self {
        Content(text.into_bytes())
    }
}
impl From<Vec<u8>> for Content {
    fn from(bytes: Vec<u8>) -> Self {
        Content(bytes)
    }
}
pub trait IntoContent {
    fn into_content(self) -> Content;
}
impl<T: Into<Content>> IntoContent for T {
    fn into_content(self) -> Content {
        self.into()
    }
}
pub fn page<T: IntoContent>(body: T) -> usize {
    body.into_content().0.len()
}
pub fn cover<T: Into<Content>>(body: T) -> usize {
    body.into().0.len()
}
pub fn covers<T: Into<Content>>(bodies: impl IntoIterator<Item = T>) -> usize {
    bodies.into_iter().map(|b| b.into().0.len()).sum()
}
/// Only a `String` has it.
pub trait Signed {
    fn sign(self) -> String;
}
impl Signed for String {
    fn sign(self) -> String {
        self + "!"
    }
}
pub fn signed(text: impl Signed) -> String {
    text.sign()
}
