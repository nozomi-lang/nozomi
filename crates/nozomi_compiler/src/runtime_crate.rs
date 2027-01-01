//! A part of the runtime is the same code in all programs: what a program shows when it stops, its
//! small blocks of memory, its output, its arguments and its decimals. In a small program, `rustc`
//! would work longer on that than on all else. So it compiles it only once on this computer, as a
//! crate.

use crate::kept::copy_to;
use crate::last_build::LastBuild;
use crate::pieces::{environment, finish, named};
use crate::release::Options;
use crate::rust::runtime_crate;
use crate::steps::step;
use crate::toolchain::Rust;
use std::path::{Path, PathBuf};

pub const CRATE: &str = "nozomi_runtime";

/// The compiled crate for a program with these `options`. `None` if it can't be made: a program has
/// all of it as modules then.
pub fn compiled(toolchain: &Rust, options: &Options, work: &Path) -> Option<PathBuf> {
    // What `--learn` counts is about one program, and so is the code that `rustc` makes from that.
    if options.flags.iter().any(|flag| flag.starts_with("-Cprofile")) {
        return None;
    }

    let mut rustc = toolchain.rustc();
    rustc.args(["--edition=2024", "--crate-type=rlib", "--crate-name", CRATE]);
    // The calls of the program are found from inside of it.
    rustc.args(["-Copt-level=3", "-Cpanic=abort", "-Cforce-unwind-tables=yes"]);
    rustc.args(options.flags.iter().filter(|flag| flag.starts_with("-Ctarget-cpu=")));

    let text = runtime_crate();
    let made_from = (&toolchain.version, std::env::consts::ARCH, format!("{rustc:?}"), environment(), &text);
    let folder = LastBuild::runtimes().join(named("runtime", &made_from));
    let name = format!("lib{CRATE}.rlib");
    let file = folder.join(&name);

    if file.exists() {
        crate::disk::use_now(&folder);
        return Some(file);
    }

    let source = work.join(format!("{CRATE}.rs"));
    std::fs::write(&source, text).ok()?;
    // Other programs don't have to know where this one is.
    rustc.arg(format!("--remap-path-prefix={}=nozomi", work.display()));
    rustc.arg("--out-dir").arg(work).arg(source);
    step("runtime", || finish(&mut rustc)).ok()?;
    copy_to(&work.join(name), &file).ok()?;
    Some(file)
}
