//! Traits that only a borrow has, although its type can be copied, as the `Contains` of `ipnet`.

use inside::Covers;
use std::net::Ipv4Addr;

#[derive(Clone, Copy)]
pub struct Dot(pub u32, pub u32);

/// All dots up to this one.
#[derive(Clone, Copy)]
pub struct Field(pub Dot);

pub trait Holds<T> {
    fn has(&self, other: T) -> bool;
}

impl Holds<&Dot> for Field {
    fn has(&self, other: &Dot) -> bool {
        other.0 <= self.0 .0 && other.1 <= self.0 .1
    }
}

impl<'a> Holds<&'a Field> for Field {
    fn has(&self, other: &'a Field) -> bool {
        self.has(&other.0)
    }
}

impl Holds<&Ipv4Addr> for Field {
    fn has(&self, other: &Ipv4Addr) -> bool {
        u32::from(other.octets()[3]) <= self.0 .0
    }
}

mod inside {
    /// Nobody outside sees this one.
    pub trait Covers<T> {
        fn all(&self, other: T) -> bool;
    }

    impl Covers<&super::Dot> for super::Field {
        fn all(&self, other: &super::Dot) -> bool {
            other.0 < self.0 .0
        }
    }
}

impl Field {
    pub fn covers<T>(&self, other: T) -> bool
    where
        Self: inside::Covers<T>,
    {
        self.all(other)
    }

    pub fn holds<T>(&self, other: T) -> bool
    where
        Self: Holds<T>,
    {
        self.has(other)
    }
}

pub trait Weighs {
    fn weight(self) -> u32;
}

impl Weighs for &Dot {
    fn weight(self) -> u32 {
        self.0 + self.1
    }
}

/// Both forms of this one have it.
impl Weighs for Field {
    fn weight(self) -> u32 {
        self.0.weight()
    }
}

impl Weighs for &Field {
    fn weight(self) -> u32 {
        self.0.weight()
    }
}

pub fn weigh(what: impl Weighs) -> u32 {
    what.weight()
}

pub struct Mark(pub String);

impl From<&Dot> for Mark {
    fn from(dot: &Dot) -> Self {
        Mark(format!("{}x{}", dot.0, dot.1))
    }
}

pub fn mark(at: impl Into<Mark>) -> String {
    at.into().0
}
