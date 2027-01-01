//! The tuned programs that ask for many small pieces of memory, with `mimalloc` in place of the
//! allocator of the system. A program has one allocator, so this one is on its own.

mod common;
#[allow(dead_code)]
mod maps;
#[allow(dead_code)]
mod texts;

use common::{Race, Random};

#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The plain program, and only its allocator is another.
mod trees {
    include!("../../trees.rs");
    pub fn run() {
        main()
    }
}

fn races() -> Vec<Race> {
    let own: Vec<Race> = vec![
        ("sort", "sort_unstable, mimalloc", sort),
        ("sort_texts", "sort_unstable, mimalloc", || texts::sort_texts(|names| names.sort_unstable())),
        ("trees", "mimalloc", trees::run),
        ("vectors", "with_capacity, mimalloc", vectors),
    ];
    [own, maps::with_memory()].concat()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.as_slice() {
        [bench, name, ..] => races().iter().find(|race| race.0 == bench && race.1 == name).expect("one of these").2(),
        _ => races().iter().for_each(|race| println!("{} {}", race.0, race.1)),
    }
}

fn sort() {
    let mut random = Random(42);
    let mut numbers: Vec<u64> = (0..1_000_000).map(|_| random.next() >> 20).collect();
    let mut names: Vec<String> = numbers[..200_000].iter().map(|n| format!("name {}", n % 1_000_000)).collect();
    numbers.sort_unstable();
    names.sort_unstable();
    println!("{} {} {} {}", numbers[0], numbers[500_000], names[0], names[100_000]);
}

fn vectors() {
    let (small, large) = (1_500_000usize, 20_000_000usize);
    let mut sum = 0;
    for i in 0..small {
        let items: Vec<usize> = (0..i % 16).map(|j| i + j).collect();
        sum += items.iter().map(|item| item % 7).sum::<usize>();
    }
    let items: Vec<usize> = (0..large).collect();
    sum += items.iter().map(|item| item % 3).sum::<usize>();
    println!("{sum} {}", items.len());
}
