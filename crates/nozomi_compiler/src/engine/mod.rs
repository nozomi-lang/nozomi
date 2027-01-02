//! Runs a program for `nozomi run`, from the lowered form that `nozomi build` prints as Rust.
//!
//! `make` turns the functions that `main` needs into steps, and refuses a program with something
//! that it doesn't know yet, which then runs in `eval` or is built. `run` goes through the steps.

mod chain;
mod compare;
mod ends;
mod entries;
mod functions;
mod lanes;
mod library;
mod make;
mod map;
mod numbers;
mod place;
mod room;
mod run;
mod show;
mod start;
mod steps;
mod times;
mod types;
mod value;
mod walk;
mod wide;

pub(crate) use library::sorted;
pub(crate) use show::duration;
pub use start::{chosen, Choice, Ready};
