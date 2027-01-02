//! What makes the programs of `nozomi build` fast, and that the quick builds of
//! `nozomi run` and `nozomi test` do none of it.

// Every test here runs a `rustc` that is a shell script.
#![cfg(unix)]

use nozomi_compiler::disk::for_test;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const COUNT: &str = "\
let main ~(n: u32 = 5) =
  let mut total: u32 = 0
  for i in 0..n
    total += i
  assert total < 100
  print total
";

/// `shapes` is a crate next to the program.
const WITH_CRATE: &str = "\
use Rust.shapes.pick

let deep (n: u32) : u32 = pick n

let main (n: u32) = print (deep n)
";
const SHAPES: &str = "pub fn pick(n: u32) -> u32 { [1, 2, 3][n as usize] }\n";

/// A folder for a program, with a `rustc` that notes how it is called.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let root = for_test(&format!("release-{name}"));
        fs::create_dir_all(root.join("bin")).unwrap();
        let root = root.canonicalize().unwrap();
        let path = std::env::var_os("PATH").unwrap();
        let real = std::env::split_paths(&path).map(|p| p.join("rustc")).find(|p| p.is_file()).unwrap();
        let script =
            format!("#!/bin/sh\necho \"$@\" >> '{}/calls'\nexec '{}' \"$@\"\n", root.display(), real.display());
        fs::write(root.join("bin/rustc"), script).unwrap();
        fs::set_permissions(root.join("bin/rustc"), fs::Permissions::from_mode(0o755)).unwrap();
        let place = Place(root);
        place.write("count.nz", COUNT);
        place
    }

    fn with_crate(name: &str) -> Place {
        let place = Place::new(name);
        fs::create_dir_all(place.0.join("shapes/src")).unwrap();
        place.write("shapes/Cargo.toml", "[package]\nname = \"shapes\"\nversion = \"0.1.0\"\nedition = \"2024\"\n");
        place.write("shapes/src/lib.rs", SHAPES);
        place.write("package.toml", "[rust]\nshapes = { path = \"shapes\" }\n");
        place.write("main.nz", WITH_CRATE);
        place
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.0.join(file), text).unwrap();
    }

    /// Did it end well, and what did it print?
    fn nozomi(&self, args: &[&str]) -> (bool, String) {
        let path = std::env::var_os("PATH").unwrap();
        let path = std::env::join_paths([self.0.join("bin")].into_iter().chain(std::env::split_paths(&path))).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        command.args(args).env("PATH", path).env("RUSTC", self.0.join("bin/rustc"));
        // A program that an earlier run of the tests built would not be compiled again.
        command.env("NOZOMI_CACHE", self.0.join("cache"));
        said(command.env_remove("RUSTFLAGS").current_dir(&self.0))
    }

    fn run(&self, program: &str, args: &[&str]) -> (bool, String) {
        said(Command::new(self.0.join(program)).args(args).current_dir(&self.0))
    }

    /// How `rustc` was called since the last time.
    fn all_calls(&self) -> String {
        let all = fs::read_to_string(self.0.join("calls")).unwrap_or_default();
        let _ = fs::remove_file(self.0.join("calls"));
        all
    }

    /// The same for this crate.
    fn calls(&self, name: &str) -> Vec<String> {
        let all = self.all_calls();
        let is_for = |line: &&str| line.contains(&format!("--crate-name {name} "));
        all.lines().filter(is_for).map(String::from).collect()
    }
}

