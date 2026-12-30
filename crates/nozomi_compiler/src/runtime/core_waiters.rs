// ---- `CoreChannel`: a task that a task of another thread wakes. `std/core_channel.nz` has
// a waiter as a number, which is where it is in memory.

struct CoreWaiter {
    /// The one of its thread.
    bell: Arc<Bell>,
    place: usize,
    way: Way,
    is_woken: AtomicBool,
}

/// Two have it: the task, and the line of the channel in which it waits.
pub fn core_waiter() -> usize {
    let place = WAITING.with(|waiting| waiting.borrow_mut().add(task()));
    let waiter = Arc::new(CoreWaiter { bell: Bell::here(), place, way: task().outside.way(), is_woken: AtomicBool::new(false) });
    let _the_task_has_it = Arc::into_raw(waiter.clone());
    Arc::into_raw(waiter) as usize
}
/// SAFETY: who has the number hasn't given it to `core_forget` or `core_wake`.
fn waiter(at: usize) -> &'static CoreWaiter { unsafe { &*(at as *const CoreWaiter) } }
pub fn core_forget(at: usize) { drop(unsafe { Arc::from_raw(at as *const CoreWaiter) }) }
pub fn core_wake(at: usize) {
    let to = waiter(at);
    to.is_woken.store(true, Order::Release);
    to.bell.wake(to.place, &to.way);
    core_forget(at);
}
pub async fn core_wait(at: usize) -> u8 {
    let me = waiter(at);
    FOR_CORES.set(FOR_CORES.get() + 1);
    let _waits = WaitsForCore { place: me.place, _outside: WaitsOutside::new() };
    pause(None, || me.is_woken.load(Order::Acquire)).await
}
struct WaitsForCore { place: usize, _outside: WaitsOutside }
impl Drop for WaitsForCore {
    fn drop(&mut self) {
        FOR_CORES.set(FOR_CORES.get() - 1);
        WAITING.with(|waiting| waiting.borrow_mut().take(self.place));
    }
}
