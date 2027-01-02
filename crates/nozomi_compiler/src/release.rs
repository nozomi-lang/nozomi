//! What makes the programs of `nozomi build` fast: how `rustc` compiles them, for
//! which processor, and what one run of a program teaches the next build.

use crate::packages::ForBuild;
use crate::rust_crates::CratesFor;
use crate::toolchain::{Needs, Rust, find};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What x86-64 programs are for, unless someone says otherwise: processors with
/// AVX2, which most have since 2013.
const NEWER_X86: &str = "x86-64-v3";
/// Rust code that stops a program for those on another one.
const CHECK: &str = include_str!("runtime/newer_cpu.rs");

/// `--lto`: `rustc` optimizes a program together with its Rust crates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Lto {
    Thin,
    /// Everything as one, also Rust's library.
    Fat,
}

/// Asks a release build for so many instructions that do nothing, before all of the program. They
/// only move it. `nozomi bench` uses this, because the place of a loop can change its speed.
pub const PLACE: &str = "NOZOMI_PLACE";
/// The function with these instructions. The linker of a Mac is told to put it first.
pub const SPACE: &str = "_nozomi_space";

/// The systems that `nozomi build --target` makes programs for.
pub const CROSS_TARGETS: [&str; 2] = ["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl"];

/// Is this a system that `--target` knows?
pub fn is_cross_target(target: &str) -> bool {
    CROSS_TARGETS.contains(&target)
}

/// What was asked of a release build.
#[derive(Debug, Clone, Default)]
pub struct Release {
    /// `--target-cpu`
    pub cpu: Option<String>,
    pub lto: Option<Lto>,
    /// `--pgo`, and the arguments of the run that it learns from.
    pub pgo: Option<Vec<String>>,
    /// `--target`: the system that the program is for, when it isn't this one.
    pub target: Option<String>,
}

impl Release {
    /// With what the `package.toml` of the program says, where the command says nothing.
    pub fn for_program(&self, program: &Path) -> Result<Release, String> {
        let mut all = self.clone();

        if let Some(target) = &all.target {
            if !is_cross_target(target) {
                let known = CROSS_TARGETS.join("` and `");
                return Err(format!(
                    "`{target}` isn't a target that `nozomi build` makes programs for: it makes them for `{known}`"
                ));
            }
        }

        if self.cpu.is_none() {
            all.cpu = ForBuild::of(program)?.cpu;
        }

        if let Some(cpu) = &all.cpu {
            find(Needs::Rustc)?.check_cpu(cpu, all.target.as_deref())?;
        }

        Ok(all)
    }

    /// How Cargo compiles its crates.
    pub fn crates(&self) -> CratesFor {
        CratesFor::Release { cpu: self.cpu.clone(), joined: self.lto.is_some(), target: self.target.clone() }
    }

    /// How `rustc` compiles the program.
    pub fn options(&self, rust: &Rust) -> Result<Options, String> {
        let arch = match &self.target {
            Some(target) => arch_of(target).to_string(),
            None => arch(rust)?,
        };
        let cpu = cpu(&arch, self.cpu.as_deref());
        let is_mac = match &self.target {
            Some(target) => target.ends_with("apple-darwin"),
            None => cfg!(target_os = "macos"),
        };
        let mut all = flags(cpu, self.lto, is_mac);

        if let Some(target) = &self.target {
            all.push("--target".into());
            all.push(target.clone());

            if target.ends_with("-musl") {
                all.push("-Clinker=rust-lld".into());
            }
        }

        Ok(Options { flags: all, extra: check(&arch, cpu), place: place(is_mac), target: self.target.clone() })
    }
}

/// `x86_64` of `x86_64-unknown-linux-musl`.
pub fn arch_of(target: &str) -> &str {
    target.split('-').next().unwrap_or_default()
}

/// How `rustc` compiles a program.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub flags: Vec<String>,
    /// Rust code that comes after the program.
    pub extra: &'static str,
    /// See `PLACE`.
    pub place: usize,
    /// The system that the program is for, when it isn't this one.
    pub target: Option<String>,
}

