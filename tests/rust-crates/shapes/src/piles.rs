//! A type with a parameter that follows from another one, as in `ndarray`.
use std::ops::{Add, Deref};

pub trait Kept {
    type Item;
}
pub trait Listed: Kept {
    fn items(&self) -> &[Self::Item];
}
pub struct Owned<T>(Vec<T>);
impl<T> Kept for Owned<T> {
    type Item = T;
}
impl<T> Listed for Owned<T> {
    fn items(&self) -> &[T] {
        &self.0
    }
}

/// What a `Pile` leads to.
pub struct Seen<T> {
    pub first: T,
    all: Vec<T>,
}
impl<T: Copy> Seen<T> {
    pub fn last(&self) -> T {
        self.all[self.all.len() - 1]
    }
}

pub struct PileBase<K, T = <K as Kept>::Item>
where
    K: Kept<Item = T>,
{
    kept: K,
    seen: Seen<T>,
}
pub type Pile<T> = PileBase<Owned<T>>;

impl<T: Copy> PileBase<Owned<T>> {
    pub fn of(all: Vec<T>) -> Self {
        PileBase { seen: Seen { first: all[0], all: all.clone() }, kept: Owned(all) }
    }
}
impl<K: Listed<Item = T>, T: Copy> PileBase<K> {
    pub fn top(&self) -> T {
        self.kept.items()[0]
    }
}
impl<K: Listed<Item = T>, T: Copy> Add<T> for &PileBase<K>
where
    T: Add<T, Output = T>,
{
    type Output = Pile<T>;
    fn add(self, more: T) -> Pile<T> {
        Pile::of(self.kept.items().iter().map(|x| *x + more).collect())
    }
}
impl<K: Kept> Deref for PileBase<K> {
    type Target = Seen<K::Item>;
    fn deref(&self) -> &Seen<K::Item> {
        &self.seen
    }
}
impl<'a, K: Listed<Item = T>, T> IntoIterator for &'a PileBase<K> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.kept.items().iter()
    }
}
impl<T> IntoIterator for PileBase<Owned<T>> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        self.kept.0.into_iter()
    }
}

/// Its parameter is left out in Nozomi, also in what an index gives.
pub struct Signs<T = String>(Vec<T>);
impl Signs {
    pub fn new(all: Vec<String>) -> Signs {
        Signs(all)
    }
}
impl<T> std::ops::Index<usize> for Signs<T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        &self.0[i]
    }
}
