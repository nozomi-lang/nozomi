
// ---- `Process.asked_to_stop`

use std::sync::atomic::AtomicU64;

/// It is made when a program first waits for a signal. The handler shuts `end`, which is an
/// event at `event` for every thread, and it stays so.
struct Stop { event: UnixStream, end: UnixStream, since: Instant }
static STOP: std::sync::OnceLock<Option<Stop>> = std::sync::OnceLock::new();
/// The first signal, or 0: the nanoseconds since `since`, and in the last six bits its number and
/// whether the program that started this one has sent it.
static FIRST: AtomicU64 = AtomicU64::new(0);
/// Did the same signal come from both?
static IS_FROM_BOTH: AtomicBool = AtomicBool::new(false);
/// `timeout` and `systemd` may send the same signal to a program twice.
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
fn take_signal(number: i32, is_from_parent: bool) {
    let Some(Some(stop)) = STOP.get() else { return };
    let now = stop.since.elapsed().as_nanos() as u64;
    let kind = (number as u64) << 1 | is_from_parent as u64;

    match FIRST.compare_exchange(0, now << 6 | kind, Order::Relaxed, Order::Relaxed) {
        Ok(_) => _ = stop.end.shutdown(std::net::Shutdown::Both),
        // What comes to both, `nozomi run` hands on, and that can take a while.
        Err(first) if first & 63 == kind ^ 1 && !IS_FROM_BOTH.swap(true, Order::Relaxed) => {}
        Err(first) if now.saturating_sub(first >> 6) < SAME => {}
        // SAFETY: a handler may call both. The program ends after this one.
        Err(_) => unsafe {
            signal(number, AS_BEFORE);
            raise(number);
        },
    }
}

/// Where the system says who has sent a signal.
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod signal_sender {
    /// `struct sigaction`
    #[repr(C)]
    struct Action {
        run: usize,
        #[cfg(target_os = "macos")]
        blocked: u32,
        #[cfg(target_os = "linux")]
        blocked: [usize; 128 / size_of::<usize>()],
        flags: i32,
        #[cfg(target_os = "linux")]
        restorer: usize,
    }

    /// `SA_SIGINFO` and `SA_RESTART`
    const FLAGS: i32 = if cfg!(target_os = "macos") { 0x42 } else { 0x1000_0004 };
    /// Where a `siginfo_t` has the number of the program.
    const SENDER: usize = if cfg!(all(target_os = "linux", target_pointer_width = "64")) { 16 } else { 12 };

    unsafe extern "C" {
        fn sigaction(number: i32, new: *const Action, old: *mut Action) -> i32;
    }

    extern "C" fn on_signal(number: i32, info: *const u8, _: *const u8) {
        // SAFETY: the system gives a `siginfo_t`.
        let sender = unsafe { info.add(SENDER).cast::<u32>().read() };
        super::take_signal(number, sender == std::os::unix::process::parent_id())
    }

    pub fn listen_to(number: i32) {
        // SAFETY: all of it can be 0, and `on_signal` only does what a handler may do.
        unsafe {
            let (mut new, mut old) = (std::mem::zeroed::<Action>(), std::mem::zeroed());
            (new.run, new.flags) = (on_signal as *const () as usize, FLAGS);
            sigaction(number, &new, &mut old);

            if old.run == super::IGNORED {
                sigaction(number, &old, &mut new);
            }
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod signal_sender {
    extern "C" fn on_signal(number: i32) { super::take_signal(number, false) }

    pub fn listen_to(number: i32) {
        // SAFETY: `on_signal` only does what a handler may do.
        unsafe {
            if super::signal(number, on_signal as *const () as usize) == super::IGNORED {
                super::signal(number, super::IGNORED);
            }
        }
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

    // Miri knows no signals. A program that was started without a terminal may ignore Ctrl-C, and
    // still does.
    HANDLERS.call_once(|| SIGNALS.into_iter().filter(|_| !cfg!(miri)).for_each(signal_sender::listen_to));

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
