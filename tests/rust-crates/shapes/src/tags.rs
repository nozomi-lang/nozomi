//! Types made from all that can be made into a text, as the `Span` of `ratatui`: some keep the text
//! that they are lent, others own theirs.

use std::borrow::Cow;

#[derive(Debug, Clone)]
pub struct Tag<'a> {
    pub text: Cow<'a, str>,
}

impl<'a, T> From<T> for Tag<'a>
where
    T: Into<Cow<'a, str>>,
{
    fn from(text: T) -> Self {
        Tag { text: text.into() }
    }
}

#[derive(Debug, Clone)]
pub struct Stamp {
    pub text: String,
}

impl<Text: Into<String>> From<Text> for Stamp {
    fn from(text: Text) -> Self {
        Stamp { text: text.into() }
    }
}
