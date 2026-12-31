//! A trait for all types, whose `T` is also the name of a parameter of these types.

use std::fmt::Debug;

#[derive(Debug)]
pub struct Metres<T = f32> {
    pub long: T,
}

#[derive(Debug)]
pub struct Feet<T = f32> {
    pub long: T,
}

pub trait MadeFrom<T>: Sized {
    fn made_from(other: T) -> Self;
}

pub trait MadeInto<T>: Sized {
    fn made_into(self) -> T;
}

/// What the types themselves say.
pub trait Raw<T> {
    fn raw(other: T) -> Self;
}

impl<T, U: Raw<T>> MadeFrom<T> for U {
    fn made_from(other: T) -> U {
        U::raw(other)
    }
}

impl<T, U: MadeFrom<T>> MadeInto<U> for T {
    fn made_into(self) -> U {
        U::made_from(self)
    }
}

impl<T: Into<f64> + From<f32>> Raw<Metres<T>> for Feet<T> {
    fn raw(other: Metres<T>) -> Feet<T> {
        Feet { long: T::from(other.long.into() as f32 * 4.0) }
    }
}

impl<T: Into<f64> + From<f32>> Raw<Feet<T>> for Metres<T> {
    fn raw(other: Feet<T>) -> Metres<T> {
        Metres { long: T::from(other.long.into() as f32 / 4.0) }
    }
}
