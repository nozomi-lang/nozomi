//! Traits for what is only behind a borrow, which give what owns it.

pub trait Chanted: ToOwned {
    fn chanted(&self) -> Self::Owned;
}

/// Says it as the trait does, not with `String`.
impl Chanted for str {
    fn chanted(&self) -> Self::Owned {
        format!("{self}, {self}!")
    }
}

pub trait Turned: ToOwned {
    fn turned(&self) -> Self::Owned;
}

impl<T: Clone> Turned for [T] {
    fn turned(&self) -> Self::Owned {
        self.iter().rev().cloned().collect()
    }
}
