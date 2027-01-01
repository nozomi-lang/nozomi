
// ---- `par for`

use std::sync::{Condvar, MutexGuard};

/// Work that can be cut in pieces.
pub trait Work: Send + Sized {
    type Item;
    fn len(&self) -> usize;
    /// Cut off a piece of `n` items, at most `len`.
    fn cut(&mut self, n: usize) -> Self;
    fn run(self, f: impl FnMut(Self::Item));
}
pub struct Numbers<T> { start: T, count: u128 }
impl<T: Int> Numbers<T> {
    pub fn new(start: T, end: T, inclusive: bool) -> Self {
        let last = inclusive && start <= end;
        Numbers { start, count: start.count_to(end).saturating_add(last as u128) }
    }
}
impl<T: Int> Range<T> {
    pub fn numbers(self) -> Numbers<T> { Numbers::new(self.start, self.end, false) }
}
impl<T: Int + Send> Work for Numbers<T> {
    type Item = T;
    fn len(&self) -> usize { self.count.min(usize::MAX as u128) as usize }
    fn cut(&mut self, n: usize) -> Self {
        let start = self.start;
        self.start = start.skip(n as u128);
        self.count -= n as u128;
        Numbers { start, count: n as u128 }
    }
    #[inline(always)]
    fn run(self, f: impl FnMut(T)) { self.start.each(self.count, f) }
}
impl<'a, T: Sync> Work for &'a [T] {
    type Item = &'a T;
    fn len(&self) -> usize { <[T]>::len(self) }
    fn cut(&mut self, n: usize) -> Self {
        let (piece, rest) = self.split_at(n);
        *self = rest;
        piece
    }
    fn run(self, f: impl FnMut(&'a T)) { self.iter().for_each(f) }
}
impl<'a, T: Send> Work for &'a mut [T] {
    type Item = &'a mut T;
    fn len(&self) -> usize { <[T]>::len(self) }
    fn cut(&mut self, n: usize) -> Self {
        let (piece, rest) = std::mem::take(self).split_at_mut(n);
        *self = rest;
        piece
    }
    fn run(self, f: impl FnMut(&'a mut T)) { self.iter_mut().for_each(f) }
}
impl<T: Send> Work for Vector<T> {
    type Item = T;
    fn len(&self) -> usize { super::vector_len(List(self)) }
    fn cut(&mut self, n: usize) -> Self { let start = self.f_count - n; super::vector_split_off(self, start) }
    fn run(self, f: impl FnMut(T)) { self.into_iter().for_each(f) }
}
impl<T: Send, E: Send> Work for Borrows<T, E> {
    type Item = T;
    fn len(&self) -> usize { super::vector_len(List(self)) }
    fn cut(&mut self, n: usize) -> Self { let start = self.f_count - n; borrows(super::vector_split_off(self, start)) }
    fn run(self, f: impl FnMut(T)) { self.into_iter().for_each(f) }
}

thread_local! {
    /// Set on the threads of a `par for`: one inside another runs in place.
    static WORKING: Cell<bool> = const { Cell::new(false) };
}

/// Run `f` on every item, on as many threads as the computer has cores.
/// Each thread takes a piece, large at first and small towards the end, so
/// that all of them finish together.
pub fn par_for<W: Work>(work: W, f: impl Fn(W::Item) + Sync) {
    if cores().min(work.len()) < 2 || WORKING.get() {
        return work.run(f);
    }

    share_out(work, f, true, "")
}
/// The same for a body that runs tasks. This thread may have tasks of its own,
/// so it only waits.
pub fn par_for_with_tasks<W: Work>(work: W, f: impl Fn(W::Item) + Sync, at: &'static str) {
    if work.len() > 0 { share_out(work, f, false, at) }
}
fn share_out<W: Work>(work: W, f: impl Fn(W::Item) + Sync, helps: bool, at: &'static str) {
    let rounds = work.len();
    let threads = cores().min(rounds);
    let work = Mutex::new(work);
    let key = std::ptr::from_ref(&work).addr();
    let next = || {
        // After a panic in the lock, there is no more work.
        let mut work: MutexGuard<W> = work.lock().ok()?;
        let n = work.len();
        // One that waits doesn't hold up the ones after it.
        let most = if helps { n / (threads * 4) } else { 1 };
        if !helps && n > 0 { rounds_left(key, LoopRounds { at, all: rounds, threads, left: n - 1 }) }
        (n > 0).then(|| work.cut(most.max(1)))
    };
    with_panics(&|| {
        while let Some(piece) = next() {
            piece.run(&f);
        }
    }, |job| on_threads(threads, helps, job));
    if !helps { rounds_are_done(key) }
}
/// The same for an iterator of the program's own. Nobody knows how much it
/// has, so a thread takes one item, then two, and so on.
pub fn par_each<I: Send, T>(mut items: I, next: impl Fn(&mut I) -> Option<T> + Sync, f: impl Fn(T) + Sync) {
    if WORKING.get() || cores() < 2 {
        while let Some(item) = next(&mut items) { f(item) }
        return;
    }

    share_out_each(items, next, f, true)
}
pub fn par_each_with_tasks<I: Send, T>(items: I, next: impl Fn(&mut I) -> Option<T> + Sync, f: impl Fn(T) + Sync) {
    share_out_each(items, next, f, false)
}
fn share_out_each<I: Send, T>(items: I, next: impl Fn(&mut I) -> Option<T> + Sync, f: impl Fn(T) + Sync, helps: bool) {
    // `None` after the end: the iterator may not like to be asked again.
    let items = Mutex::new(Some(items));
    let take = |n: usize| {
        let mut taken = Vec::new();
        let Ok(mut held) = items.lock() else { return taken };

        while taken.len() < n {
            let Some(items) = held.as_mut() else { break };

            match next(items) {
                Some(item) => taken.push(item),
                None => *held = None,
            }
        }

        taken
    };
    with_panics(&|| {
        let mut n = 1;

        loop {
            let taken = take(n);
            if taken.is_empty() { break }
            taken.into_iter().for_each(&f);
            n = if helps { (n * 2).min(64) } else { 1 };
        }
    }, |job| on_threads(cores(), helps, job));
}

pub fn cores() -> usize {
    static CORES: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *CORES.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()))
}

/// The threads that every `par for` of the program shares. They sleep until
/// there is a job.
struct Pool {
    job: Option<Job>,
    /// How many more threads the job wants, and how many are at it.
    wanted: usize,
    working: usize,
    threads: usize,
    /// How many of the threads that can go on are for this job.
    counted: usize,
}
#[derive(Clone, Copy)]
struct Job(*const (dyn Fn() + Sync));
// SAFETY: what it points to is `Sync`.
unsafe impl Send for Job {}

static POOL: Mutex<Pool> = Mutex::new(Pool { job: None, wanted: 0, working: 0, threads: 0, counted: 0 });
static NEW_JOB: Condvar = Condvar::new();
static ALL_DONE: Condvar = Condvar::new();

/// Run `job` on this many threads. This one is one of them if it `helps`. It
/// returns when all of them have.
fn on_threads(threads: usize, helps: bool, job: &(dyn Fn() + Sync)) {
    let mut pool = POOL.lock().unwrap();
    // Another thread's `par for` has the pool.
    let is_free = pool.job.is_none();

    if !is_free && !helps {
        drop(pool);
        let left = std::sync::atomic::AtomicUsize::new(threads);
        // One of them counts instead of this one, which gets that back from the last one.
        threads_start(threads - 1);
        let ends = || if left.fetch_sub(1, Order::AcqRel) > 1 { thread_waits() };
        let job = || {
            WORKING.set(true);
            job();
            ends()
        };
        let thread = || std::thread::Builder::new().stack_size(1 << 28);
        return std::thread::scope(|all| {
            let started = (0..threads).filter(|_| thread().spawn_scoped(all, job).is_ok()).count();
            // If the system has no more threads, the others do the work.
            (started..threads).for_each(|_| ends());
            if started == 0 { no_threads() }
        });
    }

    let others = threads - helps as usize;

    if is_free {
        // SAFETY: this function returns only when no thread has the job.
        pool.job = Some(Job(unsafe { std::mem::transmute::<&(dyn Fn() + Sync), *const (dyn Fn() + Sync)>(job) }));
        pool.wanted = others;

        while pool.threads < others {
            // If the system has no more threads, the others do the work.
            let started = std::thread::Builder::new().stack_size(1 << 28).spawn(work_for_ever);
            if started.is_err() { break }
            pool.threads += 1;
        }

        pool.counted = others.min(pool.threads);
        // As above.
        threads_start(pool.counted.saturating_sub(!helps as usize));
        NEW_JOB.notify_one();
    }

    if !helps && pool.threads == 0 {
        pool.job = None;
        drop(pool);
        no_threads()
    }

    drop(pool);

    if helps {
        WORKING.set(true);
        job();
        WORKING.set(false);
    }

    if is_free {
        let mut pool = POOL.lock().unwrap();
        let mut is_counted = helps;

        if helps {
            // These don't start any more.
            let late = pool.wanted.min(pool.counted);
            threads_end(late);
            pool.counted -= late;
            pool.wanted = 0;

            if pool.working > 0 {
                thread_waits();
                is_counted = false;
            }
        }

        // Without this thread, one of the others has to start.
        while pool.working > 0 || !helps && pool.wanted == others { pool = ALL_DONE.wait(pool).unwrap() }
        threads_end(pool.counted.saturating_sub(!is_counted as usize));
        pool.wanted = 0;
        pool.job = None;
    }
}
fn no_threads() -> ! { trap("the system has no more threads", "a `par for`") }
fn work_for_ever() {
    keep_blocks();
    WORKING.set(true);
    let mut pool = POOL.lock().unwrap();

    loop {
        let job = match pool.job {
            Some(job) if pool.wanted > 0 => job,
            _ => {
                pool = NEW_JOB.wait(pool).unwrap();
                continue;
            }
        };

        pool.wanted -= 1;
        pool.working += 1;
        // Each thread wakes the next, so a short job doesn't wake them all.
        if pool.wanted > 0 { NEW_JOB.notify_one() }
        drop(pool);
        // SAFETY: `on_threads` waits while a thread is `working`.
        unsafe { (*job.0)() };
        pool = POOL.lock().unwrap();
        pool.working -= 1;

        if pool.working == 0 {
            ALL_DONE.notify_one()
        } else {
            pool.counted -= 1;
            thread_waits();
        }
    }
}
