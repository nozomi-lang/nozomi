// ---- Tokio on the thread of the program, if `drives_tokio` in `rust.rs` says so
//
// Our tasks run as always. When none can go on, the thread looks after Tokio's sockets and times
// until one can, so no other thread has to wake it for each of them. Tokio counts in whole
// milliseconds, so a `Time.sleep` can end one or two later than in other programs.

use ::nozomi_tokio::runtime::{Builder, Runtime as Tokio};
use ::tokio::io::{unix::AsyncFd, Interest};

static TOKIO: std::sync::LazyLock<Tokio> = std::sync::LazyLock::new(|| {
    Builder::new_current_thread().enable_all().build().expect("the system gives events")
});
thread_local! {
    /// Our own events are one of the files that Tokio watches.
    static OUR_EVENTS: std::cell::OnceCell<AsyncFd<Arc<OwnedFd>>> = const { std::cell::OnceCell::new() };
    /// Ends the wait of this thread, which only happens while it lasts.
    static WAIT: RefCell<Option<Waker>> = const { RefCell::new(None) };
}

pub fn run_beside_tokio<T>(main: impl Future<Output = T>) -> T {
    let _entered = TOKIO.enter();
    Bell::here();
    run(main)
}

fn wait_for_events(time: Option<Duration>) {
    if time == Some(Duration::ZERO) {
        return TOKIO.block_on(async {
            ::tokio::task::yield_now().await;
            poll_fn(|context| Poll::Ready(_ = has_own_events(context))).await
        });
    }

    let can_go_on = || HERE.with(|h| !h.ready.borrow().is_empty());
    let news = poll_fn(|context| {
        if has_own_events(context) || can_go_on() {
            return Poll::Ready(());
        }

        WAIT.with(|wait| *wait.borrow_mut() = Some(context.waker().clone()));
        Poll::Pending
    });
    TOKIO.block_on(async {
        match time {
            Some(time) => _ = ::tokio::time::timeout(time, news).await,
            None => news.await,
        }
    });
    WAIT.with(|wait| wait.borrow_mut().take());
}
/// A task can go on because of Tokio, on this thread.
fn end_wait() { _ = WAIT.try_with(|wait| wait.borrow_mut().take().map(Waker::wake)) }

/// Wakes the tasks that our own events are for. If there are none, Tokio polls this again when
/// there are.
fn has_own_events(context: &mut Context) -> bool {
    OUR_EVENTS.with(|events| {
        let events = events.get_or_init(|| {
            let queue = EVENTS.with(|events| events.queue.get().expect("the bell is in it").clone());
            AsyncFd::with_interest(queue, Interest::READABLE).expect("Tokio can watch it")
        });
        let mut has_some = false;

        while let Poll::Ready(ready) = events.poll_read_ready(context) {
            let mut ready = ready.expect("Tokio stays until the program ends");
            while EVENTS.with(|events| events.look(Some(Duration::ZERO))) {}
            ready.clear_ready();
            has_some = true;
        }

        has_some
    })
}
