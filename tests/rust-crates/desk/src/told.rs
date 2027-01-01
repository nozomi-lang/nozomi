//! What is in the brackets has to have a trait for this to be read or given by a handler.

use crate::{FromPath, IntoReply, Reply};

pub trait Tell {
    fn tell(&self) -> String;
}

impl Tell for u32 {
    fn tell(&self) -> String {
        format!("number {self}")
    }
}

pub trait Hear: Sized {
    fn hear(said: &str) -> Self;
}

impl Hear for u32 {
    fn hear(said: &str) -> u32 {
        said.len() as u32
    }
}

/// As `Json<T>` of `axum`.
pub struct Told<T>(pub T);

impl<T: Tell> IntoReply for Told<T> {
    fn into_reply(self) -> Reply {
        Reply(200, self.0.tell())
    }
}

impl<S, T: Hear> FromPath<S> for Told<T> {
    fn from_path(path: &str, _: &S) -> Result<Self, Reply> {
        Ok(Told(T::hear(path)))
    }
}
