Something that `nozomi build --crate` can't show to Rust.

What the `.nzi` lists is what Rust code can use. Each function there needs one
type for each argument, and a type that Rust can have too: numbers, `bool`,
`char`, `String`, `Vector`, `Map`, `Set`, `Option`, `Result`, `Error`, tuples,
your own structs and enums from the same `.nzi`, and types from Rust crates.

Wrong:

    val largest<T: Ord> : &Vector<T> -> Option<T>

Right:

    val largest : &Vector<u64> -> Option<u64>

A `struct Counter` without its fields has private fields in Rust, and can hold
anything. A constant is a `pub const`, or a function if Rust can't have it as one.
A method can be a function that takes the value: `val price : &Item -> u64`.
What isn't for Rust doesn't have to be in the `.nzi` at all.
