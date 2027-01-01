//! Layers on a registry, as `tracing-subscriber` has them.

mod ends {
    /// Only the prelude shows it, and not its name.
    pub trait Start {
        fn start(self) -> String;
    }

    impl<T: super::Source> Start for T {
        fn start(self) -> String {
            format!("{} started", self.name())
        }
    }
}

pub mod start {
    pub use super::ends::Start;
}

/// As `tracing_subscriber::prelude` is.
pub mod go {
    pub use super::ends::Start as _;
}

pub trait Source {
    fn name(&self) -> String;
}

/// A layer on something says of what it is one.
pub trait Sheet<S> {
    fn note(&self) -> String;
}

pub trait Pile: Source + Sized {
    fn with<L: Sheet<Self>>(self, sheet: L) -> Piled<L, Self> {
        Piled { sheet, below: self }
    }
}
impl<T: Source> Pile for T {}

pub struct Ground;

impl Source for Ground {
    fn name(&self) -> String {
        "ground".to_string()
    }
}

pub fn ground() -> Ground {
    Ground
}

pub struct Piled<L, S> {
    sheet: L,
    below: S,
}

impl<S: Source, L: Sheet<S>> Source for Piled<L, S> {
    fn name(&self) -> String {
        format!("{} + {}", self.below.name(), self.sheet.note())
    }
}

/// What it lies on is only in its type.
pub struct Lines<S> {
    is_loud: bool,
    on: std::marker::PhantomData<fn(S)>,
}

impl<S> Lines<S> {
    pub fn loud(self, is_loud: bool) -> Lines<S> {
        Lines { is_loud, on: self.on }
    }
}

pub fn lines<S>() -> Lines<S> {
    Lines { is_loud: false, on: std::marker::PhantomData }
}

impl<S: Source> Sheet<S> for Lines<S> {
    fn note(&self) -> String {
        if self.is_loud { "LINES" } else { "lines" }.to_string()
    }
}
