//! A map with a hasher of its own, as in `ahash`.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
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
