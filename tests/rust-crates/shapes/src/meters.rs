//! A trait whose methods a function with a type parameter calls.

mod sealed {
    pub trait Sealed {}
}

pub trait Named {
    fn name(&self) -> &str;
}

pub trait Meter: Named + sealed::Sealed {
    type Unit: std::fmt::Display;

    fn next(&mut self) -> u32;
    fn unit(&self) -> Self::Unit;
    fn add(&mut self, more: &[u32], why: &str) -> usize;
    fn last(&self) -> Option<&u32>;
    fn shows<T: std::fmt::Debug>(&self, what: T) -> String;
    fn twice(&mut self) -> u32 {
        self.next() + self.next()
    }
}

/// It has a type in its brackets.
pub trait Turn<T> {
    fn turned(&self, by: T) -> T;
}
impl Turn<u32> for Gauge {
    fn turned(&self, by: u32) -> u32 {
        by
    }
}

#[derive(Debug, Clone)]
pub struct Gauge {
    pub values: Vec<u32>,
}
impl Gauge {
    pub fn new(first: u32) -> Gauge {
        Gauge { values: vec![first] }
    }
}
impl sealed::Sealed for Gauge {}
impl Named for Gauge {
    fn name(&self) -> &str {
        "gauge"
    }
}
impl Meter for Gauge {
    type Unit = char;
    fn next(&mut self) -> u32 {
        let next = self.values.last().map_or(0, |n| n + 1);
        self.values.push(next);
        next
    }
    fn unit(&self) -> char {
        'm'
    }
    fn add(&mut self, more: &[u32], _: &str) -> usize {
        self.values.extend(more);
        self.values.len()
    }
    fn last(&self) -> Option<&u32> {
        self.values.last()
    }
    fn shows<T: std::fmt::Debug>(&self, what: T) -> String {
        format!("{what:?}")
    }
}

/// One with no name, and no type of its own.
pub trait Steps {
    fn step(&mut self) -> u32;
    fn label(&self) -> &str;
}
struct Up(u32);
impl Steps for Up {
    fn step(&mut self) -> u32 {
        self.0 += 1;
        self.0
    }
    fn label(&self) -> &str {
        "up"
    }
}
pub fn steps() -> impl Steps {
    Up(0)
}
pub fn boxed_steps(from: u32) -> Box<dyn Steps> {
    Box::new(Up(from))
}
