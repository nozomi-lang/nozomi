//! What a handler gets can be a part of the state, which says itself how it is made from the whole.

use crate::{FromPath, Reply};
use std::ops::Deref;

pub trait Part<S> {
    fn part(whole: &S) -> Self;
}
impl<T: Clone> Part<T> for T {
    fn part(whole: &T) -> T {
        whole.clone()
    }
}

pub struct Given<T>(pub T);

impl<S, T: Part<S>> FromPath<S> for Given<T> {
    fn from_path(_: &str, state: &S) -> Result<Self, Reply> {
        Ok(Given(T::part(state)))
    }
}
impl<T> Deref for Given<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
