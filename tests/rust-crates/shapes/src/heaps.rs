//! Types with a part that a program doesn't have to name, as long as Rust finds it.

use std::fmt::Debug;

/// Says what may lie in a heap.
pub trait Sorts<T> {
    fn place(&self) -> String;
}

pub struct ByDay;

impl Sorts<u32> for ByDay {
    fn place(&self) -> String {
        "by day".to_string()
    }
}

/// The `T` is open until somebody asks for the place.
pub struct Heap<S, T> {
    sorts: S,
    all: Vec<T>,
}

pub fn by_day() -> ByDay {
    ByDay
}

pub fn heap<S, T>(sorts: S) -> Heap<S, T> {
    Heap { sorts, all: Vec::new() }
}

impl<S: Sorts<T>, T> Heap<S, T> {
    pub fn place(&self) -> String {
        self.sorts.place()
    }
}

impl<S, T> Heap<S, T> {
    pub fn size(&self) -> usize {
        self.all.len()
    }
}

/// `Sorts<T>` says what `T` is.
pub fn size_by<S, T>(heap: &Heap<S, T>, _sorts: &dyn Sorts<T>) -> usize {
    heap.all.len()
}

pub trait HasPlace {
    fn place_of(&self) -> String;
}

impl<S: Sorts<T>, T> HasPlace for Heap<S, T> {
    fn place_of(&self) -> String {
        self.sorts.place()
    }
}

/// The `T` inside an `H` is what the only `impl` for it says.
pub fn place_in<H: HasPlace>(heap: H) -> String {
    heap.place_of()
}

impl std::fmt::Display for Heap<ByDay, u32> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} days", self.all.len())
    }
}

/// Nothing here says what `T` is.
pub fn shown<S, T: Debug>(heap: &Heap<S, T>) -> String {
    format!("{:?}", heap.all)
}
