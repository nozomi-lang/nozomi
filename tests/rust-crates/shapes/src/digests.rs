//! A list whose length is a type, as the crates for hashes have one: only its `==` leads to an array.

pub trait Size {
    type Items<T>: AsRef<[T]>;
}

pub struct Three;
impl Size for Three {
    type Items<T> = [T; 3];
}

pub struct Fixed<T, S: Size>(S::Items<T>);
impl<T: PartialEq, S: Size<Items<T> = [T; N]>, const N: usize> PartialEq<[T; N]> for Fixed<T, S> {
    fn eq(&self, other: &[T; N]) -> bool {
        self.0 == *other
    }
}
impl<T: PartialEq, S: Size<Items<T> = [T; N]>, const N: usize> PartialEq<Fixed<T, S>> for [T; N] {
    fn eq(&self, other: &Fixed<T, S>) -> bool {
        *self == other.0
    }
}

pub fn digest(text: &str) -> Fixed<u8, Three> {
    let sum = |by: usize| text.bytes().step_by(by).fold(0u8, u8::wrapping_add);
    Fixed([sum(1), sum(2), sum(3)])
}
pub fn words(text: &str) -> Fixed<String, Three> {
    let mut words = text.split(' ').map(str::to_string);
    Fixed([(); 3].map(|()| words.next().unwrap_or_default()))
}

/// How many steps a table is made for, and the usual number.
pub struct Table<const L: usize>;
pub type UsualTable = Table<2>;

pub struct Sum<W, I = UsualTable> {
    start: W,
    table: std::marker::PhantomData<I>,
}
impl<const L: usize> Sum<u16, Table<L>> {
    pub fn new(start: &u16) -> Self {
        Sum { start: *start, table: std::marker::PhantomData }
    }
    pub fn of(&self, bytes: &[u8]) -> u16 {
        bytes.iter().fold(self.start, |sum, b| sum.wrapping_mul(L as u16) ^ u16::from(*b))
    }
    pub fn steps(&self) -> usize {
        L
    }
}
impl<const L: usize> Sum<u32, Table<L>> {
    pub fn new(start: &u32) -> Self {
        Sum { start: *start, table: std::marker::PhantomData }
    }
    pub fn of(&self, bytes: &[u8]) -> u32 {
        bytes.iter().fold(self.start, |sum, b| sum.wrapping_mul(L as u32) ^ u32::from(*b))
    }
}

pub struct First;
pub struct Last;

/// Which end comes first, and the usual one.
pub trait Order {
    const NAME: &'static str;
}
impl Order for First {
    const NAME: &'static str = "first";
}
impl Order for Last {
    const NAME: &'static str = "last";
}

pub struct Bits<T = usize, O: Order = First> {
    items: Vec<T>,
    order: std::marker::PhantomData<O>,
}
impl<T, O: Order> Bits<T, O> {
    pub fn new() -> Self {
        Self::with_capacity(0)
    }
    pub fn with_capacity(size: usize) -> Self {
        Bits { items: Vec::with_capacity(size), order: std::marker::PhantomData }
    }
    pub fn push(&mut self, item: T) {
        self.items.push(item);
    }
    pub fn about(&self) -> String {
        format!("{} from the {}", self.items.len(), O::NAME)
    }
}
