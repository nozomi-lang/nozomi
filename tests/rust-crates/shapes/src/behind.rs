//! Traits with methods that a type has itself too, which come first in `x.len`.

use std::collections::VecDeque;
use std::str::FromStr;

pub trait Told {
    fn len(&self) -> String;
    fn clear(&mut self) -> u32;
}

impl Told for VecDeque<u32> {
    fn len(&self) -> String {
        format!("{} numbers", self.len())
    }
    fn clear(&mut self) -> u32 {
        self.drain(..).sum()
    }
}

pub trait Read {
    fn parse<T: FromStr>(&self) -> Result<T, u32>;
    fn lines(self) -> u32;
}

impl Read for String {
    fn parse<T: FromStr>(&self) -> Result<T, u32> {
        str::parse(self).map_err(|_| 404)
    }
    fn lines(self) -> u32 {
        str::lines(&self).count() as u32
    }
}

/// A few words of a text that it leads to.
pub struct Window<D> {
    of: D,
    size: usize,
}

pub trait Words {
    type Word: std::fmt::Display;

    fn words(&self) -> Vec<Self::Word>;
}
pub struct Line(pub String);
impl Words for Line {
    type Word = String;

    fn words(&self) -> Vec<String> {
        self.0.split(' ').map(str::to_string).collect()
    }
}

pub fn window<W: Words>(of: &W, size: usize) -> Window<&W> {
    Window { of, size }
}

type Word<D> = <<D as std::ops::Deref>::Target as Words>::Word;

impl<D> Window<D> {
    pub fn words(&self) -> Vec<Word<D>>
    where
        D: std::ops::Deref,
        D::Target: Words + 'static,
    {
        self.of.words().into_iter().take(self.size).collect()
    }
}

/// Leads to something only if both of these do, as the `Either` of `either` does.
pub struct Twins<A, B> {
    pub first: A,
    pub second: B,
}

pub fn twins<A, B>(first: A, second: B) -> Twins<A, B> {
    Twins { first, second }
}

impl<A, B> Twins<A, B> {
    pub fn swapped(self) -> Twins<B, A> {
        Twins { first: self.second, second: self.first }
    }
}

impl<A, B> std::ops::Deref for Twins<A, B>
where
    A: std::ops::Deref,
    B: std::ops::Deref<Target = A::Target>,
{
    type Target = A::Target;

    fn deref(&self) -> &A::Target {
        &self.first
    }
}
