#!/bin/sh
# Tries the programs that use Rust crates with another Rust, such as the next beta:
#
#     tests/with_rust.sh beta
#     tests/with_rust.sh beta rust_derive_attributes    # only these tests
#
# `rustup` installs it, and your usual Rust stays as it is. That one still builds the compiler.
set -eu
cd "$(dirname "$0")/.."
rust=${1:?which Rust? Write a name that rustup knows, such as beta or 1.101.0}
shift
[ $# -gt 0 ] || set -- rust_crates rust_derive_attributes first_examples_of_crates

rustup toolchain install "$rust" --profile minimal --component rust-src --no-self-update
rustup run "$rust" rustc --version

# The number that `rustdoc` writes for the format of its JSON.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
echo 'pub fn empty() {}' > "$work/empty.rs"
RUSTC_BOOTSTRAP=1 rustup run "$rust" rustdoc "$work/empty.rs" -Zunstable-options --output-format json -o "$work"
format=$(sed 's/.*"format_version":\([0-9]*\).*/\1/' "$work/empty.json")
newest=$(sed -n 's/^const NEWEST_FORMAT: f64 = \([0-9]*\).*/\1/p' crates/nozomi_compiler/src/rust_crates/docs.rs)
echo "The format of rustdoc's JSON is $format, and the newest one that we know is $newest."

# Cargo starts the tests with this, so the programs get the other Rust.
host=$(rustc -vV | sed -n 's/^host: //p' | tr 'a-z-' 'A-Z_')
env "CARGO_TARGET_${host}_RUNNER=env RUSTUP_TOOLCHAIN=$rust" cargo test -p nozomi_compiler --test native -- "$@"
