// ---- `CoreChannel`: a task that a task of another thread wakes. `std/core_channel.nz` has
// a waiter as a number, which is where it is in memory.

use std::sync::Arc;

/// Each thread that waits for others has one. Who has something for it to wake writes that
/// down here, and rings if it sleeps.
struct Bell { news: Mutex<News>, ringer: bell::Ringer }
struct News {
    is_asleep: bool,
    /// Nothing but another thread can wake it.
    is_stuck: bool,
    /// Places in `WAITING`.
    woken: Vec<usize>,
}
struct CoreWaiter {
    /// The one of its thread.
    bell: Arc<Bell>,
    place: usize,
    is_woken: AtomicBool,
}
thread_local! {
    static BELL: std::cell::OnceCell<Arc<Bell>> = const { std::cell::OnceCell::new() };
    /// The tasks of this thread that wait. A place may have another task by the time its
    /// news is read. That one is woken for nothing, sees it, and waits on.
    static WAITING: RefCell<Slots<Rc<Task>>> = const { RefCell::new(Slots { items: Vec::new(), free: Vec::new() }) };
    /// How many of `waiting_outside` only wait for a `CoreChannel`.
    static FOR_CORES: Cell<usize> = const { Cell::new(0) };
}

impl Bell {
    fn here() -> Arc<Bell> {
        BELL.with(|bell| bell.get_or_init(|| {
            let queue = EVENTS.with(|events| events.queue().map(|_| events.queue.get().expect("it was just made").clone()));
            let ringer = queue.and_then(bell::new).unwrap_or_else(|e| trap(&format!("a task can't wait: {e}"), "a `CoreChannel`"));
            HERE.with(|h| h.look.set(Some(look_at_bell)));
            Arc::new(Bell { news: Mutex::new(News { is_asleep: false, is_stuck: false, woken: Vec::new() }), ringer })
        }).clone())
    }
    fn tell(&self, place: usize) {
        let mut news = self.news.lock().unwrap();
        news.woken.push(place);
        let was_asleep = std::mem::take(&mut news.is_asleep);
        if std::mem::take(&mut news.is_stuck) { thread_goes_on() }
        drop(news);
        if was_asleep { self.ringer.ring() }
    }
    /// Wakes the tasks that others have written down. If there are none, this thread may
    /// fall asleep, for ever if they are stuck.
    fn read(&self, falls_asleep: bool, is_stuck: bool) -> bool {
        let mut news = self.news.lock().unwrap();
        let woken = std::mem::take(&mut news.woken);
        news.is_asleep = falls_asleep && woken.is_empty();
        // An event for something else can end the sleep too.
        if std::mem::take(&mut news.is_stuck) { thread_goes_on() }
        news.is_stuck = is_stuck && news.is_asleep;
        if news.is_stuck { thread_waits() }
        drop(news);
        WAITING.with(|waiting| {
            let waiting = waiting.borrow();
            woken.iter().filter_map(|place| waiting.items[*place].as_ref()).for_each(wake);
        });
        !woken.is_empty()
    }
}

/// What the loop does when it has nothing else to do, and now and then.
fn look_at_bell(time: Option<Duration>) {
    let bell = Bell::here();
    let falls_asleep = time != Some(Duration::ZERO);
    // There may be a `time` that nobody waits for any more.
    let is_stuck = falls_asleep && HERE.with(|h| h.times.get() == 0 && h.waiting_outside.get() == FOR_CORES.get());
    let has_news = bell.read(falls_asleep, is_stuck);
    let time = if has_news { Some(Duration::ZERO) } else { time };
    EVENTS.with(|events| events.look(time));
    if !has_news { bell.read(false, false); }
}

