//! Two traits of one type can have a method of the same name. Rust takes that of the one with a `use`.

pub struct Kettle(pub u32);

pub trait Boils {}

impl Boils for Kettle {}

pub trait Heat {
    fn level(&self) -> u32;
    fn rest(&self) -> String;
}

pub trait Water {
    fn level(&self) -> String;
    fn rest(&self) -> u32;
}

impl<T: Boils> Heat for T {
    fn level(&self) -> u32 {
        90
    }
    fn rest(&self) -> String {
        "warm".into()
    }
}

impl<T: Boils> Water for T {
    fn level(&self) -> String {
        "full".into()
    }
    fn rest(&self) -> u32 {
        2
    }
}
