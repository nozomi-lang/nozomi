//! A task that awaits a future of a Rust crate only gets a place where a wake finds it when it
//! has to wait. No wake may be lost while it gets one. This is `runtime/from_rust.rs` with a small
//! loop around it, so that Miri can try the orders that a computer hardly ever has:
//! `MIRIFLAGS=-Zmiri-many-seeds cargo +nightly miri test -p nozomi_compiler --test wakes_in_order`

#![allow(dead_code)]

use nz::{from_rust, run, run_a_moment};
use std::future::poll_fn;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::task::{Poll, Waker};
use std::thread::{spawn, JoinHandle};

const ROUNDS: usize = if cfg!(miri) { 8 } else { 3000 };

mod nz {
    use std::cell::{Cell, RefCell};
    use std::future::{poll_fn, Future};
    use std::pin::pin;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering as Order};
    use std::sync::{Arc, Condvar, Mutex};
    use std::task::{Context, Poll, Waker};
    use std::time::{Duration, Instant};

    include!("../src/runtime/from_rust.rs");

    pub struct Task {
        is_ready: Cell<bool>,
        outside: Outside,
    }
    impl Task {
        fn wait_until(&self, _: Instant) {}
        fn stop_waiting(&self, _: Instant) {}
        fn has_waited_until(&self, _: Instant) -> bool {
            false
        }
    }
    fn wake(task: &Rc<Task>) {
        task.is_ready.set(true);
    }
    fn task() -> Rc<Task> {
        HERE.with(|h| h.task.clone())
    }

    struct Outside;
    impl Outside {
        fn way(&self) -> Way {
            Way
        }
    }
    struct Way;
    struct WaitsOutside;
    impl WaitsOutside {
        fn new() -> WaitsOutside {
            WaitsOutside
        }
    }

    const CANCELLED: u8 = 1;

    #[derive(Default)]
    pub struct Limits {
        until: Option<Instant>,
        waiting: RefCell<Slots>,
    }
    impl Limits {
        fn stopped_before_trying(&self, _: bool) -> Option<u8> {
            None
        }
        fn stopped_by(&self, _: Option<Instant>) -> Option<u8> {
            None
        }
    }
    async fn cut<T>() -> T {
        unreachable!("nothing stops it")
    }
    async fn breathe() -> bool {
        false
    }

    #[derive(Default)]
    struct Slots(Vec<Option<Rc<Task>>>);
    impl Slots {
        fn add(&mut self, task: Rc<Task>) -> usize {
            self.0.push(Some(task));
            self.0.len() - 1
        }
        fn take(&mut self, place: usize) {
            self.0[place] = None;
        }
    }

    struct Here {
        task: Rc<Task>,
        limits: RefCell<Rc<Limits>>,
    }
    thread_local! {
        static HERE: Here = Here {
            task: Rc::new(Task { is_ready: Cell::new(false), outside: Outside }),
            limits: RefCell::default(),
        };
        static WAITING: RefCell<Slots> = RefCell::default();
        static BELL: Arc<Bell> = Arc::default();
    }

    #[derive(Default)]
    struct Bell {
        woken: Mutex<Vec<usize>>,
        rings: Condvar,
    }
    impl Bell {
        fn here() -> Arc<Bell> {
            BELL.with(Arc::clone)
        }
        fn wake(self: &Arc<Bell>, place: usize, _: &Way) {
            if BELL.try_with(|bell| Arc::ptr_eq(bell, self)).unwrap_or(false) {
                wake_at(place);
            } else {
                self.woken.lock().unwrap().push(place);
                self.rings.notify_one();
            }
        }
        fn sleep(&self) {
            let woken = self.woken.lock().unwrap();
            let limit = Duration::from_secs(20);
            let (mut woken, end) = self.rings.wait_timeout_while(woken, limit, |woken| woken.is_empty()).unwrap();
            assert!(!end.timed_out(), "a wake was lost");
            woken.drain(..).for_each(wake_at);
        }
    }
    fn wake_at(place: usize) {
        WAITING.with(|waiting| waiting.borrow().0[place].iter().for_each(wake));
    }

    /// Polls a task again only when something has woken it.
    pub fn run<T>(work: impl Future<Output = T>) -> T {
        let mut work = pin!(work);

        loop {
            if let Poll::Ready(value) = work.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                return value;
            }

            while !task().is_ready.replace(false) {
                Bell::here().sleep();
            }
        }
    }

    /// Polls it once, and drops it.
    pub fn run_a_moment(work: impl Future) {
        _ = pin!(work).poll(&mut Context::from_waker(Waker::noop()));
        task().is_ready.set(false);
    }
}

/// `count` threads that each say that the step is done and wake it `times`. `Relaxed`, so that
/// only the wake itself puts anything in order.
fn wake_from_threads(waker: &Waker, is_done: &Arc<AtomicBool>, count: usize, times: usize) -> Vec<JoinHandle<()>> {
    let helper = |_| {
        let (waker, is_done) = (waker.clone(), is_done.clone());
        spawn(move || {
            is_done.store(true, Relaxed);
            (0..times).for_each(|_| waker.wake_by_ref());
        })
    };
    (0..count).map(helper).collect()
}

/// A future with so many steps, and the threads that wake it.
async fn steps(steps: usize, threads: usize, times: usize) {
    for _ in 0..steps {
        let is_done = Arc::new(AtomicBool::new(false));
        let mut helpers = Vec::new();

        poll_fn(|context| {
            if is_done.load(Relaxed) {
                return Poll::Ready(());
            }

            if helpers.is_empty() {
                helpers = wake_from_threads(context.waker(), &is_done, threads, times);
            }

            Poll::Pending
        })
        .await;
        helpers.into_iter().for_each(|helper| helper.join().unwrap());
    }
}

#[test]
fn another_thread_wakes_it_while_it_gets_a_place() {
    (0..ROUNDS).for_each(|_| run(from_rust(steps(1, 1, 1))));
}

#[test]
fn another_thread_wakes_it_again() {
    (0..ROUNDS / 4).for_each(|_| run(from_rust(steps(3, 1, 1))));
}

#[test]
fn threads_wake_it_together_and_twice() {
    (0..ROUNDS / 4).for_each(|_| run(from_rust(steps(2, 2, 2))));
}

#[test]
fn it_wakes_itself_before_it_waits() {
    let mut polls = 0;
    run(from_rust(poll_fn(|context| {
        polls += 1;
        context.waker().wake_by_ref();
        context.waker().wake_by_ref();
        if polls == 4 {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })));
    assert_eq!(polls, 4);
}

#[test]
fn a_thread_wakes_it_when_it_is_gone() {
    for _ in 0..ROUNDS {
        let is_done = Arc::new(AtomicBool::new(false));
        let mut helpers = Vec::new();
        run_a_moment(from_rust(poll_fn(|context| {
            helpers = wake_from_threads(context.waker(), &is_done, 1, 2);
            Poll::<()>::Pending
        })));
        // The next one can wait in the same thread, and hears the old news.
        run(from_rust(steps(1, 1, 1)));
        helpers.into_iter().for_each(|helper| helper.join().unwrap());
    }
}
