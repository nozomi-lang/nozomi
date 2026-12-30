//! Functions that get a function which gives futures.

use std::future::Future;

pub async fn in_turn(mut work: impl AsyncFnMut() -> usize) -> usize {
    work().await + work().await
}
pub async fn both_at_once(work: impl AsyncFn() -> usize) -> usize {
    let (one, two) = (work(), work());
    two.await + one.await
}
pub async fn just_once(work: impl AsyncFnOnce() -> usize) -> usize {
    let work = work();
    work.await
}
pub async fn with_title(work: impl AsyncFn(&str) -> usize) -> usize {
    let title = String::from("a title");
    work(&title).await
}

/// The function is gone before its future is done.
pub fn only_future<F: Future>(work: impl FnOnce() -> F) -> F {
    work()
}
pub fn first_of_many<F: Future>(mut work: impl FnMut() -> F) -> F {
    work()
}
pub fn with_name<F: Future>(work: impl FnOnce(&str) -> F) -> F {
    let name = String::from("roses");
    work(&name)
}
pub async fn two_futures<F: Future<Output = usize>>(mut work: impl FnMut() -> F) -> usize {
    let (one, two) = (work(), work());
    two.await + one.await
}

/// `Fut` has a name here, as most crates write it.
pub async fn twice<F, Fut>(mut work: F) -> usize
where
    F: FnMut() -> Fut,
    Fut: Future<Output = usize>,
{
    work().await + work().await
}
pub async fn once<F, Fut>(work: F) -> usize
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = usize>,
{
    work().await
}
/// It could do that on another thread.
pub async fn twice_elsewhere<F, Fut>(mut work: F) -> usize
where
    F: FnMut() -> Fut + Send,
    Fut: Future<Output = usize> + Send,
{
    work().await + work().await
}
