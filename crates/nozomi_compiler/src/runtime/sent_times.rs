// ---- `within` and `Time.sleep` there
//
// Tokio's clock wakes the task.

fn clock(until: Instant) -> ::nozomi_tokio::time::Sleep {
    let _entered = TOKIO.enter();
    ::nozomi_tokio::time::sleep_until(until.into())
}

pub async fn time_sleep(nanos: u64) -> u8 {
    let limits = LIMITS.with_borrow(Clone::clone);
    let until = Instant::now().checked_add(Duration::from_nanos(nanos));
    let mut time = pin!(None);
    poll_fn(|context| {
        if let Some(why) = limits.as_ref().and_then(|l| l.stopped()) {
            return Poll::Ready(why);
        }

        if nanos == 0 {
            return Poll::Ready(DONE);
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
        }
    });

    result.await.ok_or_else(|| stopped(limits.stopped().unwrap_or(CANCELLED)))
}
