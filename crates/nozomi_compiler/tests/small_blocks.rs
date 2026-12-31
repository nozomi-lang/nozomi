//! The allocator of built programs, `runtime/small_blocks.rs`.

use nozomi_compiler::small_blocks::{keep_blocks, SmallBlocks};
use std::alloc::{GlobalAlloc, Layout};
use std::sync::mpsc::sync_channel;

/// A block with a mark at both ends, which shows when someone else writes to
/// it.
struct Marked {
    start: *mut u8,
    layout: Layout,
    mark: u8,
}
unsafe impl Send for Marked {}
impl Marked {
    fn new(size: usize, mark: u8) -> Self {
        let layout = Layout::from_size_align(size, 8).unwrap();
        let start = unsafe { SmallBlocks.alloc(layout) };
        assert!(!start.is_null() && start.addr() % 16 == 0);
        unsafe { start.write_bytes(mark, size) }
        Marked { start, layout, mark }
    }
    fn check(&self) {
        let bytes = unsafe { std::slice::from_raw_parts(self.start, self.layout.size()) };
        assert!(bytes.iter().all(|&b| b == self.mark), "somebody else wrote to this block");
    }
    fn resize(&mut self, size: usize) {
        let kept = size.min(self.layout.size());
        self.start = unsafe { SmallBlocks.realloc(self.start, self.layout, size) };
        self.layout = Layout::from_size_align(size, 8).unwrap();
        let bytes = unsafe { std::slice::from_raw_parts(self.start, kept) };
        assert!(bytes.iter().all(|&b| b == self.mark), "a new size lost what was there");
        unsafe { self.start.write_bytes(self.mark, size) }
    }
}
impl Drop for Marked {
    fn drop(&mut self) {
        self.check();
        unsafe { SmallBlocks.dealloc(self.start, self.layout) }
    }
}

// Miri needs thousands of times as long for each. Enough to fill a list, which has 256 blocks.
const STEPS: usize = if cfg!(miri) { 100 } else { 50_000 };

/// Asks for blocks of every size, resizes them, and frees some here and the
/// rest on the next thread.
#[test]
fn threads_trade_blocks() {
    // Half of them are like the threads of a Rust crate.
    trade_blocks(4, |i| i % 2 == 0);
}

#[test]
fn many_threads_of_crates_trade_blocks() {
    trade_blocks(16, |_| false);
}

fn trade_blocks(threads: usize, keeps: fn(usize) -> bool) {
    let (send, mut receive): (Vec<_>, Vec<_>) = (0..threads).map(|_| sync_channel::<Marked>(500)).unzip();
    receive.rotate_right(1);
    std::thread::scope(|scope| {
        for (i, (send, receive)) in send.into_iter().zip(receive).enumerate() {
            scope.spawn(move || {
                if keeps(i) {
                    keep_blocks()
                }

                let mut held = Vec::new();
                let mut state = i as u32 + 1;

                for step in 0..STEPS * 4 / threads {
                    state = state.wrapping_mul(1103515245).wrapping_add(12345);
                    let random = (state >> 16) as usize;
                    held.push(Marked::new(random % 300 + 1, step as u8));

                    if random % 3 == 0 {
                        held[0].resize(random % 290 + 1)
                    }

                    if held.len() > 400 {
                        held.swap_remove(random % 400);
                    }

                    if random % 2 == 0 {
                        let one = held.swap_remove(random % held.len());
                        let _ = send.try_send(one);
                    }

                    if let Ok(one) = receive.try_recv() {
                        one.check()
                    }
                }
            });
        }
    });
}

/// One thread only asks and another only frees. How many different blocks does it get?
fn blocks_that_go_round(keep: fn(), mut also: impl FnMut(usize) + Send) -> usize {
    let (send, receive) = sync_channel::<Marked>(100);
    std::thread::scope(|scope| {
        scope.spawn(move || {
            keep();
            receive.iter().for_each(drop);
        });
        let asks = scope.spawn(move || {
            keep();
            let mut seen = std::collections::HashSet::new();

            for i in 0..STEPS * 5 {
                let block = Marked::new(248, i as u8);
                seen.insert(block.start.addr());
                send.send(block).unwrap();
                also(i);
            }

            seen.len()
        });
        asks.join().unwrap()
    })
}

#[test]
fn blocks_go_round() {
    let seen = blocks_that_go_round(keep_blocks, |_| ());
    assert!(seen < 6000, "{seen} blocks, where 100 were in use at a time");
}

