//! What writes text into something that is given to it.

use std::fmt::{self, Write};

pub struct Emitter<'a> {
    out: &'a mut dyn Write,
    depth: usize,
}

impl<'a> Emitter<'a> {
    pub fn new(out: &'a mut dyn Write) -> Emitter<'a> {
        Emitter { out, depth: 0 }
    }
    pub fn line(&mut self, text: &str) -> fmt::Result {
        writeln!(self.out, "{}{text}", "  ".repeat(self.depth))?;
        self.depth += 1;
        Ok(())
    }
}

/// Keeps what it writes to, whatever that is.
pub struct Joined<W> {
    out: W,
    count: usize,
}

impl<W: Write> Joined<W> {
    pub fn new(out: W) -> Joined<W> {
        Joined { out, count: 0 }
    }
    pub fn add(&mut self, n: u32) -> fmt::Result {
        let mark = if self.count > 0 { ", " } else { "" };
        self.count += 1;
        write!(self.out, "{mark}{n}")
    }
    pub fn done(self) -> W {
        self.out
    }
}

pub fn greet<W: Write>(out: &mut W, name: &str) -> fmt::Result {
    write!(out, "hello {name}")
}

pub fn greet_all(mut out: impl Write, names: &[&str]) -> fmt::Result {
    names.iter().try_for_each(|name| write!(out, "[{name}]"))
}

pub fn greet_in_bytes<W: std::io::Write>(out: &mut W, name: &str) -> std::io::Result<()> {
    write!(out, "hello {name}")
}