impl Options {
    /// Fast to build, and slow to run.
    pub fn debug() -> Options {
        Options { flags: vec!["-Copt-level=0".into()], extra: "", place: 0, target: None }
    }

    /// The same, for another system.
    #[cfg(test)]
    pub fn debug_for(target: Option<&str>) -> Options {
        let mut flags = vec!["-Copt-level=0".into()];

        if let Some(target) = target {
            flags.extend(["--target".into(), target.into()]);

            if target.ends_with("-musl") {
                flags.push("-Clinker=rust-lld".into());
            }
        }

        Options { flags, extra: "", place: 0, target: target.map(String::from) }
    }

    /// Was the program made for a Mac, whose line numbers sit in files beside it?
    pub fn mac_target(&self) -> bool {
        match &self.target {
            Some(target) => target.ends_with("apple-darwin"),
            None => cfg!(target_os = "macos"),
        }
    }

    /// What `rustc` needs to build for another system.
    pub fn target_args(&self) -> Vec<String> {
        match &self.target {
            Some(target) => vec!["--target".into(), target.clone()],
            None => Vec::new(),
        }
    }

    /// All the Rust code that comes after the program.
    pub fn after(&self) -> String {
        let mut all = self.extra.to_string();

        if self.place > 0 {
            all.push_str(&format!(
                "\ncore::arch::global_asm!(\".globl {SPACE}\", \".no_dead_strip {SPACE}\", \".p2align 2\", \
                 \"{SPACE}:\", \".rept {}\", \"nop\", \".endr\");\n",
                self.place
            ));
        }

        all
    }

    fn with(&self, flag: &str, file: &Path) -> Options {
        let mut all = self.clone();
        all.flags.push(format!("{flag}={}", file.display()));
        all
    }
}

/// Only a Mac can move a program so far.
fn place(is_mac: bool) -> usize {
    let asked = std::env::var(PLACE).ok().filter(|_| is_mac);
    asked.and_then(|place| place.parse().ok()).unwrap_or(0)
}

/// `x86_64` or `aarch64`. A Mac can have a `rustc` for the other one, but to ask takes
/// time, so only the one that needs to know does.
pub fn arch(rust: &Rust) -> Result<String, String> {
    match std::env::consts::ARCH {
        "x86_64" => Ok(rust.host()?.split('-').next().unwrap_or_default().to_string()),
        other => Ok(other.to_string()),
    }
}

/// The processor that programs are made for, or `rustc`'s own choice. That one is
/// right for ARM: the M1 on a Mac, and elsewhere what every 64-bit ARM has. The
/// newer parts of ARM are missing in computers that are still sold.
pub fn cpu<'a>(arch: &str, asked: Option<&'a str>) -> Option<&'a str> {
    asked.or((arch == "x86_64").then_some(NEWER_X86))
}

/// The same for the Rust crates of a program that runs only here. A release build has crates for
/// this processor too, if nobody asked for another one, so they are built once for both.
pub fn cpu_here(arch: &str) -> Option<&'static str> {
    cpu(arch, None).filter(|_| is_newer_x86())
}

