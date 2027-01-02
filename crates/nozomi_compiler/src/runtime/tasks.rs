
// ---- `async`
//
// One thread runs all tasks. A task that waits is in `timers`, or a socket
// knows it, and it is in the `Limits` that can stop it. What wakes it puts it
// in `ready`.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::future::{poll_fn, Future};
use std::pin::{pin, Pin};
use std::rc::{Rc, Weak};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

/// A future of any function. Rust doesn't let a `dyn Future<Output = &'a String>` stand for one
/// with a shorter `'a`, so nothing could put one into a Map that holds others. This type can:
/// what the future gives goes through a pointer, and only the marker names it.
pub struct Fut<'a, T>(Pin<Box<dyn Give + 'a>>, std::marker::PhantomData<fn() -> T>);
pub fn fut<'a, T>(f: impl Future<Output = T> + 'a) -> Fut<'a, T> { Fut(Box::pin(f), std::marker::PhantomData) }
impl<T> Future for Fut<'_, T> {
    type Output = T;
    #[inline]
    fn poll(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<T> {
        self.look_who_polls(context);
        let mut place = std::mem::MaybeUninit::<T>::uninit();
        // SAFETY: `fut` made it from a future that gives a `T`, and `true` says that it is there.
        unsafe {
            let is_done = self.0.as_mut().give(context, place.as_mut_ptr().cast());
            if is_done { Poll::Ready(place.assume_init()) } else { Poll::Pending }
        }
    }
}
trait Give {
    /// Is it done? Then its value is in `to`, which has to be a place for one.
    unsafe fn give(self: Pin<&mut Self>, context: &mut Context, to: *mut ()) -> bool;
    fn is_of_crate(&self) -> bool { false }
}
impl<F: Future> Give for F {
    #[inline]
    unsafe fn give(self: Pin<&mut Self>, context: &mut Context, to: *mut ()) -> bool {
        let Poll::Ready(value) = self.poll(context) else { return false };
        unsafe { to.cast::<F::Output>().write(value) };
        true
    }
}
impl<T> Show for Fut<'_, T> { fn debug(&self, out: &mut String) { out.push_str("async") } }

/// The future of a closure that borrows what the closure owns or changes, which Rust has no way to
/// say of a `Fn` or an `FnMut`. `ownership/flow.rs` has seen that this is safe:
///
/// - Our own functions call the closure. The future is done before the closure is gone, and before
///   the next call if the closure changes something.
/// - A Rust crate calls it, whose signature says nothing about that. The closure is in a variable
///   that outlives the future, or goes along with it (`called_once`). If it changes something, the
///   crate can call it only once. For an `AsyncFn` there is an `async` closure instead of this.
/// - `Arc.new` and others of Rust's library store it, and only we call it.
pub fn unbound<'a, T>(f: Fut<'_, T>) -> Fut<'a, T> { unsafe { std::mem::transmute(f) } }

/// A future that has already run up to its `later`.
pub fn started<'a, T>(f: impl Future<Output = T> + 'a) -> Fut<'a, T> {
    let mut f = fut(f);
    let _ = Pin::new(&mut f).poll(&mut Context::from_waker(our_waker()));
    f
}
pub async fn later() {
    let mut is_started = false;
    poll_fn(|_| if std::mem::replace(&mut is_started, true) { Poll::Ready(()) } else { Poll::Pending }).await
}

