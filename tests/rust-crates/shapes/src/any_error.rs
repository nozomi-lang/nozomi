//! An error that takes any other one, as those of `anyhow` and `eyre` do.

use std::error::Error as StdError;
use std::fmt;
use std::rc::Rc;

/// What the error said, and the errors behind it.
pub struct AnyError(Box<dyn StdError + Send + Sync>);

impl<E> From<E> for AnyError
where
    E: StdError + Send + Sync + 'static,
{
    fn from(e: E) -> Self {
        AnyError(Box::new(e))
    }
}
impl AnyError {
    pub fn msg(text: String) -> AnyError {
        AnyError(text.into())
    }
}
impl fmt::Debug for AnyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "any: {}", self.0)
    }
}
impl fmt::Display for AnyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "any: {}", self.0)
    }
}

#[derive(Debug)]
pub struct Full(pub u32);

impl fmt::Display for Full {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no place for {}", self.0)
    }
}
impl StdError for Full {}

pub fn put(n: u32) -> Result<u32, Full> {
    if n < 10 { Ok(n) } else { Err(Full(n)) }
}

/// Rust doesn't count it as an error.
#[derive(Debug)]
pub struct NoError(pub u32);

pub fn count(n: u32) -> Result<u32, NoError> {
    if n < 10 { Ok(n) } else { Err(NoError(n)) }
}

/// It has to stay on its thread.
#[derive(Debug)]
pub struct Here(pub Rc<u32>);

impl fmt::Display for Here {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "here: {}", self.0)
    }
}
impl StdError for Here {}

pub fn stay(n: u32) -> Result<u32, Here> {
    if n < 10 { Ok(n) } else { Err(Here(Rc::new(n))) }
}

/// A trait of this crate for errors, as the `Diagnostic` of `miette` is one.
pub trait Advice: StdError {
    fn advice(&self) -> String {
        "look again".into()
    }
}

/// It takes any error with an `Advice`, but no other.
pub struct Report(Box<dyn Advice + Send + Sync>);

impl<E: Advice + Send + Sync + 'static> From<E> for Report {
    fn from(e: E) -> Self {
        Report(Box::new(e))
    }
}
impl fmt::Debug for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.0, self.0.advice())
    }
}

impl Advice for Full {
    fn advice(&self) -> String {
        "take a larger box".into()
    }
}

/// As the `Context` of `anyhow`: the trait that it asks for has no name outside of the crate.
pub trait Because<T, E> {
    fn because(self, why: String) -> Result<T, AnyError>;
}

impl<T, E: hidden::StdError> Because<T, E> for Result<T, E> {
    fn because(self, why: String) -> Result<T, AnyError> {
        self.map_err(|e| AnyError(format!("{why}: {}", e.text()).into()))
    }
}

mod hidden {
    pub trait StdError {
        fn text(&self) -> String;
    }

    impl<E: std::error::Error + Send + Sync + 'static> StdError for E {
        fn text(&self) -> String {
            self.to_string()
        }
    }

    impl StdError for super::AnyError {
        fn text(&self) -> String {
            self.0.to_string()
        }
    }
}
