//! What the first examples of well-known crates ask for.

#[doc(hidden)]
pub use shapes_derive::Described;

/// What a type says about itself, without a value of it.
pub trait Described {
    fn is_called(name: &str) -> bool {
        std::any::type_name::<Self>().contains(name)
    }
}
impl<T> Described for T {}
