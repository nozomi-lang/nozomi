//! What can be made from a list of fixed length, and from one of any length.

pub struct Tray<T, const ROOM: usize> {
    items: Vec<T>,
    made_from: &'static str,
}
impl<T, const ROOM: usize, const LEN: usize> From<[T; LEN]> for Tray<T, ROOM> {
    fn from(items: [T; LEN]) -> Self {
        Tray { items: items.into(), made_from: "an array" }
    }
}
impl<Item: Clone, const SIZE: usize> From<&[Item]> for Tray<Item, SIZE> {
    fn from(items: &[Item]) -> Self {
        Tray { items: items.to_vec(), made_from: "a slice" }
    }
}
impl<T, const ROOM: usize> Tray<T, ROOM> {
    pub fn is_full(&self) -> bool {
        self.items.len() >= ROOM
    }
    pub fn made_from(&self) -> &str {
        self.made_from
    }
}

/// Lines that a function adds to if the caller wants them.
#[derive(Debug)]
pub struct Notes {
    lines: Vec<String>,
}
impl Notes {
    pub fn new() -> Notes {
        Notes { lines: vec![] }
    }
    pub fn count(&self) -> usize {
        self.lines.len()
    }
}
pub fn double(n: u32, notes: Option<&mut Notes>) -> u32 {
    if let Some(notes) = notes {
        notes.lines.push(format!("doubled {n}"));
    }

    n * 2
}
