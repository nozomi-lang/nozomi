//! `E: Runs<Base = B>` says what the `B` of a function is, as in the `execute` of `sqlx`.

use std::fmt::Debug;
use std::marker::PhantomData;

pub trait Base {
    type Made: Debug;

    fn made(rows: usize) -> Self::Made;
}

pub struct Small;

#[derive(Debug)]
pub struct SmallMade {
    pub rows: usize,
}

impl Base for Small {
    type Made = SmallMade;

    fn made(rows: usize) -> SmallMade {
        SmallMade { rows }
    }
}

pub trait Runs {
    type Base: Base;

    fn rows(&self) -> usize;
}

pub struct Pool<B> {
    pub size: usize,
    base: PhantomData<B>,
}

pub type SmallPool = Pool<Small>;

impl<B> Pool<B> {
    pub fn new(size: usize) -> Pool<B> {
        Pool { size, base: PhantomData }
    }
}

impl<B: Base> Runs for &Pool<B> {
    type Base = B;

    fn rows(&self) -> usize {
        self.size
    }
}

pub struct Raw(pub String);

impl Raw {
    pub async fn run<E, B>(self, on: E) -> Result<B::Made, String>
    where
        B: Base,
        E: Runs<Base = B>,
    {
        Ok(B::made(on.rows() + self.0.len()))
    }
}
