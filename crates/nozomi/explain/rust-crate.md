`rustc` refused the way this program uses a Rust crate. The rest of the message
comes from Rust: Nozomi doesn't know every rule of a crate's functions.

If it says that Rust isn't installed or is too old, `nozomi toolchain install`
downloads one for Nozomi only.

As a warning it names a crate that `rustdoc` can't read. The program still works, but it
can't use what has a type of that crate in it.
