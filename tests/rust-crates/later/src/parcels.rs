//! Something that gives one value after the other, or none for a long time.

use std::future::pending;
use std::ops::Deref;

pub struct Parcels {
    left: u32,
    is_late: bool,
}

impl Parcels {
    pub fn of(count: u32) -> Parcels {
        Parcels { left: count, is_late: false }
    }
    pub fn late() -> Parcels {
        Parcels { left: 1, is_late: true }
    }
    pub async fn next(&mut self) -> Option<u32> {
        if self.is_late {
            pending::<()>().await;
        }
        self.left = self.left.checked_sub(1)?;
        Some(self.left)
    }
    pub async fn weight(&self) -> u32 {
        self.left * 10
    }
}

/// Leads to what it has.
pub struct Van(Parcels);
impl Van {
    pub fn with(parcels: Parcels) -> Van {
        Van(parcels)
    }
}
impl Deref for Van {
    type Target = Parcels;
    fn deref(&self) -> &Parcels {
        &self.0
    }
}
