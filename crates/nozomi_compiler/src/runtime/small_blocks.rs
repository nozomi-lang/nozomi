
// ---- small blocks of memory

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::ptr::null_mut;

/// Gives out blocks of up to `LARGEST` bytes, and leaves larger ones to the
/// system. A thread keeps the blocks it freed and uses them again, with a list
/// for every 16 bytes of size. That takes a few instructions, where the system
/// takes 10 to 20 ns.
///
/// Blocks of the same size are next to each other, as in the memory of most systems. A list or a
/// tree whose nodes were made one after the other is read much faster then: the processor loads the
/// next ones while it looks at the first.
///
/// Threads give full lists to `SHARED` and take them from there, so memory
/// that one thread asks for and another one frees goes round. It never goes
/// back to the system. A thread of a Rust crate has none of its own, and uses one of `SHELVES`.
pub struct SmallBlocks;

const LARGEST: usize = 256;
const SIZES: usize = LARGEST / 16 + 1;
/// How many blocks make a full list.
const FULL: u32 = 256;
/// How much to ask the system for at a time.
const CHUNK: usize = 1 << 18;
/// Each size gets a piece of a chunk for itself. The first one is `FIRST` bytes long, and each next
/// one twice as long as the last, up to `LONGEST`: that is a page of memory, or a few.
const FIRST: u32 = 1 << 10;
const LONGEST: u32 = 1 << 14;

/// Up to this size, a block that gets smaller moves.
const MOVES: usize = 1 << 12;

/// From this size on, `realloc` looks at what was freed before.
const HUGE: usize = 1 << 22;
/// The largest block of `HUGE` or more that was ever freed.
static LARGEST_FREED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// What a free block holds: the next one on its list and, in the first block
/// of a list in `SHARED`, the next list.
struct Free { next: *mut Free, next_list: *mut Free }

struct Blocks {
    sizes: [OfSize; SIZES],
    /// `FULL`, or 0 on threads that keep nothing.
    most: u32,
    /// Which one of `SHELVES` such a thread uses.
    shelf: usize,
    /// The rest of the chunk.
    rest: Unused,
}
/// It has 32 bytes, so its place takes one instruction to find.
#[derive(Clone, Copy)]
struct OfSize {
    list: *mut Free,
    unused: Unused,
    /// How many more blocks the list takes.
    room: u32,
    /// How long the last piece of a chunk was.
    piece: u32,
}
/// Memory that was never used.
#[derive(Clone, Copy)]
struct Unused { start: *mut u8, left: usize }
impl Unused {
    const NONE: Unused = Unused { start: null_mut(), left: 0 };
    /// The caller checks that there is enough.
    #[inline(always)]
    unsafe fn cut(&mut self, bytes: usize) -> *mut u8 {
        let start = self.start;
        self.start = unsafe { start.add(bytes) };
        self.left -= bytes;
        start
    }
}
// Every `alloc` and `dealloc` needs it, so they use `try_with`: `with` isn't `#[inline]`, and then
// `rustc` may leave a call in all of them. It never fails, because nothing here is dropped.
thread_local! {
    static MINE: UnsafeCell<Blocks> = const { UnsafeCell::new(Blocks::new()) };
}
/// Lets this thread keep blocks. Only for threads that run as long as the
/// program does: what they keep is lost when they end. The threads of Rust
/// crates may end, so theirs stay in `SHELVES`.
pub fn keep_blocks() {
    // SAFETY: nobody else has a borrow of it.
    MINE.with(|mine| unsafe { (*mine.get()).most = FULL })
}

