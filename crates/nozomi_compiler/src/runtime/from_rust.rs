// ---- futures of Rust crates
//
// Any thread can say that one of these can go on.

struct Call {
    is_woken: AtomicBool,
    /// The task that waits. There is none until the first try has ended without a result.
    sleeper: std::sync::OnceLock<Sleeper>,
}
struct Sleeper {
    /// The one of the thread that waits.
    bell: Arc<Bell>,
    place: usize,
    way: Way,
}
impl std::task::Wake for Call {
    fn wake(self: Arc<Call>) { self.wake_by_ref() }
    fn wake_by_ref(self: &Arc<Call>) {
        if self.is_woken.swap(true, Order::AcqRel) { return }
        if let Some(to) = self.sleeper.get() { to.bell.wake(to.place, &to.way) }
    }
}
impl Call {
    /// `waits` has the places where the task can be found from now on.
    fn can_wake(&self, waits: &Waits) {
        let sleeper = Sleeper { bell: Bell::here(), place: waits.place, way: waits.task.outside.way() };
        _ = self.sleeper.set(sleeper);
        // Who woke it before that found nobody. One of the two always sees the other, because both
        // write to `is_woken`: a `load` here could miss a `swap` that has missed the sleeper.
        if self.is_woken.fetch_or(false, Order::AcqRel) { wake(&waits.task) }
    }
}

/// What the future of a Rust crate gives. If something stops the task, that future is dropped.
pub async fn from_rust<T>(work: impl Future<Output = T>) -> T {
    let mut work = pin!(work);
    let has_waited = breathe().await;
    let limits = HERE.with(|h| h.limits.borrow().clone());

    if limits.stopped_before_trying(has_waited).is_some() {
        return cut().await;
    }

    let call = Arc::new(Call { is_woken: AtomicBool::new(true), sleeper: std::sync::OnceLock::new() });
    let waker = Waker::from(call.clone());
    // Many have their result at once, and never wait.
    let mut waits = None;
    let result = poll_fn(|_| {
        // Nobody would get what it gives now, such as a message of a channel.
        if limits.stopped_by(None) == Some(CANCELLED) {
            return Poll::Ready(None);
        }

        // Something else can wake the task too.
        if call.is_woken.swap(false, Order::AcqRel) {
            if let Poll::Ready(value) = work.as_mut().poll(&mut Context::from_waker(&waker)) {
                return Poll::Ready(Some(value));
            }
        }

        // What the crate waits for may be over too, and hears of it first.
        let is_over = limits.until.is_some_and(|until| task().has_waited_until(until));

        if is_over || limits.stopped_by(None).is_some() {
            // What is done by now counts.
            return match work.as_mut().poll(&mut Context::from_waker(&waker)) {
                Poll::Ready(value) => Poll::Ready(Some(value)),
                Poll::Pending => Poll::Ready(None),
            };
        }

        if waits.is_none() {
            call.can_wake(waits.insert(Waits::new(limits.clone())));
        }

        Poll::Pending
    })
    .await;
    drop(waits);

    match result {
        Some(value) => value,
        None => cut().await,
    }
}

/// The task is where a `Waker` and what can stop it find it, until this is gone.
struct Waits { task: Rc<Task>, place: usize, limits: Rc<Limits>, place_in_limits: usize, _outside: WaitsOutside }
impl Waits {
    fn new(limits: Rc<Limits>) -> Waits {
        let task = task();
        let place = WAITING.with(|waiting| waiting.borrow_mut().add(task.clone()));
        let place_in_limits = limits.waiting.borrow_mut().add(task.clone());
        limits.until.inspect(|time| task.wait_until(*time));
        Waits { task, place, limits, place_in_limits, _outside: WaitsOutside::new() }
    }
}
impl Drop for Waits {
    fn drop(&mut self) {
        WAITING.with(|waiting| waiting.borrow_mut().take(self.place));
        self.limits.waiting.borrow_mut().take(self.place_in_limits);
        self.limits.until.inspect(|time| self.task.stop_waiting(*time));
    }
}
