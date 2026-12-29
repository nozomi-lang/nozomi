//! What needs the usual value of a type.

/// What is in it, or the usual one.
pub fn or_usual<T: Default>(of: Option<T>) -> T {
    of.unwrap_or_default()
}
