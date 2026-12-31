//! A future that is woken in every way that is allowed, at random times: before its first `poll`
//! has ended, by another thread, more than once, for nothing, and when it is long gone.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (x ^ (x >> 31)) % n
    }

    /// Mostly nothing, or a moment as long as a poll takes, or much longer.
    fn moment(&mut self) -> u64 {
        match self.below(4) {
            0 => 0,
            1 => self.below(30),
            2 => self.below(300),
            _ => self.below(5000),
        }
    }
}

/// A step that another thread ends.
struct Step {
    is_done: AtomicBool,
    /// The one of the last `poll`: only that has to be called.
    waker: Mutex<Waker>,
}

impl Step {
    fn wake(&self) {
        let waker = self.waker.lock().unwrap().clone();
        waker.wake();
    }
}

/// What a helper does with a step.
struct Job {
    step: Arc<Step>,
    waits: u64,
    wakes_for_nothing: u64,
    waits_again: u64,
    wakes_too_late: u64,
    has_woken: Arc<AtomicBool>,
}

static HELPERS: LazyLock<Vec<Sender<Job>>> = LazyLock::new(|| (0..3).map(|_| helper()).collect());
/// Each step and when it began, for `watch`.
static STEPS: Mutex<Vec<(Instant, Weak<Step>)>> = Mutex::new(Vec::new());

fn helper() -> Sender<Job> {
    let (send, jobs) = channel::<Job>();
    std::thread::spawn(move || {
        for job in jobs {
            spin(job.waits);

            for _ in 0..job.wakes_for_nothing {
                job.step.wake();
                spin(job.waits_again);
            }

            job.step.is_done.store(true, SeqCst);
            job.step.wake();
            job.has_woken.store(true, SeqCst);
            let kept = job.step.waker.lock().unwrap().clone();

            for _ in 0..job.wakes_too_late {
                spin(job.waits_again);
                kept.wake_by_ref();
            }
        }
    });
    send
}

fn spin(times: u64) {
    (0..times).for_each(|_| std::hint::spin_loop());
}

struct Answer<T> {
    random: Random,
    steps: u64,
    now: Option<Arc<Step>>,
    value: Option<T>,
}

/// Gives `value` after so many steps, each of which ends in a way that `seed` decides.
pub fn answer<T: Unpin>(seed: u64, steps: u64, value: T) -> impl Future<Output = T> {
    Answer { random: Random(seed), steps, now: None, value: Some(value) }
}

impl<T: Unpin> Future for Answer<T> {
    type Output = T;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<T> {
        let me = &mut *self;

        if let Some(step) = &me.now {
            step.waker.lock().unwrap().clone_from(context.waker());

            if !step.is_done.load(SeqCst) {
                return Poll::Pending;
            }

            me.now = None;
        }

        while me.steps > 0 {
            me.steps -= 1;

            if me.random.below(4) > 0 {
                me.begin(context);
                return Poll::Pending;
            }
        }

        Poll::Ready(me.value.take().expect("nobody asks again after the answer"))
    }
}

impl<T> Answer<T> {
    fn begin(&mut self, context: &mut Context) {
        let random = &mut self.random;
        let step = Arc::new(Step { is_done: AtomicBool::new(false), waker: Mutex::new(context.waker().clone()) });
        self.now = Some(step.clone());
        STEPS.lock().unwrap().push((Instant::now(), Arc::downgrade(&step)));

        // It wakes itself, once or more often.
        if random.below(3) == 0 {
            step.is_done.store(true, SeqCst);
            (0..=random.below(3)).for_each(|_| context.waker().wake_by_ref());
            return;
        }

        if random.below(4) == 0 {
            context.waker().wake_by_ref();
        }

        let has_woken = Arc::new(AtomicBool::new(false));
        let is_before_the_end = random.below(3) == 0;
        let job = Job {
            step,
            waits: if is_before_the_end { 0 } else { random.moment() },
            wakes_for_nothing: random.below(3),
            waits_again: random.moment(),
            wakes_too_late: random.below(3),
            has_woken: has_woken.clone(),
        };
        HELPERS[random.below(3) as usize].send(job).unwrap();

        while is_before_the_end && !has_woken.load(SeqCst) {
            std::thread::yield_now();
        }

        spin(random.moment());
    }
}

/// Ends the program if a future still has a step after so many seconds: then a wake was lost.
/// It looks at each step, because the others may go on.
pub fn watch(seconds: u64) {
    let limit = Duration::from_secs(seconds);

    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(200));
        let mut steps = STEPS.lock().unwrap();
        steps.retain(|(_, step)| step.strong_count() > 0);

        if steps.iter().any(|(begin, _)| begin.elapsed() > limit) {
            println!("a wake was lost");
            std::process::exit(1);
        }
    });
}
