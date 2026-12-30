//! Functions that get a function which gives futures.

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
