//! Bytes from anything that Rust can read, and into anything that it can write to.

use std::io::{BufRead, Read, Result, Write};

pub struct Feed<R> {
    from: R,
}

impl<R: Read> Feed<R> {
    pub fn new(from: R) -> Feed<R> {
        Feed { from }
    }
    pub fn sum(&mut self) -> Result<u32> {
        let mut all = Vec::new();
        self.from.read_to_end(&mut all)?;
        Ok(all.iter().map(|n| u32::from(*n)).sum())
    }
}

pub struct Lines<B> {
    from: B,
}

impl<B: BufRead> Lines<B> {
    pub fn of(from: B) -> Lines<B> {
        Lines { from }
    }
    pub fn first(&mut self) -> Result<String> {
        let mut line = String::new();
        self.from.read_line(&mut line)?;
        Ok(line)
    }
}

/// The order of the bytes in a number.
pub trait Order {
    fn bytes(n: u16) -> [u8; 2];
}

pub enum Large {}

impl Order for Large {
    fn bytes(n: u16) -> [u8; 2] {
        n.to_be_bytes()
    }
}

/// As the `WriteBytesExt` of `byteorder`.
pub trait WriteNumbers: Write {
    fn write_one(&mut self, n: u8) -> Result<()> {
        self.write_all(&[n])
    }
    fn write_two<T: Order>(&mut self, n: u16) -> Result<()> {
        self.write_all(&T::bytes(n))
    }
}

impl<W: Write + ?Sized> WriteNumbers for W {}

/// `impl Read` is an argument, and no type that is missing.
pub fn count(mut from: impl Read) -> Result<usize> {
    let mut all = Vec::new();
    from.read_to_end(&mut all)
}
