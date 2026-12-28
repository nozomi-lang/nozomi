//! `nozomi build --crate`: a Nozomi file as a crate that Rust code uses.
//! `tests/crate-for-rust` has two of those, and a Cargo project that calls them.

use nozomi_compiler::disk::for_test;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn write(folder: &Path, path: &str, text: &str) {
    let path = folder.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn run(program: &str, folder: &Path, args: &[&str]) -> (bool, String) {
    let mut command = Command::new(program);
    // `cargo test` chooses a Rust for all that it starts.
    command.args(args).current_dir(folder).env_remove("RUSTUP_TOOLCHAIN");
    let out = command.output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

fn nozomi(folder: &Path, args: &[&str]) -> (bool, String) {
    run(env!("CARGO_BIN_EXE_nozomi"), folder, args)
}

/// A new folder with a copy of what is in `from`.
fn copy(from: &str, name: &str) -> PathBuf {
    let folder = for_test(&format!("crate-{name}"));
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(from);
    copy_into(&from, &folder);
    folder.canonicalize().unwrap()
}

fn copy_into(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap().map(|entry| entry.unwrap()) {
        let (from, to) = (entry.path(), to.join(entry.file_name()));

        if !from.is_dir() {
            fs::copy(from, to).unwrap();
        } else if !from.ends_with("target") {
            fs::create_dir_all(&to).unwrap();
            copy_into(&from, &to);
        }
    }
}

/// `nozomi build --crate name.nz -o name`
fn make(folder: &Path, name: &str) {
    assert_eq!(nozomi(folder, &["build", "--crate", &format!("{name}.nz"), "-o", name]), (true, String::new()));
}

fn check(folder: &Path, name: &str) -> (bool, String) {
    nozomi(folder, &["build", "--crate", &format!("{name}.nz"), "-o", name, "--check"])
}

/// The files of a crate that was made, with their text.
fn files(folder: &Path, name: &str) -> Vec<String> {
    ["Cargo.toml", "src/lib.rs", "src/nozomi.rs"]
        .map(|file| fs::read_to_string(folder.join(name).join(file)).unwrap())
        .into()
}

/// A folder with `a.nz` and its interface.
fn small(name: &str, interface: &str, code: &str) -> PathBuf {
    let folder = for_test(&format!("crate-{name}"));
    write(&folder, "a.nzi", interface);
    write(&folder, "a.nz", code);
    folder.canonicalize().unwrap()
}

#[test]
fn a_cargo_project_uses_it() {
    let folder = copy("tests/crate-for-rust", "project");
    [
        "pricing",
        "greeting",
        "network",
        "system",
        "tables",
        "problems",
        "constants",
        "hidden",
        "traits",
        "generic",
        "lanes",
    ]
    .iter()
    .for_each(|name| make(&folder, name));
    let app = folder.join("app");
    let (ok, said) = run("cargo", &app, &["test", "--offline", "--quiet"]);
    assert!(ok, "{said}");
    let silent = (true, String::new());
    // That formats the crates that were made too.
    assert_eq!(run("cargo", &app, &["fmt", "--all"]), silent);
    assert_eq!((check(&folder, "pricing"), check(&folder, "greeting")), (silent.clone(), silent.clone()));
    assert_eq!(run("cargo", &app, &["clippy", "--offline", "--quiet", "--all-targets", "--", "-Dwarnings"]), silent);
    assert_eq!(run("cargo", &folder.join("pricing"), &["clippy", "--offline", "--quiet", "--", "-Dwarnings"]), silent);
    assert_eq!(run("cargo", &folder.join("pricing"), &["doc", "--offline", "--quiet"]), silent);
}

/// What Rust code sees, without the bodies.
#[test]
fn it_shows_only_what_the_interface_lists() {
    let folder = copy("tests/crate-for-rust", "shown");
    make(&folder, "pricing");
    let lib = files(&folder, "pricing").remove(1);
    let shown = |line: &str| assert!(lib.contains(&format!("{line}\n")), "{line}\n\n{lib}");
    shown("//! Prices for a shop.");
    shown("/// The price of all of them.\npub fn total(items: &[Item]) -> u64 {");
    shown("pub fn find(items: &[Item], name: &str) -> Option<Item> {");
    shown("pub fn check(item: &Item) -> Result<(), Problem> {");
    shown("pub fn grow(xs: &mut Vec<u64>) {");
    shown("pub fn keep(items: &[Item], wanted: impl Fn(&Item) -> bool + Sync) -> Vec<Item> {");
    shown("    /// What the receipt calls it.\n    pub name: String,");
    shown("    pub inside: Option<Box<Parcel>>,");
    shown("pub struct Code(pub u32);");
    // An example in Nozomi isn't a test in Rust.
    shown("/// ```text\n/// assert find [] \"tea\" == None\n/// ```");
    assert!(!lib.contains("hidden") && !lib.contains("package") && !lib.contains("pub mod"), "{lib}");
}

#[test]
fn a_panic_can_be_caught() {
    let folder = copy("tests/crate-for-rust/stops", "stops");
    make(&folder, "stops");
    let app = folder.join("app");

    for more in [&[][..], &["--release"]] {
        let (ok, said) = run("cargo", &app, &[&["test", "--offline", "--quiet"], more].concat());
        assert!(ok, "{said}");
    }
}

/// Miri looks at each byte that a panic leaves behind.
#[test]
fn a_panic_leaves_memory_as_it_should_be() {
    let toolchains = run("rustup", Path::new("."), &["toolchain", "list"]).1;
    let nightly = toolchains.lines().filter_map(|l| l.split_whitespace().next()).filter(|n| n.starts_with("nightly"));
    let has_miri = |name: &&str| run("rustup", Path::new("."), &["which", "--toolchain", name, "miri"]).0;

    let Some(nightly) = nightly.into_iter().find(has_miri) else {
        eprintln!("skipped: Miri isn't installed");
        return;
    };

    let folder = copy("tests/crate-for-rust/stops", "miri");
    make(&folder, "stops");
    let miri = |test: &str| {
        let mut command = Command::new("rustup");
        command.args(["run", nightly, "cargo", "miri", "test", "--offline", "--quiet", "--test", "stops", "--", test]);
        // A panic in the middle of a change may leave memory that nobody frees.
        command.env("MIRIFLAGS", "-Zmiri-tree-borrows -Zmiri-num-cpus=4 -Zmiri-ignore-leaks");
        let out = command.current_dir(folder.join("app")).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success() && said.contains("1 passed"), "{test}: {said}");
    };

    // The first one builds it for all.
    miri("texts");
    let tests = [
        "vectors",
        "maps",
        "map_loops_and_sets",
        "the_library",
        "threads_that_share_a_map",
        "functions_that_stop",
        "what_was_changed_stays",
        "all_cores",
    ];
    std::thread::scope(|threads| tests.iter().for_each(|test| drop(threads.spawn(|| miri(test)))));
}

#[test]
fn it_says_why_not_on_32_bits() {
    let folder = small("bits", "val twice : u32 -> u32", "let twice n = n * 2");
    make(&folder, "a");
    let why = "this crate is from Nozomi, where a `usize` has 64 bits, so it can't run on a computer with 32 bits";
    assert!(files(&folder, "a")[2].contains(why));

    // Only with this target can Cargo say it.
    let (_, libraries) = run("rustc", &folder, &["--print", "target-libdir", "--target", "wasm32-unknown-unknown"]);

    if Path::new(libraries.trim()).is_dir() {
        let target = ["check", "--offline", "--target", "wasm32-unknown-unknown"];
        let (ok, said) = run("cargo", &folder.join("a"), &target);
        assert!(!ok && said.contains(&format!("error: {why}\n")) && said.contains("due to 1 previous error"), "{said}");
    }
}

#[test]
fn check_finds_an_older_crate() {
    let folder = small("check", "val twice : u32 -> u32\n", "let twice n = n * 2\n");
    let old = |file: &str| {
        let help = "run `nozomi build --crate a.nz -o a`";
        (false, format!("error: `a/{file}` isn't what `a.nz` makes now\n  = help: {help}\n"))
    };
    assert_eq!(check(&folder, "a"), old("Cargo.toml"));
    assert!(!folder.join("a").exists());
    make(&folder, "a");
    assert_eq!(check(&folder, "a"), (true, String::new()));

    // What doesn't change isn't written again, so Cargo has nothing to build.
    let written = || fs::metadata(folder.join("a/src/nozomi.rs")).unwrap().modified().unwrap();
    let before = written();
    make(&folder, "a");
    assert_eq!(written(), before);

    // Git on Windows can write lines this way.
    let lib = files(&folder, "a").remove(1);
    write(&folder, "a/src/lib.rs", &lib.replace('\n', "\r\n"));
    assert_eq!(check(&folder, "a"), (true, String::new()));

    write(&folder, "a.nz", "let twice n = n + n\n");
    assert_eq!(check(&folder, "a"), old("src/nozomi.rs"));
    write(&folder, "a.nzi", "/// Two of them.\nval twice : u32 -> u32\n");
    assert_eq!(check(&folder, "a"), old("src/lib.rs"));
    make(&folder, "a");
    assert_eq!(check(&folder, "a"), (true, String::new()));
}

/// So they can be committed, and `--check` works on another computer.
#[test]
fn the_files_are_the_same_everywhere() {
    let (one, two) = (copy("tests/crate-for-rust", "same-1"), copy("tests/crate-for-rust", "same-another-2"));
    let home = std::env::var("HOME").unwrap_or("no home".into());

    for (place, name) in [("", "pricing"), ("stops", "stops")] {
        let (one, two) = (one.join(place), two.join(place));
        make(&one, name);
        // From another folder, with whole paths.
        let (source, out) = (two.join(format!("{name}.nz")), two.join(name));
        let args = ["build", "--crate", source.to_str().unwrap(), "-o", out.to_str().unwrap()];
        assert_eq!(nozomi(&std::env::temp_dir(), &args), (true, String::new()));
        let made = files(&one, name);
        assert!(made == files(&two, name), "{name}");

        for text in &made {
            assert!(!text.contains(&home) && !text.contains("nozomi-crate-"), "{name}");
        }
    }

    let manifest = files(&one.join("stops"), "stops").remove(0);
    assert!(manifest.ends_with("\n[dependencies]\ntouchy = { path = \"../touchy\" }\n"), "{manifest}");
}

/// `examples/shop` has a program in Rust that uses a crate from Nozomi, and both know the
/// types of another crate.
#[test]
fn the_example_works() {
    let shop = copy("examples/shop", "shop");
    let pays = "bob    €480.00  with free shipping\neve      €7.95  with €4.95 for shipping\n".to_string();
    let checkout = || run("cargo", &shop, &["run", "--offline", "--quiet", "-p", "checkout", "orders.txt"]);
    // The crate is there already, perhaps from an older Nozomi.
    assert_eq!(checkout(), (true, pays.clone()));

    let args = ["build", "--crate", "pricing.nz", "-o", "../crates/pricing"];
    let silent = (true, String::new());
    assert_eq!(nozomi(&shop.join("pricing"), &args), silent);
    assert_eq!(nozomi(&shop.join("pricing"), &[&args[..], &["--check"]].concat()), silent);
    assert_eq!(checkout(), (true, pays));
    let clippy = ["clippy", "--offline", "--quiet", "--workspace", "--", "-Dwarnings"];
    assert_eq!(run("cargo", &shop, &clippy), silent);
}

#[test]
fn a_type_can_have_rust_derives() {
    let folder = copy("tests/crate-for-rust/derives", "derives");
    make(&folder, "settings");
    // Only the crates that the code uses, and the version of the package.
    let manifest = files(&folder, "settings").remove(0);
    assert!(manifest.contains("version = \"1.2.3\"\n"), "{manifest}");
    let crates = "[dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n";
    assert!(manifest.ends_with(crates), "{manifest}");
    let (ok, said) = run("cargo", &folder.join("app"), &["test", "--quiet"]);
    assert!(ok, "{said}");
}

/// The interface, the code, where the error is, and what it says.
const REFUSED: &[(&str, &str, &str, &str)] = &[
    (
        "val f<A, B> : A -> B -> A",
        "let f a _ = a",
        "a.nzi:1:1",
        "`f` can't be in a crate for Rust: it has more than one type parameter",
    ),
    (
        "struct Longest\n  n: u32\n\nval longest<T> : &Vector<T> -> usize",
        "let longest xs = xs.len",
        "a.nzi:4:1",
        "`longest` can't be in a crate for Rust: Rust gets a trait `Longest` with it, and there is another `Longest`",
    ),
    (
        "val total<T: Area> : &Vector<T> -> usize",
        "trait Area\n  val area : &self -> u32\n\nlet total xs = xs.len",
        "a.nzi:1:1",
        "`total` can't be in a crate for Rust: no type here has Area",
    ),
    ("struct Pair<T>\n  a: T", "", "a.nzi:1:1", "`Pair` can't be in a crate for Rust: it is generic"),
    ("trait Shape\n  val area : &self -> f64", "", "a.nzi:1:1", "`Shape` can't be in a crate for Rust: it is a trait"),
    (
        "struct P\n  x: u32\n\nimpl P\n  val twice : &self -> u32",
        "impl P\n  let twice &self = self.x * 2",
        "a.nzi:5:3",
        "`P.twice` can't be in a crate for Rust: it is a method",
    ),
    (
        "struct P\n  x: u32\n\nimpl Shape for P",
        "trait Shape\n  val area : &self -> u32\n\nimpl Shape for P\n  let area &self = self.x",
        "a.nzi:4:1",
        "`impl Shape for P` can't be in a crate for Rust: Rust doesn't have this trait",
    ),
    (
        "val f : u32 -> u32\nimpl Display for P",
        "struct P\n  x: u32\n\nimpl Display for P\n  let fmt &self = \"#{self.x}\"\n\nlet f x = x",
        "a.nzi:2:1",
        "`impl Display for P` can't be in a crate for Rust: `a.nzi` doesn't show the type `P`",
    ),
    (
        "struct P\n  x: u32\n\nimpl Clone for P",
        "impl Clone for P\n  let clone &self = P { x: self.x + 1 }",
        "a.nzi:4:1",
        "`impl Clone for P` can't be in a crate for Rust: Rust copies the fields that it sees itself",
    ),
    (
        "struct P\n\nimpl Iterator for P\n  type Item = u32",
        "struct P\n  x: u32\n\nimpl Iterator for P\n  type Item = u32\n  let next &mut self = Some self.x",
        "a.nzi:3:1",
        "`impl Iterator for P` can't be in a crate for Rust: Rust can't go over it yet",
    ),
    (
        "val load : String -> async String",
        "let async load path = path",
        "a.nzi:1:1",
        "`load` can't be in a crate for Rust: it is `async`",
    ),
    (
        "/// Runs it later.\nval keep : (u32 -> u32) -> u32",
        "struct Job\n  run: u32 -> u32\n\nlet keep run =\n  let job = Job { run }\n  (job.run) 1",
        "a.nzi:2:1",
        "`keep` can't be in a crate for Rust: it keeps a function that it is given",
    ),
    (
        "val adder : u32 -> (u32 -> u32)",
        "let adder n = fun x -> x + n",
        "a.nzi:1:1",
        "`adder` can't be in a crate for Rust: `(u32) -> u32` is a function, which can only be an argument",
    ),
    (
        "struct Job\n  run: u32 -> u32\n\nval go : &Job -> u32",
        "let go job = (job.run) 1",
        "a.nzi:1:1",
        "`Job` can't be in a crate for Rust: in its field `run`, `(u32) -> u32` is a function, which can only be an argument",
    ),
    (
        "val add : f32x4 -> f32x4",
        "let add x = x",
        "a.nzi:1:1",
        "`add` can't be in a crate for Rust: `f32x4` is a SIMD type, which Rust has only in its nightly version",
    ),
    (
        "val AGES : Map<String, u32>\nval ages : () -> u32",
        "const AGES: Map<String, u32> = Map.new\nlet ages () = 5",
        "a.nzi:1:1",
        "`AGES` can't be in a crate for Rust: Rust gets it as a function, and there is another `ages`",
    ),
    (
        "struct View\n\nval view : &String -> View",
        "struct View\n  text: &String\n\nlet view text = View { text }",
        "a.nzi:3:1",
        "`view` can't be in a crate for Rust: a value that Rust can keep has a borrow of its argument `text`",
    ),
    (
        "struct Rules\n\nval ban : &mut Rules -> &String -> ()",
        "struct Rules\n  checks: Vector<(&String -> bool)>\n\n\
         let ban (rules: &mut Rules) (text: &String) =\n  rules.checks.push (move fun other -> text != other)",
        "a.nzi:3:1",
        "`ban` can't be in a crate for Rust: a value that Rust can keep has a borrow of its argument `text`",
    ),
    (
        "struct Rules\n\nval change : (Rules -> Rules) -> Rules",
        "struct Rules\n  checks: Vector<(&String -> bool)>\n\nlet change by = by (Rules { checks: [] })",
        "a.nzi:3:1",
        "`change` can't be in a crate for Rust: it calls a function with a `Rules`, which has a function or a borrow in it",
    ),
    (
        "struct Handle\n\nval all : &Vector<Handle> -> usize",
        "struct Handle\n  n: u32\n\nimpl Drop for Handle\n  let drop &mut self = print self.n\n\n\
         let all (handles: &Vector<Handle>) = handles.len",
        "a.nzi:3:1",
        "`all` can't be in a crate for Rust: Rust and Nozomi each need their own `Vector<Handle>`, which can't be copied",
    ),
    (
        "val f : u32 -> Other",
        "struct Other\n  n: u32\n\nlet f n = Other { n }",
        "a.nzi:1:1",
        "`f` can't be in a crate for Rust: `a.nzi` doesn't show the type `Other`",
    ),
    (
        "val f : &Map<&String, u32> -> usize",
        "let f xs = xs.len",
        "a.nzi:1:1",
        "`f` can't be in a crate for Rust: there is a borrow inside another type, `&String`",
    ),
    (
        "val f : &Vector<&String> -> usize",
        "let f xs = xs.len",
        "a.nzi:1:1",
        "`f` can't be in a crate for Rust: there is a borrow inside another type, `&String`",
    ),
    ("mod inner", "", "a.nzi:1:1", "`inner` can't be in a crate for Rust: it is a module"),
    ("/// Nothing yet.", "", "a.nzi:1:1", "nothing is listed for Rust here"),
];

#[test]
fn it_says_what_rust_cannot_have() {
    let folder = small("refused", "", "");

    for (interface, code, place, message) in REFUSED {
        write(&folder, "a.nzi", interface);
        write(&folder, "a.nz", code);
        let (ok, said) = check(&folder, "a");
        assert!(
            !ok && said.starts_with(&format!("error[not-for-rust]: {message}\n --> {place}\n")),
            "{interface}\n{said}"
        );
        assert!(said.contains("  = help: ") && said.ends_with("\n1 error\n"), "{said}");
    }

    write(&folder, "a.nzi", "val each : &mut (u32 -> ()) -> ()");
    write(&folder, "a.nz", "let each act =\n  par for i in 0_u32..3_u32\n    act i");
    let (ok, said) = check(&folder, "a");
    assert!(!ok && said.contains("so it can't change things in Rust\n --> a.nzi:1:1\n"), "{said}");
    assert!(said.contains("= help: leave out the `&mut` in the `.nzi`"), "{said}");
}

#[test]
fn it_asks_for_what_it_needs() {
    let folder = small("needs", "val one : () -> u32", "let one () = 1");
    let refused = |args: &[&str], message: &str| {
        let (ok, said) = nozomi(&folder, &[&["build"], args].concat());
        assert!(!ok && said.starts_with(&format!("error: {message}")), "{args:?}\n{said}");
    };
    refused(
        &["--crate", "a.nz"],
        "`--crate` needs a file and a folder, as in `nozomi build --crate prices.nz -o ../prices`",
    );
    refused(&["--crate", "a.nz", "-o", "a", "--debug"], "`--debug` is for a program, and `--crate` makes none");
    refused(&["a.nz", "--check"], "`--check` is for `--crate`");
    refused(
        &["--crate", "a.nz", "-o", "my.crate"],
        "the crate gets the name of its folder, and `my.crate` can't be one",
    );
    refused(&["--crate", "a.nz", "-o", "match"], "the crate gets the name of its folder, and `match` can't be one");
    write(&folder, "b.nz", "let one () = 1");
    refused(&["--crate", "b.nz", "-o", "b"], "`b.nzi` has to list what Rust can use, and there is no such file");

    // A crate that somebody wrote stays as it is.
    write(&folder, "own/src/lib.rs", "pub fn mine() {}\n");
    refused(&["--crate", "a.nz", "-o", "own"], "`own/src/lib.rs` isn't from `nozomi build --crate`, and would be lost");
    assert!(!folder.join("own/Cargo.toml").exists());
    assert_eq!(fs::read_to_string(folder.join("own/src/lib.rs")).unwrap(), "pub fn mine() {}\n");
}

/// Nothing in the crate calls `main`: `build` can't compile it yet, which is fine, but a
/// mistake in it isn't.
#[test]
fn mistakes_in_what_it_leaves_out_are_errors() {
    let not_yet = "\n  let mut n: u32 = 0\n  let twice: Vector<(u32 -> ()) -> ()> = [fun f ->\n    f 1\n    f 2]\n  \
        for t in &twice\n    t fun x ->\n      n += x\n  print n\n";
    let folder = small("left-out", "val one : () -> u32", &format!("let one () = 1\n\nlet main () ={not_yet}"));
    make(&folder, "a");

    write(
        &folder,
        "a.nz",
        "let one () = 1\n\nlet main () =\n  let a = \"a\".clone\n  let b = a\n  print a\n  print b\n",
    );
    let (ok, said) = check(&folder, "a");
    assert!(!ok && said.starts_with("error[use-after-move]: `a` was moved"), "{said}");
}
