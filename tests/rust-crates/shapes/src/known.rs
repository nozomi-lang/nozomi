//! What a `const` can call, and what it can't.

use std::cell::Cell;

#[derive(Debug)]
pub struct Table {
    pub start: u32,
    squares: [u32; 256],
}

impl Table {
    pub const EMPTY: Table = Table { start: 0, squares: [0; 256] };

    pub const fn new(start: u32) -> Table {
        let mut squares = [0; 256];
        let mut i = 0;

        while i < 256 {
            squares[i] = start + (i * i) as u32;
            i += 1;
        }

        Table { start, squares }
    }

    pub const fn of(numbers: &[u32], step: (u32, bool)) -> Table {
        assert!(numbers.len() < 4, "a table is made of 3 numbers");
        Table::new(numbers[0] + if step.1 { step.0 } else { 0 })
    }

    pub fn made_later(start: u32) -> Table {
        Table::new(start)
    }

    pub fn square(&self, i: usize) -> u32 {
        self.squares[i]
    }
}

/// Says when it goes away.
pub struct Name(&'static str);

impl Name {
    pub const fn new(text: &'static str) -> Name {
        assert!(!text.is_empty());
        Name(text)
    }

    pub fn text(&self) -> &str {
        self.0
    }
}

impl Drop for Name {
    fn drop(&mut self) {
        println!("{} is gone", self.0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pair<T>(pub T, pub T);

impl<T: Copy> Pair<T> {
    pub const fn both(one: T) -> Pair<T> {
        Pair(one, one)
    }
}

pub const fn twice(n: u32) -> u32 {
    n * 2
}

pub const LIMIT: Option<u32> = Some(40);

/// Something in it can change.
pub struct Counter {
    pub name: &'static str,
    count: Cell<u32>,
}

impl Counter {
    pub const fn new(name: &'static str) -> Counter {
        Counter { name, count: Cell::new(0) }
    }

    pub fn next(&self) -> u32 {
        self.count.set(self.count.get() + 1);
        self.count.get()
    }
}