/// Has this computer all of `x86-64-v3`? The list is the one of `newer_cpu.rs`. Rust can't ask for
/// LAHF, which every processor with AVX2 has.
fn is_newer_x86() -> bool {
    #[cfg(target_arch = "x86_64")]
    return is_x86_feature_detected!("sse3")
        && is_x86_feature_detected!("ssse3")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("cmpxchg16b")
        && is_x86_feature_detected!("sse4.1")
        && is_x86_feature_detected!("sse4.2")
        && is_x86_feature_detected!("movbe")
        && is_x86_feature_detected!("popcnt")
        && is_x86_feature_detected!("avx")
        && is_x86_feature_detected!("f16c")
        && is_x86_feature_detected!("bmi1")
        && is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("bmi2")
        && is_x86_feature_detected!("lzcnt");
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// There is no `-Ccodegen-units=1` here: on an M4, it made 11 of the 46 programs in
/// `benches` slower, up to 1.25 times, and 4 faster, up to 1.08 times.
///
/// Nor is there LTO, as `cargo build --release` has none: it optimizes all Rust crates again
/// for each change of the program. With `regex`, that took 2 seconds, and only a loop that
/// calls a tiny function of a crate got faster.
fn flags(cpu: Option<&str>, lto: Option<Lto>, is_mac: bool) -> Vec<String> {
    let mut flags = vec!["-Copt-level=3".to_string()];

    match lto {
        Some(Lto::Thin) => flags.push("-Clto=thin".into()),
        Some(Lto::Fat) => flags.push("-Clto=fat".into()),
        None => {}
    }

    if is_mac {
        // The linker of a Mac lists all public functions of Rust's library for others to use.
        flags.push("-Clink-arg=-Wl,-exported_symbol,_main".into());
    }

    flags.extend(cpu.map(|cpu| format!("-Ctarget-cpu={cpu}")));
    flags
}

/// Who asks for another processor knows where the program will run.
fn check(arch: &str, cpu: Option<&str>) -> &'static str {
    if arch == "x86_64" && cpu == Some(NEWER_X86) { CHECK } else { "" }
}

/// `--pgo`: a program that counts what it does, a run of it, and what that says.
pub struct Lesson<'a> {
    args: &'a [String],
    /// The tool that reads the counts.
    profdata: PathBuf,
    work: &'a Path,
}

