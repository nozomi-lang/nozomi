//! A type with fields and methods of the same names, and a trait for every
//! type with another trait.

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

pub trait Styled {
    type Item;
    fn with(self, style: Style) -> Self::Item;
}

impl Styled for Style {
    type Item = Style;
    fn with(self, style: Style) -> Style {
        Style { bold: self.bold || style.bold, fg: style.fg.or(self.fg) }
    }
}

#[derive(Clone, Debug)]
pub struct Text {
    pub words: String,
    pub style: Style,
}

impl Styled for &str {
    type Item = Text;
    fn with(self, style: Style) -> Text {
        Text { words: self.to_string(), style }
    }
}

/// `T` follows from the bound.
pub trait Stylize<T> {
    fn bold(self) -> T;
    fn green(self) -> T;
}

impl<T, U: Styled<Item = T>> Stylize<T> for U {
    fn bold(self) -> T {
        self.with(Style { bold: true, ..Style::new() })
    }
    fn green(self) -> T {
        self.with(Style::new().fg(Color::Green))
    }
}
impl Styled for String {
    type Item = Text;
    fn with(self, style: Style) -> Text {
        Text { words: self, style }
    }
}

/// Keeps a text, or a borrow of one.
#[derive(Clone, Debug)]
pub struct Line<'a> {
    pub text: std::borrow::Cow<'a, str>,
}

impl From<String> for Line<'_> {
    fn from(text: String) -> Self {
        Line { text: text.into() }
    }
}

impl<'a> From<&'a str> for Line<'a> {
    fn from(text: &'a str) -> Self {
        Line { text: text.into() }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Frame<'a> {
    titles: Vec<Line<'a>>,
}

impl<'a> Frame<'a> {
    /// As `Row::new` of `ratatui` takes its cells.
    pub fn of<T>(titles: T) -> Self
    where
        T: IntoIterator,
        T::Item: Into<Line<'a>>,
    {
        Frame { titles: titles.into_iter().map(Into::into).collect() }
    }
    pub fn title<T: Into<Line<'a>>>(mut self, title: T) -> Self {
        self.titles.push(title.into());
        self
    }
    pub fn shown(&self) -> String {
        let is_lent = |t: &Line| matches!(t.text, std::borrow::Cow::Borrowed(_));
        self.titles.iter().map(|t| format!("{}{}", t.text, if is_lent(t) { " (lent)" } else { "" })).collect::<Vec<_>>().join(", ")
    }
}

/// Nothing can go wrong here, as with the screen for tests of `ratatui`.
pub fn width_of(text: &str) -> Result<usize, std::convert::Infallible> {
    Ok(text.len())
}
