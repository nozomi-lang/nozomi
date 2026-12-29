//! What a crate hides from its documentation, and a program meets all the same.
use std::marker::PhantomData;

/// What a `Call` is doing. Each has methods of its own, and nobody has to name one.
pub mod state {
    #[doc(hidden)]
    pub struct Ready;
    #[doc(hidden)]
    pub struct Sent;
}

pub struct Call<S> {
    text: String,
    state: PhantomData<S>,
}
impl Call<state::Ready> {
    pub fn new(text: &str) -> Self {
        Call { text: text.into(), state: PhantomData }
    }
    pub fn send(self) -> Call<state::Sent> {
        Call { text: self.text, state: PhantomData }
    }
}
impl Call<state::Sent> {
    pub fn count(&self) -> usize {
        self.text.len()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Yes,
    No(u32),
    #[doc(hidden)]
    __Later,
}
pub fn answer(n: u32) -> Answer {
    match n {
        0 => Answer::Yes,
        1 => Answer::No(n),
        _ => Answer::__Later,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Settings {
    pub loud: bool,
    #[doc(hidden)]
    pub __unstable: u8,
}
impl Settings {
    pub fn new() -> Self {
        Settings::default()
    }
}