struct Task {
    /// `None` for the program itself, and for a task that is done.
    work: RefCell<Option<Fut<'static, ()>>>,
    is_ready: Cell<bool>,
    /// The times that it waits for now.
    times: RefCell<Vec<Instant>>,
    /// The last of its times that was over.
    over: Cell<Option<Instant>>,
    /// What time it is for its waits when a time wakes it: that one. Later ones may be over too
    /// until it gets its turn, and they still end in their order.
    clock: Cell<Option<Instant>>,
    /// Its place in `timers`, at the first of its times or before it. It stays there when the
    /// task waits no longer, because most deadlines move on many times before one is over.
    timer: Cell<Option<(Instant, u64)>>,
    outside: Outside,
}
impl Task {
    fn new(work: Option<Fut<'static, ()>>, outside: Outside) -> Rc<Task> {
        let (work, times) = (RefCell::new(work), RefCell::default());
        let (over, clock) = (Cell::new(None), Cell::new(None));
        Rc::new(Task { work, is_ready: Cell::new(false), times, over, clock, timer: Cell::new(None), outside })
    }
    /// Is it the turn of this time, or would it come before one that was over first?
    fn is_in_order(&self, time: Instant) -> bool {
        match self.clock.get() {
            Some(now) => time <= now,
            // Something else has woken it.
            None => !self.times.borrow().iter().any(|t| *t < time && Some(*t) > self.over.get()),
        }
    }
    /// Was it woken for this time, or for a later one?
    fn has_waited_until(&self, time: Instant) -> bool { self.over.get() >= Some(time) }
    fn wait_until(self: &Rc<Task>, time: Instant) {
        self.times.borrow_mut().push(time);
        HERE.with(|h| h.times.set(h.times.get() + 1));
        self.look_at(time);
    }
    fn stop_waiting(&self, time: Instant) {
        let mut times = self.times.borrow_mut();
        times.iter().rposition(|t| *t == time).map(|i| times.swap_remove(i));
        HERE.with(|h| h.times.set(h.times.get() - 1));
    }
    /// Puts it into `timers`, unless it is there already for an earlier time.
    fn look_at(self: &Rc<Task>, time: Instant) {
        if self.timer.get().is_some_and(|(at, _)| at <= time) {
            return;
        }

        self.leave_timers();
        HERE.with(|h| {
            let place = (time, h.timers_made.replace(h.timers_made.get() + 1));
            h.timers.borrow_mut().insert(place, self.clone());
            self.timer.set(Some(place));
        });
        self.outside.watch(time);
    }
    fn leave_timers(&self) {
        self.outside.unwatch();
        self.timer.take().map(|place| HERE.with(|h| h.timers.borrow_mut().remove(&place)));
    }
}
impl Drop for Task {
    /// Only the end of the program leaves one that isn't done. What it holds stays then, as
    /// everything else does.
    fn drop(&mut self) { std::mem::forget(self.work.get_mut().take()) }
}
struct Runtime {
    /// Is `run` there, which looks at all the others? It isn't in a program whose `main` isn't
    /// `async`.
    runs: Cell<bool>,
    /// Does a crate poll a task now, where `run` isn't?
    is_polled: Cell<bool>,
    ready: RefCell<VecDeque<Rc<Task>>>,
    timers: RefCell<BTreeMap<(Instant, u64), Rc<Task>>>,
    timers_made: Cell<u64>,
    /// How many times all tasks wait for.
    times: Cell<usize>,
    /// What runs now.
    task: RefCell<Rc<Task>>,
    limits: RefCell<Rc<Limits>>,
    /// Has what runs now just ended in the middle?
    is_cut: Cell<bool>,
    /// How much the task may still do before others get their turn.
    turns: Cell<u32>,
    /// How many wait for something outside the program, and how to look if
    /// it is there, or wait this long for it.
    waiting_outside: Cell<usize>,
    look: Cell<Option<fn(Option<Duration>)>>,
}
const TURNS: u32 = 64;
thread_local! {
    static HERE: Runtime = Runtime {
        runs: Cell::new(false),
        is_polled: Cell::new(false),
        ready: RefCell::default(),
        timers: RefCell::default(),
        timers_made: Cell::new(0),
        times: Cell::new(0),
        task: RefCell::new(Task::new(None, Outside::default())),
        limits: RefCell::new(Rc::new(Limits::new(None, None))),
        is_cut: Cell::new(false),
        turns: Cell::new(TURNS),
        waiting_outside: Cell::new(0),
        look: Cell::new(None),
    };
}

