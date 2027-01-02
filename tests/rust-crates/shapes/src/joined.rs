//! Functions that are parsers, and what joins them, as `separated_pair` of `nom`.

use crate::called_twice::{Found, Wrong};
use crate::lent_input::Input;

pub trait Joined<I> {
    type Output;
    type Error: Wrong<I>;

    fn run(&mut self, input: I) -> Found<I, Self::Output, Self::Error>;

    /// What is left doesn't matter.
    fn only(&mut self, input: I) -> Result<Self::Output, Self::Error> {
        self.run(input).map(|found| found.1)
    }

    /// Says nothing about the input.
    fn is_empty(&self) -> bool {
        false
    }
}

impl<I, O, E: Wrong<I>, F: FnMut(I) -> Found<I, O, E>> Joined<I> for F {
    type Output = O;
    type Error = E;

    fn run(&mut self, input: I) -> Found<I, O, E> {
        self(input)
    }
}

impl<I, O, E: Wrong<I>> Joined<I> for Box<dyn Joined<I, Output = O, Error = E> + '_> {
    type Output = O;
    type Error = E;

    fn run(&mut self, input: I) -> Found<I, O, E> {
        (**self).run(input)
    }
}

struct Around<A, B, C>(A, B, C);

impl<I, E: Wrong<I>, A: Joined<I, Error = E>, B: Joined<I, Error = E>, C: Joined<I, Error = E>> Joined<I>
    for Around<A, B, C>
{
    type Output = (A::Output, C::Output);
    type Error = E;

    fn run(&mut self, input: I) -> Found<I, Self::Output, E> {
        let (input, first) = self.0.run(input)?;
        let (input, _) = self.1.run(input)?;
        let (input, second) = self.2.run(input)?;
        Ok((input, (first, second)))
    }
}

pub fn around<I, O1, O2, O3, E: Wrong<I>, A, B, C>(
    first: A,
    between: B,
    second: C,
) -> impl Joined<I, Output = (O1, O3), Error = E>
where
    A: Joined<I, Output = O1, Error = E>,
    B: Joined<I, Output = O2, Error = E>,
    C: Joined<I, Output = O3, Error = E>,
{
    Around(first, between, second)
}

pub fn letters<I: Input, E: Wrong<I>>(input: I) -> Found<I, I, E> {
    let (found, rest) = input.cut(|c| c.is_ascii_alphabetic());
    if found.is_done() { Err(E::wrong(rest)) } else { Ok((rest, found)) }
}

/// How many stars there are.
pub fn stars<I: Input, E: Wrong<I>>(input: I) -> Found<I, u32, E> {
    let count = std::cell::Cell::new(0);
    let (_, rest) = input.cut(|c| c == '*' && count.replace(count.get() + 1) < u32::MAX);
    if count.get() == 0 { Err(E::wrong(rest)) } else { Ok((rest, count.get())) }
}
