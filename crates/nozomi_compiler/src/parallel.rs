//! Looks at the functions of a large program with all cores of the computer.
//!
//! The threads that help stay until the compiler ends, and wait for the next program. `SmallBlocks`
//! is only fast for such threads.

use crate::small_blocks::keep_blocks;
use nozomi_syntax::table::HashMap;
use std::hash::Hash;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

/// For fewer functions, one thread is as fast.
const FEW: usize = 100;
/// A thread takes so many at a time.
const SHARE: usize = 16;
/// As much as the main thread has. Only what is used takes memory.
const STACK: usize = 8 << 20;

type Job = Box<dyn FnOnce() + Send>;

struct Helpers {
    count: usize,
    jobs: Mutex<Sender<Job>>,
}

static HELPERS: LazyLock<Helpers> = LazyLock::new(|| {
    let (jobs, waiting) = channel::<Job>();
    let waiting = Arc::new(Mutex::new(waiting));
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());

    let start = |_: &usize| {
        let waiting = waiting.clone();
        // A mistake in the compiler gives the same message as on the main thread.
        let thread = std::thread::Builder::new().name("main".into()).stack_size(STACK);
        thread.spawn(move || help(&waiting)).is_ok()
    };

    Helpers { count: (1..cores).filter(start).count(), jobs: Mutex::new(jobs) }
});

fn help(waiting: &Mutex<Receiver<Job>>) {
    keep_blocks();

    loop {
        let job = waiting.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok(job) = job else { return };
        job();
    }
}

/// What `work` gives for each number below `count`, in their order. `of` is what it reads, and
/// comes back.
pub fn each<S, T>(of: S, count: usize, work: fn(&S, usize) -> T) -> (S, Vec<T>)
where
    S: Send + Sync + 'static,
    T: Send + 'static,
{
    let helpers = if count < FEW { 0 } else { HELPERS.count.min(count / SHARE) };

    if helpers == 0 {
        let all = (0..count).map(|i| work(&of, i)).collect();
        return (of, all);
    }

    let (of, next) = (Arc::new(of), Arc::new(AtomicUsize::new(0)));
    let (give, given) = channel();

    for _ in 0..helpers {
        let (of, next, give) = (of.clone(), next.clone(), give.clone());
        let job = move || {
            let done = catch_unwind(AssertUnwindSafe(|| shares(&*of, count, &next, work)));
            // Whoever gets the last answer has the only `of`.
            drop(of);
            _ = give.send(done);
        };
        _ = HELPERS.jobs.lock().unwrap_or_else(PoisonError::into_inner).send(Box::new(job));
    }

    drop(give);
    let own = catch_unwind(AssertUnwindSafe(|| shares(&*of, count, &next, work)));
    let mut all = Vec::new();

    for done in given.into_iter().chain([own]) {
        all.extend(done.unwrap_or_else(|panic| resume_unwind(panic)));
    }

    all.sort_by_key(|(start, _)| *start);
    let of = Arc::into_inner(of).expect("the helpers are done with it");
    (of, all.into_iter().flat_map(|(_, share)| share).collect())
}

/// Takes shares of the work until there is none, and gives each with its first number.
fn shares<S, T>(of: &S, count: usize, next: &AtomicUsize, work: fn(&S, usize) -> T) -> Vec<(usize, Vec<T>)> {
    let starts = std::iter::from_fn(|| Some(next.fetch_add(SHARE, Ordering::Relaxed)));
    let share = |start: usize| (start..count.min(start + SHARE)).map(|i| work(of, i)).collect();
    starts.take_while(|start| *start < count).map(|start| (start, share(start))).collect()
}

/// So many threads have their own answers.
const OWN: usize = 16;

static THREADS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static NUMBER: usize = THREADS.fetch_add(1, Ordering::Relaxed);
}

/// Answers to a question that is asked again and again, by what it is about. Each thread keeps its
/// own, so none waits for another. If there are more threads, some share theirs.
#[derive(Debug)]
pub struct Answers<K>([Kept<K>; OWN]);

/// Two that are next to each other in memory would slow each other down.
#[derive(Debug)]
#[repr(align(128))]
struct Kept<K>(Mutex<HashMap<K, bool>>);

impl<K> Default for Answers<K> {
    fn default() -> Self {
        Answers(std::array::from_fn(|_| Kept(Mutex::default())))
    }
}

impl<K: Eq + Hash> Answers<K> {
    fn own(&self) -> MutexGuard<'_, HashMap<K, bool>> {
        self.0[NUMBER.with(|n| *n) % OWN].0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self, about: &K) -> Option<bool> {
        self.own().get(about).copied()
    }

    pub fn keep(&self, about: K, answer: bool) {
        self.own().insert(about, answer);
    }

    /// For all threads.
    pub fn clear(&self) {
        self.0.iter().for_each(|kept| kept.0.lock().unwrap_or_else(PoisonError::into_inner).clear());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_order_stays() {
        for count in [0, 1, FEW - 1, FEW, 1003] {
            let (of, all) = each(vec![2; count], count, |of, i| of[i] * i);
            assert_eq!((of.len(), all), (count, (0..count).map(|i| i * 2).collect()));
        }
    }

    #[test]
    fn threads_with_and_without_own_answers_get_the_right_ones() {
        let answers = Answers::default();

        std::thread::scope(|threads| {
            for _ in 0..OWN * 2 {
                threads.spawn(|| {
                    for i in 0..100 {
                        assert!(answers.get(&i).is_none_or(|answer| answer == (i % 3 == 0)));
                        answers.keep(i, i % 3 == 0);
                        assert_eq!(answers.get(&i), Some(i % 3 == 0));
                    }
                });
            }
        });

        answers.clear();
        assert!(answers.0.iter().all(|kept| kept.0.lock().unwrap().is_empty()));
    }

    #[test]
    fn several_can_ask_at_once() {
        std::thread::scope(|threads| {
            for by in 0..20 {
                threads.spawn(move || assert_eq!(each(by, 500, |by, i| by + i).1, (by..by + 500).collect::<Vec<_>>()));
            }
        });
    }

    #[test]
    fn a_mistake_arrives_and_the_helpers_stay() {
        for wrong in [0, 700, 999] {
            let caught = catch_unwind(|| each(wrong, 1000, |wrong, i| assert_ne!(i, *wrong, "the reason")));
            let panic = caught.map(|_| ()).unwrap_err();
            assert!(panic.downcast_ref::<String>().unwrap().contains("the reason"));
            assert_eq!(each((), 1000, |_, i| i).1.len(), 1000);
        }
    }
}
