//! A value that can stop with a panic whenever something happens to it.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};

/// How many more things may happen before the panic. Below zero, there is none.
static LEFT: AtomicI64 = AtomicI64::new(-1);
/// How many values there are now.
static ALIVE: AtomicI64 = AtomicI64::new(0);

pub fn stop_after(steps: i64) {
    LEFT.store(steps, SeqCst);
}

/// Something happens. While a panic is on its way, nothing stops.
pub fn step() {
    if !std::thread::panicking() && LEFT.load(SeqCst) >= 0 && LEFT.fetch_sub(1, SeqCst) == 0 {
        panic!("touched");
    }
}

pub fn alive() -> i64 {
    ALIVE.load(SeqCst)
}

/// Both at once, like `join` of `rayon`. A panic of one goes on here.
pub fn both<A, B, RA, RB>(a: A, b: B) -> (RA, RB)
where
    A: FnOnce() -> RA + Send,
    B: FnOnce() -> RB + Send,
    RA: Send,
    RB: Send,
{
    std::thread::scope(|scope| {
        let b = scope.spawn(b);
        let a = a();
        (a, b.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    })
}

/// Its number is in memory of its own, so freeing it twice is found.
pub struct Touchy(Box<u32>);

impl Touchy {
    pub fn new(number: u32) -> Touchy {
        ALIVE.fetch_add(1, SeqCst);
        Touchy(Box::new(number))
    }

    pub fn number(&self) -> u32 {
        *self.0
    }
}

impl Clone for Touchy {
    fn clone(&self) -> Touchy {
        step();
        Touchy::new(*self.0)
    }
}

impl PartialEq for Touchy {
    fn eq(&self, other: &Touchy) -> bool {
        step();
        self.0 == other.0
    }
}

impl Eq for Touchy {}

impl PartialOrd for Touchy {
    fn partial_cmp(&self, other: &Touchy) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Touchy {
    fn cmp(&self, other: &Touchy) -> Ordering {
        step();
        self.0.cmp(&other.0)
    }
}

impl Hash for Touchy {
    fn hash<H: Hasher>(&self, state: &mut H) {
        step();
        self.0.hash(state);
    }
}

impl fmt::Debug for Touchy {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        step();
        write!(f, "<{}>", self.0)
    }
}

impl fmt::Display for Touchy {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl Drop for Touchy {
    fn drop(&mut self) {
        ALIVE.fetch_sub(1, SeqCst);
        step();
    }
}
