//! Functions that take a text only as a `&str`, and give parts of it back, as in `nom`.

pub trait Input: Sized {
    fn cut(self, is_in: impl Fn(char) -> bool) -> (Self, Self);
    fn is_done(&self) -> bool;
}

impl<'a> Input for &'a str {
    fn cut(self, is_in: impl Fn(char) -> bool) -> (Self, Self) {
        let end = self.find(|c| !is_in(c)).unwrap_or(self.len());
        self.split_at(end)
    }
    fn is_done(&self) -> bool {
        self.is_empty()
    }
}

impl<'a> Input for &'a [u8] {
    fn cut(self, is_in: impl Fn(char) -> bool) -> (Self, Self) {
        let end = self.iter().position(|b| !is_in(*b as char)).unwrap_or(self.len());
        self.split_at(end)
    }
    fn is_done(&self) -> bool {
        self.is_empty()
    }
}

/// What is left, and the digits.
pub fn digits<I: Input>(input: I) -> Result<(I, I), String> {
    let (found, rest) = input.cut(|c| c.is_ascii_digit());
    if found.is_done() {
        Err("no digits".into())
    } else {
        Ok((rest, found))
    }
}

pub fn spaces<I: Input>(input: I) -> I {
    input.cut(|c| c == ' ').1
}

/// As `take` of `nom`: a function that wants the text.
pub fn leading<I: Input>(most: u32) -> impl Fn(I) -> (I, I) {
    move |input| {
        let left = std::cell::Cell::new(most);
        let (found, rest) = input.cut(|_| left.replace(left.get().saturating_sub(1)) > 0);
        (rest, found)
    }
}
