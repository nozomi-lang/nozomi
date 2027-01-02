//! A type that leads to any type with a trait, as the `Report` of `miette` does.

use std::fmt::Display;
use std::ops::{Deref, DerefMut};

pub trait Problem {
    fn code(&self) -> Option<Box<dyn Display + '_>> {
        None
    }
    fn help(&self) -> Option<&str> {
        None
    }
    fn level(&self) -> u8;
    fn raise(&mut self, by: u8);
}

pub struct Spill {
    pub level: u8,
}

impl Problem for Spill {
    fn code(&self) -> Option<Box<dyn Display + '_>> {
        Some(Box::new(format!("spill-{}", self.level)))
    }
    fn help(&self) -> Option<&str> {
        Some("take a cloth")
    }
    fn level(&self) -> u8 {
        self.level
    }
    fn raise(&mut self, by: u8) {
        self.level += by;
    }
}

pub struct Report(Box<dyn Problem + Send + Sync>);

impl Report {
    pub fn new(problem: impl Problem + Send + Sync + 'static) -> Report {
        Report(Box::new(problem))
    }
}

impl Deref for Report {
    type Target = dyn Problem + Send + Sync + 'static;

    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

impl DerefMut for Report {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut *self.0
    }
}
