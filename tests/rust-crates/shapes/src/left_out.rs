//! Types with fields that a program can't name.

pub struct Parcel {
    pub weight: u32,
    pub sender: String,
    pub(crate) price: u32,
}

#[non_exhaustive]
pub struct Stamp {
    pub cents: u32,
}

pub enum Letter {
    #[non_exhaustive]
    Sent { days: u32 },
    Lost { days: u32 },
}

impl Parcel {
    pub fn new(weight: u32) -> Parcel {
        Parcel { weight, sender: "a friend".into(), price: weight * 2 }
    }

    pub fn price(&self) -> u32 {
        self.price
    }
}

pub fn stamp() -> Stamp {
    Stamp { cents: 80 }
}

pub fn letters() -> Vec<Letter> {
    vec![Letter::Sent { days: 2 }, Letter::Lost { days: 9 }]
}
