//! What takes any future, as `spawn` of `tokio` does.

use std::future::Future;

pub struct Held<T>(pub T);

pub async fn hold<F: Future>(future: F) -> Held<F::Output> {
    Held(future.await)
}
