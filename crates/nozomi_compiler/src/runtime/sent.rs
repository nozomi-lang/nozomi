// ---- `join` and `race` in a function that a Rust crate awaits
//
// The crate goes on with it on any of its threads, so nothing here belongs to a thread. All of it
// is one task of that crate. Whatever wakes that, everything that waits in it looks again.

use super::*;
use std::sync::{atomic::{AtomicBool, AtomicU32}, Arc};

const MOST_LATE: u32 = 64;

/// What can stop the operations under it.
struct Limits {
    above: Option<Arc<Limits>>,
    until: Option<Instant>,
    is_cancelled: AtomicBool,
    /// Has Tokio's clock said that the time is over? Then it has said so to the waits before it.
    is_over: AtomicBool,
    /// How much was tried after the time was over.
    late: AtomicU32,
}

thread_local! {
    /// The ones of what is polled now.
    static LIMITS: RefCell<Option<Arc<Limits>>> = const { RefCell::new(None) };
    /// Did what was polled just now end in the middle?
    static IS_CUT: Cell<bool> = const { Cell::new(false) };
}

impl Limits {
    /// A deadline can only get closer.
    fn inside(until: Option<Instant>) -> Arc<Limits> {
        let above = LIMITS.with_borrow(Clone::clone);
        let until = [above.as_ref().and_then(|l| l.until), until].into_iter().flatten().min();
        let (is_cancelled, is_over) = (AtomicBool::new(false), AtomicBool::new(false));
        Arc::new(Limits { above, until, is_cancelled, is_over, late: AtomicU32::new(0) })
    }
    fn stopped(&self) -> Option<u8> { self.stopped_by(self.until) }
    /// What is ready counts, also if it was late, but not without an end.
    fn stopped_before_trying(&self, tries: u32) -> Option<u8> {
        let why = self.stopped();
        why.filter(|why| *why == CANCELLED || self.late.fetch_add(tries, Order::Relaxed) >= MOST_LATE)
    }
    fn stopped_by(&self, until: Option<Instant>) -> Option<u8> {
        if self.any(|l| &l.is_cancelled) {
            return Some(CANCELLED);
        }

        until.is_some_and(|until| until <= Instant::now()).then_some(TIMED_OUT)
    }
    /// Is that so here, or for one above?
    fn any(&self, is_so: impl Fn(&Limits) -> &AtomicBool) -> bool {
        std::iter::successors(Some(self), |l| l.above.as_deref()).any(|l| is_so(l).load(Order::Relaxed))
    }
    fn cancel(&self) { self.is_cancelled.store(true, Order::Relaxed) }
}

fn poll_under<T>(limits: Option<Arc<Limits>>, work: Pin<&mut impl Future<Output = T>>, context: &mut Context) -> Poll<T> {
    let _outside = Outside(LIMITS.replace(limits));
    work.poll(context)
}

/// Puts them back, also after a panic: the thread goes on with other tasks.
struct Outside(Option<Arc<Limits>>);

impl Drop for Outside {
    fn drop(&mut self) { LIMITS.set(self.0.take()) }
}

async fn under<T>(limits: Arc<Limits>, work: impl Future<Output = T>) -> T {
    let mut work = pin!(work);
    poll_fn(|context| poll_under(Some(limits.clone()), work.as_mut(), context)).await
}

/// The future of a Rust crate. If something stops it, it is dropped, and so is what waits for it.
pub async fn from_rust<T>(work: impl Future<Output = T>) -> T {
    let Some(limits) = LIMITS.with_borrow(Clone::clone) else { return work.await };
    let mut work = pin!(work);
    let mut is_new = true;
    poll_fn(|context| {
        let is_too_late = std::mem::take(&mut is_new) && limits.stopped_before_trying(1).is_some();

        // Nobody would get what it gives after another one was first.
        if is_too_late || limits.stopped_by(None).is_some() {
            IS_CUT.set(true);
            return Poll::Pending;
        }

        let mut result = poll_under(None, work.as_mut(), context);

        if result.is_pending() && limits.any(|l| &l.is_over) {
            // What is done by now counts.
            result = poll_under(None, work.as_mut(), context);
            IS_CUT.set(result.is_pending());
        }

        result
    })
    .await
}