fn task() -> Rc<Task> { HERE.with(|h| h.task.borrow().clone()) }
fn wake(task: &Rc<Task>) {
    if !task.is_ready.replace(true) && !task.outside.wake() {
        HERE.with(|h| h.ready.borrow_mut().push_back(task.clone()));
        task.outside.way().ring();
    }
}
/// Polls a task that isn't the program itself.
fn go_on(task: &Rc<Task>) {
    task.is_ready.set(false);
    HERE.with(|h| {
        *h.task.borrow_mut() = task.clone();
        h.turns.set(TURNS);
    });
    let mut work = task.work.borrow_mut();

    let is_done = work.as_mut().is_some_and(|w| Pin::new(w).poll(&mut Context::from_waker(our_waker())).is_ready());
    task.clock.set(None);

    if is_done {
        *work = None;
        task.leave_timers();
    }
}

/// Run `main` and every task it starts.
pub fn run<T>(main: impl Future<Output = T>) -> T {
    let mut main = pin!(main);
    let ends_here = EndsHere;
    let program = task();
    HERE.with(|h| h.runs.set(true));
    let mut context = Context::from_waker(our_waker());
    wake(&program);
    let mut not_looked = 0;

    loop {
        // Those that become ready meanwhile wait for the next round, so that
        // timers are looked at in between.
        let count = HERE.with(|h| h.ready.borrow().len());

        for _ in 0..count {
            let next = HERE.with(|h| h.ready.borrow_mut().pop_front()).expect("counted just now");

            if Rc::ptr_eq(&next, &program) {
                next.is_ready.set(false);
                HERE.with(|h| {
                    *h.task.borrow_mut() = next;
                    h.turns.set(TURNS);
                });

                if let Poll::Ready(result) = main.as_mut().poll(&mut context) {
                    std::mem::forget(ends_here);
                    return result;
                }

                program.clock.set(None);
                continue;
            }

            go_on(&next);
        }

        let is_idle = HERE.with(|h| h.ready.borrow().is_empty());
        let first = HERE.with(|h| h.timers.borrow().first_key_value().map(|t| t.0.0));

        if is_idle && HERE.with(|h| h.times.get() + h.waiting_outside.get()) == 0 {
            trap("every task waits for another one, so none can go on", "the tasks of this program");
        }

        not_looked += count;
        let now = if first.is_some() { Some(Instant::now()) } else { None };
        let time = first.zip(now).map(|(first, now)| first.saturating_duration_since(now));

        if is_idle && time != Some(Duration::ZERO) {
            flush();

            match (HERE.with(|h| h.look.get()), time) {
                (Some(look), _) => look(time),
                (None, Some(time)) => std::thread::sleep(time),
                (None, None) => {}
            }

            // The next round looks at the time.
            not_looked = 0;
            continue;
        } else if not_looked >= 64 {
            HERE.with(|h| h.look.get()).into_iter().for_each(|look| look(Some(Duration::ZERO)));
            not_looked = 0;
        }

        let Some(now) = now else { continue };
        wake_all_due(now);

        // Something may have come from outside before a time that is late, and it counts too.
        if time == Some(Duration::ZERO) && first.is_some_and(|first| now - first > Duration::from_millis(1)) {
            HERE.with(|h| h.look.get()).into_iter().for_each(|look| look(Some(Duration::ZERO)));
            not_looked = 0;
        }
    }
}

fn wake_all_due(now: Instant) {
    let due = HERE.with(|h| {
        let mut timers = h.timers.borrow_mut();
        let later = timers.split_off(&(now, u64::MAX));
        std::mem::replace(&mut *timers, later)
    });
    wake_due(due.into_values(), now);
}

/// Wakes those of them that waited for a time until `now`, the first time first.
fn wake_due(tasks: impl Iterator<Item = Rc<Task>>, now: Instant) {
    let mut due = vec![];

    for task in tasks {
        task.timer.set(None);
        task.outside.unwatch();
        let after = |over: Option<Instant>| task.times.borrow().iter().filter(|time| Some(**time) > over).min().copied();
        let Some(first) = after(task.over.get()) else { continue };

        if first > now {
            task.look_at(first);
            continue;
        }

        let next = after(Some(first));
        task.over.set(Some(first));
        task.clock.set(Some(first));
        next.inspect(|time| task.look_at(*time));
        due.push((first, task));
    }

    due.sort_by_key(|(time, _)| *time);
    due.iter().for_each(|(_, task)| wake(task));
}

