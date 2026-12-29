//! `shapes` uses this crate and shows nothing of it, so a program can't name what is in it.

#[derive(Debug, Clone, PartialEq)]
pub struct Pack<T> {
    items: Vec<T>,
}
impl<T> Pack<T> {
    pub fn of(items: Vec<T>) -> Pack<T> {
        Pack { items }
    }
    pub fn count(&self) -> usize {
        self.items.len()
    }
}

/// What a type weighs is said in the crate of the type.
pub trait Weighed {
    type Weight;
    fn weight(&self) -> Self::Weight;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kilos(pub u32);

/// Every type has this, and only who can name the trait can use it.
pub trait Marked {
    fn is_marked(&self) -> bool {
        true
    }
}
impl<T> Marked for T {}
