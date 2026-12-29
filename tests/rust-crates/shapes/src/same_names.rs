//! Two traits of one type can have a method of the same name. Rust takes that of the one with a `use`.

pub struct Kettle(pub u32);

pub trait Boils {}

impl Boils for Kettle {}
impl Boils for u32 {}

pub trait Heat {
    fn level(&self) -> u32;
    fn rest(&self) -> String;
    fn best() -> u32;
}

pub trait Water {
    fn level(&self) -> String;
    fn rest(&self) -> u32;
    fn best() -> u32;
}

impl<T: Boils> Heat for T {
    fn level(&self) -> u32 {
        90
    }
    fn rest(&self) -> String {
        "warm".into()
    }
    fn best() -> u32 {
        95
    }
}

impl<T: Boils> Water for T {
    fn level(&self) -> String {
        "full".into()
    }
    fn rest(&self) -> u32 {
        2
    }
    fn best() -> u32 {
        3
    }
}

/// It has a `level` of its own.
pub struct Pot;

impl Boils for Pot {}

impl Pot {
    pub fn level(&self) -> char {
        'c'
    }
}

pub struct Pan;

pub trait Weight {
    fn size(&self) -> u32;
}

/// No program can use its `size`.
pub trait Address {
    fn size(&self) -> *const Pan;
}

impl Address for Pan {
    fn size(&self) -> *const Pan {
        self
    }
}

impl Weight for Pan {
    fn size(&self) -> u32 {
        700
    }
}

/// A trait can be there for several types, and not all of them can be used.
pub trait Holds<T> {
    fn holds(&self, what: T) -> bool;
}

impl Holds<*const u8> for Pan {
    fn holds(&self, _: *const u8) -> bool {
        false
    }
}

impl Holds<u32> for Pan {
    fn holds(&self, what: u32) -> bool {
        what < 3
    }
}
