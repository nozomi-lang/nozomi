//! `main-thread` in `package.toml`: programs whose `main` stays on the thread that the system
//! starts. A Mac allows windows only there.

#![cfg(unix)]

use nozomi_compiler::disk::for_test;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const WINDOW: &str = "\
#[cfg(target_os = \"macos\")]
pub fn can_open() -> bool {
    unsafe extern \"C\" { fn pthread_main_np() -> i32; }
    unsafe { pthread_main_np() == 1 }
}
#[cfg(not(target_os = \"macos\"))]
pub fn can_open() -> bool {
    unsafe extern \"C\" { fn getpid() -> i32; fn gettid() -> i32; }
    unsafe { getpid() == gettid() }
}
/// As the loop of a window does in some systems.
pub fn end_the_program() { std::process::exit(0) }
";
const MAIN: &str = "\
use Rust.window.{can_open, end_the_program}

let depth (n: u64) : u64 = if n == 0 then 0 else 1 + depth (n - 1)

#[test]
let a_window_opens () = assert can_open

let main ~(deep: u64 = 10) =
  print \"#{can_open} #{depth deep}\"
  end_the_program
";
const ON_MAIN: &str = "main-thread = true # for the window";

struct Place(PathBuf);

impl Place {
    fn new(name: &str, build: &str) -> Place {
        let place = Place(for_test(&format!("main-thread-{name}")));
        fs::create_dir_all(place.0.join("window/src")).unwrap();
        place.write("window/Cargo.toml", "[package]\nname = \"window\"\nversion = \"0.1.0\"\nedition = \"2024\"\n");
        place.write("window/src/lib.rs", WINDOW);
        place.write("main.nz", MAIN);
        place.ask(build);
        place
    }

    fn ask(&self, build: &str) {
        self.write("package.toml", &format!("[build]\n{build}\n\n[rust]\nwindow = {{ path = \"window\" }}\n"));
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.0.join(file), text).unwrap();
    }

    /// Did it end well, and what did it print?
    fn said(&self, program: &str, args: &[&str]) -> (bool, String) {
        let mut command = Command::new(program);
        command.args(args).env("NOZOMI_CACHE", self.0.join("cache")).env_remove("RUSTFLAGS");
        let out = command.current_dir(&self.0).output().unwrap();
        let text = [out.stdout, out.stderr].concat();
        (out.status.success(), String::from_utf8_lossy(&text).into_owned())
    }

    fn nozomi(&self, args: &[&str]) -> (bool, String) {
        self.said(env!("CARGO_BIN_EXE_nozomi"), args)
    }

    fn built(&self, args: &[&str]) -> (bool, String) {
        self.said(self.0.join("main").to_str().unwrap(), args)
    }
}

fn ok(text: &str) -> (bool, String) {
    (true, text.to_string())
}

#[test]
fn main_stays_on_the_main_thread_if_the_package_says_so() {
    let place = Place::new("stays", ON_MAIN);
    assert_eq!(place.nozomi(&["run", "main.nz"]), ok("true 10\n"));
    let (is_good, said) = place.nozomi(&["test", "main.nz"]);
    assert!(is_good, "{said}");

    for how in [&["build", "main.nz", "-o", "main"][..], &["build", "--debug", "main.nz", "-o", "main"]] {
        assert_eq!(place.nozomi(how), ok(""));
        assert_eq!(place.built(&[]), ok("true 10\n"), "{how:?}");
    }

    // The same program is built again when only this changes.
    for no in ["main-thread = false", ""] {
        place.ask(no);
        assert_eq!(place.nozomi(&["run", "main.nz"]), ok("false 10\n"), "{no}");
        assert_eq!(place.nozomi(&["build", "main.nz", "-o", "main"]), ok(""));
        assert_eq!(place.built(&[]), ok("false 10\n"), "{no}");
    }
}

/// Linux has no way to ask for that when it builds a program.
#[cfg(target_os = "macos")]
#[test]
fn the_main_thread_of_a_mac_has_a_large_stack_too() {
    let place = Place::new("stack", ON_MAIN);
    // A frame has at least 16 bytes, so this is far more than the usual 8 MB.
    let deep = ["--deep", "1000000"];
    assert_eq!(place.nozomi(&[&["run", "main.nz"], &deep[..]].concat()), ok("true 1000000\n"));
    assert_eq!(place.nozomi(&["build", "main.nz", "-o", "main"]), ok(""));
    assert_eq!(place.built(&deep), ok("true 1000000\n"));
}

/// These run on the thread that calls them, and have no `main`.
#[test]
fn libraries_for_others_build_as_before() {
    let place = Place::new("libraries", ON_MAIN);
    place.write("sizes.nz", "use Rust.window.can_open\n\nlet size () : u32 = if can_open then 2 else 1\n");
    place.write("sizes.nzi", "val size : () -> u32\n");
    assert_eq!(place.nozomi(&["build", "--crate", "sizes.nz", "-o", "sizes"]), ok(""));
    let (is_good, said) = place.nozomi(&["build", "--c", "sizes.nz", "-o", "for_c"]);
    assert!(is_good, "{said}");
}

#[test]
fn what_makes_no_sense_is_refused() {
    let place = Place::new("wrong", "main-thread = \"yes\"");

    for how in ["run", "build"] {
        place.ask("main-thread = \"yes\"");
        let (is_good, said) = place.nozomi(&[how, "main.nz"]);
        assert!(!is_good && said.contains("`main-thread` in `[build]` can only be `true` or `false`"), "{said}");
        place.ask("main_thread = true");
        let (is_good, said) = place.nozomi(&[how, "main.nz"]);
        let help = "`[build]` in `package.toml` has no `main_thread`: it can only say `main-thread` or `target-cpu`";
        assert!(!is_good && said.contains(help), "{said}");
    }
}
