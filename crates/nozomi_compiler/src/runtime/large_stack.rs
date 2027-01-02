// ---- A thread with a large stack for `main`, for deep recursion

const STACK: usize = 1 << 30;

/// A thread of Rust's library. It adds 28 KB to a program that starts no others.
pub fn on_rust_thread(run: impl FnOnce() + Send + 'static) {
    let run = || {
        #[cfg(all(target_os = "macos", not(miri)))]
        own_thread::handle_signals();
        run()
    };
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
    #[cfg(target_arch = "aarch64")]
    use std::sync::atomic::{AtomicBool, Ordering};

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
        #[cfg(not(target_arch = "aarch64"))]
        fn pthread_threadid_np(thread: usize, id: *mut u64) -> c_int;
        fn sigaltstack(new: *const SignalStack, old: *mut SignalStack) -> c_int;
        fn sigaction(signal: c_int, new: *const Action, old: *mut Action) -> c_int;
    }

    /// The signal can't use the stack that is full.
    struct ForSignal(UnsafeCell<[u8; SIGNAL_STACK]>);
    // SAFETY: only the system uses it.
    unsafe impl Sync for ForSignal {}
    static FOR_SIGNAL: ForSignal = ForSignal(UnsafeCell::new([0; SIGNAL_STACK]));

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
        // SAFETY: this is the type of macOS.
        unsafe { sigaltstack(&stack, null_mut()) };
        handle_signals();
    }

    /// For all threads. One of Rust's library has a stack for signals already.
    pub fn handle_signals() {
        let action = Action { run: on_signal as *const () as usize, blocked: 0, flags: SA_ONSTACK | SA_SIGINFO };
        // SAFETY: these are the types and numbers of macOS.
        unsafe {
            sigaction(SIGSEGV, &action, null_mut());
            sigaction(SIGBUS, &action, null_mut());
        }
    }

    extern "C" fn on_signal(signal: c_int, info: *const u8, context: *mut c_void) {
        // SAFETY: the system gives a `siginfo_t`.
        let address = unsafe { info.add(ADDRESS).cast::<usize>().read() };
        // SAFETY: both only read what the system knows about this thread.
        let end = unsafe { pthread_get_stackaddr_np(pthread_self()) - pthread_get_stacksize_np(pthread_self()) };

        // Below is a page that nobody can use.
        if (end - (1 << 14)..end).contains(&address) {
            // SAFETY: the system gives a `ucontext_t`.
            #[cfg(target_arch = "aarch64")]
            return unsafe { full_stack::stop_after_signal(context) };

            // Says the same as Rust does.
            #[cfg(not(target_arch = "aarch64"))]
            {
                let (mut id, _) = (0, context);
                // SAFETY: 0 is this thread.
                unsafe { pthread_threadid_np(0, &mut id) };
                eprintln!("\nthread 'main' ({id}) has overflowed its stack\nfatal runtime error: stack overflow, aborting");
                std::process::abort()
            }
        }

        // Another mistake: it happens again, and then the system ends the program.
        // SAFETY: 0 is what the system does by itself.
        unsafe { sigaction(signal, &Action { run: 0, blocked: 0, flags: 0 }, null_mut()) };
    }

    /// Says which calls filled the stack. A handler may hardly do anything, so the thread goes on in
    /// `stop` after it, as if the last function had called that.
    #[cfg(target_arch = "aarch64")]
    mod full_stack {
        use super::{c_int, c_void, null_mut, sigaction, Action, AtomicBool, Ordering};

        /// Where a `ucontext_t` has the address of the registers, and where those are in there.
        const REGISTERS: usize = 48;
        const FRAME: usize = 248;
        const RETURN: usize = 256;
        const STACK: usize = 264;
        const NEXT: usize = 272;

        /// Of millions, only the last ones are looked at.
        const MOST_CALLS: usize = 400;
        const ROOM: usize = 1 << 20;
        const SIGALRM: c_int = 14;
        /// If something was locked when the stack was full, `stop` could wait for it forever.
        const MOST_SECONDS: u32 = if cfg!(test) { 1 } else { 10 };
        const MESSAGE: &str = "the call stack is too deep";

        unsafe extern "C" {
            fn mmap(at: *mut c_void, size: usize, can: c_int, flags: c_int, file: c_int, from: i64) -> usize;
            fn alarm(seconds: u32) -> u32;
            fn pause() -> c_int;
            fn write(file: c_int, text: *const c_void, length: usize) -> isize;
            fn _exit(code: c_int) -> !;
        }

        pub unsafe fn stop_after_signal(context: *mut c_void) {
            static IS_KNOWN: AtomicBool = AtomicBool::new(false);

            // Another thread says it already, and ends the program.
            while IS_KNOWN.swap(true, Ordering::Relaxed) {
                // SAFETY: it only waits.
                unsafe { pause() };
            }

            // SAFETY: these are the numbers of macOS for memory of our own that can be read and written,
            // and the places of the registers. Each frame starts with the address of the one before
            // and where its function goes on, and nobody goes back to these.
            unsafe {
                sigaction(SIGALRM, &Action { run: end as *const () as usize, blocked: 0, flags: super::SA_ONSTACK }, null_mut());
                alarm(MOST_SECONDS);

                // Other threads may use what is on the full stack.
                let room = mmap(null_mut(), ROOM, 3, 0x1002, -1, 0);

                if room == usize::MAX {
                    end(0)
                }

                let registers = context.byte_add(REGISTERS).cast::<*mut u8>().read();
                let register = |at: usize| registers.add(at).cast::<usize>();
                let last = register(FRAME).read() as *mut [usize; 2];
                let mut frame = last;

                for _ in 0..MOST_CALLS {
                    match (*frame)[0] as *mut [usize; 2] {
                        before if before > frame => frame = before,
                        _ => break,
                    }
                }

                // `stop` takes the place of the last function, which may have made its frame already.
                if register(RETURN).read() == (*last)[1] {
                    register(FRAME).write((*last)[0]);
                }

                *frame = [0, 0];
                register(STACK).write(room + ROOM);
                register(NEXT).write(stop as *const () as usize);
            }
        }

        extern "C" fn stop() -> ! {
            super::super::stop(MESSAGE, super::super::crash::FULL_STACK, "")
        }

        /// `eprintln` could wait for the same lock as `stop`.
        extern "C" fn end(_: c_int) {
            // SAFETY: the system reads these texts, and then ends the program at once.
            unsafe {
                for text in ["error: ", MESSAGE, "\n"] {
                    write(2, text.as_ptr().cast(), text.len());
                }

                _exit(1)
            }
        }
    }
}
