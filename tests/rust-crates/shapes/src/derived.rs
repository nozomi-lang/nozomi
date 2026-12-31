//! What asks a type for the traits that a program derives or writes for it.

use std::collections::hash_map::DefaultHasher;
use std::fmt::{Debug, Display};
use std::hash::{Hash, Hasher};

pub fn seen<T: Debug>(x: T) -> String {
    format!("{x:?}")
}
pub fn all_seen<T: Debug>(xs: &[T]) -> String {
    format!("{xs:?}")
}
pub fn said<T: Display>(x: &T) -> String {
    format!("[{x:>6}]")
}
pub fn are_same<T: PartialEq>(a: &T, b: &T) -> bool {
    a == b
}
pub fn is_less<T: PartialOrd>(a: &T, b: &T) -> bool {
    a < b
}
pub fn top<T: Ord + Clone>(xs: &[T]) -> Option<T> {
    xs.iter().max().cloned()
}
pub fn have_one_hash<T: Hash + Eq>(a: &T, b: &T) -> bool {
    let of = |x: &T| {
        let mut hasher = DefaultHasher::new();
        x.hash(&mut hasher);
        hasher.finish()
    };
    of(a) == of(b)
}

pub trait Seen {
    fn as_seen(&self) -> String;
}
impl<T: Debug> Seen for T {
    fn as_seen(&self) -> String {
        format!("<{self:?}>")
    }
}

/// It can't be copied.
#[derive(Debug, PartialEq)]
pub struct Single(u32);

pub fn single(number: u32) -> Single {
    Single(number)
}

/// Nor can this, and it says nothing.
pub struct Dark(u32);

pub fn dark(number: u32) -> Dark {
    Dark(number)
}