/// Start a task next to the others.
/// SAFETY: what it borrows has to be there until it is done.
unsafe fn start_task(limits: Rc<Limits>, work: impl Future<Output = ()>) -> Rc<Task> {
    let work = fut(under(limits, work));
    let task = Task::new(Some(unsafe { std::mem::transmute::<Fut<'_, ()>, Fut<'static, ()>>(work) }), Outside::inside(&task()));
    wake(&task);
    task
}

/// Something that isn't in this program can wake a task as long as this is there.
struct WaitsOutside;
impl WaitsOutside {
    fn new() -> WaitsOutside {
        HERE.with(|h| h.waiting_outside.set(h.waiting_outside.get() + 1));
        WaitsOutside
    }
}
impl Drop for WaitsOutside {
    fn drop(&mut self) { HERE.with(|h| h.waiting_outside.set(h.waiting_outside.get() - 1)) }
}

// ---- cancelling and deadlines

/// Items that keep their number until they are taken out.
struct Slots<T> { items: Vec<Option<T>>, free: Vec<usize> }
impl<T> Slots<T> {
    fn add(&mut self, item: T) -> usize {
        match self.free.pop() {
            Some(i) => {
                self.items[i] = Some(item);
                i
            }
            None => {
                self.items.push(Some(item));
                self.items.len() - 1
            }
        }
    }
    fn take(&mut self, i: usize) -> Option<T> {
        self.free.push(i);
        self.items[i].take()
    }
}

/// What can stop the operations under it.
pub struct Limits {
    above: Option<Rc<Limits>>,
    until: Option<Instant>,
    /// What stopped them before that time, or `DONE`.
    why: Cell<u8>,
    /// Has a `Time.sleep` without any time asked already after the time was over?
    was_asked: Cell<bool>,
    below: RefCell<Slots<Weak<Limits>>>,
    waiting: RefCell<Slots<Rc<Task>>>,
    /// Its number in the one above.
    number: Cell<usize>,
}
const DONE: u8 = 0;
const CANCELLED: u8 = 1;
const TIMED_OUT: u8 = 2;

impl Limits {
    fn new(above: Option<Rc<Limits>>, until: Option<Instant>) -> Limits {
        let (below, waiting) = (Slots { items: vec![], free: vec![] }, Slots { items: vec![], free: vec![] });
        let (below, waiting) = (RefCell::new(below), RefCell::new(waiting));
        Limits { above, until, why: Cell::new(DONE), was_asked: Cell::new(false), below, waiting, number: Cell::new(0) }
    }
    /// New ones under the ones of what runs now. A deadline can only get
    /// closer.
    fn inside(until: Option<Instant>) -> Rc<Limits> {
        let above = HERE.with(|h| h.limits.borrow().clone());
        let until = [above.until, until].into_iter().flatten().min();
        let limits = Rc::new(Limits::new(Some(above.clone()), until));
        limits.number.set(above.below.borrow_mut().add(Rc::downgrade(&limits)));
        limits
    }
    fn stopped(&self) -> Option<u8> { self.stopped_by(self.until) }
    /// What is ready counts, also if it was late. So only one that has waited is stopped when the
    /// time is over, and one that waits for others to get their turn has.
    fn stopped_before_trying(&self, has_waited: bool) -> Option<u8> {
        let why = self.stopped_by(self.until.filter(|_| has_waited))?;
        (has_waited || why == CANCELLED).then_some(why)
    }
    fn stopped_by(&self, until: Option<Instant>) -> Option<u8> {
        let mut at = Some(self);

        while let Some(limits) = at {
            if limits.why.get() != DONE {
                return Some(limits.why.get());
            }

            at = limits.above.as_deref();
        }

        until.is_some_and(|until| until <= Instant::now()).then_some(TIMED_OUT)
    }
    fn cancel(&self) { self.stop(CANCELLED) }
    fn stop(&self, why: u8) {
        self.why.set(why);
        self.waiting.borrow().items.iter().flatten().for_each(wake);
        self.below.borrow().items.iter().flatten().filter_map(Weak::upgrade).for_each(|l| l.stop(why));
    }
}
impl Drop for Limits {
    fn drop(&mut self) {
        if let Some(above) = &self.above {
            above.below.borrow_mut().take(self.number.get());
        }
    }
}

