Something that `nozomi build --crate` can't show to Rust.

What the `.nzi` lists is what Rust code can use. Each function there needs types
that Rust can have too, and can have one type parameter. The types are numbers, `bool`,
`char`, `String`, `Vector`, `Map`, `Set`, `Option`, `Result`, `Error`, tuples,
your own structs and enums from the same `.nzi`, and types from Rust crates.

Wrong:

    val pair<A, B> : A -> B -> (A, B)

Right:

    val pair<A> : A -> String -> (A, String)

A `struct Counter` without its fields has private fields in Rust, and can hold
anything. A constant is a `pub const`, or a function if Rust can't have it as one.
An `async` function can't have type parameters, and gets only what can go to another thread.
A method can be a function that takes the value: `val price : &Item -> u64`.
What isn't for Rust doesn't have to be in the `.nzi` at all.
