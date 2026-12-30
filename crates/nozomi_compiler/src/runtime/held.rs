// ---- a crate that keeps the thread until a future is done, as `block_on` of `futures` does
//
// Where `run` is, our own tasks only go on when the crate gives the thread back. If it waits for
// one of them, nothing happens any more. `check` finds most of these calls. This finds the others,
// such as one in a function that isn't `async` itself, and stops the program.

use std::sync::atomic::AtomicU32;

/// What such a crate waits for.
pub struct Held<F> { work: Pin<Box<F>>, by: std::sync::Arc<HeldBy>, waker: Waker, looks: std::sync::Arc<Looks>, stops: fn() }
/// How the crate hears that it can go on.
struct HeldBy { waker: Mutex<Option<Waker>>, is_woken: AtomicBool }
impl std::task::Wake for HeldBy {
    fn wake(self: std::sync::Arc<HeldBy>) {
        self.is_woken.store(true, Order::Release);
        let waker = self.waker.lock().unwrap().clone();
        waker.into_iter().for_each(Waker::wake);
    }
}
#[derive(Default)]
struct Looks {
    count: AtomicU32,
    /// Will nobody wake the crate any more?
    is_stuck: AtomicBool,
    is_watched: AtomicBool,
}
thread_local! {
    /// What is polled now.
    static HELD: RefCell<Option<std::sync::Arc<HeldBy>>> = const { RefCell::new(None) };
}

/// `stops` ends the program, with the name of what keeps the thread.
pub fn held<F: Future>(work: F, stops: fn()) -> Held<F> {
    let by = std::sync::Arc::new(HeldBy { waker: Mutex::new(None), is_woken: AtomicBool::new(false) });
    Held { work: Box::pin(work), waker: Waker::from(by.clone()), by, looks: Default::default(), stops }
}
impl<F: Future> Future for Held<F> {
    type Output = F::Output;
    fn poll(self: Pin<&mut Self>, context: &mut Context) -> Poll<F::Output> {
        let held = self.get_mut();

        if !HERE.with(|h| h.runs.get()) {
            return held.work.as_mut().poll(context);
        }

        held.looks.is_stuck.store(false, Order::Release);
        held.looks.count.fetch_add(1, Order::Release);
        held.by.is_woken.store(false, Order::Release);
        *held.by.waker.lock().unwrap() = Some(context.waker().clone());
        let outside = HELD.replace(Some(held.by.clone()));
        let result = held.work.as_mut().poll(&mut Context::from_waker(&held.waker));
        HELD.set(outside);

        // Two of these are here. Whoever has another one can still wake the crate.
        let has_others = std::sync::Arc::strong_count(&held.by) > 2;

        if result.is_pending() && !has_others && !held.by.is_woken.load(Order::Acquire) {
            held.looks.is_stuck.store(true, Order::Release);
            held.looks.watch(held.stops);
        }

        result
    }
}
impl Looks {
    /// A crate can also look again and again without a `Waker`, and then a time can be over. So
    /// this waits a second for it.
    fn watch(self: &std::sync::Arc<Looks>, stops: fn()) {
        if self.is_watched.swap(true, Order::AcqRel) {
            return;
        }

        let looks = std::sync::Arc::downgrade(self);
        std::thread::spawn(move || {
            let mut last = None;

            while let Some(looks) = looks.upgrade() {
                let count = looks.count.load(Order::Acquire);
                if last == Some(count) && looks.is_stuck.load(Order::Acquire) { stops() }
                last = Some(count);
                drop(looks);
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }
}

/// Is it the one that a `Held` polls with? One of our tasks that keeps it can't wake the crate, so
/// it doesn't count.
fn is_held(waker: &Waker) -> Option<std::sync::Weak<HeldBy>> {
    HELD.with_borrow(|held| {
        let held = held.as_ref().filter(|held| std::ptr::eq(waker.data(), std::sync::Arc::as_ptr(held).cast()))?;
        Some(std::sync::Arc::downgrade(held))
    })
}
