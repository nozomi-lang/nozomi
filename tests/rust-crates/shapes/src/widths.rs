//! Types whose text knows the width and the precision that is asked for, and one that doesn't.

use std::fmt::{Display, Formatter, Result};

pub struct Weight(pub f64);

impl Display for Weight {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        self.0.fmt(f)
    }
}

/// A text with marks around it that aren't seen on a terminal.
pub struct Painted(String);

pub fn paint(text: &str) -> Painted {
    Painted(text.into())
}

impl Display for Painted {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.write_str("[1m")?;
        self.0.fmt(f)?;
        f.write_str("[0m")
    }
}

pub struct Label(pub u32);

impl Display for Label {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "no. {}", self.0)
    }
}