/// `work` with other limits.
pub async fn under<T>(limits: Rc<Limits>, work: impl Future<Output = T>) -> T {
    let mut work = pin!(work);
    poll_fn(|context| {
        let outside = HERE.with(|h| h.limits.replace(limits.clone()));
        let result = work.as_mut().poll(context);
        HERE.with(|h| *h.limits.borrow_mut() = outside);
        result
    })
    .await
}

// A future of a Rust crate has no way to say that something stopped it. It is dropped instead,
// and what waits for it ends there too: nobody goes on with it, and it is dropped as well. That
// goes up to the first one that needs no result of it, such as a `within`.

/// Ends what waits for this.
pub async fn cut<T>() -> T {
    poll_fn(|_| {
        HERE.with(|h| h.is_cut.set(true));
        Poll::Pending
    })
    .await
}
/// Did what was polled just now end in the middle?
fn was_cut() -> bool { HAS_CUTS && HERE.with(|h| h.is_cut.take()) }

/// The same as `under`, or `None` if `work` was cut.
pub async fn under_uncut<T>(limits: Rc<Limits>, work: impl Future<Output = T>) -> Option<T> {
    let mut work = pin!(work);
    poll_fn(|context| {
        let outside = HERE.with(|h| h.limits.replace(limits.clone()));
        let result = work.as_mut().poll(context);
        HERE.with(|h| *h.limits.borrow_mut() = outside);
        if result.is_pending() && was_cut() { Poll::Ready(None) } else { result.map(Some) }
    })
    .await
}

fn limits_for(nanos: u64) -> Rc<Limits> { Limits::inside(Instant::now().checked_add(Duration::from_nanos(nanos))) }

// Whoever takes a future copies it, so only a pointer to `work` goes on.
pub async fn within<T>(nanos: u64, work: impl Future<Output = T>) -> T {
    let work = pin!(work);
    let result = under_uncut(limits_for(nanos), work).await;
    result.expect("only a future of a Rust crate is stopped without a result")
}
/// `stopped` makes the result if `work` was cut.
pub async fn within_or<T>(nanos: u64, work: impl Future<Output = T>, stopped: impl FnOnce(u8) -> T) -> T {
    within_time(nanos, work, stopped).await.unwrap_or_else(|result| result)
}
/// `stopped` makes an error beside the result.
pub async fn within_time<T, E>(nanos: u64, work: impl Future<Output = T>, stopped: impl FnOnce(u8) -> E) -> Result<T, E> {
    let work = pin!(work);
    let limits = limits_for(nanos);
    let result = under_uncut(limits.clone(), work).await;
    result.ok_or_else(|| stopped(limits.stopped().unwrap_or(CANCELLED)))
}

