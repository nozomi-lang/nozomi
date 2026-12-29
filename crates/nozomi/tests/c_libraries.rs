//! `extern "mine" as Mine`, and `[c]` in `package.toml`. The C libraries are made here, with the
//! `cc` that every build needs anyway.

#![cfg(unix)]

use nozomi_compiler::disk::for_test;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const C: &str = "\
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>

struct counter { int32_t at; };

struct counter *counter_new(int32_t at) {
  struct counter *made = malloc(sizeof *made);
  made->at = at;
  return made;
}
int32_t counter_next(struct counter *of, bool is_back) { return is_back ? --of->at : ++of->at; }
void counter_free(struct counter *of) { free(of); }

int32_t counter_open(struct counter **out) { *out = counter_new(40); return 0; }
double add_all(int8_t a, uint8_t b, int16_t c, uint16_t d, uint32_t e, int64_t f, uint64_t g, size_t h, float i, double j) {
  return a + b + c + d + e + f + g + h + i + j;
}
uint32_t MINE_Version(void) { return 1; }
/* Rust and Nozomi have words with these names. */
int32_t match(int32_t fn) { return fn * 2; }
void quit(int32_t code) { exit(code); }
";

const PROGRAM: &str = "\
extern \"mine\" as Mine
  /// Only C knows what is in it.
  struct counter
  val counter_new : i32 -> *mut counter
  val counter_next : *mut counter -> bool -> i32
  val counter_free : *mut counter -> ()
  val counter_open : *mut *mut counter -> i32
  val add_all : i8 -> u8 -> i16 -> u16 -> u32 -> i64 -> u64 -> usize -> f32 -> f64 -> f64
  val MINE_Version : () -> u32
  val match : i32 -> i32
  val quit : i32 -> ()

struct Counter
  c: *mut Mine.counter

impl Counter
  let new (at: i32) =
    // SAFETY: it takes any number.
    Counter { c: unsafe Mine.counter_new at }
  let next &mut self =
    // SAFETY: `self.c` stays until the `drop`.
    unsafe Mine.counter_next self.c false

impl Drop for Counter
  let drop &mut self =
    // SAFETY: nobody can use it after this.
    unsafe Mine.counter_free self.c

let opened () : i32 =
  let mut c = Ptr.null_mut
  // SAFETY: the function writes to `c`, and `next` and `free` get what it wrote.
  unsafe
    assert Mine.counter_open (Ptr.from_mut &mut c) == 0
    let next = Mine.counter_next c true
    Mine.counter_free c
    next

let main () =
  let mut counter = Counter.new 6
  _ = counter.next
  print counter.next
  print opened

  // SAFETY: these look at nothing but their numbers.
  unsafe
    print (Mine.add_all (-1) 2 (-3) 4 5 (-6) 7 8 0.5 0.25)
    print \"#{Mine.MINE_Version} #{Mine.match 21}\"
    // It ends the program, and what was printed is there.
    Mine.quit 3
";
const PRINTED: &str = "8\n39\n16.75\n1 42\n";

