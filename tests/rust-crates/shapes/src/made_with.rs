//! Traits whose argument says what is in the brackets of the type.

#[derive(Debug)]
pub struct Inches<T>(pub T);

#[derive(Debug)]
pub struct Yards<T>(pub T);

#[derive(Debug)]
pub struct Width<T>(pub T);

pub trait Measured<From>: Sized {
    fn measured(from: From) -> Self;
}

pub trait Doubled<T>: Sized {
    fn doubled(from: T) -> Self;
}

impl<T> Measured<Inches<T>> for Width<T> {
    fn measured(from: Inches<T>) -> Width<T> {
        Width(from.0)
    }
}
impl<T> Doubled<Inches<T>> for Width<(T, T)>
where
    T: Clone,
{
    fn doubled(from: Inches<T>) -> Width<(T, T)> {
        Width((from.0.clone(), from.0))
    }
}

impl<T> From<Inches<T>> for Width<T> {
    fn from(from: Inches<T>) -> Width<T> {
        Width(from.0)
    }
}
impl<T> From<Yards<T>> for Width<Vec<T>> {
    fn from(from: Yards<T>) -> Width<Vec<T>> {
        Width(vec![from.0])
    }
}
impl<T> From<[T; 2]> for Width<T> {
    fn from([_, from]: [T; 2]) -> Width<T> {
        Width(from)
    }
}
impl From<bool> for Width<u8> {
    fn from(from: bool) -> Width<u8> {
        Width(from as u8)
    }
}
