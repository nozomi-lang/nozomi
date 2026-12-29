//! What needs the usual value of a type, and derives that write it.
pub use shapes_derive::{Emptied, Filled};

pub trait Emptied {
    fn emptied(self) -> Self
    where
        Self: Default,
    {
        Self::default()
    }
}
/// What is in it, or the usual one.
pub fn or_usual<T: Default>(of: Option<T>) -> T {
    of.unwrap_or_default()
}
/// Takes text that is shared, and not a shared `String`.
pub fn shared_length(text: std::sync::Arc<str>) -> usize {
    text.len()
}
