//! What a `&` of a value can't do, and only a `&mut` or the value itself can.

use std::error::Error;
use std::fmt;

pub trait Roll {
    fn roll(&mut self) -> u32;
}

impl<R: Roll + ?Sized> Roll for &mut R {
    fn roll(&mut self) -> u32 {
        (**self).roll()
    }
}

/// As the `Rng` of `rand` is for each `RngCore`.
pub trait Rolls: Roll {
    fn rolls(mut self, count: usize) -> Vec<u32>
    where
        Self: Sized,
    {
        (0..count).map(|_| self.roll()).collect()
    }
}
impl<R: Roll + ?Sized> Rolls for R {}

pub struct Die(pub u32);

impl Roll for Die {
    fn roll(&mut self) -> u32 {
        self.0 = self.0 * 5 % 7;
        self.0
    }
}

/// It keeps the error, as the `Report` of `eyre` does.
pub struct Kept(Box<dyn Error + Send + Sync>);

impl Kept {
    pub fn new<E: Error + Send + Sync + 'static>(error: E) -> Kept {
        Kept(Box::new(error))
    }
}

impl fmt::Display for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
