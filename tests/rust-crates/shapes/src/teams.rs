//! What the first tool beside a team's own crate meets: a default method, and an iterator with a name.

use std::slice::Iter;

pub trait Named {
    fn name(&self) -> String;

    fn loud(&self) -> String {
        self.name().to_uppercase()
    }
    /// Another trait has one too.
    fn short(&self) -> String {
        self.name().chars().take(3).collect()
    }
}

pub trait Tagged {
    fn tag(&self) -> u32;

    fn short(&self) -> String {
        format!("#{}", self.tag())
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub size: u32,
}

pub struct Shelf {
    entries: Vec<Entry>,
}
impl Shelf {
    pub fn of(names: &[&str]) -> Shelf {
        Shelf { entries: names.iter().map(|n| Entry { name: n.to_string(), size: n.len() as u32 }).collect() }
    }
    pub fn entries(&self) -> Entries<'_> {
        Entries { left: self.entries.iter() }
    }
    pub fn iter(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }
}

pub struct Entries<'a> {
    left: Iter<'a, Entry>,
}
impl<'a> Iterator for Entries<'a> {
    type Item = &'a Entry;

    fn next(&mut self) -> Option<&'a Entry> {
        self.left.next()
    }
}

pub fn names<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> String {
    entries.into_iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", ")
}

/// Its result borrows what the iterator gives.
pub fn largest<'a>(entries: impl Iterator<Item = &'a Entry>) -> Option<&'a Entry> {
    entries.max_by_key(|e| e.size)
}

/// This asks for no more than it needs.
pub fn first_long<'a, I>(entries: I, size: u32) -> String
where
    I: IntoIterator<Item = &'a Entry>,
{
    entries.into_iter().find(|e| e.size >= size).map(|e| e.name.clone()).unwrap_or_default()
}
