//! Functions that get a borrowed map or set, as a filter of `tera` does.

use crate::ShapeError;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Part {
    pub name: String,
    pub size: u32,
}
impl Part {
    pub fn new(name: &str, size: u32) -> Part {
        Part {
            name: name.into(),
            size,
        }
    }
}

pub trait Filter: Send + Sync {
    fn apply(&self, value: &Part, args: &HashMap<String, Part>) -> Result<Part, ShapeError>;
}
impl<F> Filter for F
where
    F: Fn(&Part, &HashMap<String, Part>) -> Result<Part, ShapeError> + Send + Sync,
{
    fn apply(&self, value: &Part, args: &HashMap<String, Part>) -> Result<Part, ShapeError> {
        self(value, args)
    }
}

#[derive(Default)]
pub struct Filters {
    all: HashMap<String, Box<dyn Filter>>,
    args: HashMap<String, Part>,
}
impl Filters {
    pub fn new() -> Filters {
        Filters::default()
    }
    pub fn add<F: Filter + 'static>(&mut self, name: &str, filter: F) {
        self.all.insert(name.into(), Box::new(filter));
    }
    pub fn set(&mut self, name: &str, value: Part) {
        self.args.insert(name.into(), value);
    }
    pub fn run(&self, name: &str, value: &Part) -> Result<Part, ShapeError> {
        match self.all.get(name) {
            Some(filter) => filter.apply(value, &self.args),
            None => Err(ShapeError::Unknown(name.into())),
        }
    }
    pub fn count(&self, f: impl Fn(&HashMap<String, Part>) -> usize) -> usize {
        f(&self.args)
    }
}

pub fn with_lists(f: impl Fn(&HashMap<u32, Vec<Part>>) -> u32) -> u32 {
    f(&HashMap::from([(1, vec![Part::new("a", 3), Part::new("b", 4)])]))
}
pub fn with_counts(f: impl Fn(&HashMap<String, u32>) -> u32) -> u32 {
    f(&HashMap::from([("a".to_string(), 3)]))
}
pub fn with_set(f: impl Fn(&HashSet<Part>) -> usize) -> usize {
    f(&HashSet::from([Part::new("a", 3), Part::new("b", 4)]))
}

/// It can't be copied.
#[derive(Debug)]
pub struct Lock {
    pub number: u32,
}
pub fn with_locks(f: impl Fn(&HashMap<String, Lock>) -> usize) -> usize {
    f(&HashMap::from([("a".to_string(), Lock { number: 1 })]))
}
pub fn change_counts(f: impl Fn(&mut HashMap<String, u32>)) -> u32 {
    let mut counts = HashMap::from([("a".to_string(), 3)]);
    f(&mut counts);
    counts.values().sum()
}