/// In cache lines of its own, so that two threads with two of them don't slow each other down.
#[repr(align(128))]
struct Shared { is_taken: AtomicBool, blocks: UnsafeCell<Blocks> }
// SAFETY: only `with` and `on_shelf` use the blocks, for one thread at a time.
unsafe impl Sync for Shared {}
static SHARED: Shared = Shared::new();
/// The blocks for the threads of Rust crates. A thread that finds its shelf in use goes on to the
/// next one, so threads that are busy at the same time soon have one each, and none has to wait.
static SHELVES: [Shared; 64] = [const { Shared::new() }; 64];
/// Is there a list of this size in `SHARED`? A thread looks here before it uses new memory, or
/// one with a size that nobody else frees would never use what the others gave back. An old
/// answer does no harm.
static IS_SHARED: [AtomicBool; SIZES] = [const { AtomicBool::new(false) }; SIZES];
impl Shared {
    const fn new() -> Shared {
        Shared { is_taken: AtomicBool::new(false), blocks: UnsafeCell::new(Blocks::new()) }
    }
    /// For a few instructions only. A Mutex may ask for memory itself.
    fn with<T>(&self, f: impl FnOnce(&mut Blocks) -> T) -> T {
        let mut tries = 0;

        while self.is_taken.swap(true, Order::Acquire) {
            tries += 1;
            // On a busy computer, a thread that lets others go first gets its turn much later.
            if tries < 100 { std::hint::spin_loop() } else { std::thread::yield_now() }
        }

        // SAFETY: this thread has just taken them.
        unsafe { self.use_taken(f) }
    }
    /// SAFETY: this thread has them, by setting `is_taken`.
    unsafe fn use_taken<T>(&self, f: impl FnOnce(&mut Blocks) -> T) -> T {
        let result = f(unsafe { &mut *self.blocks.get() });
        self.is_taken.store(false, Order::Release);
        result
    }
}

/// A `size` counts in 16 bytes. All of these lists hold free blocks of the
/// size they are for.
impl Blocks {
    const fn new() -> Self {
        let empty = OfSize { list: null_mut(), unused: Unused::NONE, room: 0, piece: 0 };
        Blocks { sizes: [empty; SIZES], most: 0, shelf: 0, rest: Unused::NONE }
    }

    #[inline(always)]
    unsafe fn take(&mut self, size: usize) -> *mut u8 {
        let of_size = &mut self.sizes[size];
        let block = of_size.list;

        if block.is_null() {
            let is_shared = IS_SHARED[size].load(Order::Relaxed);
            if of_size.unused.left >= 16 * size && !is_shared { return unsafe { of_size.unused.cut(16 * size) } }
            return unsafe { self.take_more(size) };
        }

        of_size.list = unsafe { (*block).next };
        block.cast()
    }

    #[inline(always)]
    unsafe fn put(&mut self, block: *mut Free, size: usize) {
        let of_size = &mut self.sizes[size];
        unsafe { (*block).next = of_size.list }
        of_size.list = block;
        if of_size.room == 0 { return unsafe { self.give_list(size) } }
        of_size.room -= 1;
    }

    #[cold]
    #[inline(never)]
    unsafe fn give_list(&mut self, size: usize) {
        if self.most == 0 {
            // The list is only the block that was just freed.
            let block = std::mem::replace(&mut self.sizes[size].list, null_mut());
            return self.on_shelf(|shelf| unsafe { shelf.put(block, size) });
        }

        // `room` doesn't know what was taken again. A thread that frees each block before it asks
        // for the next one has a short list, and keeps it. A longer one goes to the others, but
        // for the newest blocks: with none left, this thread would soon take a list back.
        let few = self.most / 8;
        let (last, length) = unsafe { self.last_of(size, few) };
        let others = unsafe { std::mem::replace(&mut (*last).next, null_mut()) };
        self.sizes[size].room = self.most;
        if others.is_null() { return self.sizes[size].room -= length }
        SHARED.with(|shared| unsafe { shared.add_list(size, others) });
    }

    /// The last one of the first `most` blocks of a list, and how many it has until there.
    /// SAFETY: the list has a block.
    unsafe fn last_of(&self, size: usize, most: u32) -> (*mut Free, u32) {
        let (mut last, mut length) = (self.sizes[size].list, 1);

        while length < most {
            let next = unsafe { (*last).next };
            if next.is_null() { break }
            (last, length) = (next, length + 1);
        }

        (last, length)
    }

    fn on_shelf<T>(&mut self, f: impl FnOnce(&mut Blocks) -> T) -> T {
        let mut tries = 0;

        while SHELVES[self.shelf].is_taken.swap(true, Order::Acquire) {
            self.shelf = (self.shelf + 1) % SHELVES.len();
            tries += 1;
            if tries % SHELVES.len() == 0 { std::thread::yield_now() }
        }

        // SAFETY: this thread has just taken them.
        unsafe {
            SHELVES[self.shelf].use_taken(|shelf| {
                shelf.most = FULL;
                f(shelf)
            })
        }
    }

    #[cold]
    #[inline(never)]
    unsafe fn take_more(&mut self, size: usize) -> *mut u8 {
        unsafe {
            if self.most == 0 { return self.on_shelf(|shelf| shelf.take(size)) }
            let list = SHARED.with(|shared| shared.take_list(size));
            if list.is_null() { return self.cut_or_ask(size) }
            self.sizes[size].list = (*list).next;
            self.sizes[size].room = self.most;
            list.cast()
        }
    }

