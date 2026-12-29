//! Derives for the operators of Rust, as `derive_more` has them.

#[doc(hidden)]
pub use shapes_derive::{Add, AddAssign, Mul, Neg};

/// Weights that `+` puts into one list.
#[derive(Clone, Debug)]
pub struct Weights(Vec<f64>);

impl Weights {
    pub fn new(first: f64) -> Weights {
        Weights(vec![first])
    }
}

impl std::ops::Add for Weights {
    type Output = Weights;

    fn add(mut self, other: Weights) -> Weights {
        self.0.extend(other.0);
        self
    }
}
