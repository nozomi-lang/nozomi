//! Types that have a trait only if what is in their brackets has it.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cup<T>(pub T);

impl<T: fmt::Display> fmt::Display for Cup<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a cup of {}", self.0)
    }
}

/// It never asks anything of what it is a label for.
#[derive(Debug)]
pub struct Label<T>(pub u32, std::marker::PhantomData<T>);

impl<T> PartialEq for Label<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl<T> Clone for Label<T> {
    fn clone(&self) -> Self {
        Label(self.0, self.1)
    }
}

/// It has none of the traits.
#[derive(Debug)]
pub struct Plain;

pub fn cup<T>(of: T) -> Cup<T> {
    Cup(of)
}
pub fn plain() -> Cup<Plain> {
    Cup(Plain)
}
pub fn label(n: u32) -> Label<Plain> {
    Label(n, std::marker::PhantomData)
}