    /// This gives null when the system has no more.
    unsafe fn cut_or_ask(&mut self, size: usize) -> *mut u8 {
        unsafe {
            if self.sizes[size].unused.left < 16 * size && !self.next_piece(size) { return null_mut() }
            self.sizes[size].unused.cut(16 * size)
        }
    }

    unsafe fn next_piece(&mut self, size: usize) -> bool {
        let of_size = &mut self.sizes[size];
        of_size.piece = (of_size.piece * 2).clamp(FIRST, LONGEST);
        let length = of_size.piece as usize;

        if self.rest.left < length {
            let chunk = unsafe { System.alloc(Layout::from_size_align_unchecked(CHUNK, 16)) };
            if chunk.is_null() { return false }
            self.rest = Unused { start: chunk, left: CHUNK };
        }

        of_size.unused = Unused { start: unsafe { self.rest.cut(length) }, left: length };
        true
    }

    // For the ones in `SHARED`, whose lists are lists of lists.
    unsafe fn add_list(&mut self, size: usize, list: *mut Free) {
        unsafe { (*list).next_list = self.sizes[size].list }
        if self.sizes[size].list.is_null() { IS_SHARED[size].store(true, Order::Relaxed) }
        self.sizes[size].list = list;
    }

    unsafe fn take_list(&mut self, size: usize) -> *mut Free {
        let list = self.sizes[size].list;
        if list.is_null() { return list }
        self.sizes[size].list = unsafe { (*list).next_list };
        if self.sizes[size].list.is_null() { IS_SHARED[size].store(false, Order::Relaxed) }
        list
    }
}

fn is_small(layout: Layout) -> bool { layout.size() <= LARGEST && layout.align() <= 16 }
fn size_of_block(layout: Layout) -> usize { layout.size().div_ceil(16) }

/// Gives a large block back to the system. `dealloc` is in every place that drops something, and
/// a call is shorter there, which `rustc` is done with sooner.
#[inline(never)]
unsafe fn give_back(block: *mut u8, layout: Layout) {
    if layout.size() >= HUGE { LARGEST_FREED.fetch_max(layout.size(), Order::Relaxed); }
    unsafe { System.dealloc(block, layout) }
}

// SAFETY: a block is at least as large as asked, starts at a multiple of 16,
// and is on a list only while nobody uses it.
unsafe impl GlobalAlloc for SmallBlocks {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !is_small(layout) { return unsafe { System.alloc(layout) } }
        MINE.try_with(|mine| unsafe { (*mine.get()).take(size_of_block(layout)) }).unwrap_or(null_mut())
    }

    #[inline]
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if !is_small(layout) { return unsafe { give_back(block, layout) } }
        let _ = MINE.try_with(|mine| unsafe { (*mine.get()).put(block.cast(), size_of_block(layout)) });
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !is_small(layout) { return unsafe { System.alloc_zeroed(layout) } }
        let block = unsafe { self.alloc(layout) };
        if !block.is_null() { unsafe { block.write_bytes(0, layout.size()) } }
        block
    }

    /// The system can make a block larger without a second one next to it, so a
    /// growing Vector takes no more memory than it has room for. But macOS
    /// never uses such a block again for one that starts small and grows. A
    /// program that grows a large Vector many times would get new memory each
    /// time, which is slow and adds up. So when it has freed a block this large
    /// before, it asks for one like that, and copies.
    ///
    /// The system also makes a block smaller where it is. The end that this leaves is
    /// often too small for anything else, so a smaller block moves, and the whole old
    /// one is free again.
    unsafe fn realloc(&self, block: *mut u8, old: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller vouches for the size.
        let new = unsafe { Layout::from_size_align_unchecked(size, old.align()) };
        let is_ready = size >= HUGE && size <= LARGEST_FREED.load(Order::Relaxed);
        let gets_smaller = size < old.size() && old.size() <= MOVES;
        let moves = is_small(old) || is_small(new) || is_ready || gets_smaller;
        if !moves { return unsafe { System.realloc(block, old, size) } }
        if is_small(old) && is_small(new) && size_of_block(old) == size_of_block(new) { return block }

        unsafe {
            let moved = self.alloc(new);

            if !moved.is_null() {
                moved.copy_from_nonoverlapping(block, old.size().min(size));
                self.dealloc(block, old);
            }

            moved
        }
    }
}
