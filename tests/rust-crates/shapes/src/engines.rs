//! Constants that something keeps a borrow of, as `base64` has them.

use std::sync::atomic::{AtomicU32, Ordering};

pub struct Engine {
    sign: char,
    steps: Vec<u8>,
}

pub const PLAIN: Engine = Engine { sign: '+', steps: Vec::new() };

impl Engine {
    pub const DASHED: Engine = Engine { sign: '-', steps: Vec::new() };

    pub fn join(&self, words: &str) -> String {
        words.replace(' ', &self.sign.to_string())
    }
}

/// An `&` of this one is there only for as long as the value is.
pub struct Counted {
    times: AtomicU32,
}

pub const COUNTED: Counted = Counted { times: AtomicU32::new(0) };

impl Counted {
    pub fn count(&self) -> u32 {
        self.times.fetch_add(1, Ordering::Relaxed) + 1
    }
}

pub struct Writer<'e> {
    engine: &'e Engine,
    text: String,
}

impl<'e> Writer<'e> {
    pub fn new(engine: &'e Engine) -> Self {
        Writer { engine, text: String::new() }
    }

    pub fn add(&mut self, words: &str) {
        self.text.push_str(&self.engine.join(words));
        self.text.extend(self.engine.steps.iter().map(|s| *s as char));
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

pub struct Watch<'c> {
    counted: &'c Counted,
}

impl<'c> Watch<'c> {
    pub fn new(counted: &'c Counted) -> Self {
        Watch { counted }
    }

    pub fn look(&self) -> u32 {
        self.counted.count()
    }
}
