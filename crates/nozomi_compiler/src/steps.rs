//! How long each step of the compiler takes. `nozomi bench --compile` asks for it.

use std::cell::RefCell;
use std::io::Write;
use std::time::{Duration, Instant};

/// Names the file that gets a line for each step: `check 0.0123`.
pub const STEPS: &str = "NOZOMI_STEPS";

/// The steps that run now, the outermost first, with the time that others took inside them.
#[derive(Default)]
struct Steps {
    open: Vec<Duration>,
    done: Vec<(&'static str, Duration)>,
}

thread_local! {
    static CURRENT: RefCell<Steps> = RefCell::default();
}

/// Does the work, and notes how long it took if anybody asks. A step inside another one
/// isn't a part of that one's time.
pub fn step<T>(name: &'static str, work: impl FnOnce() -> T) -> T {
    let Some(file) = std::env::var_os(STEPS) else { return work() };
    CURRENT.with_borrow_mut(|s| s.open.push(Duration::ZERO));
    let start = Instant::now();
    let result = work();
    let took = start.elapsed();

    let lines = CURRENT.with_borrow_mut(|s| {
        let inside = s.open.pop().unwrap_or_default();
        s.done.push((name, took - inside));

        if let Some(outer) = s.open.last_mut() {
            *outer += took;
            return None;
        }

        let lines = s.done.drain(..).map(|(name, time)| format!("{name} {}\n", time.as_secs_f64()));
        Some(lines.collect::<String>())
    });

    if let Some(lines) = lines {
        let file = std::fs::OpenOptions::new().create(true).append(true).open(file);
        _ = file.and_then(|mut f| f.write_all(lines.as_bytes()));
    }

    result
}