/// A thread that frees each block before it asks for the next one needs nobody else, so it
/// never waits for the lock of what all threads share. That is also so if it took a full list
/// from there for its first block.
#[test]
fn a_thread_keeps_a_short_list() {
    // A list is full after 256.
    const ROUNDS: usize = if cfg!(miri) { 600 } else { 2000 };
    // The other tests may share some of this size at any time. Here there always are some.
    let shares = || {
        keep_blocks();
        drop((0..600).map(|_| Marked::new(216, 1)).collect::<Vec<_>>())
    };
    std::thread::spawn(shares).join().unwrap();

    let (ask, asked) = sync_channel::<()>(0);
    let (give, given) = sync_channel::<Marked>(0);
    let seen = std::thread::scope(|scope| {
        // Takes what is shared.
        scope.spawn(move || asked.iter().for_each(|()| give.send(Marked::new(216, 1)).unwrap()));
        let keeps = scope.spawn(move || {
            keep_blocks();
            let mut taken = Vec::new();
            let mut seen = std::collections::HashSet::new();

            for i in 0..ROUNDS {
                let block = Marked::new(216, i as u8);
                seen.insert(block.start.addr());
                drop(block);
                ask.send(()).unwrap();
                taken.push(given.recv().unwrap());
            }

            seen.len()
        });
        keeps.join().unwrap()
    });
    assert_eq!(seen, 1);
}

#[test]
fn blocks_go_round_between_threads_of_crates() {
    let seen = blocks_that_go_round(|| (), |_| ());
    assert!(seen < 6000, "{seen} blocks, where 100 were in use at a time");
}

/// A crate can start a thread for each thing it does. What one of them freed is for the next.
#[test]
fn threads_that_end_leave_their_blocks() {
    let mut seen = std::collections::HashSet::new();

    for i in 0..STEPS / 100 {
        let work = std::thread::spawn(move || {
            let blocks: Vec<Marked> = (0..100).map(|_| Marked::new(232, i as u8)).collect();
            blocks.iter().map(|b| b.start.addr()).collect::<Vec<_>>()
        });
        seen.extend(work.join().unwrap());
    }

    assert!(seen.len() < 6000, "{} blocks, where 100 were in use at a time", seen.len());
}

/// Now and then it needs a block of a size that nobody freed. That takes new memory, but the
/// others still have to come from what was freed.
#[test]
fn blocks_go_round_beside_a_rare_size() {
    let mut rare = Vec::new();
    let seen = blocks_that_go_round(keep_blocks, move |i| {
        if i % 1000 == 0 {
            // At first many, because other tests freed some.
            let count = if i == 0 { STEPS } else { 1 };
            rare.extend((0..count).map(|_| Marked::new(200, i as u8)));
        }
    });
    assert!(seen < 6000, "{seen} blocks, where 100 were in use at a time");
}

#[test]
fn zeroed_blocks_are_zero() {
    for size in [1, 16, 100, 256, 257, 5000] {
        drop(Marked::new(size, 7));
        let layout = Layout::from_size_align(size, 16).unwrap();
        let block = unsafe { SmallBlocks.alloc_zeroed(layout) };
        assert!(unsafe { std::slice::from_raw_parts(block, size) }.iter().all(|&b| b == 0));
        unsafe { SmallBlocks.dealloc(block, layout) }
    }
}

/// Grows and shrinks across the sizes where another way is used, with nothing
/// freed before and then with a block that is as large. A `realloc` of the
/// system knows no large alignment, so those take their own way.
#[test]
fn large_blocks_keep_what_is_in_them() {
    let sizes = [200, 256, 257, 5000, (1 << 22) - 1, 1 << 22, 9 << 20, 20 << 20, 5 << 20, 1 << 22, 300, 256, 10];

    for round in 0..3 {
        for align in [1, 16, 64, 1 << 15] {
            let mut layout = Layout::from_size_align(100, align).unwrap();
            let mut block = unsafe { SmallBlocks.alloc(layout) };
            unsafe { block.write_bytes(9, 100) }

            for (i, size) in sizes.into_iter().enumerate() {
                let kept = size.min(layout.size());
                block = unsafe { SmallBlocks.realloc(block, layout, size) };
                assert!(!block.is_null() && block.addr() % align == 0);
                layout = Layout::from_size_align(size, align).unwrap();

                let all = unsafe {
                    block.add(kept).write_bytes(9, size - kept);
                    std::slice::from_raw_parts(block, size)
                };

                // Miri would need hours for all of it.
                let ends = if cfg!(miri) { 100.min(size) } else { size };
                let is_kept = all[..ends].iter().chain(&all[size - ends..]).all(|&b| b == 9);
                assert!(is_kept, "round {round}, align {align}, size {i}: {size}");
            }

            unsafe { SmallBlocks.dealloc(block, layout) }
        }
    }
}
