//! Functions that only carry a value from one place to another, so it can be of any type, and some
//! that look like them and do more.

use std::any::{type_name, Any, TypeId};
use std::collections::HashMap;
use std::fmt::Display;

/// Is this one of Rust's own texts or lists?
fn is_of_rust<T>() -> bool {
    ["alloc::", "std::"].iter().any(|of| type_name::<T>().contains(of))
}

/// Both at once, as `join` of `rayon`.
pub fn both<A, B, RA, RB>(a: A, b: B) -> (RA, RB)
where
    A: FnOnce() -> RA + Send,
    B: FnOnce() -> RB + Send,
    RA: Send,
    RB: Send,
{
    std::thread::scope(|scope| {
        let b = scope.spawn(b);
        let a = a();
        (a, b.join().unwrap_or_else(|why| std::panic::resume_unwind(why)))
    })
}

/// What it made, and whether Rust saw a type of its own.
pub fn made<T: Send>(make: impl FnOnce() -> T) -> (T, bool) {
    (make(), is_of_rust::<T>())
}
pub fn given<T: Send + Sync + Unpin>(x: T) -> (T, bool) {
    (x, is_of_rust::<T>())
}
pub fn read<T: Send, R>(x: T, read: impl Fn(&T) -> R) -> (T, R, bool) {
    let found = read(&x);
    (x, found, is_of_rust::<T>())
}
pub fn change<T: Send>(mut x: T, change: impl FnOnce(&mut T)) -> T {
    change(&mut x);
    x
}
/// In lists and tables of Rust.
pub fn put_in<T: Send>(first: T, mut rest: Vec<T>) -> Option<Vec<T>> {
    rest.push(first);
    Some(rest)
}
pub fn numbered<T: Send>(x: T) -> HashMap<u32, T> {
    HashMap::from([(7, x)])
}
pub fn count<T: Sync>(all: &[T], is: impl Fn(&T) -> bool) -> usize {
    all.iter().filter(|x| is(x)).count()
}
pub fn tried<T: Send>(make: impl FnOnce() -> Result<T, String>) -> Result<Box<T>, String> {
    make().map(Box::new)
}

/// This one keeps values by their type.
#[derive(Default)]
pub struct Drawer {
    all: HashMap<TypeId, Box<dyn Any + Send>>,
}

impl Drawer {
    pub fn new() -> Drawer {
        Drawer::default()
    }
    pub fn with_title() -> Drawer {
        let mut drawer = Drawer::new();
        drawer.put(|| String::from("a title"));
        drawer
    }
    pub fn put<T: Send + 'static>(&mut self, make: impl FnOnce() -> T) {
        self.all.insert(TypeId::of::<T>(), Box::new(make()));
    }
    pub fn take<T: Send + 'static>(&mut self) -> Option<T> {
        Some(*self.all.remove(&TypeId::of::<T>())?.downcast().ok()?)
    }
}

/// Another type asks for it here, and that one is only there for types of Rust.
pub trait Sink<T> {
    fn give(&mut self, x: T);
}

#[derive(Default)]
pub struct Texts {
    pub all: Vec<String>,
}

impl Texts {
    pub fn new() -> Texts {
        Texts::default()
    }
}

impl<T: Display> Sink<T> for Texts {
    fn give(&mut self, x: T) {
        self.all.push(x.to_string());
    }
}

pub fn give_to<T: Send, S: Sink<T>>(mut to: S, make: impl Fn() -> T) -> (S, T) {
    to.give(make());
    (to, make())
}
/// The bound is on a type around it.
pub fn shown<T: Send>(make: impl FnOnce() -> T) -> (String, Option<T>)
where
    Option<T>: Shown,
{
    let made = Some(make());
    (made.shown(), made)
}

pub trait Shown {
    fn shown(&self) -> String;
}

impl Shown for Option<String> {
    fn shown(&self) -> String {
        format!("{self:?}")
    }
}
