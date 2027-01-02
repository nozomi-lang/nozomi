// ---- `within` and `Time.sleep` there
//
// Tokio's clock wakes the task.

pub async fn time_sleep(nanos: u64) -> u8 {
    let limits = LIMITS.with_borrow(Clone::clone);
    let until = Instant::now().checked_add(Duration::from_nanos(nanos));
    let mut time = pin!(None);
    poll_fn(|context| {
        // So a long calculation asks if it has to stop.
        if nanos == 0 {
            let why = limits.as_ref().and_then(|l| l.stopped_before_trying(MOST_LATE));
            return Poll::Ready(why.unwrap_or(DONE));
        }

        let why = limits.as_ref().and_then(|l| l.stopped());
        let is_done = || time.is_some() && until.is_some_and(|until| until <= Instant::now());

        // What is done when the time of a `within` is over counts.
        if why != Some(CANCELLED) && is_done() {
            return Poll::Ready(DONE);
        }

        if let Some(why) = why {
            return Poll::Ready(why);
        }

        // One without an end is only stopped.
        let Some(until) = until else { return Poll::Pending };

        if time.is_none() {
            time.set(Some(clock(until)));
        }

        time.as_mut().as_pin_mut().expect("it was just set").poll(context).map(|()| DONE)
    })
    .await
}

pub async fn within<T>(nanos: u64, work: impl Future<Output = T>) -> T {
    let result = within_time(nanos, work, |_| ()).await;
    result.unwrap_or_else(|()| unreachable!("only a future of a Rust crate is stopped without a result"))
}
pub async fn within_or<T>(nanos: u64, work: impl Future<Output = T>, stopped: impl FnOnce(u8) -> T) -> T {
    within_time(nanos, work, stopped).await.unwrap_or_else(|result| result)
}
pub async fn within_time<T, E>(
    nanos: u64,
    work: impl Future<Output = T>,
    stopped: impl FnOnce(u8) -> E,
) -> Result<T, E> {
    let limits = Limits::inside(Instant::now().checked_add(Duration::from_nanos(nanos)));
    let (mut work, mut time) = (pin!(work), pin!(None));
    let result = poll_fn(|context| {
        let mut is_over = false;

        loop {
            if let Poll::Ready(value) = poll_under(Some(limits.clone()), work.as_mut(), context) {
                return Poll::Ready(Some(value));
            }

            if IS_CUT.take() {
                return Poll::Ready(None);
            }

            let Some(until) = limits.until.filter(|_| !is_over) else { return Poll::Pending };

            if time.is_none() {
                time.set(Some(clock(until)));
            }

            // What is inside sees now that the time is over.
            is_over = time.as_mut().as_pin_mut().expect("it was just set").poll(context).is_ready();

            if !is_over {
                return Poll::Pending;
            }

            limits.is_over.store(true, Order::Relaxed);
        }
    });

    result.await.ok_or_else(|| stopped(limits.stopped().unwrap_or(CANCELLED)))
}
