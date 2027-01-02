//! How much of the stack is in use on a web page, where nobody can look at the stack itself: what
//! takes it is counted. See `World::max_nested`.
//!
//! It is the same for the whole thread, as a value that is copied knows no machine.

use super::run::{Machine, Out};
use super::steps::At;
use super::value::Value;
use crate::world::stack_is_full;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// How much each of these takes, compared to the others.
pub const STEP_COST: usize = 1;
pub const CALL_COST: usize = 2;
/// A node in a node, when something goes through a value.
const NODE_COST: usize = 3;

thread_local! {
    static USED: Cell<usize> = const { Cell::new(0) };
    /// The depth of the running function. Somewhere in it a value ends, and its `drop` runs there.
    static DEPTH: Cell<u16> = const { Cell::new(0) };
    static MOST: Cell<usize> = const { Cell::new(usize::MAX) };
    /// Did something stop in the middle of a value? Then what it gave is wrong.
    static WAS_FULL: Cell<bool> = const { Cell::new(false) };
}

/// Has any program had a limit? Elsewhere, a look at this is all that the counting costs.
static IS_COUNTED: AtomicBool = AtomicBool::new(false);

#[inline(always)]
pub fn is_counted() -> bool {
    IS_COUNTED.load(Relaxed)
}

/// A program starts.
pub fn start(most: usize) {
    if most != usize::MAX {
        IS_COUNTED.store(true, Relaxed);
    }

    USED.set(0);
    DEPTH.set(0);
    MOST.set(most);
    WAS_FULL.set(false);
}

pub fn take(cost: usize) -> bool {
    let used = USED.get() + cost;
    let fits = used <= MOST.get();

    if fits {
        USED.set(used);
    }

    fits
}
pub fn give_back(cost: usize) {
    USED.set(USED.get() - cost);
}

/// Another function runs. Gives the depth of the one before.
pub fn runs(depth: u16) -> u16 {
    DEPTH.replace(depth)
}

/// Goes into a node of a value, or not if it is too deep for that. Whoever asked for it has to look
/// at `Machine::was_room` then.
#[inline(always)]
pub fn inside<R>(f: impl FnOnce() -> R) -> Option<R> {
    if !is_counted() {
        return Some(f());
    }
    if !take(NODE_COST) {
        WAS_FULL.set(true);
        return None;
    }

    let result = f();
    give_back(NODE_COST);
    Some(result)
}

impl Machine<'_> {
    /// Was there enough of the stack for what just went through a value?
    #[inline]
    pub fn was_room(&mut self, at: At) -> Result<(), Out> {
        if is_counted() && WAS_FULL.get() {
            Err(self.value_is_too_deep(at))
        } else {
            Ok(())
        }
    }
    #[cold]
    fn value_is_too_deep(&mut self, at: At) -> Out {
        self.stop(at, "the call stack is too deep (this value has too many others inside each other)")
    }

    /// Runs a `drop`, which can end a value with another `drop`, and so on. Nobody knows which step
    /// it ends in.
    pub fn call_drop(&mut self, function: u32, at: At) -> Result<Value, Out> {
        let cost = STEP_COST * usize::from(DEPTH.get());

        if is_counted() && !take(cost) {
            return Err(self.stop(at, stack_is_full(self.calls)));
        }

        let result = self.call(function, at);

        if is_counted() {
            give_back(cost);
        }

        result
    }

    /// The same for what needs the machine, and can call functions of the program.
    pub fn inside<R>(&mut self, at: At, f: impl FnOnce(&mut Self) -> Result<R, Out>) -> Result<R, Out> {
        inside(|| f(self)).unwrap_or_else(|| Err(self.value_is_too_deep(at)))
    }
}
