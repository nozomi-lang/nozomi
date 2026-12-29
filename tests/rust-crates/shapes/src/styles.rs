//! A type with fields and methods of the same names.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Color {
    Red,
    Green,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub fg: Option<Color>,
    pub bold: bool,
}

impl Style {
    pub fn new() -> Style {
        Style { fg: None, bold: false }
    }
    pub fn fg(mut self, color: Color) -> Style {
        self.fg = Some(color);
        self
    }
}

/// A field that is a function stays the field.
pub struct Scale {
    pub by: Box<dyn Fn(u32) -> u32>,
}

impl Scale {
    pub fn new() -> Scale {
        Scale { by: Box::new(|n| n * 2) }
    }
    pub fn by(&self, n: u32) -> u32 {
        n * 10
    }
}
