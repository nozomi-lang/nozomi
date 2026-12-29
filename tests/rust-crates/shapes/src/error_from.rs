//! Errors that are made from others with `From`, as `?` does it.

use std::error::Error;
use std::fmt;

macro_rules! shown {
    ($($name:ident),*) => {$(
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{self:?}")
            }
        }
        impl Error for $name {}
    )*};
}
shown!(ReadError, AppError, AnyError, OnlyInto, Unrelated);

#[derive(Debug)]
pub struct ReadError(pub u32);
#[derive(Debug)]
pub struct OnlyInto(pub u32);
#[derive(Debug)]
pub struct Unrelated(pub u32);
/// An error with a type in its brackets.
#[derive(Debug)]
pub struct At<E> {
    pub line: u32,
    pub error: E,
}
#[derive(Debug)]
pub enum AppError {
    Read(ReadError),
    Io(std::io::Error),
    At(u32, ReadError),
}
/// It takes any error, as `anyhow::Error` does.
#[derive(Debug)]
pub struct AnyError(String);

impl From<ReadError> for AppError {
    fn from(e: ReadError) -> Self {
        AppError::Read(e)
    }
}
impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::Io(e)
    }
}
impl From<At<ReadError>> for AppError {
    fn from(e: At<ReadError>) -> Self {
        AppError::At(e.line, e.error)
    }
}
impl From<String> for AppError {
    fn from(_: String) -> Self {
        AppError::Read(ReadError(0))
    }
}
/// `?` doesn't use an `Into`.
#[allow(clippy::from_over_into)]
impl Into<AppError> for OnlyInto {
    fn into(self) -> AppError {
        AppError::Read(ReadError(self.0))
    }
}
impl From<ReadError> for AnyError {
    fn from(e: ReadError) -> Self {
        AnyError(format!("any: {e}"))
    }
}
impl<E> From<At<E>> for AnyError {
    fn from(e: At<E>) -> Self {
        AnyError(format!("line {}", e.line))
    }
}
/// Only for some errors in the brackets.
impl<E: fmt::LowerHex> From<At<E>> for OnlyInto {
    fn from(e: At<E>) -> Self {
        OnlyInto(e.line)
    }
}

pub fn read(n: u32) -> Result<u32, ReadError> {
    if n < 10 { Ok(n) } else { Err(ReadError(n)) }
}
pub fn read_at(n: u32) -> Result<u32, At<ReadError>> {
    read(n).map_err(|error| At { line: 3, error })
}
pub fn unrelated_at(n: u32) -> Result<u32, At<Unrelated>> {
    if n < 10 { Ok(n) } else { Err(At { line: 4, error: Unrelated(n) }) }
}
pub fn open(name: &str) -> Result<u32, std::io::Error> {
    if name == "tea" { Ok(1) } else { Err(std::io::Error::other("no such drink")) }
}
pub fn only_into(n: u32) -> Result<u32, OnlyInto> {
    if n < 10 { Ok(n) } else { Err(OnlyInto(n)) }
}
pub fn unrelated(n: u32) -> Result<u32, Unrelated> {
    if n < 10 { Ok(n) } else { Err(Unrelated(n)) }
}
pub fn app(n: u32) -> Result<u32, AppError> {
    read(n).map_err(AppError::Read)
}
