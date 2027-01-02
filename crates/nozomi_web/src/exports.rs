//! What the WebAssembly module offers and needs.
//!
//! To call a function with a text, ask `alloc` for as many bytes as it has in
//! UTF-8, write them there, and give the function the place and the length. It
//! takes the memory back. What it returns is the place of its result, which has
//! `result_len` bytes and stays there until the next call of any function. A
//! call can make the memory grow, so take `memory.buffer` again after each.
//!
//! The page gives the three functions below as `env`, and all of them have to be
//! there, or the module doesn't start.
//!
//! The memory grows up to 1 GB. A program that needs more writes why as an error,
//! and then the call ends with an exception. After any exception, make a new
//! instance of the module for the next call.

use crate::{Page, Stream};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};

#[link(wasm_import_module = "env")]
extern "C" {
    /// Text of the program as it runs: stream 1 is its output, 2 its errors.
    fn write(stream: i32, text: *const u8, len: usize);
    /// Milliseconds since any moment, such as `performance.now()`.
    fn now() -> f64;
    /// Milliseconds since 1970: `Date.now()`.
    fn unix_now() -> f64;
}

/// Text waits for more of it, but not longer than this.
const MOST_WAITING: usize = 4096;
const MOST_MILLISECONDS: f64 = 16.0;

struct Waiting {
    stream: Stream,
    text: String,
    last: f64,
}

thread_local! {
    static RESULT: RefCell<String> = const { RefCell::new(String::new()) };
    static MAX_DEPTH: Cell<usize> = const { Cell::new(Page::MAX_DEPTH) };
    static WAITING: RefCell<Waiting> =
        const { RefCell::new(Waiting { stream: Stream::Out, text: String::new(), last: f64::NEG_INFINITY }) };
}

fn milliseconds() -> f64 {
    // SAFETY: it takes nothing and gives a number.
    unsafe { now() }
}

fn nanoseconds() -> i64 {
    (milliseconds() * 1e6) as i64
}

fn unix_millis() -> i64 {
    // SAFETY: it takes nothing and gives a number.
    unsafe { unix_now() as i64 }
}

impl Waiting {
    fn send(&mut self) {
        if !self.text.is_empty() {
            let stream = if self.stream == Stream::Out { 1 } else { 2 };
            // SAFETY: the text stays where it is until the page has read it.
            unsafe { write(stream, self.text.as_ptr(), self.text.len()) };
            self.text.clear();
        }
    }
}

fn send(stream: Stream, text: &str) {
    WAITING.with_borrow_mut(|waiting| {
        if waiting.stream != stream {
            waiting.send();
            waiting.stream = stream;
        }

        waiting.text.push_str(text);
        let time = milliseconds();

        if waiting.text.len() >= MOST_WAITING || time - waiting.last >= MOST_MILLISECONDS {
            waiting.send();
            waiting.last = time;
        }
    });
}

/// Says so when there is no more memory. Whatever asked for it stops then.
struct Memory;

const NO_MEMORY: &str = "the program needs too much memory: on a web page, it can have 1 GB\n";

#[global_allocator]
static MEMORY: Memory = Memory;

fn explained(place: *mut u8) -> *mut u8 {
    if place.is_null() {
        // What the program printed comes first, unless this happened while it was printing.
        let _ = WAITING.try_with(|waiting| waiting.try_borrow_mut().map(|mut waiting| waiting.send()));
        // SAFETY: the text is always there.
        unsafe { write(2, NO_MEMORY.as_ptr(), NO_MEMORY.len()) };
    }

    place
}

// SAFETY: the allocator of the system does all of it.
unsafe impl GlobalAlloc for Memory {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        explained(System.alloc(layout))
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        explained(System.alloc_zeroed(layout))
    }

    unsafe fn realloc(&self, place: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        explained(System.realloc(place, layout, size))
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        System.dealloc(place, layout);
    }
}

fn page() -> Page {
    Page { write: send, clock: nanoseconds, unix_millis, max_depth: MAX_DEPTH.get() }
}

/// # Safety
/// `text` came from `alloc` with this length, and nothing else has taken it.
unsafe fn taken(text: *mut u8, len: usize) -> String {
    let bytes = Box::from_raw(std::ptr::slice_from_raw_parts_mut(text, len));
    String::from_utf8(bytes.into_vec()).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

fn kept(result: String) -> *const u8 {
    RESULT.with_borrow_mut(|kept| {
        *kept = result;
        kept.as_ptr()
    })
}

#[no_mangle]
extern "C" fn alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0_u8; len].into_boxed_slice()).cast()
}

#[no_mangle]
extern "C" fn result_len() -> usize {
    RESULT.with_borrow(String::len)
}

#[no_mangle]
extern "C" fn set_max_depth(calls: usize) {
    MAX_DEPTH.set(calls);
}

/// # Safety
/// These all take a text as `taken` does.
#[no_mangle]
unsafe extern "C" fn tokens(source: *mut u8, len: usize) -> *const u8 {
    kept(crate::tokens(&taken(source, len)))
}

#[no_mangle]
unsafe extern "C" fn check(source: *mut u8, len: usize) -> *const u8 {
    kept(crate::check(&taken(source, len)))
}

#[no_mangle]
unsafe extern "C" fn format(source: *mut u8, len: usize) -> *const u8 {
    kept(crate::format(&taken(source, len)))
}

#[no_mangle]
unsafe extern "C" fn test(source: *mut u8, len: usize) -> *const u8 {
    kept(crate::test(&taken(source, len), &page()))
}

#[no_mangle]
unsafe extern "C" fn run(request: *mut u8, len: usize) -> *const u8 {
    let result = crate::run(&taken(request, len), &page());
    WAITING.with_borrow_mut(Waiting::send);
    kept(result)
}
