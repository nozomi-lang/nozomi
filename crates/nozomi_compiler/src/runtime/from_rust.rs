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

/// What the future of a Rust crate gives.
pub async fn from_rust<T>(work: impl Future<Output = T>) -> T {
    struct Ends(usize);
    impl Drop for Ends {
        fn drop(&mut self) {
            WAITING.with(|waiting| waiting.borrow_mut().take(self.0));
            HERE.with(|h| h.waiting_outside.set(h.waiting_outside.get() - 1));
        }
    }

    breathe().await;
    let place = WAITING.with(|waiting| waiting.borrow_mut().add(task()));
    let call = Arc::new(Call { bell: Bell::here(), place, is_woken: AtomicBool::new(true) });
    HERE.with(|h| h.waiting_outside.set(h.waiting_outside.get() + 1));
    let _ends = Ends(place);
    let waker = Waker::from(call.clone());
    let mut work = pin!(work);
    poll_fn(|_| match call.is_woken.swap(false, Order::AcqRel) {
        true => work.as_mut().poll(&mut Context::from_waker(&waker)),
        // Something else woke the task.
        false => Poll::Pending,
    })
    .await
}
