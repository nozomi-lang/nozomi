//! Types and functions that leave something for the call to say.

#[derive(Debug)]
pub struct TooShort;
impl std::fmt::Display for TooShort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("too short")
    }
}
impl std::error::Error for TooShort {}
#[derive(Debug)]
pub struct Wrong(pub String);
impl From<TooShort> for Wrong {
    fn from(e: TooShort) -> Self {
        Wrong(e.to_string())
    }
}
impl std::fmt::Display for Wrong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "wrong: {}", self.0)
    }
}
impl std::error::Error for Wrong {}

/// It fails with any error, as the parsers of `winnow` do.
pub fn first_two<E: From<TooShort>>(text: &str) -> Result<String, E> {
    text.get(..2).map(String::from).ok_or_else(|| TooShort.into())
}

/// A loop over it goes over what its iterator has.
pub struct Ring<T>(Vec<T>);
impl<T> Ring<T> {
    pub fn of(items: Vec<T>) -> Self {
        Ring(items)
    }
}
pub struct RingIter<T>(std::vec::IntoIter<T>);
impl<T> Iterator for RingIter<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        self.0.next()
    }
}
impl<T> IntoIterator for Ring<T> {
    type Item = <RingIter<T> as Iterator>::Item;
    type IntoIter = RingIter<T>;
    fn into_iter(self) -> RingIter<T> {
        RingIter(self.0.into_iter())
    }
}
