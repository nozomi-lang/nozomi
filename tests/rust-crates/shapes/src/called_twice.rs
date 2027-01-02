//! Functions that give a function, whose types are only known when it is called, as `tag` of `nom`.

use crate::lent_input::Input;

pub trait Starts<T> {
    fn starts(&self, with: T) -> Option<usize>;
}

impl Starts<&str> for &str {
    fn starts(&self, with: &str) -> Option<usize> {
        self.starts_with(with).then_some(with.len())
    }
}

pub trait Wrong<I> {
    fn wrong(at: I) -> Self;
}

#[derive(Debug, PartialEq)]
pub struct Stopped<I> {
    pub at: I,
}

impl<I> Wrong<I> for Stopped<I> {
    fn wrong(at: I) -> Self {
        Stopped { at }
    }
}

impl<I> Wrong<I> for () {
    fn wrong(_: I) -> Self {}
}

pub type Found<I, O, E = Stopped<I>> = Result<(I, O), E>;

/// What is left, and the mark.
pub fn mark<T: Clone, I, E: Wrong<I>>(mark: T) -> impl Fn(I) -> Found<I, I, E>
where
    I: Input + Starts<T>,
{
    move |input| {
        let Some(len) = input.starts(mark.clone()) else { return Err(E::wrong(input)) };
        let left = std::cell::Cell::new(len);
        let (found, rest) = input.cut(|_| left.replace(left.get().saturating_sub(1)) > 0);
        Ok((rest, found))
    }
}

pub fn letter<I: Input, E: Wrong<I>>(letter: char) -> impl FnMut(I) -> Found<I, char, E> {
    move |input| {
        let (found, rest) = input.cut(|c| c == letter);
        if found.is_done() { Err(E::wrong(rest)) } else { Ok((rest, letter)) }
    }
}
