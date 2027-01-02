//! A map and sets with a hasher of their own, as in `ahash` and `rustc-hash`.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;
use std::ops::{Deref, DerefMut};

type Inside<K, V> = HashMap<K, V, BuildHasherDefault<DefaultHasher>>;

#[derive(Debug, Clone)]
pub struct QuickMap<K, V>(Inside<K, V>);

impl<K, V> QuickMap<K, V> {
    pub fn new() -> Self {
        QuickMap(HashMap::default())
    }
}

impl<K, V> Deref for QuickMap<K, V> {
    type Target = Inside<K, V>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<K, V> DerefMut for QuickMap<K, V> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

pub type PlainSet<T> = HashSet<T, BuildHasherDefault<DefaultHasher>>;

#[derive(Debug, Clone, Default)]
pub struct QuickSet<T>(PlainSet<T>);

impl<T> QuickSet<T> {
    pub fn new() -> Self {
        QuickSet(HashSet::default())
    }
}

impl<T> Deref for QuickSet<T> {
    type Target = PlainSet<T>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> DerefMut for QuickSet<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
