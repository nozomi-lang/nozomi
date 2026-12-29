//! A type with a trait of another crate, which that crate also gives to all such types.

use shapes_base::steps::{IntoSteps, Steps};

/// It calls `f` with 0, 1 and so on.
pub struct Counted<F> {
    at: u32,
    f: F,
}
pub fn counted<B, F: FnMut(u32) -> B>(f: F) -> Counted<F> {
    Counted { at: 0, f }
}
impl<B, F: FnMut(u32) -> B> Steps for Counted<F> {
    type Step = B;
    fn step(&mut self) -> Option<B> {
        self.at += 1;
        (self.at <= 3).then(|| (self.f)(self.at - 1))
    }
}
pub fn all_steps<S: IntoSteps>(steps: S) -> Vec<S::Step> {
    let mut steps = steps.into_steps();
    std::iter::from_fn(|| steps.step()).collect()
}