pub async fn time_sleep(nanos: u64) -> u8 {
    // So a long calculation asks if it has to stop.
    if nanos == 0 {
        let limits = HERE.with(|h| h.limits.borrow().clone());
        return limits.stopped().filter(|why| *why == CANCELLED || limits.was_asked.replace(true)).unwrap_or(DONE);
    }

    let until = Instant::now().checked_add(Duration::from_nanos(nanos));
    let mut is_new = true;
    pause(until, || !std::mem::take(&mut is_new) && until.is_some_and(is_over)).await
}
/// Is it over for the task that runs now?
fn is_over(time: Instant) -> bool { time <= Instant::now() && HERE.with(|h| h.task.borrow().is_in_order(time)) }
/// Waits until something stops it, or until `is_done`. What makes it done wakes
/// the task, or it is the time `until`. What is done when the time of a `within` is over counts:
/// the program may not have run for a while.
async fn pause(until: Option<Instant>, mut is_done: impl FnMut() -> bool) -> u8 {
    let limits = HERE.with(|h| h.limits.borrow().clone());
    let until = [until, limits.until].into_iter().flatten().min();
    let mut waits = Pause { limits, until, place: None };
    poll_fn(|_| {
        let why = waits.limits.stopped();

        if why != Some(CANCELLED) && is_done() {
            return Poll::Ready(DONE);
        }

        // If nobody stopped it, it is the time, and that comes after one that was over first.
        if let Some(why) = why.filter(|_| waits.limits.stopped_by(None).is_some() || waits.limits.until.is_none_or(is_over)) {
            return Poll::Ready(why);
        }

        if waits.place.is_none() {
            let task = task();
            waits.until.inspect(|time| task.wait_until(*time));
            waits.place = Some(waits.limits.waiting.borrow_mut().add(task));
        }

        Poll::Pending
    })
    .await
}
/// What wakes the task finds it as long as this is there. A crate can drop a task that waits, so
/// everything that comes after a wait is in a `drop`.
struct Pause { limits: Rc<Limits>, until: Option<Instant>, place: Option<usize> }
impl Drop for Pause {
    fn drop(&mut self) {
        if let Some(place) = self.place {
            let task = self.limits.waiting.borrow_mut().take(place);
            task.iter().zip(self.until).for_each(|(task, time)| task.stop_waiting(time));
        }
    }
}

/// Lets the others go on after a while, for work that never has to wait. Did it do so now?
async fn breathe() -> bool {
    let has_a_turn = || HERE.with(|h| h.turns.replace(h.turns.get().saturating_sub(1))) > 0;

    if has_a_turn() {
        return false;
    }

    let mut is_new_turn = false;
    poll_fn(|_| {
        if std::mem::replace(&mut is_new_turn, true) {
            has_a_turn();
            return Poll::Ready(true);
        }

        wake(&task());
        Poll::Pending
    })
    .await
}

/// What an operation that may not have to wait begins with.
pub async fn turn() -> u8 {
    let has_waited = breathe().await;
    HERE.with(|h| h.limits.borrow().stopped_before_trying(has_waited)).unwrap_or(DONE)
}

