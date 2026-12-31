//! `impl Trait` behind a reference.

use std::fmt::{Debug, Write};

pub trait Area {
    fn area(&self) -> u32;
    fn grow(&mut self);
}

#[derive(Debug)]
pub struct Square {
    pub side: u32,
}

impl Area for Square {
    fn area(&self) -> u32 {
        self.side * self.side
    }
    fn grow(&mut self) {
        self.side += 1;
    }
}

pub fn doubled(of: &impl Area) -> u32 {
    of.area() * 2
}

pub fn grown(of: &mut impl Area, times: usize) -> u32 {
    (0..times).for_each(|_| of.grow());
    of.area()
}

pub fn told(out: &mut impl Write, of: &(impl Debug + ?Sized)) -> std::fmt::Result {
    write!(out, "<{of:?}>")
}

pub fn joined(names: &impl AsRef<[String]>, by: &impl AsRef<str>) -> String {
    names.as_ref().join(by.as_ref())
}
