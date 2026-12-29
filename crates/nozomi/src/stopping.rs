//! Ctrl-C in a terminal goes to `nozomi run` and to the program that it has started, and
//! `kill` only to `nozomi run`. The program may want to finish something first
//! (`Process.asked_to_stop`), so `nozomi run` stays until it has ended.

use std::io;
use std::process::{Child, ExitStatus};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

const CTRL_C: i32 = 2;
const SHOULD_END: i32 = 15;
const AS_BEFORE: usize = 0;
const IGNORED: usize = 1;

/// The program that runs, or 0.
static PROGRAM: AtomicI32 = AtomicI32::new(0);
/// The last signal that came meanwhile, or 0.
static HEARD: AtomicI32 = AtomicI32::new(0);

unsafe extern "C" {
    fn signal(number: i32, handler: usize) -> usize;
    fn kill(program: i32, number: i32) -> i32;
    fn raise(number: i32) -> i32;
}

/// It may interrupt anything, so it takes no memory and no lock.
extern "C" fn on_signal(number: i32) {
    HEARD.store(number, Relaxed);
    let program = PROGRAM.load(Relaxed);

    if number == SHOULD_END && program != 0 {
        // SAFETY: a handler may call it, and the program hasn't been waited for yet.
        unsafe { kill(program, number) };
    }
}

/// Waits for a program that was just started, and hands it the signals that only came here.
pub fn wait_for(program: &mut Child) -> io::Result<ExitStatus> {
    PROGRAM.store(program.id() as i32, Relaxed);

    for number in [CTRL_C, SHOULD_END] {
        // SAFETY: `on_signal` only does what a handler may do.
        unsafe {
            if signal(number, on_signal as *const () as usize) == IGNORED {
                signal(number, IGNORED);
            }
        }
    }

    let status = program.wait();
    PROGRAM.store(0, Relaxed);
    status
}

/// Ends `nozomi run` as its program has ended, if the same signal came to both. A shell then
/// sees that somebody stopped it.
pub fn end_like(status: ExitStatus) {
    let number = std::os::unix::process::ExitStatusExt::signal(&status);

    if let Some(number) = number.filter(|n| *n == HEARD.load(Relaxed)) {
        // SAFETY: both only take numbers.
        unsafe {
            signal(number, AS_BEFORE);
            raise(number);
        }
    }
}