/// Tasks that wait for another one, for `std/channel.nz`.
#[derive(Default)]
struct Waiters { all: RefCell<VecDeque<Rc<Waiter>>> }
struct Waiter {
    task: Rc<Task>,
    is_woken: Cell<bool>,
}
impl Waiters {
    fn wake_one(&self) -> bool {
        let first = self.all.borrow_mut().pop_front();

        if let Some(waiter) = &first {
            waiter.is_woken.set(true);
            wake(&waiter.task);
        }

        first.is_some()
    }
}
/// The caller frees it when nothing waits.
fn waiters(at: *mut u8) -> &'static Waiters { unsafe { &*at.cast() } }
pub fn waiters_new() -> *mut u8 { Box::into_raw(Box::<Waiters>::default()).cast() }
pub fn waiters_free(at: *mut u8) { drop(unsafe { Box::<Waiters>::from_raw(at.cast()) }) }
pub fn waiters_wake(at: *mut u8, all: bool) { while waiters(at).wake_one() && all {} }
pub async fn waiters_wait(at: *mut u8) -> u8 {
    let me = Rc::new(Waiter { task: task(), is_woken: Cell::new(false) });
    let mut line = InLine { all: waiters(at), me, goes_on: false };
    line.all.all.borrow_mut().push_back(line.me.clone());
    let why = pause(None, || line.me.is_woken.get()).await;
    line.goes_on = why == DONE;
    why
}
/// One that doesn't go on leaves the line. If it was woken before that, the next one is instead.
struct InLine { all: &'static Waiters, me: Rc<Waiter>, goes_on: bool }
impl Drop for InLine {
    fn drop(&mut self) {
        if self.goes_on {
            return;
        }

        if self.me.is_woken.get() {
            self.all.wake_one();
            return;
        }

        // From the end: most of those that stop came last, and others may wait for a long time.
        let mut all = self.all.all.borrow_mut();
        let place = all.iter().rposition(|w| Rc::ptr_eq(w, &self.me));
        place.map(|i| all.remove(i));
    }
}

// ---- side by side

/// The tasks of a `Task.scope`, which can fail with an `E`. What they borrow lasts for `'a`,
/// so Rust sees that it is there until the call of `end`, which waits for them.
pub struct Tasks<'a, E> { all: Rc<Family<E>>, borrows: std::marker::PhantomData<Cell<&'a ()>> }
struct Family<E> {
    limits: Rc<Limits>,
    left: Cell<usize>,
    failed: RefCell<Option<E>>,
    /// Was one of them cut? Then the scope is too, so that what waits for it doesn't take it for
    /// done.
    is_cut: Cell<bool>,
    /// The task that waits for them.
    parent: Rc<Task>,
    started: Started,
}
impl<E> Family<E> {
    fn fail(&self, e: E) {
        let mut failed = self.failed.borrow_mut();

        if failed.is_none() {
            *failed = Some(e);
            self.limits.cancel();
        }
    }
    fn finish(&self) {
        self.left.set(self.left.get() - 1);

        if self.left.get() == 0 {
            wake(&self.parent);
        }
    }
    async fn wait(&self) {
        poll_fn(|_| if self.left.get() == 0 { Poll::Ready(()) } else { Poll::Pending }).await
    }
}
impl<E> Show for Tasks<'_, E> { fn debug(&self, out: &mut String) { out.push_str("Tasks") } }
impl<'a, E: 'a> Tasks<'a, E> {
    pub fn new() -> Self {
        let limits = Limits::inside(None);
        let (failed, is_cut, started) = (RefCell::new(None), Cell::new(false), Started::default());
        let all = Family { limits, left: Cell::new(0), failed, is_cut, parent: task(), started };
        Tasks { all: Rc::new(all), borrows: std::marker::PhantomData }
    }
    pub fn limits(&self) -> Rc<Limits> { self.all.limits.clone() }
    /// There is no `result` if what the scope does itself was cut.
    pub async fn end<T>(self, result: Option<T>) -> T {
        self.all.wait().await;

        match result {
            Some(result) if !(HAS_CUTS && self.all.is_cut.get()) => result,
            _ => cut().await,
        }
    }
    pub async fn end_fallible<T>(self, result: Option<Result<T, E>>) -> Result<T, E> {
        let result = result.map(|r| r.map_err(|e| self.all.fail(e)));
        self.all.wait().await;

        match (self.all.failed.take(), result) {
            (Some(e), _) => Err(e),
            (None, Some(Ok(value))) if !(HAS_CUTS && self.all.is_cut.get()) => Ok(value),
            (None, Some(Err(()))) => unreachable!("a failure is kept"),
            _ => cut().await,
        }
    }
    fn start<T: 'a>(&self, work: impl Future<Output = T> + 'a, done: impl FnOnce(&Family<E>, T) + 'a) {
        let all = self.all.clone();
        let started = self.all.clone();
        let place = started.started.place();
        all.left.set(all.left.get() + 1);

        // SAFETY: a scope comes to its `end`, or a crate drops it, and the tasks with it. Until
        // then, `'a` lasts.
        let task = unsafe {
            start_task(all.limits.clone(), async move {
                let mut work = pin!(work);
                let result = poll_fn(|context| match work.as_mut().poll(context) {
                    Poll::Pending if was_cut() => Poll::Ready(None),
                    result => result.map(Some),
                });

                match result.await {
                    Some(value) => done(&all, value),
                    None => all.is_cut.set(true),
                }

                all.started.take(place);
                all.finish();
            })
        };
        started.started.put(place, task);
    }
}
pub fn tasks_spawn<'a, E: 'a>(tasks: &mut Tasks<'a, E>, work: impl Future<Output = ()> + 'a) { tasks.start(work, |_, ()| ()) }
pub fn tasks_spawn_fallible<'a, E: 'a>(tasks: &mut Tasks<'a, E>, work: impl Future<Output = Result<(), E>> + 'a) {
    tasks.start(work, |all, result| if let Err(e) = result { all.fail(e) })
}
pub fn tasks_spawn_isolated<'a, E: 'a, F: 'a>(
    tasks: &mut Tasks<'a, E>,
    work: impl Future<Output = Result<(), F>> + 'a,
    text: impl FnOnce(F) -> String + 'a,
) {
    tasks.start(work, |_, result| if let Err(e) = result { eprint(text(e)) })
}

