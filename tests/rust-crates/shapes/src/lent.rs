//! Types with a borrow among their arguments, as `ignore::Match<&Glob>` is one.

use crate::ShapeError;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// What a search gives.
#[derive(Debug, Clone, PartialEq)]
pub enum Found<T> {
    Nothing,
    One(T),
}
impl<T> Found<T> {
    pub fn is_one(&self) -> bool {
        matches!(self, Found::One(_))
    }
    pub fn item(&self) -> Option<&T> {
        match self {
            Found::Nothing => None,
            Found::One(x) => Some(x),
        }
    }
    pub fn into_item(self) -> Option<T> {
        match self {
            Found::Nothing => None,
            Found::One(x) => Some(x),
        }
    }
    pub fn or(self, other: Found<T>) -> Found<T> {
        if self.is_one() {
            self
        } else {
            other
        }
    }
}
pub fn found<T>(x: T) -> Found<T> {
    Found::One(x)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub name: String,
    pub size: u32,
}
impl Rule {
    pub fn new(name: &str, size: u32) -> Rule {
        Rule {
            name: name.into(),
            size,
        }
    }
    pub fn doubled(&self) -> u32 {
        self.size * 2
    }
}

#[derive(Debug, Clone, Default)]
pub struct Rules {
    all: Vec<Rule>,
}
impl Rules {
    pub fn new() -> Rules {
        Rules::default()
    }
    pub fn add(&mut self, name: &str, size: u32) {
        self.all.push(Rule::new(name, size));
    }
    pub fn find(&self, name: &str) -> Found<&Rule> {
        self.all
            .iter()
            .find(|r| r.name == name)
            .map_or(Found::Nothing, Found::One)
    }
    pub fn first(&self) -> Option<Found<&Rule>> {
        self.all.first().map(Found::One)
    }
    pub fn check(&self, name: &str) -> Result<Found<&Rule>, ShapeError> {
        match self.find(name) {
            Found::Nothing => Err(ShapeError::Unknown(name.into())),
            rule => Ok(rule),
        }
    }
    pub fn change(&mut self, name: &str) -> Found<&mut Rule> {
        self.all
            .iter_mut()
            .find(|r| r.name == name)
            .map_or(Found::Nothing, Found::One)
    }
    pub fn searches(&self) -> Vec<Found<&Rule>> {
        self.all.iter().map(Found::One).collect()
    }
    /// Text, seen in many ways.
    pub fn text(&self) -> Found<&str> {
        self.all
            .first()
            .map_or(Found::Nothing, |r| Found::One(r.name.as_str()))
    }
    pub fn owned_text(&self) -> Found<&String> {
        self.all
            .first()
            .map_or(Found::Nothing, |r| Found::One(&r.name))
    }
    pub fn tidy_text(&self) -> Found<Cow<'_, str>> {
        self.all
            .first()
            .map_or(Found::Nothing, |r| Found::One(crate::tidy(&r.name)))
    }
    pub fn path(&self) -> Found<PathBuf> {
        self.all
            .first()
            .map_or(Found::Nothing, |r| Found::One(PathBuf::from(&r.name)))
    }
    pub fn boxed(&self) -> Found<Box<Rule>> {
        self.all
            .first()
            .map_or(Found::Nothing, |r| Found::One(Box::new(r.clone())))
    }
    pub fn list(&self) -> Found<&[Rule]> {
        Found::One(&self.all)
    }
    pub fn size(&self) -> Found<&u32> {
        self.all
            .first()
            .map_or(Found::Nothing, |r| Found::One(&r.size))
    }
    pub fn ends(&self) -> Found<[u32; 2]> {
        match (self.all.first(), self.all.last()) {
            (Some(a), Some(b)) => Found::One([a.size, b.size]),
            _ => Found::Nothing,
        }
    }
}

/// A key and its value, where the map keeps them.
#[derive(Debug, Clone, Copy)]
pub struct Entry<'a, K, V> {
    pair: (&'a K, &'a V),
}
impl<'a, K, V> Entry<'a, K, V> {
    pub fn pair(&self) -> (&'a K, &'a V) {
        self.pair
    }
    pub fn value(&self) -> &'a V {
        self.pair.1
    }
}
#[derive(Debug, Clone, Default)]
pub struct Sorted<K, V> {
    all: BTreeMap<K, V>,
}
impl<K: Ord, V> Sorted<K, V> {
    pub fn new() -> Sorted<K, V> {
        Sorted {
            all: BTreeMap::new(),
        }
    }
    pub fn put(&mut self, key: K, value: V) -> Option<V> {
        self.all.insert(key, value)
    }
    pub fn size(&self) -> usize {
        self.all.len()
    }
    pub fn first(&self) -> Option<Entry<'_, K, V>> {
        self.all.iter().next().map(|pair| Entry { pair })
    }
    pub fn first_pair(&self) -> Found<(&K, &V)> {
        self.all.iter().next().map_or(Found::Nothing, Found::One)
    }
}

