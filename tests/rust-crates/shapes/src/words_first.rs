//! What a `try` or an `await` in front of it would take away: a method of a Result, as `optional`
//! of `rusqlite`, and one of a value that `await` waits for, as `axum::serve`.

use std::future::{ready, IntoFuture, Ready};

pub struct Row(u32);

impl Row {
    pub fn get<T: From<u32>>(&self) -> T {
        T::from(self.0)
    }
}

pub struct Rows(u32);

pub fn rows(first: u32) -> Rows {
    Rows(first)
}

impl Rows {
    pub fn first<T, F: FnOnce(&Row) -> T>(&self, read: F) -> Result<T, String> {
        if self.0 == 0 { Err("no row".into()) } else { Ok(read(&Row(self.0))) }
    }
}

pub trait OrNone<T> {
    fn or_none(self) -> Result<Option<T>, String>;
}

impl<T> OrNone<T> for Result<T, String> {
    fn or_none(self) -> Result<Option<T>, String> {
        Ok(self.ok())
    }
}

pub struct Shift(u32);

pub fn shift(hours: u32) -> Shift {
    Shift(hours)
}

impl Shift {
    pub fn until(self, hours: u32) -> Shift {
        Shift(self.0.min(hours))
    }
}

impl IntoFuture for Shift {
    type Output = Result<u32, String>;
    type IntoFuture = Ready<Result<u32, String>>;

    fn into_future(self) -> Self::IntoFuture {
        ready(Ok(self.0))
    }
}
