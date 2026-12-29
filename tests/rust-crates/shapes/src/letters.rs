//! What a letter has in lists, and what can be done with those.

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
