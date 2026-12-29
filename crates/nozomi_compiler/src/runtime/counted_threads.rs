// ---- the threads that can go on, for `CoreChannel`. If there are none, then all of them wait
// for each other. A thread that waits for the threads of its `par for` isn't counted.

use std::sync::atomic::AtomicUsize;

static ACTIVE: AtomicUsize = AtomicUsize::new(1);

fn threads_start(count: usize) { ACTIVE.fetch_add(count, Order::SeqCst); }
fn threads_end(count: usize) { ACTIVE.fetch_sub(count, Order::SeqCst); }
fn thread_goes_on() { threads_start(1) }
/// Only a thread that is active can wake another one, so nothing happens after the last one.
fn thread_waits() { if ACTIVE.fetch_sub(1, Order::SeqCst) == 1 { all_wait() } }

/// A `par for` with an `await`.
struct LoopRounds { at: &'static str, all: usize, threads: usize, left: usize }
static ROUNDS: Mutex<Vec<(usize, LoopRounds)>> = Mutex::new(Vec::new());

fn rounds_left(key: usize, rounds: LoopRounds) {
    let mut all = ROUNDS.lock().unwrap();

    match all.iter_mut().find(|r| r.0 == key) {
        Some(known) => known.1 = rounds,
        None => all.push((key, rounds)),
    }
}
fn rounds_are_done(key: usize) { ROUNDS.lock().unwrap().retain(|r| r.0 != key) }

fn all_wait() -> ! {
    let rounds = ROUNDS.lock().unwrap();

    if let Some((_, r)) = rounds.iter().find(|r| r.1.left > 0) {
        let (s, have) = if r.left == 1 { ("", "hasn't") } else { ("s", "haven't") };
        let (is, more) = if r.threads == 1 { ("is", "") } else { ("are", "s") };
        let what = format!(
            "every thread waits for a `CoreChannel`, and {} round{s} of this `par for` {have} started: \
             there {is} only {} thread{more} for {} rounds",
            r.left, r.threads, r.all
        );
        let help = "put the sides that need each other in one round, with `join`, or have no more rounds than `Task.cores`";
        stop(&what, r.at, &format!("\n  help: {help}"))
    }

    stop(
        "every thread waits for a `CoreChannel`, and nobody is left who could send to it or receive from it",
        "the tasks of this program",
        "\n  help: call `close` after the last `send`, and then every `recv` ends",
    )
}