fn said(command: &mut Command) -> (bool, String) {
    let out = command.output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

fn ok(text: &str) -> (bool, String) {
    (true, text.to_string())
}

/// `rustdoc` uses the crates as they were built for the program.
#[test]
fn what_a_crate_uses_is_compiled_once() {
    let place = Place::with_crate("once");
    fs::create_dir_all(place.0.join("colors/src")).unwrap();
    place.write("colors/Cargo.toml", "[package]\nname = \"colors\"\nversion = \"0.1.0\"\nedition = \"2024\"\n");
    place.write("colors/src/lib.rs", "pub struct Color(pub u32);\n");
    let manifest = fs::read_to_string(place.0.join("shapes/Cargo.toml")).unwrap();
    place.write("shapes/Cargo.toml", &(manifest + "\n[dependencies]\ncolors = { path = \"../colors\" }\n"));
    place.write("shapes/src/lib.rs", &format!("{SHAPES}pub fn red() -> colors::Color {{ colors::Color(1) }}\n"));
    assert!(place.nozomi(&["build", "main.nz"]).0);
    let calls = place.all_calls();
    let of_colors = calls.lines().filter(|call| call.contains("--crate-name colors "));
    assert_eq!(of_colors.count(), 1, "{calls}");
}

#[test]
fn only_a_release_build_takes_time_to_be_fast() {
    let place = Place::new("quick");
    assert_eq!(place.nozomi(&["build", "count.nz", "-o", "count"]), ok(""));
    let release = place.calls("nozomi_program");
    assert!(release[0].contains("-Copt-level=3"), "{release:?}");
    // Without a crate there is nothing to join.
    assert!(!release[0].contains("lto"), "{release:?}");
    assert_eq!(place.run("count", &[]), ok("10\n"));

    assert_eq!(place.nozomi(&["build", "count.nz", "--debug", "-o", "count"]), ok(""));
    let debug = place.calls("nozomi_program");
    assert!(!["opt-level=3", "lto", "target-cpu"].iter().any(|flag| debug[0].contains(flag)), "{debug:?}");
}

#[test]
fn a_release_build_joins_the_crates_only_when_asked() {
    let place = Place::with_crate("crates");
    assert_eq!(place.nozomi(&["run", "main.nz", "2"]), ok("3\n"));
    assert_eq!(place.calls_of_both(), Vec::<&str>::new());
    assert_eq!(place.nozomi(&["build", "main.nz", "-o", "main"]), ok(""));
    assert_eq!(place.run("main", &["1"]), ok("2\n"));
    let calls = place.all_calls();
    assert!(!calls.contains("lto"), "{calls}");
    // On x86-64, the crates of `build` are for newer processors than those of `run`.
    let is_again = calls.contains("--crate-name shapes ");
    assert_eq!(is_again, cfg!(target_arch = "x86_64"), "{calls}");

    // The crate is compiled once, in a way that can be joined.
    assert_eq!(place.nozomi(&["build", "main.nz", "--lto=thin", "-o", "main"]), ok(""));
    assert_eq!(place.calls_of_both(), [["-Clto=thin"], ["-C linker-plugin-lto"]].concat());
    assert_eq!(place.run("main", &["1"]), ok("2\n"));

    // Neither way makes the other compile it again.
    place.write("main.nz", &WITH_CRATE.replace("deep n)", "deep n + 1)"));
    assert_eq!(place.nozomi(&["build", "main.nz", "-o", "main"]), ok(""));
    assert_eq!(place.run("main", &["1"]), ok("3\n"));
    assert_eq!(place.nozomi(&["build", "main.nz", "--lto=thin", "-o", "main"]), ok(""));
    assert_eq!(place.run("main", &["1"]), ok("3\n"));
    assert!(place.calls("shapes").is_empty());

    assert_eq!(place.nozomi(&["build", "main.nz", "--lto=fat", "-o", "main"]), ok(""));
    let fat = place.calls("nozomi_program");
    assert!(fat[0].contains("-Clto=fat") && !fat[0].contains("-Clto=thin"), "{fat:?}");
    assert_eq!(place.run("main", &["1"]), ok("3\n"));
}

/// A command calls Cargo a few times, and each of them needs the folder of this Rust.
#[test]
fn a_command_asks_only_once_where_rust_is() {
    let place = Place::with_crate("asks");
    assert_eq!(place.nozomi(&["run", "main.nz", "1"]), ok("2\n"));
    let calls = fs::read_to_string(place.0.join("calls")).unwrap();
    let asked = calls.lines().filter(|line| *line == "--print sysroot").count();
    assert_eq!(asked, 1, "{calls}");
}

impl Place {
    /// The ways to join crates that were asked for, for the program and then for
    /// its crate. Each is compiled at most once.
    fn calls_of_both(&self) -> Vec<&'static str> {
        let all = self.all_calls();
        let mut found = Vec::new();

        for name in ["nozomi_program", "shapes"] {
            let for_it = |line: &&str| line.contains(&format!("--crate-name {name} ")) && !line.contains("rustdoc");
            let calls: Vec<&str> = all.lines().filter(for_it).collect();
            assert_eq!(calls.len(), 1, "{name}: {calls:?}");
            let ways = ["-Clto=thin", "-C linker-plugin-lto"];
            found.extend(ways.into_iter().filter(|way| calls[0].contains(way)));
        }

        found
    }
}

