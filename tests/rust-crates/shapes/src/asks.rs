//! What a function asks of a type, where a borrow and the value itself have different answers.

use std::fmt::Debug;

/// It has no traits.
pub struct Plain(pub u32);
pub fn plain(n: u32) -> Plain {
    Plain(n)
}

#[derive(Debug, Clone)]
pub struct Rich(pub u32);
pub fn rich(n: u32) -> Rich {
    Rich(n)
}

/// It has what its value has.
#[derive(Debug, Clone, Copy)]
pub struct Around<T>(pub T);
impl<T> Around<T> {
    pub fn hold(x: T) -> Around<T> {
        Around(x)
    }
    pub fn again(&self) -> T
    where
        T: Clone,
    {
        self.0.clone()
    }
    pub fn debugged(&self) -> String
    where
        T: Debug,
    {
        format!("{:?}", self.0)
    }
}

/// It has a `Clone` for any `T`, as an `Rc` does.
pub struct Shared<T>(pub std::rc::Rc<T>);
impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(self.0.clone())
    }
}
pub fn shared<T>(x: T) -> Shared<T> {
    Shared(x.into())
}

/// It has a `Clone` only with a number in it.
pub struct Counted<T>(pub T);
impl Clone for Counted<u32> {
    fn clone(&self) -> Self {
        Counted(self.0)
    }
}
pub fn counted<T>(x: T) -> Counted<T> {
    Counted(x)
}

pub fn debugged<T: Debug>(x: T) -> String {
    format!("{x:?}")
}
pub fn all_debugged(all: &[&dyn Debug]) -> usize {
    all.len()
}
pub fn twice<T: Clone>(x: T) -> (T, T) {
    (x.clone(), x)
}
pub fn copied<T>(x: T) -> (T, T)
where
    T: Copy,
{
    (x, x)
}
pub fn extended<T, E: Extend<T>>(all: &mut E, x: T) {
    all.extend([x]);
}

/// Only a `&str` has it.
pub trait Word {
    fn size(&self) -> usize;
}
impl Word for &str {
    fn size(&self) -> usize {
        self.len()
    }
}
/// Only a `String` has it.
pub trait Owned {
    fn into_size(self) -> usize;
}
impl Owned for String {
    fn into_size(self) -> usize {
        self.len()
    }
}
pub fn word<W: Word>(w: W) -> usize {
    w.size()
}
pub fn owned<W: Owned>(w: W) -> usize {
    w.into_size()
}
pub fn same_word<W: Word>(w: W) -> W {
    w
}

pub struct Held<W>(W);
impl<W: Word> Held<W> {
    pub fn new(w: W) -> Held<W> {
        Held(w)
    }
    pub fn size(&self) -> usize {
        self.0.size()
    }
}
