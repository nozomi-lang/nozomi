//! Helpers shared by the random compiler tests (`random_edits`, `random_numbers`,
//! `random_pages`, `random_programs`).

#![allow(dead_code)]

pub mod chains;
pub mod changes;
pub mod closures;
pub mod ends;
pub mod gen;
pub mod interpret;
pub mod layout;
pub mod lent;
pub mod options;
pub mod own;
pub mod pages;
pub mod plain;
pub mod programs;
pub mod proofs;
pub mod replaced;

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::sync::mpsc;
use std::time::Duration;

/// xorshift64: the same choices on every run.
pub struct Rng(pub u64);

impl Rng {
    pub fn from_seed(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn for_program(seed: u64, program: &str, edit: usize) -> Rng {
        let mix = |h: u64, b: u64| (h ^ b).wrapping_mul(0x100_0000_01b3);
        let start = program.bytes().fold(mix(seed, edit as u64), |h, b| mix(h, b.into()));
        Rng(start | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        ((self.next_u64() >> 8) % n.max(1) as u64) as usize
    }

    pub fn chance(&mut self, num: usize, den: usize) -> bool {
        self.below(den) < num
    }

    pub fn pick<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.below(all.len())]
    }
}

pub fn setting(name: &str) -> Option<u64> {
    std::env::var(name).ok().map(|v| v.parse().unwrap_or_else(|_| panic!("{name} is not a number")))
}

thread_local! {
    static PANIC: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
    static IS_CAUGHT: Cell<bool> = const { Cell::new(false) };
}

/// Install a panic hook that records the location and message on the panicking thread, or
/// prints them if nobody asks for them there.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();

        match IS_CAUGHT.get() {
            true => PANIC.set(Some((at, info.to_string()))),
            false => _ = writeln!(std::io::stderr(), "{info}"),
        }
    }));
}

/// Run `f` on a named thread with an 8 MiB stack and a time limit.
/// Returns `Ok(value)`, `Err((location, message))` on panic, or aborts/returns timeout.
pub fn run_catching<T: Send + 'static>(
    name: String,
    timeout: Duration,
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<Result<T, (String, String)>, ()> {
    run_catching_deep(8 << 20, name, timeout, f)
}

/// The same with a stack of this size.
pub fn run_catching_deep<T: Send + 'static>(
    stack: usize,
    name: String,
    timeout: Duration,
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<Result<T, (String, String)>, ()> {
    let (done, wait) = mpsc::channel();
    let thread = std::thread::Builder::new().name(name).stack_size(stack);
    thread
        .spawn(move || {
            IS_CAUGHT.set(true);
            let res = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
                Ok(v) => Ok(v),
                Err(_) => Err(PANIC.take().unwrap_or_else(|| ("unknown".into(), "panic".into()))),
            };
            let _ = done.send(res);
        })
        .expect("cannot start a thread");

    wait.recv_timeout(timeout).map_err(|_| ())
}

/// Same as `run_catching`, aborting the process if the timeout expires (for `random_edits`).
pub fn run_or_abort(name: String, timeout: Duration, f: impl FnOnce() + Send + 'static) -> Option<(String, String)> {
    match run_catching(name.clone(), timeout, f) {
        Ok(Ok(())) => None,
        Ok(Err(panic)) => Some(panic),
        Err(()) => {
            let _ = writeln!(std::io::stderr(), "{name} never ends");
            std::process::abort()
        }
    }
}
