// ---- A thread with a large stack for `main`, for deep recursion

const STACK: usize = 1 << 30;

/// A thread of Rust's library. It adds 28 KB to a program that starts no others.
pub fn on_rust_thread(run: impl FnOnce() + Send + 'static) {
    let t = std::thread::Builder::new().name("main".into()).stack_size(STACK).spawn(run);

    let Ok(t) = t else {
        eprintln!("error: cannot start the program's thread");
        std::process::exit(1)
    };

    if t.join().is_err() {
        std::process::exit(101);
    }
}

#[cfg(any(not(target_os = "macos"), miri))]
pub use on_rust_thread as on_own_thread;

/// A thread of the system, for a program that starts no others. It has to notice by itself that
/// its stack is full.
#[cfg(all(target_os = "macos", not(miri)))]
pub fn on_own_thread(run: impl FnOnce() + Send + 'static) {
    own_thread::start(run)
}

#[cfg(all(target_os = "macos", not(miri)))]
mod own_thread {
    use std::cell::UnsafeCell;
    use std::ffi::{c_int, c_void};
    use std::hint::black_box;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// `pthread_attr_t`
    #[repr(C, align(8))]
    struct Attributes([u8; 64]);
    /// `stack_t`
    #[repr(C)]
    struct SignalStack { start: *mut u8, size: usize, flags: c_int }
    /// `struct sigaction`
    #[repr(C)]
    struct Action { run: usize, blocked: u32, flags: c_int }

    const SIGBUS: c_int = 10;
    const SIGSEGV: c_int = 11;
    const SA_ONSTACK: c_int = 1;
    const SA_SIGINFO: c_int = 0x40;
    /// Where a `siginfo_t` has the address that couldn't be used.
    const ADDRESS: usize = 24;
    const SIGNAL_STACK: usize = 1 << 17;

    unsafe extern "C" {
        fn pthread_attr_init(all: *mut Attributes) -> c_int;
        fn pthread_attr_setstacksize(all: *mut Attributes, size: usize) -> c_int;
        fn pthread_create(
            thread: *mut usize,
            all: *const Attributes,
            run: extern "C" fn(*mut c_void) -> *mut c_void,
            with: *mut c_void,
        ) -> c_int;
        fn pthread_join(thread: usize, result: *mut *mut c_void) -> c_int;
        fn pthread_self() -> usize;
        fn pthread_get_stackaddr_np(thread: usize) -> usize;
        fn pthread_get_stacksize_np(thread: usize) -> usize;
        fn pthread_threadid_np(thread: usize, id: *mut u64) -> c_int;
        fn sigaltstack(new: *const SignalStack, old: *mut SignalStack) -> c_int;
        fn sigaction(signal: c_int, new: *const Action, old: *mut Action) -> c_int;
    }

    /// The signal can't use the stack that is full.
    struct ForSignal(UnsafeCell<[u8; SIGNAL_STACK]>);
    // SAFETY: only the system uses it.
    unsafe impl Sync for ForSignal {}
    static FOR_SIGNAL: ForSignal = ForSignal(UnsafeCell::new([0; SIGNAL_STACK]));

    /// Where the stack ends. Below is a page that nobody can use.
    static END: AtomicUsize = AtomicUsize::new(0);

    pub fn start<F: FnOnce() + Send + 'static>(run: F) {
        let mut run = Some(run);
        let (mut all, mut thread) = (Attributes([0; 64]), 0);
        // SAFETY: `run` stays here until the thread has ended.
        let failed = unsafe {
            pthread_attr_init(&mut all);
            pthread_attr_setstacksize(&mut all, super::STACK);
            pthread_create(&mut thread, &all, inside::<F>, (&raw mut run).cast())
        };

        if failed != 0 {
            eprintln!("error: cannot start the program's thread");
            std::process::exit(1)
        }

        // SAFETY: nobody else waits for it.
        unsafe { pthread_join(thread, null_mut()) };
    }

    extern "C" fn inside<F: FnOnce()>(run: *mut c_void) -> *mut c_void {
        notice_a_full_stack();
        // SAFETY: it is the `run` of `start`, which waits.
        let run = unsafe { &mut *run.cast::<Option<F>>() };

        // `main` begins as far down as on a thread of Rust. Higher up, the same code took up to
        // 7% more time in some programs.
        let room = [0_u8; 112];
        black_box(&room);

        if let Some(run) = run.take() {
            run()
        }

        null_mut()
    }

    fn notice_a_full_stack() {
        let stack = SignalStack { start: FOR_SIGNAL.0.get().cast(), size: SIGNAL_STACK, flags: 0 };
        let action = Action { run: on_signal as *const () as usize, blocked: 0, flags: SA_ONSTACK | SA_SIGINFO };
        // SAFETY: these are the types and numbers of macOS.
        unsafe {
            let me = pthread_self();
            END.store(pthread_get_stackaddr_np(me) - pthread_get_stacksize_np(me), Ordering::Relaxed);
            sigaltstack(&stack, null_mut());
            sigaction(SIGSEGV, &action, null_mut());
            sigaction(SIGBUS, &action, null_mut());
        }
    }

    /// Says the same as Rust does.
    extern "C" fn on_signal(signal: c_int, info: *const u8, _: *const c_void) {
        // SAFETY: the system gives a `siginfo_t`.
        let address = unsafe { info.add(ADDRESS).cast::<usize>().read() };
        let end = END.load(Ordering::Relaxed);

        if (end - (1 << 14)..end).contains(&address) {
            let mut id = 0;
            // SAFETY: 0 is this thread.
            unsafe { pthread_threadid_np(0, &mut id) };
            eprintln!("\nthread 'main' ({id}) has overflowed its stack\nfatal runtime error: stack overflow, aborting");
            std::process::abort()
        }

        // Another mistake: it happens again, and then the system ends the program.
        // SAFETY: 0 is what the system does by itself.
        unsafe { sigaction(signal, &Action { run: 0, blocked: 0, flags: 0 }, null_mut()) };
    }
}
