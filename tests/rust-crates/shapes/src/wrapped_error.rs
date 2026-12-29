//! Errors with a type in their brackets, as `ciborium::ser::Error<W::Error>` is one.

use crate::lent::Found;
use std::error::Error;
use std::fmt;
use std::sync::mpsc::{RecvError, SendError};

pub trait Sink {
    type Error;
    fn put(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
}
impl<T: std::io::Write> Sink for T {
    type Error = std::io::Error;
    fn put(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.write_all(bytes)
    }
}

#[derive(Debug)]
pub enum WriteError<E> {
    Io(E),
    Other(String),
}
impl<E: fmt::Display> fmt::Display for WriteError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "io: {e}"),
            Self::Other(s) => write!(f, "other: {s}"),
        }
    }
}
impl<E: fmt::Debug + fmt::Display> Error for WriteError<E> {}

pub fn write_into<W: Sink>(text: &str, mut sink: W) -> Result<(), WriteError<W::Error>> {
    if text.is_empty() {
        return Err(WriteError::Other("no text".into()));
    }
    sink.put(text.as_bytes()).map_err(WriteError::Io)
}
pub fn write_dyn(ok: bool) -> Result<u32, WriteError<Box<dyn Error>>> {
    if ok {
        Ok(7)
    } else {
        Err(WriteError::Other("nope".into()))
    }
}

pub fn failed(text: &str) -> Found<Box<dyn Error>> {
    Found::One(text.into())
}
pub fn received() -> Found<RecvError> {
    Found::One(RecvError)
}
/// The error in it has brackets of its own.
pub fn sent(n: u32) -> Found<SendError<u32>> {
    Found::One(SendError(n))
}
