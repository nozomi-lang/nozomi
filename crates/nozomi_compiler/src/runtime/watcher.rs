// ---- a task that a crate polls where `run` isn't
//
// `block_on` in a program whose `main` isn't `async` is one. The crate only polls a task again
// when its `Waker` was called, so a thread of its own looks at the times and sockets for it.

use watcher::{round_without_run, watch_queue, Door, WATCHER};
mod watcher {
    use super::*;
    use std::io::Read;
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::os::unix::net::UnixStream;
    use std::sync::{Arc, LazyLock};

    /// The way to the crate that polls a task, for other threads. The tasks of a scope have the one of
    /// the task that has started them.
    #[derive(Default)]
    pub struct Door(Mutex<Option<Waker>>);
    impl Door {
        pub fn ring(&self) {
            let waker = self.0.lock().unwrap().clone();
            waker.into_iter().for_each(Waker::wake);
        }
        /// The crate can give the task to another one between two polls.
        pub fn leads_to(&self, by: &PolledBy) {
            let waker = match by {
                PolledBy::Crate(waker) => Some(waker.clone()),
                PolledBy::Held(_) => None,
                PolledBy::Task(task) => task.outside.way().0.map(Waker::from),
            };
            let _old = std::mem::replace(&mut *self.0.lock().unwrap(), waker);
        }
    }
    impl std::task::Wake for Door {
        fn wake(self: Arc<Door>) { self.ring() }
    }

    pub struct Watcher { watched: Mutex<Watched>, bell: UnixStream }
    struct Watched {
        times: BTreeMap<(Instant, u64), Arc<Door>>,
        queues: Vec<WatchedQueue>,
        /// The number of the next one.
        next: u64,
        is_asleep: bool,
    }
    /// The events of the sockets of a thread.
    struct WatchedQueue {
        queue: Arc<OwnedFd>,
        /// Has its thread looked since the last event?
        is_read: bool,
        doors: Vec<(u64, Arc<Door>)>,
    }

    pub static WATCHER: LazyLock<Watcher> = LazyLock::new(|| {
        let start = || {
            let (bell, hears) = UnixStream::pair()?;
            bell.set_nonblocking(true)?;
            hears.set_nonblocking(true)?;
            std::thread::Builder::new().spawn(move || WATCHER.run(hears))?;
            Ok(bell)
        };
        let bell = start().unwrap_or_else(|e: std::io::Error| trap(&format!("a task can't wait: {e}"), ""));
        let watched = Watched { times: BTreeMap::new(), queues: vec![], next: 0, is_asleep: false };
        Watcher { watched: Mutex::new(watched), bell }
    });

    impl Watched {
        fn number(&mut self) -> u64 {
            self.next += 1;
            self.next
        }
    }
    impl Watcher {
        /// Lets the thread look again at what there is.
        fn tell(&self, watched: &mut Watched) {
            if std::mem::take(&mut watched.is_asleep) { let _ = (&self.bell).write(&[1]); }
        }
        pub fn add_time(&self, time: Instant, door: Arc<Door>) -> (Instant, u64) {
            let mut watched = self.watched.lock().unwrap();
            let place = (time, watched.number());
            watched.times.insert(place, door);
            if watched.times.first_key_value().is_some_and(|(first, _)| *first == place) { self.tell(&mut watched) }
            place
        }
        pub fn take_time(&self, place: (Instant, u64)) {
            let _door = self.watched.lock().unwrap().times.remove(&place);
        }
        fn add_queue(&self, queue: &Arc<OwnedFd>, door: Arc<Door>) -> u64 {
            let mut watched = self.watched.lock().unwrap();
            let number = watched.number();

            match watched.queues.iter_mut().find(|q| Arc::ptr_eq(&q.queue, queue)) {
                Some(q) => q.doors.push((number, door)),
                None => watched.queues.push(WatchedQueue { queue: queue.clone(), is_read: true, doors: vec![(number, door)] }),
            }

            self.tell(&mut watched);
            number
        }
        fn take_queue(&self, queue: &Arc<OwnedFd>, number: u64) {
            let mut watched = self.watched.lock().unwrap();
            let Some(i) = watched.queues.iter().position(|q| Arc::ptr_eq(&q.queue, queue)) else { return };
            let doors = &mut watched.queues[i].doors;
            let door = doors.iter().position(|(n, _)| *n == number).map(|i| doors.swap_remove(i));
            let queue = if doors.is_empty() { Some(watched.queues.swap_remove(i)) } else { None };
            drop(watched);
            drop((door, queue));
        }
        /// This thread has looked at its events.
        fn has_read(&self, queue: &Arc<OwnedFd>) {
            let mut watched = self.watched.lock().unwrap();

            if let Some(q) = watched.queues.iter_mut().find(|q| Arc::ptr_eq(&q.queue, queue) && !q.is_read) {
                q.is_read = true;
                self.tell(&mut watched);
            }
        }

