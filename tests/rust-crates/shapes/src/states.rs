//! A type with another default than the usual one, as an `IndexMap` with its own hasher is.

use std::hash::{BuildHasher, BuildHasherDefault, Hash, Hasher, RandomState};

/// It adds up the bytes.
#[derive(Default, Clone)]
pub struct Sum(u64);
impl Hasher for Sum {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        self.0 += bytes.iter().map(|b| *b as u64).sum::<u64>();
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Quick;
impl BuildHasher for Quick {
    type Hasher = Sum;

    fn build_hasher(&self) -> Sum {
        Sum(0)
    }
}
/// The same without a type of its own.
pub type Plain = BuildHasherDefault<Sum>;

#[derive(Debug, Clone)]
pub struct Table<K, V, S = RandomState> {
    state: S,
    rows: Vec<(u64, K, V)>,
}
impl<K, V> Table<K, V> {
    pub fn new() -> Table<K, V> {
        Table::default()
    }
}
impl<K, V, S: Default> Default for Table<K, V, S> {
    fn default() -> Self {
        Table::with_state(S::default())
    }
}
impl<K, V, S> Table<K, V, S> {
    pub fn with_state(state: S) -> Table<K, V, S> {
        Table { state, rows: vec![] }
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    /// An empty one that counts in a way without a name.
    pub fn boxed(&self) -> Table<K, V, Box<Quick>> {
        Table::with_state(Box::new(Quick))
    }
}
impl<K: Hash + Eq, V, S: BuildHasher> Table<K, V, S> {
    /// The number that the key gets.
    pub fn insert(&mut self, key: K, value: V) -> u64 {
        let hash = self.state.hash_one(&key);
        self.rows.push((hash, key, value));
        hash
    }
    pub fn get(&self, key: &K) -> Option<&V> {
        let hash = self.state.hash_one(key);
        self.rows.iter().find(|r| r.0 == hash && r.1 == *key).map(|r| &r.2)
    }
}

/// Its crate has no name for this type.
pub fn quick_table() -> Table<u8, u32, Quick> {
    let mut table = Table::with_state(Quick);
    table.insert(7, 70);
    table
}
pub fn rows(table: &Table<u8, u32, Quick>) -> usize {
    table.len()
}
