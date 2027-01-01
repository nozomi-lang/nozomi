
// ---- `Process.asked_to_stop`

use std::sync::atomic::AtomicU64;

/// It is made when a program first waits for a signal. The handler shuts `end`, which is an
/// event at `event` for every thread, and it stays so.
struct Stop { event: UnixStream, end: UnixStream, since: Instant }
static STOP: std::sync::OnceLock<Option<Stop>> = std::sync::OnceLock::new();
/// The nanoseconds from `since` to the first signal, or 0.
static ASKED: AtomicU64 = AtomicU64::new(0);
/// `timeout`, `systemd` and `nozomi run` may send the same signal to a program twice.
const SAME: u64 = 100_000_000;
/// Ctrl-C, and what `kill` and the system send. They have these numbers everywhere.
const SIGNALS: [i32; 2] = [2, 15];
const AS_BEFORE: usize = 0;
const IGNORED: usize = 1;

unsafe extern "C" {
    fn signal(number: i32, handler: usize) -> usize;
    fn raise(number: i32) -> i32;
}

/// It may interrupt anything, so it takes no memory and no lock.
extern "C" fn on_signal(number: i32) {
    let Some(Some(stop)) = STOP.get() else { return };
    let now = (stop.since.elapsed().as_nanos() as u64).max(1);

    match ASKED.compare_exchange(0, now, Order::Relaxed, Order::Relaxed) {
        Ok(_) => _ = stop.end.shutdown(std::net::Shutdown::Both),
        Err(first) if now.saturating_sub(first) < SAME => {}
        // SAFETY: a handler may call both. The program ends after this one.
        Err(_) => unsafe {
            signal(number, AS_BEFORE);
            raise(number);
        },
    }
}
fn listen() -> Option<Stop> {
    let (event, end) = UnixStream::pair().ok()?;
    Some(Stop { event, end, since: Instant::now() })
}
/// From here on, signals are for who asked.
fn listened() -> io::Result<&'static Stop> {
    static HANDLERS: std::sync::Once = std::sync::Once::new();
    let stop = STOP.get_or_init(listen).as_ref().ok_or(io::ErrorKind::Other)?;

    // Miri knows no signals.
    HANDLERS.call_once(|| for number in SIGNALS.into_iter().filter(|_| !cfg!(miri)) {
        // SAFETY: `on_signal` only does what a handler may do.
        unsafe {
            // A program that was started without a terminal may ignore Ctrl-C, and still does.
            if signal(number, on_signal as *const () as usize) == IGNORED {
                signal(number, IGNORED);
            }
        }
    });

    Ok(stop)
}
fn stop_event() -> io::Result<Rc<Socket>> { Socket::new(listened()?.event.try_clone()?.into(), None, false) }
pub async fn net_asked_to_stop() {
    match stop_event() {
        Ok(event) => _ = event.ready(READ).await,
        // Without a file for it, signals do what they did before.
        Err(_) => _ = time_sleep(u64::MAX).await,
    }
}