impl<'a> Lesson<'a> {
    pub fn new(args: &'a [String], rust: &Rust, work: &'a Path) -> Result<Lesson<'a>, String> {
        Ok(Lesson { args, profdata: rust.profdata()?, work })
    }

    /// The program that counts.
    pub fn program(&self) -> PathBuf {
        self.work.join("counting")
    }

    pub fn counting(&self, options: &Options) -> Options {
        options.with("-Cprofile-generate", &self.counts())
    }

    /// Runs that program, and gives the options that use what it did.
    pub fn learn(&self, options: &Options) -> Result<Options, String> {
        eprintln!("running the program once, to see what it does most");
        // What it prints says nothing about the build.
        let run = Command::new(self.program())
            .args(self.args)
            .env("LLVM_PROFILE_FILE", self.counts().join("%m-%p.profraw"))
            .stdout(Stdio::null())
            .status()
            .map_err(|e| format!("cannot run the program for `--pgo`: {e}"))?;

        if !run.success() {
            let how =
                run.code().map_or(format!("was stopped by {run}"), |code| format!("stopped with exit code {code}"));
            return Err(format!(
                "`--pgo` runs the program once: the program has to end well, and it {how}\n  \
                 help: its arguments for that run go after `--`, as in `nozomi build --pgo main.nz -- input.txt`"
            ));
        }

        let files = std::fs::read_dir(self.counts()).into_iter().flatten().flatten().map(|f| f.path());
        let files: Vec<PathBuf> = files.filter(|f| f.extension().is_some_and(|e| e == "profraw")).collect();

        if files.is_empty() {
            return Err("the run for `--pgo` left no counts of what the program did".into());
        }

        let learned = self.work.join("program.profdata");
        let merged = Command::new(&self.profdata).args(["merge", "-o"]).arg(&learned).args(files).output();
        let merged = merged.map_err(|e| format!("cannot run `{}`: {e}", self.profdata.display()))?;

        if !merged.status.success() {
            return Err(format!("`llvm-profdata` failed:\n{}", String::from_utf8_lossy(&merged.stderr).trim_end()));
        }

        Ok(options.with("-Cprofile-use", &learned))
    }

    fn counts(&self) -> PathBuf {
        self.work.join("counts")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const X86: &str = "x86_64";
    const ARM: &str = "aarch64";

    #[test]
    fn x86_programs_are_for_newer_processors() {
        assert_eq!(cpu(X86, None), Some("x86-64-v3"));
        assert_eq!(cpu(X86, Some("x86-64")), Some("x86-64"));
        assert_eq!(cpu(X86, Some("native")), Some("native"));
    }

    /// `check` and `run` take the crates of a release build, or the ones for every processor.
    #[test]
    fn crates_that_run_here_are_for_this_computer() {
        assert_eq!(cpu_here(ARM), None);
        assert_eq!(cpu_here(X86), if is_newer_x86() { cpu(X86, None) } else { None });
        assert!(!is_newer_x86() || std::env::consts::ARCH == X86);
    }

    /// A Raspberry Pi 4 has none of what came after the first 64-bit ARM.
    #[test]
    fn arm_programs_run_on_every_arm() {
        assert_eq!(cpu(ARM, None), None);
        assert_eq!(cpu(ARM, Some("native")), Some("native"));
    }

    #[test]
    fn only_programs_for_newer_processors_check_for_one() {
        assert!(check(X86, cpu(X86, None)).contains("cpuid"));
        assert!(check(X86, Some("x86-64-v3")).contains("cpuid"));
        assert_eq!(check(X86, Some("x86-64")), "");
        assert_eq!(check(X86, Some("native")), "");
        assert_eq!(check(ARM, cpu(ARM, None)), "");
    }

    #[test]
    fn rustc_gets_what_makes_a_program_fast() {
        let flags = |cpu, lto| -> Vec<String> {
            let all = flags(cpu, lto, false);
            all.into_iter().filter(|flag| !flag.contains("-exported_symbol")).collect()
        };
        let plain = ["-Copt-level=3"];
        assert_eq!(flags(None, None), plain);
        assert_eq!(flags(None, Some(Lto::Thin)), [&plain[..], &["-Clto=thin"]].concat());
        assert_eq!(flags(None, Some(Lto::Fat)), [&plain[..], &["-Clto=fat"]].concat());
        assert_eq!(flags(Some("x86-64-v3"), None), [&plain[..], &["-Ctarget-cpu=x86-64-v3"]].concat());
        assert!(super::flags(None, None, true).iter().any(|f| f.contains("-exported_symbol,_main")));
        assert!(!super::flags(None, None, false).iter().any(|f| f.contains("-exported_symbol")));
    }

    #[test]
    fn a_program_for_linux_gets_the_target_and_the_linker_it_needs() {
        let dflt = Options::debug_for(Some("x86_64-unknown-linux-musl"));
        assert_eq!(dflt.target_args(), ["--target", "x86_64-unknown-linux-musl"]);
        assert!(dflt.flags.contains(&"--target".to_string()));
        assert!(dflt.flags.contains(&"x86_64-unknown-linux-musl".to_string()));
        assert!(dflt.flags.contains(&"-Clinker=rust-lld".to_string()));
        let aarch = Options::debug_for(Some("aarch64-unknown-linux-musl"));
        assert!(aarch.flags.contains(&"-Clinker=rust-lld".to_string()));
        let here = Options::debug_for(None);
        assert!(here.target_args().is_empty() && !here.flags.iter().any(|f| f == "--target"));
    }

    #[test]
    fn a_release_build_for_a_target_passes_it_to_rustc() {
        let rust = Rust::fake("x86_64-unknown-linux-gnu");
        let release = Release { target: Some("x86_64-unknown-linux-musl".into()), ..Release::default() };
        let options = release.options(&rust).unwrap();
        assert!(options.flags.contains(&"--target".to_string()));
        assert!(options.flags.contains(&"x86_64-unknown-linux-musl".to_string()));
        assert!(options.flags.contains(&"-Clinker=rust-lld".to_string()));
        assert!(options.extra.contains("cpuid"), "x86-64 gets the check");
        let arm = Release { target: Some("aarch64-unknown-linux-musl".into()), ..Release::default() };
        assert!(arm.options(&rust).unwrap().extra.is_empty());
    }

    #[test]
    fn only_the_two_linux_targets_are_known() {
        assert!(is_cross_target("x86_64-unknown-linux-musl"));
        assert!(is_cross_target("aarch64-unknown-linux-musl"));
        assert!(!is_cross_target("x86_64-unknown-linux-gnu"));
        assert!(!is_cross_target("wasm32-wasip1"));
        assert_eq!(arch_of("aarch64-unknown-linux-musl"), "aarch64");
        assert_eq!(arch_of("x86_64-unknown-linux-musl"), "x86_64");
    }
}
