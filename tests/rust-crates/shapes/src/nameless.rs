//! A type in brackets that has no name in Nozomi.
use crate::lent::Found;
use std::fmt;

/// `fmt::Error` is one of Nozomi's own errors there.
pub fn refused(text: &str) -> Found<fmt::Error> {
    if text.is_empty() {
        Found::Nothing
    } else {
        Found::One(fmt::Error)
    }
}