/// Two have it: the task, and the line of the channel in which it waits.
pub fn core_waiter() -> usize {
    let place = WAITING.with(|waiting| waiting.borrow_mut().add(task()));
    let waiter = Arc::new(CoreWaiter { bell: Bell::here(), place, is_woken: AtomicBool::new(false) });
    let _the_task_has_it = Arc::into_raw(waiter.clone());
    Arc::into_raw(waiter) as usize
}
/// SAFETY: who has the number hasn't given it to `core_forget` or `core_wake`.
fn waiter(at: usize) -> &'static CoreWaiter { unsafe { &*(at as *const CoreWaiter) } }
pub fn core_forget(at: usize) { drop(unsafe { Arc::from_raw(at as *const CoreWaiter) }) }
pub fn core_wake(at: usize) {
    let to = waiter(at);
    to.is_woken.store(true, Order::Release);
    let is_here = BELL.with(|bell| bell.get().is_some_and(|bell| Arc::ptr_eq(bell, &to.bell)));

    if is_here {
        WAITING.with(|waiting| waiting.borrow().items[to.place].as_ref().map(wake));
    } else {
        to.bell.tell(to.place);
    }

    core_forget(at);
}
pub async fn core_wait(at: usize) -> u8 {
    let me = waiter(at);
    HERE.with(|h| h.waiting_outside.set(h.waiting_outside.get() + 1));
    FOR_CORES.set(FOR_CORES.get() + 1);
    let why = pause(None, || me.is_woken.load(Order::Acquire)).await;
    HERE.with(|h| h.waiting_outside.set(h.waiting_outside.get() - 1));
    FOR_CORES.set(FOR_CORES.get() - 1);
    WAITING.with(|waiting| waiting.borrow_mut().take(me.place));
    why
}

/// An event of its own kind in the queue of the thread. The queue stays open as long as
/// somebody can ring.
#[cfg(target_os = "macos")]
mod bell {
    use super::*;
    const BY_USER: i16 = -10;
    const ADD_AND_CLEAR: u16 = 0x1 | 0x20;
    const RING: u32 = 0x100_0000;

    pub struct Ringer(Arc<OwnedFd>);
    pub fn new(queue: Arc<OwnedFd>) -> io::Result<Ringer> {
        send(&queue, ADD_AND_CLEAR, 0)?;
        Ok(Ringer(queue))
    }
    impl Ringer {
        pub fn ring(&self) { send(&self.0, 0, RING).expect("the queue is open"); }
    }
    fn send(queue: &OwnedFd, flags: u16, more: u32) -> io::Result<()> {
        let new = events::Event { file: 0, filter: BY_USER, flags, more, data: 0, socket: std::ptr::null() };
        // SAFETY: it reads one event, and has no room to give any.
        checked(unsafe { events::kevent(queue.as_raw_fd(), &new, 1, std::ptr::null_mut(), 0, std::ptr::null()) }).map(|_| ())
    }
}
/// A file that counts, watched by the queue of the thread. Nobody reads it: each write is
/// an event.
#[cfg(any(target_os = "linux", target_os = "android"))]
mod bell {
    use super::*;
    const NOT_FOR_CHILDREN: i32 = 0x80000;
    const DOES_NOT_BLOCK: i32 = 0x800;
    const IN: u32 = 0x1;
    const ONLY_NEW: u32 = 1 << 31;

    unsafe extern "C" {
        fn eventfd(start: u32, flags: i32) -> i32;
        #[link_name = "write"]
        fn write_number(file: i32, from: *const u64, size: usize) -> isize;
    }

    pub struct Ringer(OwnedFd);
    pub fn new(queue: Arc<OwnedFd>) -> io::Result<Ringer> {
        // SAFETY: nobody else has the new file, and the event is only read.
        unsafe {
            let file = OwnedFd::from_raw_fd(checked(eventfd(0, NOT_FOR_CHILDREN | DOES_NOT_BLOCK))?);
            let mut event = events::Event { what: IN | ONLY_NEW, socket: 0 };
            checked(events::epoll_ctl(queue.as_raw_fd(), 1, file.as_raw_fd(), &mut event))?;
            Ok(Ringer(file))
        }
    }
    impl Ringer {
        pub fn ring(&self) {
            // SAFETY: it reads the 8 bytes of a number.
            unsafe { write_number(self.0.as_raw_fd(), &1, 8) };
        }
    }
}
