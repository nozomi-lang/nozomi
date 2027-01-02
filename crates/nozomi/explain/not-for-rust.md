Something that `nozomi build --crate` can't show to Rust.

What the `.nzi` next to the main file lists is what Rust code can use. Each
function there needs types that Rust can have too. They are numbers, `bool`,
`char`, `String`, `Vector`, `Map`, `Set`, `Option`, `Result`, `Error`, tuples,
your own structs and enums from the same `.nzi`, and types from Rust crates.

Wrong:

    struct Grid<T>

Right:

    struct Grid<T>
      cells: Vector<T>

A `struct Counter` without its fields has private fields in Rust, and can hold
anything, but it can't have type parameters. A constant is a `pub const`, or a function if
Rust can't have it as one.
An `async` function can't have type parameters, and gets only what can go to another thread.
A method can be a function that takes the value: `val price : &Item -> u64`.
A type of another module has to move to this `.nzi`, and the module takes it with
`use Crate.Config`.
What isn't for Rust doesn't have to be in the `.nzi` at all. An `impl Default` that
Rust calls does, as with `#[serde(default)]`.
