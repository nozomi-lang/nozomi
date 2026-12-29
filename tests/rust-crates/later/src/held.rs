//! What takes any future, as `spawn` of `tokio` does, and gives a type with its `Output`.

use std::future::Future;

pub struct Held<T>(pub T);

pub async fn hold<F: Future>(future: F) -> Held<F::Output> {
    Held(future.await)
}

/// It could poll the future on another thread.
pub async fn hold_anywhere<F: Future + Send + 'static>(future: F) -> Held<F::Output> {
    Held(future.await)
}
