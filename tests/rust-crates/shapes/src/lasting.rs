//! Results that keep a borrow, with each way that Rust has to say so.

/// What has a name.
pub trait Named {
    fn name(&self) -> String;
}

impl Named for String {
    fn name(&self) -> String {
        self.clone()
    }
}

impl Named for &str {
    fn name(&self) -> String {
        self.to_string()
    }
}

/// A text of someone else.
#[derive(Clone, Copy, Debug)]
pub struct Quote<'a>(pub &'a str);

impl<'a> Quote<'a> {
    pub fn new(text: &'a str) -> Quote<'a> {
        Quote(text)
    }

    pub fn text(&self) -> &'a str {
        self.0
    }

    /// What it says, or this if that is nothing.
    pub fn or(&self, other: &'a str) -> Quote<'_> {
        if self.0.is_empty() { Quote(other) } else { *self }
    }

    /// The same one, for as long as the other text is there.
    pub fn beside(&'a self, _other: &'a str) -> &'a Quote<'a> {
        self
    }
}

/// Texts that can be lent to themselves.
#[derive(Debug, Default)]
pub struct Pile<'a> {
    texts: Vec<&'a str>,
}

impl<'a> Pile<'a> {
    pub fn new(first: &'a str) -> Pile<'a> {
        Pile { texts: vec![first] }
    }

    pub fn len(&self) -> usize {
        self.texts.len()
    }

    /// Puts its first text on it once more.
    pub fn double(&'a mut self) -> usize {
        let first = self.texts[0];
        self.texts.push(first);
        self.texts.len()
    }

    /// The letters of this mark, which is gone after that.
    pub fn letters(&mut self, mark: Mark<'_>) -> Box<dyn Iterator<Item = char>> {
        let letters: Vec<char> = mark.0.chars().skip(self.texts.len()).collect();
        Box::new(letters.into_iter())
    }
}

/// A text that it still looks at when it goes.
pub struct Mark<'a>(&'a str);

impl<'a> Mark<'a> {
    pub fn new(text: &'a str) -> Mark<'a> {
        Mark(text)
    }
}

impl Drop for Mark<'_> {
    fn drop(&mut self) {
        assert!(!self.0.is_empty());
    }
}

/// In edition 2024, this has the lifetime of `text`.
pub fn upper(text: &str) -> impl Named {
    text.to_uppercase()
}

/// This has no lifetime.
pub fn lower(text: &str) -> impl Named + use<> {
    text.to_lowercase()
}

/// The longer one of the two, for as long as the first text is there.
pub fn longer<'a, 'b: 'a>(one: Quote<'a>, other: Quote<'b>) -> Quote<'a> {
    if one.0.len() < other.0.len() { other } else { one }
}

/// Any value with a name, in a box.
pub fn boxed<'a, T: Named + 'a>(item: T) -> Box<dyn Named + 'a> {
    Box::new(item)
}

/// The same quote. The only lifetime that the function has is written twice.
pub fn again<'a>(quote: &'a Quote<'a>) -> Quote<'_> {
    *quote
}

/// The letters of any value's name, with the value there for as long.
pub fn spelled(item: &impl Named) -> impl Iterator<Item = char> {
    let letters: Vec<char> = item.name().chars().collect();
    letters.into_iter()
}

/// A function that has the text.
pub fn counted<'a>(text: &'a str) -> impl Fn() -> usize + 'a {
    move || text.len()
}

/// A function that only one thread can call at a time.
pub fn greeter() -> Box<dyn Fn() -> String> {
    Box::new(|| "hello".into())
}

/// The letters of the first that the second has too. Both are iterators of one type.
pub fn shared<I: IntoIterator<Item = char>>(one: I, other: I) -> String {
    let other: Vec<char> = other.into_iter().collect();
    one.into_iter().filter(|c| other.contains(c)).collect()
}

/// Is it this text? It only takes texts that are there as long as the function.
pub fn same<'a>(text: &'a str) -> impl Fn(&'a str) -> bool {
    move |other| text == other
}

/// The same for any text.
pub fn same_as_any(text: &str) -> impl for<'b> Fn(&'b str) -> bool + use<'_> {
    move |other| text == other
}

/// Takes the letters out of one text, and says in the other how many there were.
pub fn drained<'a>(from: &'a mut String, log: &mut String) -> Box<dyn Iterator<Item = char> + 'a> {
    log.push_str(&from.len().to_string());
    Box::new(from.drain(..))
}
