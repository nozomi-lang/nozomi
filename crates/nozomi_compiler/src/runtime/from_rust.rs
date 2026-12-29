// ---- futures of Rust crates
//
// Any thread can say that one of these can go on.

struct Call {
    /// The one of the thread that waits.
    bell: Arc<Bell>,
    place: usize,
    is_woken: AtomicBool,
}
impl std::task::Wake for Call {
    fn wake(self: Arc<Call>) {
        if !self.is_woken.swap(true, Order::AcqRel) { self.bell.wake(self.place) }
    }
}

/// What the future of a Rust crate gives. If something stops the task, that future is dropped.
pub async fn from_rust<T>(work: impl Future<Output = T>) -> T {
    let mut work = pin!(work);
    breathe().await;
    let limits = HERE.with(|h| h.limits.borrow().clone());

    if limits.stopped_before_trying().is_some() {
        return cut().await;
    }

    let waits = Waits::new(limits);
    let call = Arc::new(Call { bell: Bell::here(), place: waits.place, is_woken: AtomicBool::new(true) });
    let waker = Waker::from(call.clone());
    let result = poll_fn(|_| {
        // Nobody would get what it gives now, such as a message of a channel.
        if waits.limits.stopped_by(None).is_some() {
            return Poll::Ready(None);
        }

        // Something else can wake the task too.
        if call.is_woken.swap(false, Order::AcqRel) {
            if let Poll::Ready(value) = work.as_mut().poll(&mut Context::from_waker(&waker)) {
                return Poll::Ready(Some(value));
            }
        }

        if waits.limits.stopped().is_some() { Poll::Ready(None) } else { Poll::Pending }
    })
    .await;
    drop(waits);

    match result {
        Some(value) => value,
        None => cut().await,
    }
}

/// The task is where a `Waker` and what can stop it find it, until this is gone.
struct Waits { task: Rc<Task>, place: usize, limits: Rc<Limits>, place_in_limits: usize }
impl Waits {
    fn new(limits: Rc<Limits>) -> Waits {
        let task = task();
        let place = WAITING.with(|waiting| waiting.borrow_mut().add(task.clone()));
        let place_in_limits = limits.waiting.borrow_mut().add(task.clone());
        limits.until.inspect(|time| task.wait_until(*time));
        HERE.with(|h| h.waiting_outside.set(h.waiting_outside.get() + 1));
        Waits { task, place, limits, place_in_limits }
    }
}
impl Drop for Waits {
    fn drop(&mut self) {
        WAITING.with(|waiting| waiting.borrow_mut().take(self.place));
        self.limits.waiting.borrow_mut().take(self.place_in_limits);
        self.limits.until.inspect(|time| self.task.stop_waiting(*time));
        HERE.with(|h| h.waiting_outside.set(h.waiting_outside.get() - 1));
    }
}
