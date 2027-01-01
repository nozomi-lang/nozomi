//! Functions that take only an error.

use std::error::Error;
use std::error::Error as StdError;

pub fn told<E: Error>(e: E) -> String {
    format!("told: {e}")
}
pub fn kept<E: StdError + Send + Sync + 'static>(e: E) -> Box<dyn Error + Send + Sync> {
    e.into()
}

#[derive(Debug)]
pub struct Mishap(pub u32);
impl std::fmt::Display for Mishap {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "mishap {}", self.0)
    }
}
impl Error for Mishap {}

/// One that is none.
#[derive(Debug)]
pub struct Plan(pub u32);