/// It keeps what it is made of.
#[derive(Debug, Clone)]
pub struct Search<'a> {
    rules: &'a Rules,
    pub steps: u32,
}
impl<'a> Search<'a> {
    pub fn new(rules: &'a Rules) -> Search<'a> {
        Search { rules, steps: 0 }
    }
    pub fn step(&mut self) -> Found<&'a Rule> {
        self.steps += 1;
        self.rules
            .all
            .get(self.steps as usize - 1)
            .map_or(Found::Nothing, Found::One)
    }
    pub fn count(&self) -> usize {
        self.rules.all.len()
    }
}
/// The longest of these texts.
pub fn longest<'a>(texts: &'a [String]) -> Found<&'a str> {
    texts
        .iter()
        .max_by_key(|t| t.len())
        .map_or(Found::Nothing, |t| Found::One(t))
}
/// The biggest of these rules.
pub fn biggest(rules: &[Rule]) -> Found<&Rule> {
    rules
        .iter()
        .max_by_key(|r| r.size)
        .map_or(Found::Nothing, Found::One)
}
/// Only what is in the list has to last.
pub fn shortest<'a>(texts: &[&'a str]) -> Found<&'a str> {
    texts
        .iter()
        .min_by_key(|t| t.len())
        .map_or(Found::Nothing, |t| Found::One(t))
}
pub fn itself<'a>(text: &&'a str) -> Found<&'a str> {
    Found::One(text)
}
pub fn if_any(text: Option<&String>, list: Option<&Vec<String>>) -> usize {
    text.map_or(0, |t| t.len()) + list.map_or(0, |l| l.len())
}
pub fn all_sizes(lists: &[&[String]]) -> usize {
    lists.iter().map(|l| l.len()).sum()
}
pub fn both<'a>(rules: &'a [&'a Rule]) -> Found<&'a Rule> {
    rules.first().map_or(Found::Nothing, |r| Found::One(*r))
}
/// An error of Rust's own library, whose type Nozomi doesn't keep.
pub fn number(text: &str) -> Found<std::num::ParseIntError> {
    text.parse::<u32>().err().map_or(Found::Nothing, Found::One)
}
/// It can be copied if what is in it can.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Twice<T>(pub T, pub T);
pub fn twice<T: Clone>(x: T) -> Twice<T> {
    Twice(x.clone(), x)
}
impl Rules {
    pub fn twice(&self) -> Option<Twice<&Rule>> {
        self.all.first().map(twice)
    }
    pub fn best(&self) -> Best<'_> {
        Best {
            rule: self.find("best"),
            name: self.text(),
        }
    }
}
#[derive(Debug, Clone)]
pub struct Best<'a> {
    pub rule: Found<&'a Rule>,
    pub name: Found<&'a str>,
}
pub fn if_rule(rule: Option<&Rule>) -> u32 {
    rule.map_or(0, |r| r.size)
}

/// Its parameter has a default, and a program sees what it is: `url::Host` is such a type.
#[derive(Debug, Clone, PartialEq)]
pub enum Place<S = String> {
    Named(S),
    Nowhere,
}
impl Place<String> {
    pub fn read(text: &str) -> Place<String> {
        Place::Named(text.into())
    }
}
impl<'a> Place<&'a str> {
    pub fn to_owned(&self) -> Place<String> {
        match self {
            Place::Named(name) => Place::Named(name.to_string()),
            Place::Nowhere => Place::Nowhere,
        }
    }
}
impl Rules {
    pub fn place(&self) -> Option<Place<&str>> {
        self.all.first().map(|r| Place::Named(r.name.as_str()))
    }
}

/// How a `Group` counts: a program sees nothing of it, as with the hasher of a set.
#[derive(Debug, Clone, Default)]
pub struct ByOne;
#[derive(Debug, Clone, Default)]
pub struct ByTwo;
#[derive(Debug, Clone, Default)]
pub struct Group<T, S = ByOne> {
    all: Vec<T>,
    step: S,
}
impl<T> Group<T> {
    pub fn new() -> Group<T> {
        Group {
            all: Vec::new(),
            step: ByOne,
        }
    }
    pub fn by_two(self) -> Group<T, ByTwo> {
        Group {
            all: self.all,
            step: ByTwo,
        }
    }
}
impl<T, S> Group<T, S> {
    pub fn add(&mut self, item: T) {
        self.all.push(item);
    }
    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.all.iter()
    }
    pub fn with<'a, S2>(&'a self, other: &'a Group<T, S2>) -> Groups<'a, T, S, S2> {
        Groups {
            one: self,
            other,
            at: 0,
        }
    }
}
impl<'a, T, S> IntoIterator for &'a Group<T, S> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.all.iter()
    }
}
pub struct Groups<'a, T, S, S2> {
    one: &'a Group<T, S>,
    other: &'a Group<T, S2>,
    at: usize,
}
impl<'a, T, S, S2> Iterator for Groups<'a, T, S, S2> {
    type Item = &'a T;
    fn next(&mut self) -> Option<&'a T> {
        self.at += 1;
        self.one.all.iter().chain(&self.other.all).nth(self.at - 1)
    }
}

/// A list has it, and so has an array of any length.
pub trait Weigh {
    fn weight(&self) -> u32;
}
impl<const N: usize> Weigh for [u8; N] {
    fn weight(&self) -> u32 {
        self[..].weight()
    }
}
impl Weigh for [u8] {
    fn weight(&self) -> u32 {
        self.iter().map(|b| u32::from(*b)).sum()
    }
}

/// An array inside the brackets of another type, as `ndarray`'s `Array2<A>` is.
pub type Ends = Found<[u32; 2]>;
pub fn ends_of(a: u32, b: u32) -> Ends {
    Found::One([a, b])
}
pub struct Holder<T> {
    pub found: Found<[T; 2]>,
}
impl<T> Holder<T> {
    pub fn new(a: T, b: T) -> Self {
        Holder { found: Found::One([a, b]) }
    }
    pub fn first(&self) -> Option<&T> {
        match &self.found {
            Found::One([a, _]) => Some(a),
            Found::Nothing => None,
        }
    }
}
