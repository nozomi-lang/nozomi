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

/// One item of each in turn, as itertools' `Interleave`.
pub struct InTurn<I, J> {
    a: I,
    b: J,
    is_b: bool,
}
impl<I, J> Iterator for InTurn<I, J>
where
    I: Iterator,
    J: Iterator<Item = I::Item>,
{
    type Item = I::Item;
    fn next(&mut self) -> Option<I::Item> {
        self.is_b = !self.is_b;

        match self.is_b {
            true => self.a.next().or_else(|| self.b.next()),
            false => self.b.next().or_else(|| self.a.next()),
        }
    }
}

pub fn in_turn<I, J>(a: I, b: J) -> InTurn<I::IntoIter, J::IntoIter>
where
    I: IntoIterator,
    J: IntoIterator<Item = I::Item>,
{
    InTurn { a: a.into_iter(), b: b.into_iter(), is_b: false }
}

pub trait InTurnExt: Iterator {
    fn in_turn_with<J>(self, other: J) -> InTurn<Self, J::IntoIter>
    where
        Self: Sized,
        J: IntoIterator<Item = Self::Item>,
    {
        InTurn { a: self, b: other.into_iter(), is_b: false }
    }
}
impl<I: Iterator> InTurnExt for I {}
