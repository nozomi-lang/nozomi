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
