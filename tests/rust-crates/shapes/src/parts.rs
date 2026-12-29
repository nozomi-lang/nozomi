//! A type parameter that is a part of what another trait gives.

pub trait Gives {
    type Item;

    fn give(self) -> Self::Item;
}

pub struct Bag<T>(T);

impl<T> Bag<T> {
    pub fn new(inside: T) -> Self {
        Bag(inside)
    }
}

impl<T> Gives for Bag<T> {
    type Item = T;

    fn give(self) -> T {
        self.0
    }
}

pub trait MayGive {
    type Good;
    type Bad;

    fn good(self) -> Option<Self::Good>;
    fn bad(self) -> Option<Self::Bad>;
}

impl<G: Gives<Item = Result<T, E>>, T, E> MayGive for G {
    type Good = T;
    type Bad = E;

    fn good(self) -> Option<T> {
        self.give().ok()
    }

    fn bad(self) -> Option<E> {
        self.give().err()
    }
}

/// What two of them give, if both do.
pub fn both<A: MayGive, B: MayGive>(a: A, b: B) -> Option<(A::Good, B::Good)> {
    Some((a.good()?, b.good()?))
}