/// Polls `work` until it has given its result, or was cut and has none.
fn step<T>(work: Pin<&mut impl Future<Output = T>>, (result, is_cut): (&mut Option<T>, &mut bool), context: &mut Context) {
    if result.is_none() && !(HAS_CUTS && *is_cut) {
        match work.poll(context) {
            Poll::Ready(value) => *result = Some(value),
            Poll::Pending if was_cut() => *is_cut = true,
            Poll::Pending => {}
        }
    }
}
/// Runs both, and calls `look` whenever one of them may be done. One that was cut gives nothing:
/// this is cut too then, if what there is isn't enough.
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
        step(a.as_mut(), (&mut x, &mut cut_a), context);
        look(&x, &y);
        step(b.as_mut(), (&mut y, &mut cut_b), context);
        look(&x, &y);

        if !(x.is_some() || HAS_CUTS && cut_a) || !(y.is_some() || HAS_CUTS && cut_b) {
            return Poll::Pending;
        }

        if HAS_CUTS && !is_enough(&x, &y) {
            HERE.with(|h| h.is_cut.set(true));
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
    let (a, b) = (pin!(a), pin!(b));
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
    let (a, b) = (pin!(a), pin!(b));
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
/// Runs them until one is done, the first ones first, and then stops the others.
/// Those can all stop without a trace.
macro_rules! select {
    ($name:ident: $($work:ident $result:ident $type:ident),*) => {
        pub async fn $name<$($type),*>($($work: impl Future<Output = $type>),*) -> ($(Option<$type>,)*) {
            let losers = Limits::inside(None);
            $(let mut $work = pin!($work);)*
            let mut results = ($(None::<$type>,)*);
            let mut is_cut = false;
            poll_fn(|context| {
                let ($($result,)*) = &mut results;
                let outside = HERE.with(|h| h.limits.replace(losers.clone()));
                let mut is_done = false;
                $(if !is_done { step($work.as_mut(), ($result, &mut is_cut), context); is_done = $result.is_some() || HAS_CUTS && is_cut; })*
                HERE.with(|h| *h.limits.borrow_mut() = outside);
                if is_done { Poll::Ready(()) } else { Poll::Pending }
            })
            .await;
            // This task goes on with them at once, so they needn't wake it.
            let me = task();
            let is_ready = me.is_ready.replace(true);
            losers.cancel();
            me.is_ready.set(is_ready);
            let ($($result,)*) = &results;
            $(if $result.is_none() { under_uncut(losers.clone(), $work).await; })*
            if HAS_CUTS && is_cut { cut().await } else { results }
        }
    };
}
select!(select_2: a x A, b y B);
select!(select_3: a x A, b y B, c z C);
select!(select_4: a x A, b y B, c z C, d w D);
select!(select_5: a x A, b y B, c z C, d w D, e v E);
select!(select_6: a x A, b y B, c z C, d w D, e v E, f u F);
select!(select_7: a x A, b y B, c z C, d w D, e v E, f u F, g t G);
select!(select_8: a x A, b y B, c z C, d w D, e v E, f u F, g t G, h s H);

/// Each one is a task, so that one which goes on doesn't touch the others.
pub async fn join_all<'a, T: 'a>(all: impl Into<Vector<Fut<'a, T>>>) -> Vector<T> {
    let all = all.into();
    let results: Rc<Vec<Cell<Option<T>>>> = Rc::new(all.iter().map(|_| Cell::new(None)).collect());
    let tasks = Tasks::<'a, ()>::new();

    for (i, work) in all.into_iter().enumerate() {
        let results = results.clone();
        tasks.start(work, move |_, value| results[i].set(Some(value)));
    }

    tasks.end(Some(())).await;
    results.iter().map(|r| r.take().expect("it is done")).collect()
}
/// The same items, as the type that a Vector of borrows has.
pub async fn lasting<T, E>(items: impl Future<Output = Vector<T>>) -> Borrows<T, E> { borrows(items.await) }
