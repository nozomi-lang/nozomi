//! One type of which a parameter says what kind it is, as `Graph` and `UnGraph` in `petgraph`.

use crate::walks::Places;
use std::marker::PhantomData;
use std::ops::Index;

#[derive(Debug, Clone)]
pub enum OneWay {}
#[derive(Debug, Clone)]
pub enum TwoWay {}

pub trait Kind {
    const BOTH: bool;
}
impl Kind for OneWay {
    const BOTH: bool = false;
}
impl Kind for TwoWay {
    const BOTH: bool = true;
}

#[derive(Debug, Clone)]
pub struct Net<N, K = OneWay> {
    names: Vec<N>,
    ways: Vec<(usize, usize)>,
    kind: PhantomData<K>,
}
pub type OneWayNet<N> = Net<N, OneWay>;
pub type TwoWayNet<N> = Net<N, TwoWay>;

impl<N> Net<N, OneWay> {
    pub fn new() -> Self {
        Net { names: vec![], ways: vec![], kind: PhantomData }
    }
}
impl<N> Net<N, TwoWay> {
    pub fn new_two_way() -> Self {
        Net { names: vec![], ways: vec![], kind: PhantomData }
    }
}
impl<N, K: Kind> Net<N, K> {
    pub fn add_place(&mut self, name: N) -> usize {
        self.names.push(name);
        self.names.len() - 1
    }
    pub fn add_way(&mut self, from: usize, to: usize) {
        self.ways.push((from, to));
    }
    pub fn leads(&self, from: usize, to: usize) -> bool {
        self.ways.contains(&(from, to)) || K::BOTH && self.ways.contains(&(to, from))
    }
    pub fn into_kind<Other>(self) -> Net<N, Other> {
        Net { names: self.names, ways: self.ways, kind: PhantomData }
    }
}
impl<N, K> Index<usize> for Net<N, K> {
    type Output = N;
    fn index(&self, at: usize) -> &N {
        &self.names[at]
    }
}
impl<N, K: Kind> Places for Net<N, K> {
    type Place = usize;
    fn start(&self) -> usize {
        0
    }
    fn after(&self, place: &usize) -> Option<usize> {
        (0..self.names.len()).find(|to| to > place && self.leads(*place, *to))
    }
}

pub fn round_trip(names: Vec<String>) -> Net<String, TwoWay> {
    let ways = (1..names.len()).map(|i| (i, i - 1)).collect();
    Net { names, ways, kind: PhantomData }
}
pub fn count_ways<N>(net: &TwoWayNet<N>) -> usize {
    net.ways.len() * 2
}
