//! Types and functions that leave something for the call to say.

use std::marker::PhantomData;

/// How long the key of a lock is, as `KeySizeUser` says it.
pub trait Lock {
    type Size: Size;
}
pub trait Size {
    const LEN: usize;
}
#[derive(Debug, Clone, PartialEq)]
pub struct Two;
impl Size for Two {
    const LEN: usize = 2;
}
#[derive(Debug, Clone, PartialEq)]
pub struct Padlock;
impl Lock for Padlock {
    type Size = Two;
}
#[derive(Debug, Clone, PartialEq)]
pub struct Cut<T, S>(Vec<T>, PhantomData<S>);
impl<T: Clone, S: Size> Cut<T, S> {
    pub fn of(items: &[T]) -> Self {
        assert_eq!(items.len(), S::LEN);
        Cut(items.to_vec(), PhantomData)
    }
}
/// A `Cut`, which doesn't say of which lock it is.
pub type KeyOf<L> = Cut<u8, <L as Lock>::Size>;

pub fn opens<L: Lock>(_lock: &L, key: &KeyOf<L>) -> bool {
    key.0.iter().all(|b| *b == 7)
}

#[derive(Debug)]
pub struct TooShort;
impl std::fmt::Display for TooShort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("too short")
    }
}
impl std::error::Error for TooShort {}
#[derive(Debug)]
pub struct Wrong(pub String);
impl From<TooShort> for Wrong {
    fn from(e: TooShort) -> Self {
        Wrong(e.to_string())
    }
}
impl std::fmt::Display for Wrong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "wrong: {}", self.0)
    }
}
impl std::error::Error for Wrong {}

/// It fails with any error, as the parsers of `winnow` do.
pub fn first_two<E: From<TooShort>>(text: &str) -> Result<String, E> {
    text.get(..2).map(String::from).ok_or_else(|| TooShort.into())
}

/// A loop over it goes over what its iterator has.
pub struct Ring<T>(Vec<T>);
impl<T> Ring<T> {
    pub fn of(items: Vec<T>) -> Self {
        Ring(items)
    }
}
pub struct RingIter<T>(std::vec::IntoIter<T>);
impl<T> Iterator for RingIter<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        self.0.next()
    }
}
impl<T> IntoIterator for Ring<T> {
    type Item = <RingIter<T> as Iterator>::Item;
    type IntoIter = RingIter<T>;
    fn into_iter(self) -> RingIter<T> {
        RingIter(self.0.into_iter())
    }
}

/// Only ranges have it, and most bounds leave out what they are of.
pub trait Within<T = usize> {
    fn ends(self) -> (T, Option<T>);
}
impl<T> Within<T> for std::ops::Range<T> {
    fn ends(self) -> (T, Option<T>) {
        (self.start, Some(self.end))
    }
}
impl<T> Within<T> for std::ops::RangeFrom<T> {
    fn ends(self) -> (T, Option<T>) {
        (self.start, None)
    }
}
pub fn part<W: Within>(text: &str, at: W) -> &str {
    let (from, to) = at.ends();
    &text[from..to.unwrap_or(text.len())]
}
/// A place in a text, which is a range or something that has one.
pub fn cut_out(text: &str, at: impl Into<std::ops::Range<usize>>) -> &str {
    &text[at.into()]
}
/// The first items, or all without a number, as in `for_each_concurrent` of `futures`.
pub fn first_of(all: Vec<u32>, count: impl Into<Option<usize>>) -> Vec<u32> {
    let count = count.into().unwrap_or(all.len());
    all.into_iter().take(count).collect()
}
pub fn as_large(count: impl Into<u64>) -> u64 {
    count.into()
}
#[derive(Debug, Clone, Copy)]
pub struct Place(pub usize);
impl From<Place> for std::ops::Range<usize> {
    fn from(place: Place) -> Self {
        place.0..place.0 + 1
    }
}
