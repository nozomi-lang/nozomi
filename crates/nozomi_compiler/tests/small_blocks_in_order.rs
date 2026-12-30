//! Where new blocks of `runtime/small_blocks.rs` are. This is a program of its own, because other
//! tests free blocks that a new one could get.

use nozomi_compiler::small_blocks::{keep_blocks, SmallBlocks};
use std::alloc::{GlobalAlloc, Layout};

/// A program makes the nodes of a list in turns with other things. Whoever reads the list later
/// is much faster when the nodes are next to each other.
#[test]
fn blocks_of_a_size_are_next_to_each_other() {
    const BLOCKS: usize = if cfg!(miri) { 1000 } else { 10_000 };
    keep_blocks();

    let new = |size: usize| unsafe {
        let block = SmallBlocks.alloc(Layout::from_size_align(size, 8).unwrap());
        assert!(!block.is_null());
        block.addr()
    };

    let mut nodes = Vec::new();

    for i in 0..BLOCKS {
        nodes.push(new(48));
        new(i * 32 % 200 + 56);
    }

    let neighbours = nodes.windows(2).filter(|pair| pair[1] == pair[0] + 48).count();
    assert!(neighbours > BLOCKS * 9 / 10, "only {neighbours} of {BLOCKS}");
}
