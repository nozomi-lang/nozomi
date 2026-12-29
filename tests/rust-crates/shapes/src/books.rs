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
