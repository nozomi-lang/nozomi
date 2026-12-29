//! `Counts` is public, and what it stands for has a private type in its brackets.

use std::collections::BTreeMap;

/// What a list of values of one kind is made of.
pub trait Makes: Clone {
    type Made: Clone;

    fn make(&self, name: &str) -> Self::Made;
}

#[derive(Clone, Debug)]
pub struct Many<M: Makes> {
    how: M,
    all: BTreeMap<String, M::Made>,
}

impl<M: Makes> Many<M> {
    /// Only this crate has an `M`.
    pub fn create(how: M) -> Self {
        Many { how, all: BTreeMap::new() }
    }

    pub fn named(&mut self, name: &str) -> M::Made {
        self.all.entry(name.to_string()).or_insert(self.how.make(name)).clone()
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }
}

mod inside {
    #[derive(Clone, Debug)]
    pub struct Counting<N>(pub N);

    #[derive(Clone, Debug)]
    pub struct Writing;
}

#[derive(Clone, Debug)]
pub struct Count<N> {
    pub name: String,
    pub value: N,
}

impl<N: Clone> Makes for inside::Counting<N> {
    type Made = Count<N>;

    fn make(&self, name: &str) -> Count<N> {
        Count { name: name.to_string(), value: self.0.clone() }
    }
}

impl Makes for inside::Writing {
    type Made = String;

    fn make(&self, name: &str) -> String {
        name.to_uppercase()
    }
}

pub type CountsOf<N> = Many<inside::Counting<N>>;
pub type Counts = CountsOf<u32>;
pub type Words = Many<inside::Writing>;

/// For each of them, so also for `Counts`.
impl<N: Clone> CountsOf<N> {
    pub fn starting_at(value: N) -> Self {
        Many::create(inside::Counting(value))
    }
}

impl Words {
    pub fn new() -> Self {
        Many::create(inside::Writing)
    }
}

/// Nothing but this function gives one, so it has no name at all.
pub fn hidden() -> inside::Writing {
    inside::Writing
}
