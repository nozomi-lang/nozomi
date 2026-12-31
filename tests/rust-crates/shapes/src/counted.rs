//! Iterators without a name that count the items they make.

use std::sync::atomic::{AtomicUsize, Ordering};

static MADE: AtomicUsize = AtomicUsize::new(0);

fn count<T>(_: &T) {
    MADE.fetch_add(1, Ordering::Relaxed);
}

/// How many items were made since the last call.
pub fn made() -> usize {
    MADE.swap(0, Ordering::Relaxed)
}

/// These have no end.
pub fn numbers_from(first: u32) -> impl Iterator<Item = u32> {
    (first..).inspect(count)
}

pub fn numbers_to(end: u32) -> Box<dyn Iterator<Item = u32>> {
    Box::new((0..end).inspect(count))
}

#[derive(Debug, Clone)]
pub struct Jar {
    pub label: String,
    pub grams: u32,
}

pub struct Shelf {
    jars: Vec<Jar>,
}
impl Shelf {
    pub fn new(labels: Vec<String>) -> Shelf {
        Shelf { jars: labels.into_iter().zip(1..).map(|(label, i)| Jar { label, grams: i * 100 }).collect() }
    }
    pub fn add(&mut self, label: &str) {
        self.jars.push(Jar { label: label.to_string(), grams: 50 });
    }
    pub fn all(&self) -> impl Iterator<Item = &Jar> {
        self.jars.iter().inspect(count)
    }
    pub fn labels(&self) -> impl Iterator<Item = &str> {
        self.jars.iter().map(|jar| jar.label.as_str()).inspect(count)
    }
    pub fn grams(&self) -> impl Iterator<Item = u32> + '_ {
        self.jars.iter().map(|jar| jar.grams).inspect(count)
    }
    pub fn all_mut(&mut self) -> impl Iterator<Item = &mut Jar> {
        self.jars.iter_mut().inspect(count)
    }
    pub fn into_all(self) -> impl Iterator<Item = Jar> {
        self.jars.into_iter().inspect(count)
    }
}
