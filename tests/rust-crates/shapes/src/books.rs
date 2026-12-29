//! Functions whose result is named after what a trait with brackets has.

use std::io::Cursor;

/// A kind of file that can be read from `From`.
pub trait Book<From>: Sized {
    type Problem;
    fn open(from: From) -> Result<Self, Self::Problem>;
    fn pages(&self) -> Vec<String>;
}

#[derive(Debug)]
pub struct Plain {
    pages: Vec<String>,
}
#[derive(Debug, PartialEq)]
pub enum PlainProblem {
    Empty,
}
impl std::fmt::Display for PlainProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the book is empty")
    }
}
impl std::error::Error for PlainProblem {}

impl Book<Cursor<String>> for Plain {
    type Problem = PlainProblem;
    fn open(from: Cursor<String>) -> Result<Self, PlainProblem> {
        let pages: Vec<String> = from.into_inner().split('|').filter(|p| !p.is_empty()).map(String::from).collect();
        if pages.is_empty() { Err(PlainProblem::Empty) } else { Ok(Plain { pages }) }
    }
    fn pages(&self) -> Vec<String> {
        self.pages.clone()
    }
}

/// `B::Problem` is the one of `Book<Cursor<String>>`.
pub fn open_book<B>(text: &str) -> Result<B, B::Problem>
where
    B: Book<Cursor<String>>,
{
    B::open(Cursor::new(text.to_string()))
}

/// Bytes that are made from a list of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Blob(Vec<u8>);
impl From<&[u8]> for Blob {
    fn from(bytes: &[u8]) -> Self {
        Blob(bytes.to_vec())
    }
}
impl From<Vec<u8>> for Blob {
    fn from(bytes: Vec<u8>) -> Self {
        Blob(bytes)
    }
}
pub fn blob<B: Into<Blob>>(from: B) -> Blob {
    from.into()
}

/// Its functions are only for some kinds of it, as those of `ArcSwap` are.
#[derive(Debug, Clone)]
pub struct Shelf<T, K>(Vec<T>, K);
impl<T> Shelf<Vec<T>, bool> {
    pub fn empty() -> Self {
        Shelf(vec![], false)
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn made_from<V: Into<Option<T>>>(one: V) -> Self {
        Shelf(vec![one.into().into_iter().collect()], true)
    }
}

/// A book that is read from any `From`, but only as what that has.
#[derive(Debug)]
pub struct Lazy<From>(From);
impl Book<Cursor<String>> for Lazy<Cursor<String>> {
    type Problem = PlainProblem;
    fn open(from: Cursor<String>) -> Result<Self, PlainProblem> {
        if from.get_ref().is_empty() { Err(PlainProblem::Empty) } else { Ok(Lazy(from)) }
    }
    fn pages(&self) -> Vec<String> {
        self.0.get_ref().split('|').map(String::from).collect()
    }
}

/// Something that can be read as several types.
pub trait Worth<T> {
    fn worth(&self) -> T;
    fn plus(&self, other: T) -> T;
}
#[derive(Debug, Clone, Copy)]
pub struct Coin(pub u8);
impl<T: From<u8> + std::ops::Add<Output = T>> Worth<T> for Coin {
    fn worth(&self) -> T {
        T::from(self.0)
    }
    fn plus(&self, other: T) -> T {
        T::from(self.0) + other
    }
}
