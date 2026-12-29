//! A derive for `FromStr` of Rust's library, as `strum` has one.

#[doc(hidden)]
pub use shapes_derive::EnumString;

/// No variant is called like this.
#[derive(Debug)]
pub struct NoSuchName;
impl std::fmt::Display for NoSuchName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("there is no such name")
    }
}