/// Polls `work` until it has given its result, or was cut and has none. Is it over now?
fn step<T>(work: Pin<&mut impl Future<Output = T>>, (result, is_cut): (&mut Option<T>, &mut bool), context: &mut Context) -> bool {
    if result.is_some() || *is_cut {
        return false;
    }

    if let Poll::Ready(value) = work.poll(context) {
        *result = Some(value);
    } else {
        *is_cut = IS_CUT.take();
    }

    result.is_some() || *is_cut
}
/// As the `both` of tasks. If one of them is over, that can stop the other one, which looks
/// again at once.
async fn both<A, B>(
    a: impl Future<Output = A>,
    b: impl Future<Output = B>,
    mut look: impl FnMut(&Option<A>, &Option<B>),
    is_enough: impl Fn(&Option<A>, &Option<B>) -> bool,
) -> (Option<A>, Option<B>) {
    let (mut a, mut b) = (pin!(a), pin!(b));
    let (mut x, mut y) = (None, None);
    let (mut cut_a, mut cut_b) = (false, false);
    poll_fn(|context| {
        loop {
            let a_is_over = step(a.as_mut(), (&mut x, &mut cut_a), context);
            look(&x, &y);
            let b_is_over = step(b.as_mut(), (&mut y, &mut cut_b), context);
            look(&x, &y);

            if (x.is_some() || cut_a) && (y.is_some() || cut_b) {
                break;
            }

            if !a_is_over && !b_is_over {
                return Poll::Pending;
            }
        }

        if !is_enough(&x, &y) {
            IS_CUT.set(true);
            return Poll::Pending;
        }

        Poll::Ready(())
    })
    .await;
    (x, y)
}
pub async fn join<T: From<(A, B)>, A, B>(a: impl Future<Output = A>, b: impl Future<Output = B>) -> T {
    let (x, y) = both(a, b, |_, _| (), |x, y| x.is_some() && y.is_some()).await;
    (x.expect("it is done"), y.expect("it is done")).into()
}
pub async fn try_join<T: From<(A, B)>, A, B, E>(
    a: impl Future<Output = Result<A, E>>,
    b: impl Future<Output = Result<B, E>>,
) -> Result<T, E> {
    let limits = Limits::inside(None);
    let mut b_failed_first = None;
    let look = |x: &Option<Result<A, E>>, y: &Option<Result<B, E>>| {
        let failed = (matches!(x, Some(Err(_))), matches!(y, Some(Err(_))));

        if b_failed_first.is_none() && failed != (false, false) {
            b_failed_first = Some(failed.1);
            limits.cancel();
        }
    };
    let is_enough = |x: &Option<Result<A, E>>, y: &Option<Result<B, E>>| {
        x.is_some() && y.is_some() || matches!(x, Some(Err(_))) || matches!(y, Some(Err(_)))
    };

    match both(under(limits.clone(), a), under(limits.clone(), b), look, is_enough).await {
        (Some(Ok(x)), Some(Ok(y))) => Ok((x, y).into()),
        (Some(Err(_)), Some(Err(e))) if b_failed_first == Some(true) => Err(e),
        (Some(Err(e)), _) | (_, Some(Err(e))) => Err(e),
        _ => unreachable!("it isn't enough"),
    }
}
pub async fn race<T>(a: impl Future<Output = T>, b: impl Future<Output = T>) -> T {
    let (of_a, of_b) = (Limits::inside(None), Limits::inside(None));
    let mut b_is_first = None;
    let look = |x: &Option<T>, y: &Option<T>| {
        if b_is_first.is_none() && (x.is_some() || y.is_some()) {
            b_is_first = Some(y.is_some());
            if y.is_some() { of_a.cancel() } else { of_b.cancel() }
        }
    };
    let is_enough = |x: &Option<T>, y: &Option<T>| x.is_some() || y.is_some();
    let (x, y) = both(under(of_a.clone(), a), under(of_b.clone(), b), look, is_enough).await;
    if b_is_first == Some(true) { y } else { x }.expect("one is done")
}
