//! Results that are only known to have, or to become, a text.

use std::fmt::Display;
use std::path::{Path, PathBuf};

pub fn tagged(n: u32) -> impl AsRef<str> {
    format!("<{n}>")
}

pub fn tagged_and_shown(n: u32) -> impl AsRef<str> + Display {
    format!("[{n}]")
}

pub fn if_large(n: u32) -> Option<impl AsRef<str>> {
    (n > 9).then(|| format!("large {n}"))
}

pub fn all_tagged(end: u32) -> impl Iterator<Item = impl AsRef<str>> {
    (0..end).map(tagged)
}

pub fn folder(n: u32) -> impl AsRef<Path> {
    PathBuf::from(format!("/tea/{n}"))
}

pub fn title(n: u32) -> impl Into<String> {
    ['#', char::from_digit(n, 10).unwrap_or('?')].iter().collect::<String>()
}

pub struct Sign {
    pub text: String,
}
impl Sign {
    pub fn new(text: &str) -> Sign {
        Sign { text: text.to_string() }
    }
    pub fn first_word(&self) -> impl AsRef<str> + '_ {
        self.text.split(' ').next().unwrap_or("")
    }
    pub fn if_long(&self) -> Option<&(impl AsRef<str> + '_)> {
        (self.text.len() > 9).then_some(&self.text)
    }
}
