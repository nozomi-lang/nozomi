//! The names that every program knows, and the steps of a chain.

use crate::lanes::lanes;
use nozomi_syntax::parser::SELECT;

/// The functions that need no module, and what they take.
pub const PRELUDE: &[(&str, &str)] = &[
    ("print", "T -> ()"),
    ("eprint", "T -> ()"),
    ("drop", "T -> ()"),
    ("replace", "T -> T -> T"),
    ("assert", "bool -> ()"),
    ("within", "Time.Duration -> async T -> async T"),
    ("join", "async A -> async B -> async (A, B)"),
    ("join_all", "Vector<async T> -> async Vector<T>"),
    ("try_join", "async Result<A, E> -> async Result<B, E> -> async Result<(A, B), E>"),
    ("race", "async T -> async T -> async T"),
];

pub fn is_prelude_fn(n: &str) -> bool {
    PRELUDE.iter().any(|p| p.0 == n)
}

/// Those that a program can name, without the lanes.
#[rustfmt::skip]
pub const BUILT_IN_TYPES: [&str; 24] = [
    "Vector", "Map", "String", "Atomic", "Ptr", "Task", "Option", "Result", "bool", "char", "f32", "f64",
    "i8", "i16", "i32", "i64", "i128", "u8", "u16", "u32", "u64", "u128", "usize", "isize",
];

pub fn is_builtin_type(n: &str) -> bool {
    lanes(n).is_some() || BUILT_IN_TYPES.contains(&n) || matches!(n, "Io" | "Intrinsics" | SELECT)
}

/// Does the method `name` ask a Vector for its items one by one? If so, it can
/// follow a step.
pub fn takes_steps(name: &str) -> bool {
    matches!(
        name,
        "map"
            | "filter"
            | "filter_map"
            | "flat_map"
            | "enumerate"
            | "reversed"
            | "take"
            | "skip"
            | "step_by"
            | "take_while"
            | "skip_while"
            | "chunks"
            | "windows"
            | "chunk_by"
            | "inspect"
            | "scan"
            | "flatten"
            | "chain"
            | "zip"
            | "reduce"
            | "unzip"
            | "iter"
            | "lazy"
            | "collect"
            | "all_ok"
            | "all_some"
            | "len"
            | "count"
            | "is_empty"
            | "contains"
            | "position"
            | "partition"
            | "sum"
            | "product"
            | "max"
            | "min"
            | "max_by"
            | "min_by"
            | "top_by"
            | "max_with"
            | "min_with"
            | "first"
            | "last"
            | "get"
            | "join"
            | "find"
            | "any"
            | "all"
            | "fold"
    )
}

/// Does a lazy chain have the built-in method `name` of a Vector?
pub fn is_of_chain(name: &str) -> bool {
    takes_steps(name) && !matches!(name, "len" | "get" | "iter")
}

/// Does it give more steps, and no answer yet?
pub fn gives_steps(name: &str) -> bool {
    matches!(
        name,
        "map"
            | "filter"
            | "filter_map"
            | "flat_map"
            | "enumerate"
            | "reversed"
            | "take"
            | "skip"
            | "step_by"
            | "take_while"
            | "skip_while"
            | "chunks"
            | "windows"
            | "chunk_by"
            | "inspect"
            | "scan"
            | "flatten"
            | "chain"
            | "zip"
    )
}
