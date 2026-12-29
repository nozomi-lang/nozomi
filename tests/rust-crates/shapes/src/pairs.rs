//! A type parameter that is only what a trait says for the arguments, as in the `TextDiff`
//! of `similar`.

pub trait Lined {
    fn first(&self) -> &Self;
    fn size(&self) -> usize;
}

impl Lined for str {
    fn first(&self) -> &str {
        self.lines().next().unwrap_or("")
    }
    fn size(&self) -> usize {
        self.len()
    }
}

impl Lined for [u8] {
    fn first(&self) -> &[u8] {
        &self[..self.len().min(1)]
    }
    fn size(&self) -> usize {
        self.len()
    }
}

pub trait Input<'a> {
    type Output: Lined + ?Sized;
    fn input(self) -> &'a Self::Output;
}

impl<'a> Input<'a> for &'a str {
    type Output = str;
    fn input(self) -> &'a str {
        self
    }
}

impl<'a> Input<'a> for &'a String {
    type Output = str;
    fn input(self) -> &'a str {
        self
    }
}

impl<'a> Input<'a> for &'a Vec<u8> {
    type Output = [u8];
    fn input(self) -> &'a [u8] {
        self
    }
}

pub struct Pair<'old, 'new, T: ?Sized> {
    old: &'old T,
    new: &'new T,
}

impl<'old, 'new, T: Lined + ?Sized> Pair<'old, 'new, T> {
    pub fn sizes(&self) -> (usize, usize) {
        (self.old.size(), self.new.size())
    }
    pub fn first(&self) -> &'old T {
        self.old.first()
    }
}

pub fn pair<'old, 'new, Old, New, T>(old: Old, new: New) -> Pair<'old, 'new, T>
where
    Old: Input<'old, Output = T>,
    New: Input<'new, Output = T>,
    T: Lined + ?Sized,
{
    Pair { old: old.input(), new: new.input() }
}
