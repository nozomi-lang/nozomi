//! What a grid keeps its items in depends on its size, as in `nalgebra`: a
//! trait's associated type says it.

use std::fmt::Debug;
use std::ops::{Add, Mul};

/// A size that the type has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fixed<const N: usize>;
/// A size that only the value has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Free(pub usize);

pub trait Size: Copy {
    fn count(self) -> usize;
}
impl<const N: usize> Size for Fixed<N> {
    fn count(self) -> usize {
        N
    }
}
impl Size for Free {
    fn count(self) -> usize {
        self.0
    }
}
pub trait Known: Size {
    const SIZE: Self;
}
impl<const N: usize> Known for Fixed<N> {
    const SIZE: Self = Fixed;
}

pub struct Home;
pub trait Room<R: Size, C: Size = Fixed<1>> {
    type Items<T: Clone + Debug>: AsRef<[T]> + From<Vec<T>>;
}
impl<const R: usize, const C: usize> Room<Fixed<R>, Fixed<C>> for Home {
    type Items<T: Clone + Debug> = Block<T, R, C>;
}
impl<C: Size> Room<Free, C> for Home {
    type Items<T: Clone + Debug> = Heap<T>;
}

#[derive(Debug, Clone)]
pub struct Block<T, const R: usize, const C: usize>(Vec<T>);
#[derive(Debug, Clone)]
pub struct Heap<T>(Vec<T>);
impl<T, const R: usize, const C: usize> AsRef<[T]> for Block<T, R, C> {
    fn as_ref(&self) -> &[T] {
        &self.0
    }
}
impl<T, const R: usize, const C: usize> From<Vec<T>> for Block<T, R, C> {
    fn from(items: Vec<T>) -> Self {
        assert_eq!(items.len(), R * C);
        Block(items)
    }
}
impl<T> AsRef<[T]> for Heap<T> {
    fn as_ref(&self) -> &[T] {
        &self.0
    }
}
impl<T> From<Vec<T>> for Heap<T> {
    fn from(items: Vec<T>) -> Self {
        Heap(items)
    }
}

/// A grid with its items row by row.
#[derive(Debug, Clone)]
pub struct Grid<T, R, C, S> {
    pub rows: R,
    pub columns: C,
    items: S,
    of: std::marker::PhantomData<T>,
}
pub type Own<T, R, C> = Grid<T, R, C, <Home as Room<R, C>>::Items<T>>;
pub type Square<T> = Own<T, Fixed<2>, Fixed<2>>;
pub type Table<T> = Own<T, Free, Free>;
/// The number of columns is what the trait says without it.
pub type Column<T, const N: usize> = Grid<T, Fixed<N>, Fixed<1>, <Home as Room<Fixed<N>>>::Items<T>>;

fn grid<T: Clone + Debug, R: Size, C: Size>(rows: R, columns: C, items: Vec<T>) -> Own<T, R, C>
where
    Home: Room<R, C>,
{
    Grid { rows, columns, items: items.into(), of: std::marker::PhantomData }
}

impl<T: Clone + Debug + Default, R: Known, C: Known> Own<T, R, C>
where
    Home: Room<R, C>,
{
    pub fn empty() -> Self {
        grid(R::SIZE, C::SIZE, vec![T::default(); R::SIZE.count() * C::SIZE.count()])
    }
    pub fn of(items: Vec<T>) -> Self {
        grid(R::SIZE, C::SIZE, items)
    }
}
impl<T: Clone + Debug + Default> Own<T, Free, Free> {
    pub fn empty(rows: usize, columns: usize) -> Self {
        grid(Free(rows), Free(columns), vec![T::default(); rows * columns])
    }
}
impl<T: Clone + Debug, R: Size, C: Size, S: AsRef<[T]>> Grid<T, R, C, S> {
    pub fn items(&self) -> Vec<T> {
        self.items.as_ref().to_vec()
    }
    pub fn at(&self, row: usize, column: usize) -> T {
        self.items.as_ref()[row * self.columns.count() + column].clone()
    }
    pub fn turned(&self) -> Own<T, C, R>
    where
        Home: Room<C, R>,
    {
        let (rows, columns) = (self.rows.count(), self.columns.count());
        let items = (0..columns).flat_map(|c| (0..rows).map(move |r| (r, c))).map(|(r, c)| self.at(r, c));
        grid(self.columns, self.rows, items.collect())
    }
}
impl<T, R: Size, M: Size, C: Size, A: AsRef<[T]>, B: AsRef<[T]>> Mul<Grid<T, M, C, B>> for Grid<T, R, M, A>
where
    T: Clone + Debug + Default + Add<Output = T> + Mul<Output = T>,
    Home: Room<R, C>,
{
    type Output = Own<T, R, C>;
    fn mul(self, by: Grid<T, M, C, B>) -> Own<T, R, C> {
        let mut items = Vec::new();
        for r in 0..self.rows.count() {
            for c in 0..by.columns.count() {
                let parts = (0..self.columns.count()).map(|m| self.at(r, m) * by.at(m, c));
                items.push(parts.fold(T::default(), |a, b| a + b));
            }
        }
        grid(self.rows, by.columns, items)
    }
}

/// The whole numbers that go with a type.
pub trait Real {
    type Whole;
    fn cut(self) -> Self::Whole;
}
impl Real for f64 {
    type Whole = i64;
    fn cut(self) -> i64 {
        self as i64
    }
}
impl Real for f32 {
    type Whole = i32;
    fn cut(self) -> i32 {
        self as i32
    }
}
/// It is there for all of them, by what `Real` says.
pub trait Counted {
    type Count;
}
impl<T: Real> Counted for T {
    type Count = Option<T::Whole>;
}
pub fn count<T: Real>(x: T, is_there: bool) -> <T as Counted>::Count {
    is_there.then(|| x.cut())
}

/// Cuts a length into as many parts as the caller wants.
pub struct Cuts(pub u32);
impl Cuts {
    pub fn parts<const N: usize>(&self) -> [u32; N] {
        std::array::from_fn(|i| self.0 / N as u32 + u32::from((i as u32) < self.0 % N as u32))
    }
    pub fn ends(&self) -> [Option<u32>; 2] {
        [Some(0), Some(self.0)]
    }
}
pub fn halves(n: u32) -> [u32; 2] {
    [n / 2, n - n / 2]
}
/// The first word, and as many of the next as the caller wants.
pub fn words<const N: usize>(text: &str) -> (&str, [&str; N]) {
    let mut words = text.split(' ');
    let first = words.next().unwrap_or("");
    (first, std::array::from_fn(|_| words.next().unwrap_or("")))
}
pub fn ends(n: u32) -> ([u32; 2], bool) {
    ([0, n], n > 0)
}

/// Keeps its items in a list whose length is in the type.
pub struct Packed<L>(pub L);
pub trait Cells {
    type Cell;
    fn first(&self) -> Self::Cell;
}
impl<T: Copy, const N: usize> Cells for Packed<[T; N]> {
    type Cell = T;
    fn first(&self) -> T {
        self.0[0]
    }
}
pub fn packed() -> Packed<[u32; 3]> {
    Packed([7, 8, 9])
}
pub fn first_cell<C: Cells>(of: &C) -> C::Cell {
    of.first()
}