/// The names and lines of the calls survive when a crate is joined.
#[test]
fn a_crash_in_a_joined_crate_shows_the_calls() {
    let place = Place::with_crate("crash");
    let (_, ran) = place.nozomi(&["run", "main.nz", "7"]);
    assert!(ran.contains("\n  in `deep`, called at main.nz:5:"), "{ran}");
    let of_program = |text: &str| -> Vec<String> {
        text.lines().filter(|l| l.contains("main.nz:") || l.contains("index out")).map(|l| l.trim().into()).collect()
    };

    for lto in [&[][..], &["--lto=thin"], &["--lto=fat"]] {
        assert_eq!(place.nozomi(&[&["build", "main.nz", "-o", "main"], lto].concat()), ok(""));
        let (is_good, built) = place.run("main", &["7"]);
        assert!(!is_good);
        assert_eq!(of_program(&built), of_program(&ran), "{built}");
    }
}

const NATIVE: [&str; 5] = ["build", "main.nz", "--target-cpu=native", "-o", "main"];

#[test]
fn a_processor_of_the_command_is_for_the_crates_too() {
    let place = Place::with_crate("cpu");
    assert_eq!(place.nozomi(&NATIVE), ok(""));
    let calls = fs::read_to_string(place.0.join("calls")).unwrap();
    let for_native = |name: &str| {
        let mut lines = calls.lines().filter(|l| l.contains(&format!("--crate-name {name} ")));
        lines.any(|l| l.contains("-Ctarget-cpu=native"))
    };
    assert!(for_native("nozomi_program") && for_native("shapes"), "{calls}");
    assert_eq!(place.run("main", &["1"]), ok("2\n"));
}

#[test]
fn the_processor_comes_from_the_command_or_the_package() {
    let place = Place::with_crate("cpu-of-package");
    // One that every `rustc` knows for this computer.
    let known = if cfg!(target_arch = "x86_64") { "x86-64" } else { "generic" };
    place.write(
        "package.toml",
        &format!("[build]\ntarget-cpu = \"{known}\" # any\n\n[rust]\nshapes = {{ path = \"shapes\" }}\n"),
    );
    assert_eq!(place.nozomi(&["build", "main.nz", "-o", "main"]), ok(""));
    let calls = place.calls("nozomi_program");
    assert!(calls[0].contains(&format!("-Ctarget-cpu={known}")), "{calls:?}");
    // The command decides, and `run` asks for no processor.
    assert_eq!(place.nozomi(&NATIVE), ok(""));
    assert!(place.calls("nozomi_program")[0].contains("-Ctarget-cpu=native"));
    assert_eq!(place.nozomi(&["run", "main.nz", "1"]), ok("2\n"));
    assert!(!place.calls("nozomi_program")[0].contains("target-cpu"));
}

#[test]
fn what_makes_no_sense_is_refused() {
    let place = Place::new("wrong");
    let refused = |args: &[&str], words: &str| {
        let (is_good, said) = place.nozomi(&[&["build", "count.nz", "-o", "count"], args].concat());
        assert!(!is_good && said.contains(words), "{args:?}: {said}");
        assert!(!place.0.join("count").exists());
    };
    refused(&["--target-cpu=pentium-9"], "error: `rustc` doesn't know the processor `pentium-9`");
    refused(&["--target-cpu="], "error: `--target-cpu=` needs the name of a processor");
    refused(
        &["--target=x86_64-unknown-linux-gnu"],
        "`x86_64-unknown-linux-gnu` isn't a target that `nozomi build` makes programs for",
    );
    refused(&["--target="], "error: `--target=` needs a system, as in `--target x86_64-unknown-linux-musl`");
    refused(
        &["--target", "x86_64-unknown-linux-musl", "--debug"],
        "`--target` makes a program fast, and `--debug` doesn't: leave one of them out",
    );
    refused(&["--lto=big"], "error: `--lto` can only be `--lto=thin` or `--lto=fat`");
    refused(
        &["--lto=thin", "--debug"],
        "error: `--lto` makes a program fast, and `--debug` doesn't: leave one of them out",
    );
    refused(&["--pgo", "--debug"], "error: `--pgo` makes a program fast, and `--debug` doesn't: leave one of them out");
    place.write("package.toml", "[build]\ntarget-cpu = 3\n");
    refused(&[], "`target-cpu` in `[build]` needs the name of a processor, as in `target-cpu = \"native\"`");
    place.write("package.toml", "[build]\ntarget_cpu = \"native\"\n");
    refused(&[], "`[build]` in `package.toml` has no `target_cpu`: it can only say `main-thread` or `target-cpu`");
}

