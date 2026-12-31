//! `same_crates` once more, with the allocator of Nozomi's programs. It shows how much of a
//! difference comes from that alone. A program has one allocator, so this one is on its own.

mod same_crates;

pub type ArgRace = (&'static str, &'static str, fn(&[String]));

#[allow(dead_code)]
mod blocks {
    use std::sync::atomic::{AtomicBool, Ordering as Order};
    include!("../../../crates/nozomi_compiler/src/runtime/small_blocks.rs");
}

#[global_allocator]
static MEMORY: blocks::SmallBlocks = blocks::SmallBlocks;

fn main() {
    blocks::keep_blocks();
    let all = same_crates::races("our allocator");
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.as_slice() {
        [bench, _, rest @ ..] => all.iter().find(|race| race.0 == bench).expect("one of these").2(rest),
        _ => all.iter().for_each(|race| println!("{} {}", race.0, race.1)),
    }
}
