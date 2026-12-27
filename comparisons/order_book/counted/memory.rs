
// Only for the check of `race.py`: this counts how often a program asks for memory, in place of
// its own `#[global_allocator]`, and says so at the end.
struct Counted<A>(A);

static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

unsafe extern "C" {
    fn atexit(at_the_end: extern "C" fn()) -> i32;
}

extern "C" fn say_how_often() {
    eprintln!("{}", ASKED.load(std::sync::atomic::Ordering::Relaxed));
}

impl<A> Counted<A> {
    fn count(&self) {
        if ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {
            // SAFETY: the function only prints a number.
            unsafe { atexit(say_how_often) };
        }
    }
}

// SAFETY: everything is left to the other one.
unsafe impl<A: std::alloc::GlobalAlloc> std::alloc::GlobalAlloc for Counted<A> {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        self.count();
        unsafe { self.0.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: std::alloc::Layout) -> *mut u8 {
        self.count();
        unsafe { self.0.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: std::alloc::Layout, size: usize) -> *mut u8 {
        self.count();
        unsafe { self.0.realloc(block, layout, size) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: std::alloc::Layout) {
        unsafe { self.0.dealloc(block, layout) }
    }
}
