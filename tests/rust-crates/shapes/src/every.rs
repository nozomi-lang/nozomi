//! A derive that is called differently from its trait.

#[doc(hidden)]
pub use shapes_derive::Every;

/// What `Every` gives a type.
pub trait IntoEvery: Sized {
    type Every: Iterator<Item = Self> + Clone;
    fn every() -> Self::Every;
}
/// Its result is what the macro says.
pub fn all_like<T: IntoEvery>(_one: &T) -> T::Every {
    T::every()
}