fn run(program: &str, folder: &Path, args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(program).args(args).current_dir(folder).output().unwrap();
    (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

fn nozomi(folder: &Path, args: &[&str]) -> (Option<i32>, String) {
    run(env!("CARGO_BIN_EXE_nozomi"), folder, args)
}

/// A package with this under `[c]`.
fn package(name: &str, c: &str, program: &str) -> PathBuf {
    let folder = for_test(&format!("c-libraries-{name}")).canonicalize().unwrap();
    fs::create_dir_all(folder.join("lib")).unwrap();
    fs::write(folder.join("package.toml"), format!("[package]\nname = \"app\"\n\n[c]\n{c}\n")).unwrap();
    fs::write(folder.join("main.nz"), program).unwrap();
    folder
}

fn cc(folder: &Path, args: &[&str]) {
    let (code, out) = run("cc", folder, args);
    assert!(code == Some(0), "{out}");
}

/// `lib/libmine.a`
fn static_library(folder: &Path, code: &str) {
    fs::write(folder.join("mine.c"), code).unwrap();
    cc(folder, &["-c", "mine.c", "-o", "mine.o"]);
    let (code, out) = run("ar", folder, &["rcs", "lib/libmine.a", "mine.o"]);
    assert!(code == Some(0), "{out}");
}

const IN_FOLDER: &str = "mine = { lib = \"mine\", path = \"lib\" }";

#[test]
fn a_program_calls_a_c_library() {
    let folder = package("static", IN_FOLDER, PROGRAM);
    // Only a build needs the library.
    assert_eq!(nozomi(&folder, &["check", "main.nz"]), (Some(0), String::new()));
    let (code, out) = nozomi(&folder, &["run", "main.nz"]);
    assert!(code == Some(1) && out.contains("there is no C library `libmine` in `lib`"), "{out}");

    static_library(&folder, C);
    assert_eq!(nozomi(&folder, &["run", "main.nz"]), (Some(3), PRINTED.into()));
    let (code, out) = nozomi(&folder, &["build", "main.nz", "-o", "app"]);
    assert!(code == Some(0), "{out}");
    assert_eq!(run(folder.join("app").to_str().unwrap(), &folder, &[]), (Some(3), PRINTED.into()));

    // A new library is linked, although the program is the same.
    static_library(&folder, &C.replace("return 1;", "return 25;"));
    assert_eq!(nozomi(&folder, &["run", "main.nz"]), (Some(3), PRINTED.replace("1 42", "25 42")));
}

#[test]
fn a_shared_library_is_found_when_the_program_starts() {
    let folder = package("shared", IN_FOLDER, PROGRAM);
    fs::write(folder.join("mine.c"), C).unwrap();

    match cfg!(target_os = "macos") {
        true => {
            cc(&folder, &["-dynamiclib", "-install_name", "@rpath/libmine.dylib", "mine.c", "-o", "lib/libmine.dylib"])
        }
        false => cc(&folder, &["-shared", "-fPIC", "mine.c", "-o", "lib/libmine.so"]),
    }

    assert_eq!(nozomi(&folder, &["run", "main.nz"]), (Some(3), PRINTED.into()));
    let (code, out) = nozomi(&folder, &["build", "main.nz", "-o", "app"]);
    assert!(code == Some(0), "{out}");
    assert_eq!(run(folder.join("app").to_str().unwrap(), Path::new("/"), &[]), (Some(3), PRINTED.into()));
}

#[test]
fn pkg_config_finds_a_library() {
    if Command::new("pkg-config").arg("--version").output().is_err() {
        eprintln!("skipped: there is no pkg-config");
        return;
    }

    let folder = package("pkg-config", "mine = \"1.2\"", PROGRAM);
    static_library(&folder, C);
    let lib = folder.join("lib");
    let known = |version: &str| {
        let text = format!("Name: mine\nDescription: x\nVersion: {version}\nLibs: -L{} -lmine\n", lib.display());
        fs::write(lib.join("mine.pc"), text).unwrap();
        let mut nozomi = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        let out = nozomi.args(["run", "main.nz"]).current_dir(&folder).env("PKG_CONFIG_PATH", &lib).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
    };
    assert_eq!(known("1.3"), PRINTED);
    // Another version is linked, although the program is the same.
    static_library(&folder, &C.replace("return 1;", "return 25;"));
    assert_eq!(known("1.4"), PRINTED.replace("1 42", "25 42"));
    let old = known("1.1");
    assert!(old.contains("the C library `mine` is 1.1 here, and `package.toml` asks for 1.2 or newer"), "{old}");
    // Without the file, it isn't installed.
    let (_, out) = nozomi(&folder, &["run", "main.nz"]);
    assert!(out.contains("`pkg-config` doesn't know the C library `mine`"), "{out}");
}

#[test]
fn a_library_needs_a_line() {
    let folder = package("no-line", "", PROGRAM);
    let (code, out) = nozomi(&folder, &["check", "main.nz"]);
    assert!(code == Some(1) && out.contains("error[c-library]: `package.toml` doesn't say where"), "{out}");
    assert!(out.contains("write `mine = { lib = \"mine\" }` under `[c]`"), "{out}");
}

#[test]
fn a_module_keeps_its_functions_and_a_test_calls_them() {
    let folder = package("module", IN_FOLDER, "mod Twice\n\nlet main () = print (Twice.twice 4)\n");
    static_library(&folder, C);
    let twice = "extern \"mine\" as Mine\n  val match : i32 -> i32\n\n\
        // SAFETY: it looks at nothing but the number.\nlet twice (n: i32) : i32 = unsafe Mine.match n\n\n\
        #[test]\nlet doubles () = assert (twice 2 == 4)\n";
    fs::write(folder.join("twice.nz"), twice).unwrap();
    assert_eq!(nozomi(&folder, &["run", "main.nz"]), (Some(0), "8\n".into()));
    assert_eq!(nozomi(&folder, &["test"]), (Some(0), "1 test passed\n".into()));

    fs::write(folder.join("main.nz"), "mod Twice\n\nlet main () = print (unsafe Twice.Mine.match 4)\n").unwrap();
    let (code, out) = nozomi(&folder, &["check", "main.nz"]);
    assert!(code == Some(1) && out.contains("only the file with this `extern` block can use `Mine`"), "{out}");
}

const TYPES: &str = "\
extern \"c\" as LibC
  struct file
  val puts : &String -> i32
  val name : String -> i32
  val getchar : () -> char
  val close : file -> i32
  val wide : i128 -> i32
  val next : *mut file -> *mut file?
  val fclose : *mut file -> i32

let main () =
  print (unsafe LibC.fclose Ptr.null_mut)
";

#[test]
fn some_types_are_not_the_same_in_c() {
    let folder = package("types", "", TYPES);
    let (code, out) = nozomi(&folder, &["check", "main.nz"]);
    assert_eq!(code, Some(1));

    for (error, help) in [
        ("`puts` can't take `&String`", "a text of C is `*const u8`, or `*mut u8` if the function changes it"),
        ("`name` can't take `String`", "a text of C is `*const u8`"),
        ("`getchar` can't give `char`", "the `char` of C is `u8`, or `i8` where it can be negative"),
        ("`close` can't take `LibC.file`", "write a pointer: `*mut LibC.file`"),
        ("`wide` can't take `i128`", "C and Nozomi share numbers, `bool` and pointers"),
        ("`next` can't give `*mut LibC.file?`", "write `*mut LibC.file`, and ask it `.is_null`"),
    ] {
        let at = out.find(&format!("error[c-library]: the C function {error}\n")).expect(error);
        assert!(out[at..].contains(help), "no {help}:\n{out}");
    }

    assert_eq!(out.matches("error[").count(), 6, "{out}");
}

#[test]
fn some_commands_say_that_they_cannot() {
    let folder = package("cannot", IN_FOLDER, PROGRAM);
    static_library(&folder, C);
    fs::write(folder.join("main.nzi"), "val opened : () -> i32\n").unwrap();
    let (code, out) = nozomi(&folder, &["build", "--crate", "main.nz", "-o", "made"]);
    assert!(code == Some(1) && out.contains("a crate for Rust can't use the C library `mine` yet"), "{out}");
}