        fn run(&self, hears: UnixStream) {
            loop {
                let mut watched = self.watched.lock().unwrap();
                let now = Instant::now();
                let later = watched.times.split_off(&(now, u64::MAX));
                let due = std::mem::replace(&mut watched.times, later);
                watched.is_asleep = due.is_empty();
                let first = watched.times.first_key_value().map(|((time, _), _)| time.saturating_duration_since(now));
                let queues: Vec<_> = watched.queues.iter().filter(|q| q.is_read).map(|q| q.queue.clone()).collect();
                drop(watched);

                if !due.is_empty() {
                    due.values().for_each(|door| door.ring());
                    continue;
                }

                let files = std::iter::once(hears.as_raw_fd()).chain(queues.iter().map(|q| q.as_raw_fd()));
                let mut files: Vec<_> = files.map(|file| Watching { file, wants: IN, has: 0 }).collect();
                // It rounds up, because one that comes too early would come again and again.
                let millis = first.map_or(-1, |time| time.as_nanos().div_ceil(1_000_000).min(i32::MAX as u128) as i32);
                // SAFETY: these files are open, and there are as many as it says.
                unsafe { poll(files.as_mut_ptr(), files.len() as _, millis) };
                let _ = (&hears).read(&mut [0; 64]);
                let mut watched = self.watched.lock().unwrap();
                watched.is_asleep = false;
                let mut doors = vec![];

                for (queue, _) in queues.iter().zip(&files[1..]).filter(|(_, file)| file.has != 0) {
                    if let Some(q) = watched.queues.iter_mut().find(|q| Arc::ptr_eq(&q.queue, queue)) {
                        q.is_read = false;
                        doors.extend(q.doors.iter().map(|(_, door)| door.clone()));
                    }
                }

                drop(watched);
                doors.iter().for_each(|door| door.ring());
            }
        }
    }

    #[repr(C)]
    struct Watching { file: i32, wants: i16, has: i16 }
    const IN: i16 = 1;
    #[cfg(target_os = "macos")]
    type FileCount = u32;
    #[cfg(not(target_os = "macos"))]
    type FileCount = std::ffi::c_ulong;
    unsafe extern "C" {
        fn poll(files: *mut Watching, count: FileCount, millis: i32) -> i32;
    }

    thread_local! {
        /// The queue of this thread, if a task waits for one of its sockets.
        static WATCHED_QUEUE: RefCell<Option<Arc<OwnedFd>>> = const { RefCell::new(None) };
    }
    /// A task waits for a socket as long as this is there.
    pub struct WatchesQueue { queue: Arc<OwnedFd>, number: u64 }
    pub fn watch_queue(queue: &Arc<OwnedFd>) -> Option<WatchesQueue> {
        let door = task().outside.way().0?;
        WATCHED_QUEUE.set(Some(queue.clone()));
        Some(WatchesQueue { queue: queue.clone(), number: WATCHER.add_queue(queue, door) })
    }
    impl Drop for WatchesQueue {
        fn drop(&mut self) { WATCHER.take_queue(&self.queue, self.number) }
    }

    /// What `run` does between two rounds, before the crate polls a task.
    pub fn round_without_run() {
        let outside = task();
        HERE.with(|h| {
            h.look.get().into_iter().for_each(|look| look(Some(Duration::ZERO)));
            WATCHED_QUEUE.with_borrow(|queue| queue.iter().for_each(|queue| WATCHER.has_read(queue)));

            if !h.timers.borrow().is_empty() {
                wake_all_due(Instant::now());
            }

            let count = h.ready.borrow().len();

            for _ in 0..count {
                let next = h.ready.borrow_mut().pop_front();
                next.into_iter().for_each(|next| go_on(&next));
            }

            *h.task.borrow_mut() = outside;
            h.turns.set(TURNS);
        });
    }
}
