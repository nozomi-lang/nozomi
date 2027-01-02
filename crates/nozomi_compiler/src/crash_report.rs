//! What a program shows when it stops with an error is the same code in all programs. In a small
//! one, it would be a quarter of the work of `rustc`. So that compiles it only once on this
//! computer, as a crate.

use crate::kept::copy_to;
use crate::last_build::LastBuild;
use crate::pieces::{environment, finish, named};
use crate::rust::CRASH;
use crate::steps::step;
use crate::toolchain::Rust;
use std::path::{Path, PathBuf};

pub const CRATE: &str = "nozomi_crash";

/// The compiled crate. `None` if it can't be made: a program has it as a module then.
pub fn compiled(toolchain: &Rust, work: &Path, target: Option<&str>) -> Option<PathBuf> {
    let mut rustc = toolchain.rustc();
    rustc.args(["--edition=2024", "--crate-type=rlib", "--crate-name", CRATE]);
    // It is for every processor. The calls of the program are found from inside of it.
    rustc.args(["-Copt-level=3", "-Cpanic=abort", "-Cforce-unwind-tables=yes"]);

    if let Some(target) = target {
        rustc.args(["--target", target]);
    }

    let arch = target.map_or(std::env::consts::ARCH, crate::release::arch_of);
    let made_from = (&toolchain.version, arch, format!("{rustc:?}"), environment(), CRASH);
    let folder = LastBuild::runtimes().join(named("crash", &made_from));
    let name = format!("lib{CRATE}.rlib");
    let file = folder.join(&name);

    if file.exists() {
        crate::disk::use_now(&folder);
        return Some(file);
    }

    let source = work.join(format!("{CRATE}.rs"));
    std::fs::write(&source, CRASH).ok()?;
    // Other programs don't have to know where this one is.
    rustc.arg(format!("--remap-path-prefix={}=nozomi", work.display()));
    rustc.arg("--out-dir").arg(work).arg(source);
    step("crash report", || finish(&mut rustc)).ok()?;
    copy_to(&work.join(name), &file).ok()?;
    Some(file)
}
