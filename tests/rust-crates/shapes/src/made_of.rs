//! What a function takes says what the numbers in a call are, or that a list has to be lent.

pub struct Color(pub u8, pub u8, pub u8);

impl From<(u8, u8, u8)> for Color {
    fn from((r, g, b): (u8, u8, u8)) -> Color {
        Color(r, g, b)
    }
}

impl From<&str> for Color {
    fn from(name: &str) -> Color {
        Color(name.len() as u8, 0, 0)
    }
}

pub fn bright(color: impl Into<Color>) -> u32 {
    let Color(r, g, b) = color.into();
    r as u32 + g as u32 + b as u32
}

/// Several kinds of numbers can become one.
pub struct Size(pub u64);

impl From<u16> for Size {
    fn from(n: u16) -> Size {
        Size(n.into())
    }
}

impl From<u32> for Size {
    fn from(n: u32) -> Size {
        Size(n.into())
    }
}

pub fn wide(size: impl Into<Size>) -> u64 {
    size.into().0
}

pub struct Message<'a>(&'a [u8]);

impl<'a> From<&'a [u8]> for Message<'a> {
    fn from(bytes: &'a [u8]) -> Message<'a> {
        Message(bytes)
    }
}

pub fn sealed<'a>(message: impl Into<Message<'a>>) -> Vec<u8> {
    message.into().0.iter().rev().copied().collect()
}
