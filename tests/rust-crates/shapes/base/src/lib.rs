//! What `shapes` shows as its own, with `pub use shapes_base::*`.

#[derive(Debug, Clone)]
pub struct Depth {
    pub meters: f64,
}

pub trait Deepen {
    fn deepen(&self, by: f64) -> Depth;
}
impl Deepen for f64 {
    fn deepen(&self, by: f64) -> Depth {
        Depth { meters: self + by }
    }
}

pub fn deepest(all: Vec<Depth>) -> Option<Depth> {
    all.into_iter().max_by(|a, b| a.meters.total_cmp(&b.meters))
}

pub mod units {
    pub const FATHOM: f64 = 1.8288;
}

pub fn old_pack(label: &str) -> shapes_packs::Pack {
    shapes_packs::Pack::named(label)
}

/// As `fallible_iterator` has them: whatever has steps can be made into them.
pub mod steps {
    pub trait Steps {
        type Step;
        fn step(&mut self) -> Option<Self::Step>;
    }
    pub trait IntoSteps {
        type Step;
        type Steps: Steps<Step = Self::Step>;
        fn into_steps(self) -> Self::Steps;
    }
    impl<S: Steps> IntoSteps for S {
        type Step = S::Step;
        type Steps = S;
        fn into_steps(self) -> S {
            self
        }
    }
}
