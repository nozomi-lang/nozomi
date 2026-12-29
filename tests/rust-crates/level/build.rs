//! Compiles `level.c`, which knows how much it was optimized.

use std::{env, process::Command};

fn main() {
    let out = env::var("OUT_DIR").unwrap();
    let level = env::var("OPT_LEVEL").unwrap();
    let run = |program: &str, args: &[&str]| assert!(Command::new(program).args(args).status().unwrap().success());
    let (object, library) = (format!("{out}/level.o"), format!("{out}/liblevel.a"));

    // Optimizing real C code takes longer, so the one for the macros is there first.
    if level != "0" {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }

    run("cc", &["-c", "level.c", &format!("-DLEVEL={level}"), "-o", &object]);
    run("ar", &["crs", &library, &object]);
    println!("cargo::rustc-link-search=native={out}");
    println!("cargo::rustc-link-lib=static=level");
    println!("cargo::rerun-if-changed=level.c");
}
