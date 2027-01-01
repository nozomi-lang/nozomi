// ---- a task that a Rust crate polls
//
// `buffer_unordered` of `futures` has a `Waker` for each task, and polls one again only after its
// own was called. So such a task is one of its own here too, and what wakes it calls that `Waker`.

use std::task::{RawWaker, RawWakerVTable};

/// Whom to tell that a task can go on, if a crate polls it.
#[derive(Default)]
struct Outside {
    by: RefCell<Option<PolledBy>>,
    /// Only where `run` isn't.
    way: Way,
    /// Its place in the times of the `WATCHER`.
    watched: Cell<Option<(Instant, u64)>>,
}
/// How another thread tells the crate that a task can go on.
#[derive(Clone, Default)]
struct Way(Option<std::sync::Arc<Door>>);
impl Way {
    fn ring(&self) { self.0.iter().for_each(|door| door.ring()) }
}
#[derive(Clone)]
enum PolledBy {
    Crate(Waker),
    /// `block_on` in a program where `run` is.
    Held(std::sync::Weak<HeldBy>),
    /// `select_all` gives back the tasks that aren't done, and the program can await them itself.
    Task(Rc<Task>),
}
impl Outside {
    fn new() -> Outside {
        let way = Way(if HERE.with(|h| h.runs.get()) { None } else { Some(Default::default()) });
        Outside { way, ..Outside::default() }
    }
    /// For a task that this one starts.
    fn inside(task: &Task) -> Outside { Outside { way: task.outside.way(), ..Outside::default() } }
    fn way(&self) -> Way { self.way.clone() }
    fn watch(&self, time: Instant) {
        self.watched.set(self.way().0.map(|door| WATCHER.add_time(time, door)));
    }
    fn unwatch(&self) { self.watched.take().into_iter().for_each(|place| WATCHER.take_time(place)) }
    fn wake(&self) -> bool {
        let by = self.by.borrow().clone();

        match by {
            Some(PolledBy::Crate(waker)) => waker.wake(),
            Some(PolledBy::Held(by)) => by.upgrade().into_iter().for_each(std::task::Wake::wake),
            Some(PolledBy::Task(task)) => wake(&task),
            None => return false,
        }

        true
    }
}

/// What every task is polled with here. Calling it does nothing, because `wake` knows the task.
fn our_waker() -> &'static Waker { &OUR_WAKER }
// SAFETY: it has no data.
static OUR_WAKER: Waker = unsafe { Waker::new(std::ptr::null(), &OURS) };
static OURS: RawWakerVTable = RawWakerVTable::new(|_| RawWaker::new(std::ptr::null(), &OURS), |_| (), |_| (), |_| ());
fn is_ours(context: &Context) -> bool { std::ptr::eq(context.waker().vtable(), &OURS) }

impl<T> Fut<'_, T> {
    #[inline]
    fn look_who_polls(&mut self, context: &Context) {
        if !is_ours(context) && !self.0.is_of_crate() {
            let work = std::mem::replace(&mut self.0, Box::pin(std::future::pending::<()>()));
            let limits = Rc::new(Limits::new(None, None));
            self.0 = Box::pin(OfCrate { work: Some(work), task: Task::new(None, Outside::new()), limits, under: None });
        }
    }
}

struct OfCrate<'a> {
    work: Option<Pin<Box<dyn Give + 'a>>>,
    task: Rc<Task>,
    /// Its own, because it can begin in a `within` and go on after that.
    limits: Rc<Limits>,
    under: Option<Under>,
}
/// The limits that the task is polled under now. They wake it when they stop.
struct Under { limits: Rc<Limits>, task: Rc<Task>, place: usize }
impl Under {
    fn new(limits: Rc<Limits>, task: Rc<Task>) -> Under {
        let place = limits.waiting.borrow_mut().add(task.clone());
        limits.until.inspect(|time| task.wait_until(*time));
        Under { limits, task, place }
    }
}
impl Drop for Under {
    fn drop(&mut self) {
        self.limits.waiting.borrow_mut().take(self.place);
        self.limits.until.inspect(|time| self.task.stop_waiting(*time));
    }
}
impl OfCrate<'_> {
    /// What stops those stops the task.
    fn is_under(&mut self, limits: &Rc<Limits>) {
        if !self.under.as_ref().is_some_and(|under| Rc::ptr_eq(&under.limits, limits)) {
            self.under = Some(Under::new(limits.clone(), self.task.clone()));
        }

        if let Some(why) = limits.stopped().filter(|_| self.limits.why.get() == DONE) {
            // It goes on at once, so nothing needs to wake it.
            self.task.is_ready.set(true);
            self.limits.stop(why);
        }
    }
}
impl Give for OfCrate<'_> {
    unsafe fn give(mut self: Pin<&mut Self>, context: &mut Context, to: *mut ()) -> bool {
        let by = if is_ours(context) {
            PolledBy::Task(task())
        } else if let Some(by) = is_held(context.waker()) {
            PolledBy::Held(by)
        } else {
            PolledBy::Crate(context.waker().clone())
        };
        self.task.outside.way.0.iter().for_each(|door| door.leads_to(&by));
        *self.task.outside.by.borrow_mut() = Some(by);
        // One that a crate polls inside another one leaves that to it.
        let is_outermost = HERE.with(|h| !h.runs.get() && !h.is_polled.replace(true));

        if is_outermost {
            // It is polled now, so nothing needs to wake it.
            self.task.is_ready.set(true);
            round_without_run();
        }

        let limits = HERE.with(|h| h.limits.replace(self.limits.clone()));
        self.is_under(&limits);
        self.task.is_ready.set(false);
        let outside = HERE.with(|h| h.task.replace(self.task.clone()));
        let work = self.work.as_mut().expect("only `drop` takes it");
        // SAFETY: `to` is the same place, for the same value.
        let is_done = unsafe { work.as_mut().give(&mut Context::from_waker(our_waker()), to) };
        self.task.clock.set(None);
        HERE.with(|h| {
            *h.task.borrow_mut() = outside;
            *h.limits.borrow_mut() = limits;

            if is_outermost { h.is_polled.set(false) }
        });
        // The crate may sleep now.
        if is_outermost && !is_done { flush() }
        is_done
    }
    fn is_of_crate(&self) -> bool { true }
}
impl Drop for OfCrate<'_> {
    fn drop(&mut self) {
        self.work = None;
        self.under = None;
        self.task.leave_timers();
        self.task.outside.by.take();
    }
}

// Such a crate can also drop a task before it is done.

/// The tasks that a scope has started. They borrow what is around it, so they go with it.
struct Started(RefCell<Slots<Option<Rc<Task>>>>);
impl Default for Started {
    fn default() -> Started { Started(RefCell::new(Slots { items: vec![], free: vec![] })) }
}
impl Started {
    fn place(&self) -> usize { self.0.borrow_mut().add(None) }
    fn put(&self, place: usize, task: Rc<Task>) { self.0.borrow_mut().items[place] = Some(Some(task)) }
    fn take(&self, place: usize) { self.0.borrow_mut().take(place); }
}
impl<E> Drop for Tasks<'_, E> {
    fn drop(&mut self) {
        let left = std::mem::take(&mut self.all.started.0.borrow_mut().items);

        for task in left.into_iter().flatten().flatten() {
            let Ok(mut work) = task.work.try_borrow_mut() else { trap("a task ends the scope that has started it", "") };
            let work = work.take();
            task.leave_timers();
            drop(work);
        }
    }
}
