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
