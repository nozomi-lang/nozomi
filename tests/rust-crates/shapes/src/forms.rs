//! A type with one `From` for each of its forms, as the `DateTime` of `chrono`.

use std::marker::PhantomData;

pub struct Near;
pub struct Far;

pub struct Stamp<Zone> {
    pub at: u64,
    zone: PhantomData<Zone>,
}

pub struct Seconds(pub u64);

impl<Zone> Stamp<Zone> {
    fn new(at: u64) -> Stamp<Zone> {
        Stamp { at, zone: PhantomData }
    }
}

impl From<Stamp<Near>> for Stamp<Far> {
    fn from(other: Stamp<Near>) -> Self {
        Stamp::new(other.at + 7)
    }
}
impl From<Stamp<Far>> for Stamp<Near> {
    fn from(other: Stamp<Far>) -> Self {
        Stamp::new(other.at - 7)
    }
}
impl From<Seconds> for Stamp<Near> {
    fn from(time: Seconds) -> Self {
        Stamp::new(time.0)
    }
}
impl From<Seconds> for Stamp<Far> {
    fn from(time: Seconds) -> Self {
        Stamp::new(time.0 + 7)
    }
}
impl From<bool> for Stamp<Far> {
    fn from(late: bool) -> Self {
        Stamp::new(if late { 99 } else { 1 })
    }
}

impl Stamp<Far> {
    pub fn far_only(&self) -> String {
        format!("far {}", self.at)
    }
}
