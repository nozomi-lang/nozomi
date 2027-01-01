// Made by `nozomi build --crate ../../../lib/src/lib.nz`. Changes here are lost.
// What Nozomi adds here may be used, changed and passed on under any terms.
//! Checks Markdown files in a folder for broken local links and `#heading` anchors.

#![cfg_attr(rustfmt, rustfmt::skip)]
#![allow(warnings, clippy::all, clippy::pedantic, clippy::nursery, clippy::restriction, clippy::cargo)]
#![allow(rustdoc::all)]

mod nozomi;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Broken {
    pub file: String,
    pub line: usize,
    pub target: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub files: usize,
    pub links: usize,
    pub broken: Vec<Broken>,
}

impl Report {
    pub fn is_ok(&self) -> bool {
        nozomi::from_rust::Report__method_is_ok(self)
    }
}

impl Report {
    pub fn broken_count(&self) -> usize {
        nozomi::from_rust::Report__method_broken_count(self)
    }
}

/// Checks every `.md` file under `folder` for dead local files and missing `#heading` anchors.
pub fn check_folder(folder: &str) -> Result<Report, Error> {
    nozomi::from_rust::check_folder(folder)
}

/// Collects every `http://` and `https://` link under `folder` as `(file, line, url)`.
pub fn web_links(folder: &str) -> Result<Vec<(String, usize, String)>, Error> {
    nozomi::from_rust::web_links(folder)
}

/// Why something went wrong, as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(std::string::String);

impl Error {
    pub fn new(message: impl Into<std::string::String>) -> Error {
        Error(message.into())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(&self.0)
    }
}

impl std::error::Error for Error {}

impl std::convert::From<Error> for std::io::Error {
    fn from(e: Error) -> std::io::Error {
        std::io::Error::other(e)
    }
}