/// Without `llvm-profdata` this checks only what the error says.
#[test]
fn a_run_of_the_program_teaches_the_next_build() {
    let place = Place::new("pgo");
    let build = |args: &[&str]| place.nozomi(&[&["build", "count.nz", "-o", "count", "--pgo"], args].concat());
    let (is_good, said) = build(&[]);

    if said.contains("`--pgo` needs `llvm-profdata`") {
        assert!(!is_good && said.contains("rustup component add llvm-tools"), "{said}");
        eprintln!("there is no `llvm-profdata` here, so `--pgo` wasn't tested");
        return;
    }

    assert_eq!((is_good, said.as_str()), (true, "running the program once, to see what it does most\n"));
    let calls = place.calls("nozomi_program");
    assert!(calls[0].contains("-Cprofile-generate=") && calls[1].contains("-Cprofile-use="), "{calls:?}");
    assert_eq!(place.run("count", &[]), ok("10\n"));
    assert_eq!(fs::read_dir(&place.0).unwrap().filter(|f| is_profile(&f.as_ref().unwrap().path())).count(), 0);

    // What follows `--` is for that run.
    fs::remove_file(place.0.join("count")).unwrap();
    let (is_good, said) = build(&["--", "--n", "50"]);
    assert!(!is_good && said.contains("isn't true"), "{said}");
    assert!(said.contains("the program has to end well, and it stopped with exit code 1"), "{said}");
    assert!(!place.0.join("count").exists());
    assert!(build(&["--", "--n", "6"]).0);
    assert_eq!(place.run("count", &[]), ok("10\n"));
}

fn is_profile(file: &Path) -> bool {
    file.extension().is_some_and(|e| e == "profraw" || e == "profdata")
}

/// `rustc` for another system is asked for `--target` and `rust-lld`, and the real one builds
/// the program here so that the test needs no other system's library.
#[test]
fn a_program_for_linux_passes_the_target_to_rustc() {
    let place = Place::new("cross");
    let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|p| p.join("rustc"))
        .find(|p| p.is_file())
        .unwrap();
    let libdir = place.0.join("musl-lib");
    fs::create_dir_all(&libdir).unwrap();
    fs::write(libdir.join("libstd-fake.rlib"), "").unwrap();
    let script = format!(
        "#!/bin/sh\n\
         case \"$*\" in *'--print target-libdir'*) echo '{}'; exit 0;; esac\n\
         echo \"$@\" >> '{}/calls'\n\
         set -- $(echo \"$@\" | sed 's/--target [^ ]*//g; s/-Clinker=rust-lld//g; s/-Ctarget-cpu=x86-64-v3//g')\n\
         exec '{}' \"$@\"\n",
        libdir.display(),
        place.0.display(),
        real.display(),
    );
    fs::write(place.0.join("bin/rustc"), script).unwrap();
    fs::set_permissions(place.0.join("bin/rustc"), fs::Permissions::from_mode(0o755)).unwrap();

    assert_eq!(place.nozomi(&["build", "count.nz", "--target", "x86_64-unknown-linux-musl", "-o", "count"]), ok(""));
    let calls = place.calls("nozomi_program");
    assert!(calls[0].contains("--target x86_64-unknown-linux-musl"), "{calls:?}");
    assert!(calls[0].contains("-Clinker=rust-lld"), "{calls:?}");
    assert_eq!(place.run("count", &[]), ok("10\n"));
}

#[test]
fn what_a_crash_shows_is_compiled_only_once() {
    let place = Place::new("report");
    place.write("small.nz", "let small n =\n  assert n < 3\n  n\n\nlet main (n: u32) = print (small n)\n");
    let build = |options: &[&str]| place.nozomi(&[&["build", "small.nz", "-o", "small"], options].concat());
    let stopped = "\
error: this isn't true: `n < 3`
  left:  5
  right: 3
 --> small.nz:2:10
  in `small`, called at small.nz:5:27
";

    for (options, times) in [(&[][..], 1), (&["--lto=fat"], 0), (&["--target-cpu=native"], 0), (&["--debug"], 0)] {
        assert_eq!(build(options), ok(""));
        assert_eq!(place.calls("nozomi_crash").len(), times, "{options:?}");
        assert_eq!(place.run("small", &["2"]), ok("2\n"));
        assert_eq!(place.run("small", &["5"]), (false, stopped.into()), "{options:?}");
    }

    // If it can't be kept, the program has all of it itself.
    fs::remove_dir_all(place.0.join("cache")).unwrap();
    fs::create_dir(place.0.join("cache")).unwrap();
    place.write("cache/runtimes", "");
    assert_eq!(build(&[]), ok(""));
    assert_eq!(place.run("small", &["5"]), (false, stopped.into()));
}
