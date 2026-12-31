//! Iterators that can also give their items from the end.

/// The numbers up to `end`, in steps.
#[derive(Debug, Clone)]
pub struct Steps {
    next: u32,
    end: u32,
    step: u32,
}

impl Steps {
    pub fn new(next: u32, end: u32, step: u32) -> Steps {
        Steps { next, end, step }
    }
}

impl Iterator for Steps {
    type Item = u32;

    fn next(&mut self) -> Option<Self::Item> {
        let is = self.next;
        self.next += self.step;
        (is < self.end).then_some(is)
    }
}

impl DoubleEndedIterator for Steps {
    fn next_back(&mut self) -> Option<Self::Item> {
        (self.next < self.end).then(|| {
            let is = self.next + (self.end - 1 - self.next) / self.step * self.step;
            self.end = is;
            is
        })
    }

    fn nth_back(&mut self, n: usize) -> Option<Self::Item> {
        self.end = self.end.saturating_sub(n as u32 * self.step);
        self.next_back()
    }
}

/// The items of a list, each with its place.
#[derive(Debug)]
pub struct Placed<T> {
    all: std::collections::VecDeque<T>,
    first: usize,
}

pub fn placed<T>(all: Vec<T>) -> Placed<T> {
    Placed { all: all.into(), first: 0 }
}

impl<U> Iterator for Placed<U> {
    type Item = (usize, U);

    fn next(&mut self) -> Option<Self::Item> {
        self.first += 1;
        Some((self.first - 1, self.all.pop_front()?))
    }
}

impl<V> DoubleEndedIterator for Placed<V> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let last = self.all.pop_back()?;
        Some((self.first + self.all.len(), last))
    }
}

/// The numbers of a list where they are.
#[derive(Debug)]
pub struct Numbers<'a>(&'a [u32]);

pub fn numbers(all: &[u32]) -> Numbers<'_> {
    Numbers(all)
}

impl<'a> Iterator for Numbers<'a> {
    type Item = &'a u32;

    fn next(&mut self) -> Option<Self::Item> {
        let (first, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(first)
    }
}

impl DoubleEndedIterator for Numbers<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let (last, rest) = self.0.split_last()?;
        self.0 = rest;
        Some(last)
    }
}
