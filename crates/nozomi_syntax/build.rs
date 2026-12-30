//! This does nothing, but Cargo links it before it compiles anything else. So a computer without a
//! linker says so in the first second, and not after some minutes, at the very end.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
}
