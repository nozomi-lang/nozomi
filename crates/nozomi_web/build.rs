fn main() {
    println!("cargo::rerun-if-changed=build.rs");

    if std::env::var("CARGO_CFG_TARGET_FAMILY").is_ok_and(|family| family.split(',').any(|f| f == "wasm")) {
        // The part of the stack that is in the memory of the module. The rest is
        // in the engine, which ends first.
        println!("cargo::rustc-link-arg-cdylib=-zstack-size={}", 64 << 20);
        // A program that grows without end stops here, and not when the page is out of memory.
        // `exports.rs` has the message, with this number.
        println!("cargo::rustc-link-arg-cdylib=--max-memory={}", 1 << 30);
    }
}
