//! A value that counts how often it is copied.

use std::sync::atomic::{AtomicUsize, Ordering};

static COPIES: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug)]
pub struct Counted(u32);

impl Counted {
    pub fn new(number: u32) -> Counted {
        Counted(number)
    }
    pub fn number(&self) -> u32 {
        self.0
    }
}
impl Clone for Counted {
    fn clone(&self) -> Counted {
        COPIES.fetch_add(1, Ordering::Relaxed);
        Counted(self.0)
    }
}
impl crate::Part for Counted {
    fn shown(&self) -> String {
        self.0.to_string()
    }
    fn blank() -> Counted {
        Counted(0)
    }
}
/// How many copies there were since the last call.
pub fn copies() -> usize {
    COPIES.swap(0, Ordering::Relaxed)
}
