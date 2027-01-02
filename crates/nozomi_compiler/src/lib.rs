//! Nozomi's compiler.
//!
//! `link` joins a program's files, `check` gives everything a type, and then
//! `eval` runs the program or `lower`, `rust` and `build` compile it.

pub mod annotate;
pub mod asm;
pub mod build;
pub mod builtins;
mod c_libraries;
pub mod check;
mod constants;
pub mod core;
pub mod disk;
mod dyn_traits;
pub mod engine;
pub mod eval;
pub mod export;
pub mod fix;
pub mod git;
mod in_place;
mod interface;
pub mod json;
mod kept;
pub mod lanes;
mod last_build;
mod lengths;
pub mod link;
pub mod lint;
pub mod lower;
mod math;
pub mod miri;
pub mod must_build;
mod names;
pub mod ownership;
pub mod packages;
mod parallel;
mod pieces;
pub mod prelude;
pub mod print;
pub mod program;
pub mod ranges;
pub mod release;
pub mod report;
mod runtime_crate;
pub mod rust;
pub mod rust_crates;
pub mod steps;
pub mod toolchain;
mod unread;
mod usage;
pub mod value;
pub mod why;
pub mod world;

pub use nozomi_syntax::{ast, whole::Whole};

/// 1-based line and column of byte `offset` in `source`.
pub fn line_col(source: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(source.len());
    let before = &source[..offset];
    let line = before.matches('\n').count() + 1;
    let col = before.rfind('\n').map(|p| offset - p).unwrap_or(offset + 1);
    (line, col)
}

/// How the interpreter and built programs read their arguments.
#[path = "runtime/arguments.rs"]
pub mod arguments;

/// What the interpreter and built programs ask of the system.
#[cfg(unix)]
#[path = "runtime/system.rs"]
pub mod system;

#[cfg(test)]
mod decimals;

include!("runtime/utf8.rs");
include!("runtime/sides.rs");
include!("runtime/unfit.rs");

/// The allocator of built programs, for the compiler and the interpreter too.
pub mod small_blocks {
    use std::sync::atomic::{AtomicBool, Ordering as Order};
    include!("runtime/small_blocks.rs");
}

/// How built programs sort many items.
pub mod sort_groups {
    use std::cmp::Ordering;
    include!("runtime/sort_groups.rs");
}
