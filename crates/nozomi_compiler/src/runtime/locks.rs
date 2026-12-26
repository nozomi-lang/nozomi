
// ---- `Mutex`: the lock that `std/mutex.nz` puts next to its value

/// It has no value of its own, so nothing has to live as long as a guard of
/// Rust does.
struct Lock {
    state: std::sync::atomic::AtomicU32,
    /// The thread that has it.
    owner: std::sync::atomic::AtomicUsize,
    sleeping: Mutex<()>,
    freed: std::sync::Condvar,
}
const FREE: u32 = 0;
const TAKEN: u32 = 1;
/// A thread may be sleeping until it is free.
const WANTED: u32 = 2;
thread_local! { static THREAD: u8 = const { 0 }; }

/// `std/mutex.nz` has it as a number, which is where it is in memory.
fn lock(at: usize) -> &'static Lock { unsafe { &*(at as *const Lock) } }
pub fn lock_new() -> usize {
    let (state, owner) = (std::sync::atomic::AtomicU32::new(FREE), std::sync::atomic::AtomicUsize::new(0));
    Box::into_raw(Box::new(Lock { state, owner, sleeping: Mutex::new(()), freed: std::sync::Condvar::new() })) as usize
}
pub fn lock_free(at: usize) { drop(unsafe { Box::from_raw(at as *mut Lock) }) }
#[inline]
pub fn lock_take(at: usize) {
    let lock = lock(at);
    let me = THREAD.with(|t| std::ptr::from_ref(t) as usize);
    if lock.state.compare_exchange(FREE, TAKEN, Order::Acquire, Order::Relaxed).is_err() { lock.wait(me) }
    lock.owner.store(me, Order::Relaxed);
}
#[inline]
pub fn lock_give_back(at: usize) {
    let lock = lock(at);
    lock.owner.store(0, Order::Relaxed);
    if lock.state.swap(FREE, Order::Release) == WANTED { lock.wake() }
}
impl Lock {
    #[cold]
    fn wait(&self, me: usize) {
        if self.owner.load(Order::Relaxed) == me {
            trap("this thread has the lock already, so it would wait forever", "`Mutex.lock`");
        }

        // Most are free again after a moment.
        for _ in 0..100 {
            std::hint::spin_loop();
            if self.state.compare_exchange(FREE, TAKEN, Order::Acquire, Order::Relaxed).is_ok() { return }
        }

        let mut sleeping = self.sleeping.lock().unwrap();
        while self.state.swap(WANTED, Order::Acquire) != FREE { sleeping = self.freed.wait(sleeping).unwrap() }
    }
    #[cold]
    fn wake(&self) {
        // Whoever saw that it was taken sleeps now.
        drop(self.sleeping.lock().unwrap());
        self.freed.notify_one();
    }
}
