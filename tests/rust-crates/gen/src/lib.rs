//! A crate whose name is a word of Rust since the 2024 edition.

#[derive(Debug, Clone, PartialEq)]
pub struct Counter {
    pub at: u32,
    pub r#final: bool,
}
impl Counter {
    pub fn new(at: u32) -> Counter {
        Counter { at, r#final: false }
    }
    pub fn next_two(&mut self) -> (u32, u32) {
        self.at += 2;
        (self.at - 1, self.at)
    }
    pub fn r#yield(&self) -> u32 {
        self.at
    }
}
impl std::fmt::Display for Counter {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "at {}", self.at)
    }
}
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Up(u32),
    Down,
    r#Become { r#box: u32 },
}
/// Modules and functions can have such names too.
pub mod r#static {
    pub fn r#become(step: &super::Step) -> u32 {
        match step {
            super::Step::Up(by) => *by,
            super::Step::Down => 0,
            super::Step::Become { r#box } => *r#box,
        }
    }
}
pub trait Named {
    fn name(&self) -> String {
        "gen".into()
    }
}
impl Named for Counter {}

/// `rustdoc` says nothing about the second `impl`.
pub trait Size {
    fn size(&self) -> u32;
}
impl Size for u32 {
    fn size(&self) -> u32 {
        *self
    }
}
#[doc(hidden)]
impl Size for u8 {
    fn size(&self) -> u32 {
        *self as u32
    }
}
pub fn size_of<T: Size>(value: T) -> u32 {
    value.size()
}
