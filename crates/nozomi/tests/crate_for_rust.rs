//! `nozomi build --crate`: a Nozomi file as a crate that Rust code uses.
//! `tests/crate-for-rust` has two of those, and a Cargo project that calls them.

use nozomi_compiler::disk::{for_test, kept_for_test, run_new};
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
    copy_to(for_test(&format!("crate-{name}")), from)
}

fn copy_to(folder: PathBuf, from: &str) -> PathBuf {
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
    ["Cargo.toml", "src/lib.rs", "src/nozomi.rs", "src/runtime.rs"]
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
        "waits",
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
        "values_that_are_carried",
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

/// After an update of Nozomi, nobody has to look for a change in the `.nz`.
#[test]
fn check_knows_a_crate_of_another_nozomi() {
    let folder = small("maker", "val twice : u32 -> u32\n", "let twice n = n * 2\n");
    make(&folder, "a");
    let [manifest, _, code, _] = files(&folder, "a").try_into().unwrap();
    let version = concat!("[package.metadata.nozomi]\nversion = \"", env!("CARGO_PKG_VERSION"), "\"\n");
    assert!(manifest.contains(version), "{manifest}");

    // The same crate is good, whoever made it.
    write(&folder, "a/Cargo.toml", &manifest.replace(version, "[package.metadata.nozomi]\nversion = \"0.0.9\"\n"));
    assert_eq!(check(&folder, "a"), (true, String::new()));

    write(&folder, "a/src/nozomi.rs", &code.replace("nz", "nozomi"));
    let (ok, said) = check(&folder, "a");
    assert!(!ok && said.starts_with("error: `a` was made by another Nozomi, 0.0.9, and this one is "), "{said}");

    write(&folder, "a/Cargo.toml", &manifest.replace(version, ""));
    let (ok, said) = check(&folder, "a");
    assert!(!ok && said.starts_with("error: `a` was made by an older Nozomi, and this one is "), "{said}");
}

#[test]
fn it_says_where_it_is_from_and_what_it_is() {
    let folder = for_test("crate-about");
    write(&folder, "prices/src/a.nzi", "val one : () -> u32\n");
    write(&folder, "prices/src/a.nz", "let one () = 1\n");
    write(
        &folder,
        "prices/package.toml",
        "[package]\nname = \"prices\"\nversion = \"1.2.3\"\ndescription = \"What \\\"we\\\" ask\"\nlicense = \"MIT\" # ours\n\
         repository = \"https://example.com/prices\"\n",
    );
    let args = ["build", "--crate", "src/a.nz", "-o", "../crates/ours"];
    assert_eq!(nozomi(&folder.join("prices"), &args), (true, String::new()));
    let [manifest, lib, code, runtime] = files(&folder.join("crates"), "ours").try_into().unwrap();

    for text in [&manifest, &lib, &code, &runtime] {
        assert!(text.lines().next().unwrap().contains("`nozomi build --crate ../../prices/src/a.nz`"), "{text}");
    }

    let about = "version = \"1.2.3\"\nedition = \"2024\"\ndescription = \"What \\\"we\\\" ask\"\nlicense = \"MIT\"\n\
                 repository = \"https://example.com/prices\"\n";
    assert!(manifest.contains(about), "{manifest}");
    let (ok, said) = run("cargo", &folder.join("crates/ours"), &["check", "--offline"]);
    assert!(ok && !said.contains("warning"), "{said}");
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

/// Others read `examples/shop/crates/pricing` to see what a generated crate looks like.
/// Each change of the generated code makes it old, so this only has to pass before a release.
#[test]
#[ignore]
fn the_crate_of_the_example_is_the_newest() {
    let folder = copy("examples/shop", "newest").join("pricing");
    let said = nozomi(&folder, &["build", "--crate", "pricing.nz", "-o", "../crates/pricing", "--check"]);
    let help = "run `nozomi build --crate pricing.nz -o ../crates/pricing` in `examples/shop/pricing`, and commit it";
    assert_eq!(said, (true, String::new()), "{help}");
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
    let folder = copy_to(kept_for_test("crate-derives"), "tests/crate-for-rust/derives");
    make(&folder, "settings");
    // Only the crates that the code uses, and the version of the package.
    let manifest = files(&folder, "settings").remove(0);
    assert!(manifest.contains("version = \"1.2.3\"\n"), "{manifest}");
    let crates =
        "[dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\nthiserror = \"2\"\n";
    assert!(manifest.ends_with(crates), "{manifest}");
    let (ok, said) = run("cargo", &folder.join("app"), &["test", "--quiet"]);
    assert!(ok, "{said}");
}

/// Functions that wait, also with the Tokio of the program that calls them.
#[test]
fn rust_can_wait_for_it() {
    let folder = copy_to(kept_for_test("crate-awaited"), "tests/crate-for-rust/awaited");
    make(&folder, "teas");
    let (ok, said) = run("cargo", &folder.join("app"), &["test", "--quiet"]);
    assert!(ok, "{said}");
}

#[test]
fn a_type_can_have_a_trait_of_a_crate() {
    let folder = copy_to(kept_for_test("crate-traits"), "tests/crate-for-rust/rules");
    make(&folder, "rules");
    assert_eq!(check(&folder, "rules"), (true, String::new()));
    let (ok, said) = run("cargo", &folder.join("app"), &["test", "--quiet"]);
    assert!(ok, "{said}");
}

/// The interface, the code, where the error is, and what it says.
const REFUSED: &[(&str, &str, &str, &str)] = &[
    (
        "val f<A, B, C> : A -> B -> C -> A",
        "let f a _ _ = a",
        "a.nzi:1:1",
        "`f` can't be in a crate for Rust: its type parameters make too many combinations for Rust",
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
    (
        "struct Pair<T>",
        "struct Pair<T>\n  a: T",
        "a.nzi:1:1",
        "`Pair` can't be in a crate for Rust: it is generic and hides its fields",
    ),
    (
        "struct Phantom<T>\n  x: u32",
        "",
        "a.nzi:1:1",
        "`Phantom` can't be in a crate for Rust: its type parameter `T` isn't used in any field",
    ),
    ("trait Shape\n  val area : &self -> f64", "", "a.nzi:1:1", "`Shape` can't be in a crate for Rust: it is a trait"),
    (
        "impl P\n  val twice : &self -> u32",
        "struct P\n  x: u32\n\nimpl P\n  let twice &self = self.x * 2",
        "a.nzi:2:3",
        "`P.twice` can't be in a crate for Rust: `a.nzi` doesn't show the type `P`",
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
        "val load<T> : T -> async T",
        "let async load path = path",
        "a.nzi:1:1",
        "`load` can't be in a crate for Rust: it is `async`, and has type parameters",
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
    (
        "use Rust.std.collections.VecDeque\nuse Rust.std.path.PathBuf\n\nval f : &VecDeque<PathBuf> -> usize",
        "let f xs = xs.len",
        "a.nzi:4:1",
        "`f` can't be in a crate for Rust: a type with `Rust.std.path.PathBuf` in it can't go there yet",
    ),
    (
        "val f : &Vector<String> -> Lazy<&String>",
        "let f xs = xs.lazy",
        "a.nzi:1:1",
        "`f` can't be in a crate for Rust: a `Lazy<&String>` can't cross yet",
    ),
    (
        "val f : Lazy<u32> -> u32",
        "let f xs = xs.sum",
        "a.nzi:1:1",
        "`f` can't be in a crate for Rust: a `Lazy<u32>` can't cross yet",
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

/// The library's `Error` goes to a function of a crate, a type has a `Default` that only Rust asks for,
/// and a function hands on the future of another one.
#[test]
fn it_has_what_rust_needs_inside() {
    let folder = small(
        "inside",
        "struct Config deriving Debug\n  percent: u64\n\nimpl Default for Config\n\nval first : () -> Config\n\
         val load : &str -> Result<String, String>\nval later : &str -> async Result<Config, String>",
        "use Rust.said.Said\n\nmod Inner\n\nimpl Default for Config\n  let default () = Config { percent: 50 }\n\n\
         let first () : Config = Rust.said.usual\n\nlet load (path: &str) : Result<String, String> =\n  \
         (Fs.read path).said \"no settings\"\n\nlet later path =\n  \
         if path == \"usual\" then return Inner.later \"a\"\n  let name = path.trim\n  Inner.later name",
    );
    write(
        &folder,
        "inner.nz",
        "use Crate.Config\n\nlet async later (path: &str) : Result<Config, String> =\n  \
         fail \"no path\" if path.is_empty\n  Ok Config { percent: 7 }\n",
    );
    write(&folder, "package.toml", "[package]\nname = \"a\"\n\n[rust]\nsaid = { path = \"said\" }\n");
    write(&folder, "said/Cargo.toml", "[package]\nname = \"said\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    let said = "pub trait Said<T> { fn said(self, text: &str) -> Result<T, String>; }\n\
                impl<T, E: std::error::Error> Said<T> for Result<T, E> {\n    \
                fn said(self, text: &str) -> Result<T, String> { self.map_err(|e| format!(\"{text}: {e}\")) }\n}\n\
                pub fn usual<T: Default>() -> T { T::default() }\n";
    write(&folder, "said/src/lib.rs", said);
    make(&folder, "a");
    let shown = &files(&folder, "a")[1];
    assert!(shown.contains("pub async fn later("), "{shown}");
    // The `Error` of the library is only there for the code inside.
    assert!(shown.contains("pub(crate) struct Error") && !shown.contains("pub struct Error"), "{shown}");

    // Without its line, Rust doesn't know of the `impl`.
    let listed = fs::read_to_string(folder.join("a.nzi")).unwrap();
    write(&folder, "a.nzi", &listed.replace("impl Default for Config\n\n", ""));
    let (ok, said) = check(&folder, "a");
    let message = "Rust needs the `Default` of `Config` here, and the interface doesn't list it";
    assert!(!ok && said.contains(&format!("error[not-for-rust]: {message}\n")), "{said}");
    assert!(said.contains("= help: write `impl Default for Config` in the `.nzi`\n"), "{said}");
}

/// What one file shows Rust is all in its own `.nzi`.
#[test]
fn it_says_where_a_type_of_another_module_has_to_be() {
    let folder = small(
        "of-a-module",
        "val cents : &Config.Config -> u64",
        "mod Config\n\nlet cents (c: &Config.Config) = c.cents",
    );
    write(&folder, "config.nz", "struct Config\n  cents: u64\n");
    let (ok, said) = check(&folder, "a");
    let help =
        "a crate for Rust has only the types that are written in `a.nzi`: move `Config` from the module `Config` to it";
    assert!(!ok && said.contains(&format!("= help: {help}\n")), "{said}");

    write(&folder, "a.nzi", "struct Config\n  cents: u64\n\nval cents : &Config -> u64");
    write(&folder, "a.nz", "mod Config\n\nlet cents (c: &Config) = c.cents");
    let (ok, said) = check(&folder, "a");
    let help = "give the module another name, and its file `config.nz` too";
    assert!(!ok && said.contains("]: the module `Config` has the name of something else in this file\n"), "{said}");
    assert!(said.contains(&format!("= help: {help}\n")) && said.ends_with("\n1 error\n"), "{said}");
}

#[test]
fn it_says_which_traits_a_type_cannot_have_there() {
    let folder = copy_to(kept_for_test("crate-refused-traits"), "tests/crate-for-rust/rules");
    let says = |interface: &str, code: &str, message: &str| {
        write(&folder, "a.nzi", interface);
        write(&folder, "a.nz", code);
        let (ok, said) = check(&folder, "a");
        assert!(!ok && said.starts_with(&format!("error[not-for-rust]: {message}\n")), "{interface}\n{said}");
        said
    };

    let limit = "struct Limit\n  most: i64\n\n";
    let refuses = "  let refuses &self entry sum = None\n";

    let said = says(
        &format!("{limit}impl Rule for Limit\n"),
        &format!("use Rust.tally_core.Rule\n\nimpl Rule for Limit\n{refuses}  let label &self = \"a limit\"\n"),
        "`impl Rule for Limit` can't be in a crate for Rust: `label` returns a borrow, and Rust has a copy of the value\n \
         --> a.nz:5:3",
    );
    assert!(
        said.contains("= help: leave out the fields of `Limit` in `a.nzi`, and Rust has the value itself\n"),
        "{said}"
    );
    assert!(said.ends_with("\n1 error\n"), "{said}");

    says(
        "use Rust.tally_core.Ledger\n\nstruct Book\n  ledger: Ledger\n\nimpl Rule for Book\n",
        &format!("use Rust.tally_core.Rule\n\nimpl Rule for Book\n{refuses}"),
        "`impl Rule for Book` can't be in a crate for Rust: Rust and Nozomi each need their own `Book`, which can't be \
         copied\n --> a.nz:4:3",
    );

    let report = |line: &str| {
        format!("impl Report for Limit\n  type Line = Row\n\n  let line &self entry = Row {{ n: 1 }}\n\n{line}\n")
    };
    let row = "impl Display for Row\n  let fmt &self = \"row\"";
    says(
        &format!("{limit}impl Report for Limit\n"),
        &format!("use Rust.tally_core.Report\n\nstruct Row\n  n: u32\n\n{}", report(row)),
        "`impl Report for Limit` can't be in a crate for Rust: in its type `Line`, `a.nzi` doesn't show the type `Row`\n \
         --> a.nz:6:1",
    );
    let said = says(
        &format!("struct Row\n  n: u32\n\n{limit}impl Report for Limit\n"),
        &format!("use Rust.tally_core.Report\n\n{}", report(row)),
        "`impl Report for Limit` can't be in a crate for Rust: it needs `impl Display for Row`, which `a.nzi` doesn't \
         list\n --> a.nz:3:1",
    );
    assert!(said.contains("= help: list that one too\n"), "{said}");

    says(
        "val one : () -> u32\n\nimpl Rule for Limit\n",
        &format!("use Rust.tally_core.Rule\n\n{limit}impl Rule for Limit\n{refuses}\nlet one () = 1\n"),
        "`impl Rule for Limit` can't be in a crate for Rust: `a.nzi` doesn't show the type `Limit`\n --> a.nzi:3:1",
    );
    says(
        "struct Grid<T>\n  cells: Vector<T>\n\nimpl Display for Grid<T>\n",
        "impl Display for Grid<T>\n  let fmt &self = \"a grid\"\n",
        "`impl Display for Grid<T>` can't be in a crate for Rust: `Grid` has type parameters\n --> a.nzi:4:1",
    );

    // It is in Rust anyway, and the `.nzi` doesn't say so.
    let said = says(
        "struct Grid<T>\n  cells: Vector<T>\n\nval grid : i64 -> Grid<i64>\n",
        &format!("use Rust.tally_core.Rule\n\nimpl Rule for Grid<T>\n{refuses}\nlet grid n = Grid {{ cells: [n] }}\n"),
        "`impl Rule for Grid<T>` can't be in a crate for Rust: `Grid` has type parameters\n --> a.nz:3:1",
    );
    assert!(said.ends_with("\n1 error\n"), "{said}");
}

/// Rust can go on with an `async` function on another thread, where Nozomi's own tasks aren't.
#[test]
fn it_says_what_an_async_function_cannot_do_there() {
    let folder = copy_to(kept_for_test("crate-awaited-errors"), "tests/crate-for-rust/awaited");
    let says = |interface: &str, code: &str, parts: &[&str]| {
        write(&folder, "a.nzi", interface);
        write(&folder, "a.nz", code);
        let (ok, said) = check(&folder, "a");
        assert!(!ok && said.ends_with("\n1 error\n"), "{said}");
        parts.iter().for_each(|part| assert!(said.contains(part), "{part}\n\n{said}"));
    };

    says(
        "val load : &Vector<String> -> async ()",
        "let async one (name: &String) = print name\n\nlet async all names =\n  \
         await Task.scope fun tasks ->\n    for name in names\n      tasks.spawn (one name)\n\n\
         let async load names = await all names\n",
        &[
            "error[wait-in-handler]: `Task.scope` can't be awaited in a function that a Rust crate runs\n --> a.nz:4:9\n",
            "= note: a.nzi:1:1: this gives `load` to Rust, which can run it on any thread\n",
            "= help: wait for a few at once with `join` or `try_join`, or for one after the other in a loop\n",
        ],
    );
    says(
        "val load : () -> async u32",
        "use Rust.std.rc.Rc\n\nlet async load () =\n  let name = Rc.new 5u32\n  \
         _ = await Time.sleep (millis 1)\n  *name\n",
        &["error[data-race]: `name` can't be held during this `await`: a `Rust.std.rc.Rc<u32>` stays on the thread"],
    );
    says(
        "use Rust.std.rc.Rc\n\nval load : Rc<u32> -> async u32",
        "use Rust.std.rc.Rc\n\nlet async load name = *name\n",
        &[
            "error[not-for-rust]: `load` can't be in a crate for Rust: it is `async`, and a `Rust.std.rc.Rc<u32>` \
             stays on the thread that made it\n --> a.nzi:3:1\n",
            "= help: take a value that can go to another thread",
        ],
    );
    says(
        "val load : u32 -> async u32",
        "let async load n =\n  if n == 0 then 0 else await load (n - 1)\n",
        &["error[wait-in-handler]: `load`, which calls itself, can't be awaited in a function that a Rust crate runs"],
    );
}

#[test]
fn only_the_package_has_to_name_tokio() {
    let code = "let async nap () =\n  _ = await Time.sleep (millis 1)\n";
    let folder = small("nap", "val nap : () -> async ()\n", code);
    let make = || nozomi(&folder, &["build", "--crate", "a.nz", "-o", "nap"]);
    let (ok, said) = make();
    let help =
        "it needs the clock of Tokio there, and no crate of this program has it. Add `tokio = \"1\"` to `[rust]`";
    assert!(
        !ok && said.contains("error[wait-in-handler]: `Time.sleep` can't be awaited") && said.contains(help),
        "{said}"
    );

    write(&folder, "package.toml", "[package]\nname = \"naps\"\nversion = \"0.1.0\"\n\n[rust]\ntokio = \"1\"\n");
    let (ok, said) = make();
    assert!(ok, "{said}");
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
    refused(&["a.nz", "--depfile", "a.d"], "`--depfile` is for `--crate`");
    refused(&["--crate", "a.nz", "-o", "a", "--depfile"], "`--depfile` needs a file path");

    // Building a submodule directly as a crate points to its nested folder and suggests `lib.nz`.
    write(&folder, "check.nzi", "val one : () -> u32\n");
    write(&folder, "check.nz", "mod Sub\n\nlet one () : u32 = Sub.one\n");
    write(&folder, "check/sub.nz", "let one () : u32 = 1\n");
    let (ok, said) = nozomi(&folder, &["build", "--crate", "check.nz", "-o", "out"]);
    assert!(!ok && said.contains("missing-module") && said.contains("lib.nz"), "{said}");
}

fn run_timed(program: &str, folder: &Path, args: &[&str], env: &[(&str, &str)]) -> (bool, String) {
    let mut command = Command::new(program);
    command.args(args).current_dir(folder).env_remove("RUSTUP_TOOLCHAIN").envs(env.iter().copied());
    let out = run_new(&mut command).unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

/// Neither its versions nor its warnings are about the generated crate.
#[test]
fn it_changes_nothing_for_its_workspace() {
    let folder = small("in-workspace", "val one : () -> u32", "let one () = 1\n");
    make(&folder, "a");
    write(
        &folder,
        "Cargo.toml",
        "[workspace]\nresolver = \"3\"\nmembers = [\"a\"]\n\n[workspace.lints.rust]\nunused = \"deny\"\n",
    );
    let (ok, said) = run("cargo", &folder, &["check", "--offline"]);
    assert!(ok && !said.contains("warning"), "{said}");

    // Cargo takes older versions of every crate for the oldest Rust that one of them names.
    let (_, about) = run("cargo", &folder, &["metadata", "--offline", "--no-deps", "--format-version", "1"]);
    assert!(about.contains("\"rust_version\":null"), "{about}");
}

#[test]
fn depfile_lists_all_inputs_escapes_paths_and_writes_on_error() {
    let base = for_test("crate-depfile");
    // Folder with spaces, `#` and `$` to test Makefile escaping.
    let folder = base.join("my dir #1 $pkg");
    fs::create_dir_all(&folder).unwrap();

    // A local package that the main package uses.
    write(&folder, "shared/package.toml", "[package]\nname = \"shared\"\nversion = \"0.1.0\"\n");
    write(&folder, "shared/src/lib.nzi", "val bonus : () -> u32\n");
    write(&folder, "shared/src/lib.nz", "let bonus () : u32 = 5\n");

    // Main package: pricing.nz -> rates.nz -> tax.nz, plus shared package.
    write(
        &folder,
        "app/package.toml",
        "[package]\nname = \"pricing\"\nversion = \"0.1.0\"\n\n[dependencies]\nshared = { path = \"../shared\" }\n",
    );
    write(&folder, "app/pricing.nzi", "val price : u32 -> u32\n");
    write(
        &folder,
        "app/pricing.nz",
        "mod Rates\nuse Shared.bonus\n\nlet price (n: u32) : u32 = Rates.total n + bonus\n",
    );
    write(&folder, "app/rates.nz", "mod Tax\n\nlet total (n: u32) : u32 = n + Tax.vat n\n");
    write(&folder, "app/rates/tax.nz", "let vat (n: u32) : u32 = n / 10\n");

    let depfile = folder.join("out/pricing.d");
    let (ok, said) = run_timed(
        env!("CARGO_BIN_EXE_nozomi"),
        &folder.join("app"),
        &["build", "--crate", "pricing.nz", "-o", "../crates/pricing", "--depfile", depfile.to_str().unwrap()],
        &[],
    );
    assert!(ok, "{said}");

    let content = fs::read_to_string(&depfile).unwrap();
    // Escaped spaces, `#` and `$` in paths.
    assert!(content.contains("my\\ dir\\ \\#1\\ $$pkg"), "{content}");
    for expected in [
        "app/pricing.nz",
        "app/pricing.nzi",
        "app/rates.nz",
        "app/rates/tax.nz",
        "app/package.toml",
        "shared/src/lib.nz",
        "shared/src/lib.nzi",
        "shared/package.toml",
    ] {
        assert!(content.contains(expected), "missing {expected} in:\n{content}");
    }
    assert!(!content.contains("std/"), "std files must not be in depfile:\n{content}");

    // On error, the depfile is still written with everything read until the error.
    fs::remove_file(&depfile).unwrap();
    write(&folder, "app/rates/tax.nz", "let vat (n: u32) : u32 = \"not a number\"\n");
    let (ok, _said) = run_timed(
        env!("CARGO_BIN_EXE_nozomi"),
        &folder.join("app"),
        &["build", "--crate", "pricing.nz", "-o", "../crates/pricing", "--depfile", depfile.to_str().unwrap()],
        &[],
    );
    assert!(!ok);
    let err_content = fs::read_to_string(&depfile).unwrap();
    assert!(err_content.contains("app/rates/tax.nz"), "{err_content}");
    assert!(err_content.contains("app/pricing.nz"), "{err_content}");
    assert!(err_content.contains("app/package.toml"), "{err_content}");
}

#[test]
fn cargo_build_rs_rebuilds_only_when_nozomi_inputs_change() {
    let folder = for_test("crate-cargo-build-rs");
    // A `Duration` and a `Set` bring code of the library that is in no file, and `tariffs` is Rust.
    write(
        &folder,
        "nz/pricing.nzi",
        "val price : u32 -> u32\nval pause : u64 -> Duration\nval kinds : () -> Set<u32>\n",
    );
    let pricing = |mods: &str, price: &str| {
        format!(
            "{mods}\nuse Rust.tariffs.Tariff\n\nlet price (n: u32) : u32 = {price}\n\nlet pause n = secs n\n\n\
             let kinds () = [(Tariff.new 7).percent].to_set\n"
        )
    };
    write(&folder, "nz/pricing.nz", &pricing("mod Rates", "Rates.total n"));
    write(&folder, "nz/rates.nz", "mod Tax\n\nlet total (n: u32) : u32 = n + Tax.vat n\n");
    write(
        &folder,
        "nz/package.toml",
        "[package]\nname = \"pricing\"\nversion = \"0.1.0\"\n\n[rust]\ntariffs = { path = \"../crates/tariffs\" }\n",
    );
    write(&folder, "Cargo.toml", "[workspace]\nresolver = \"3\"\nmembers = [\"crates/*\"]\n");
    write(
        &folder,
        "crates/tariffs/Cargo.toml",
        "[package]\nname = \"tariffs\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    let tariffs = |field: &str| {
        format!(
            "pub struct Tariff {{\n    pub {field}: u32,\n}}\n\nimpl Tariff {{\n    pub fn new({field}: u32) -> Self {{\n        \
             Tariff {{ {field} }}\n    }}\n}}\n"
        )
    };
    write(&folder, "crates/tariffs/src/lib.rs", &tariffs("percent"));
    write(&folder, "nz/rates/tax.nz", "let vat (n: u32) : u32 = n / 10\n");

    // Initial crate generation (as documented).
    let (ok, said) = run_timed(
        env!("CARGO_BIN_EXE_nozomi"),
        &folder.join("nz"),
        &["build", "--crate", "pricing.nz", "-o", "../crates/pricing"],
        &[],
    );
    assert!(ok, "{said}");

    // Documented build.rs inside crates/pricing.
    let build_rs = r#"use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let nozomi = env::var_os("NOZOMI").unwrap_or_else(|| "nozomi".into());
    let depfile = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("pricing.d");
    println!("cargo::rerun-if-env-changed=NOZOMI");

    let status = Command::new(&nozomi)
        .args(["build", "--crate", "../../nz/pricing.nz", "-o", ".", "--depfile"])
        .arg(&depfile)
        .status()
        .unwrap_or_else(|e| {
            panic!(
                "cannot run `{}` ({e}): install Nozomi or set NOZOMI to its path",
                PathBuf::from(&nozomi).display()
            )
        });

    if let Ok(deps) = std::fs::read_to_string(&depfile) {
        emit_deps(&deps);
    }
    if !status.success() {
        panic!("`nozomi build --crate` failed");
    }
}

fn emit_deps(deps: &str) {
    let Some((_, list)) = deps.split_once(": ") else { return };
    let mut path = String::new();
    let mut chars = list.trim_end().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if matches!(chars.peek(), Some(' ' | '#')) => path.push(chars.next().unwrap()),
            '$' if chars.peek() == Some(&'$') => {
                chars.next();
                path.push('$');
            }
            ' ' => {
                if !path.is_empty() {
                    println!("cargo::rerun-if-changed={path}");
                    path.clear();
                }
            }
            c => path.push(c),
        }
    }
    if !path.is_empty() {
        println!("cargo::rerun-if-changed={path}");
    }
}
"#;
    write(&folder, "crates/pricing/build.rs", build_rs);
    write(
        &folder,
        "crates/app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\npricing = { path = \"../pricing\" }\n",
    );
    write(
        &folder,
        "crates/app/src/lib.rs",
        "#[test]\nfn computes_price() {\n    let got = pricing::price(100);\n    assert_eq!(got, std::env::var(\"WANT\").unwrap().parse::<u32>().unwrap());\n}\n",
    );

    let bin = env!("CARGO_BIN_EXE_nozomi");
    let cargo_test = |want: &str, nozomi_bin: &str| {
        run_timed("cargo", &folder, &["test", "--offline", "-p", "app"], &[("NOZOMI", nozomi_bin), ("WANT", want)])
    };

    // 1. First build succeeds with tax = 10 -> 110.
    let (ok, said) = cargo_test("110", bin);
    assert!(ok && said.contains("Compiling pricing"), "{said}");

    // 2. Nothing changed -> zero recompilation.
    let (ok, said) = cargo_test("110", bin);
    assert!(ok, "{said}");
    assert!(!said.contains("Compiling pricing") && !said.contains("Compiling app"), "unexpected recompile:\n{said}");

    // `nozomi update` writes other versions of the crates there.
    std::thread::sleep(std::time::Duration::from_millis(50));
    write(&folder, "nz/package.lock", &fs::read_to_string(folder.join("nz/package.lock")).unwrap());
    let (ok, said) = cargo_test("110", bin);
    assert!(ok && said.contains("Compiling pricing"), "{said}");

    // 3. Change in a transitive module (pricing -> rates -> tax) is noticed.
    std::thread::sleep(std::time::Duration::from_millis(50));
    write(&folder, "nz/rates/tax.nz", "let vat (n: u32) : u32 = n / 5\n");
    let (ok, said) = cargo_test("120", bin);
    assert!(ok && said.contains("Compiling pricing"), "{said}");

    // 4. Adding a new module is noticed, and later edits to that new module are noticed too.
    std::thread::sleep(std::time::Duration::from_millis(50));
    write(&folder, "nz/extra.nz", "let fee () : u32 = 3\n");
    write(&folder, "nz/pricing.nz", &pricing("mod Rates\nmod Extra", "Rates.total n + Extra.fee"));
    let (ok, said) = cargo_test("123", bin);
    assert!(ok && said.contains("Compiling pricing"), "{said}");

    std::thread::sleep(std::time::Duration::from_millis(50));
    write(&folder, "nz/extra.nz", "let fee () : u32 = 7\n");
    let (ok, said) = cargo_test("127", bin);
    assert!(ok && said.contains("Compiling pricing"), "{said}");

    // 5. An error in a module fails Cargo, and repairing it succeeds.
    std::thread::sleep(std::time::Duration::from_millis(50));
    write(&folder, "nz/extra.nz", "let fee () : u32 = \"broken\"\n");
    let (ok, said) = cargo_test("127", bin);
    assert!(!ok, "expected failure on broken Nozomi file:\n{said}");

    std::thread::sleep(std::time::Duration::from_millis(50));
    write(&folder, "nz/extra.nz", "let fee () : u32 = 9\n");
    let (ok, said) = cargo_test("129", bin);
    assert!(ok && said.contains("Compiling pricing"), "{said}");

    // 6. A change in a Rust crate that the Nozomi file uses is an error at the line of that file.
    std::thread::sleep(std::time::Duration::from_millis(50));
    write(&folder, "crates/tariffs/src/lib.rs", &tariffs("rate"));
    let (ok, said) = cargo_test("129", bin);
    assert!(!ok && said.contains("pricing.nz:9:") && !said.contains("src/nozomi.rs"), "{said}");

    std::thread::sleep(std::time::Duration::from_millis(50));
    write(&folder, "crates/tariffs/src/lib.rs", &tariffs("percent"));
    let (ok, said) = cargo_test("129", bin);
    assert!(ok, "{said}");
    let (ok, said) = cargo_test("129", bin);
    assert!(ok && !said.contains("Compiling"), "{said}");

    // 7. Missing `nozomi` binary gives a clear install message.
    let (ok, said) = cargo_test("129", "/no/such/nozomi-binary");
    assert!(!ok && said.contains("install Nozomi"), "{said}");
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

#[test]
fn methods_work_and_misuse_fails_to_compile() {
    let folder = for_test("crate-methods");
    write(
        &folder,
        "shop.nzi",
        "\
enum Problem deriving Eq
  | TooHigh

impl Display for Problem

struct Order
  name: String
  cents: u64

impl Order
  /// Creates an order.
  val new : &String -> u64 -> Order
  val total : &self -> u64
  val discount : &mut self -> u64 -> ()
  val add_fees : &mut self -> &Vector<u64> -> ()
  val charge : &self -> u64 -> Result<u64, Problem>
  val into_name : self -> String

struct Point deriving Copy
  x: u32
  y: u32

impl Point
  val sum : &self -> u32

struct Counter

impl Counter
  val new : () -> Counter
  val add : &mut self -> u64 -> ()
  val value : &self -> u64
",
    );
    write(
        &folder,
        "shop.nz",
        "\
impl Display for Problem
  let fmt &self =
    match self with
      | .TooHigh -> \"too high\"

impl Order
  let new (name: &String) (cents: u64) = Order { name: name.clone, cents }
  let total &self = self.cents
  let discount &mut self (amount: u64) =
    self.cents = if amount >= self.cents then 0 else self.cents - amount
  let add_fees &mut self (fees: &Vector<u64>) =
    for fee in fees
      self.cents += fee
  let charge &self (limit: u64) : Result<u64, Problem> =
    fail .TooHigh if self.cents > limit
    Ok self.cents
  let into_name self = self.name

impl Point
  let sum &self = self.x + self.y

struct Counter
  n: u64

impl Counter
  let new () = Counter { n: 0 }
  let add &mut self (by: u64) =
    self.n += by
  let value &self = self.n
",
    );
    make(&folder, "shop");
    let code = fs::read_to_string(folder.join("shop/src/lib.rs")).unwrap();
    assert!(code.contains("/// Creates an order.\n"), "{code}");

    write(
        &folder,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nshop = { path = \"../shop\" }\n",
    );
    write(
        &folder,
        "app/src/lib.rs",
        r#"#[test]
fn calls_all_method_kinds() {
    let mut order = shop::Order::new("tea", 250);
    assert_eq!(order.total(), 250);
    order.discount(50);
    order.add_fees(&[10, 20]);
    assert_eq!(order.total(), 230);
    assert_eq!(order.charge(300), Ok(230));
    let err: Box<dyn std::error::Error> = Box::new(order.charge(100).unwrap_err());
    assert_eq!(err.to_string(), "too high");
    assert_eq!(order.into_name(), "tea");

    let p = shop::Point { x: 3, y: 4 };
    assert_eq!(p.sum(), 7);

    let mut c = shop::Counter::new();
    c.add(5);
    c.add(7);
    assert_eq!(c.value(), 12);
}
"#,
    );

    let (ok, said) = run("cargo", &folder.join("app"), &["test", "--offline", "--quiet"]);
    assert!(ok, "{said}");

    // Misuse from Rust must fail to compile.
    for (name, bad) in [
        (
            "use_after_move",
            "fn f() { let o = shop::Order::new(\"tea\", 10); let _ = o.into_name(); let _ = o.total(); }",
        ),
        ("mut_on_immut", "fn f() { let o = shop::Order::new(\"tea\", 10); o.discount(1); }"),
        (
            "overlap_borrow",
            "fn f() { let mut o = shop::Order::new(\"tea\", 10); let r = &o; o.discount(1); let _ = r.total(); }",
        ),
    ] {
        write(&folder, "app/src/bad.rs", bad);
        write(&folder, "app/src/lib.rs", "mod bad;\n");
        let (ok, said) = run("cargo", &folder.join("app"), &["check", "--offline"]);
        assert!(!ok, "{name} unexpectedly compiled:\n{said}");
    }
}

#[test]
fn multi_param_generic_functions_work_and_misuse_fails() {
    let folder = for_test("crate-multi-param");
    write(
        &folder,
        "pairs.nzi",
        "\
struct Tag deriving Clone, Eq
  id: u32

val pair<A, B> : A -> B -> (A, B)
val first_pair<A, B> : &Vector<A> -> &Vector<B> -> (A, B)?
",
    );
    write(
        &folder,
        "pairs.nz",
        "\
let pair a b = (a, b)

let first_pair xs ys =
  let a = try xs.first
  let b = try ys.first
  Some (a.clone, b.clone)
",
    );
    make(&folder, "pairs");

    write(
        &folder,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\npairs = { path = \"../pairs\" }\n",
    );
    write(
        &folder,
        "app/src/lib.rs",
        r#"#[test]
fn calls_multi_param_generics() {
    assert_eq!(pairs::pair(7u32, "hi".to_string()), (7u32, "hi".to_string()));
    assert_eq!(pairs::pair(pairs::Tag { id: 1 }, true), (pairs::Tag { id: 1 }, true));
    assert_eq!(
        pairs::first_pair(&[1u32, 2], &["a".to_string()]),
        Some((1u32, "a".to_string()))
    );
    assert_eq!(pairs::first_pair::<u32, String>(&[], &[]), None);
}
"#,
    );

    let (ok, said) = run("cargo", &folder.join("app"), &["test", "--offline", "--quiet"]);
    assert!(ok, "{said}");

    // Passing a borrowed reference for an owned type parameter must not compile.
    write(&folder, "app/src/bad.rs", "fn f() { let x = 1u32; let _ = pairs::pair(&x, 2u32); }\n");
    write(&folder, "app/src/lib.rs", "mod bad;\n");
    let (ok, said) = run("cargo", &folder.join("app"), &["check", "--offline"]);
    assert!(!ok, "borrowed arg unexpectedly compiled:\n{said}");
}

#[test]
fn generic_types_work_and_misuse_fails_to_compile() {
    let folder = for_test("crate-generic-types");
    write(
        &folder,
        "grids.nzi",
        "\
struct Grid<T> deriving Clone, Eq
  width: usize
  cells: Vector<T>

enum Boxed<T> deriving Clone, Eq
  | One T
  | Empty

val make_grid : usize -> Vector<u32> -> Grid<u32>
val grid_len : &Grid<u32> -> usize
val first_cell<T> : &Grid<T> -> T?
val wrap : String -> Boxed<String>
val unwrap_or : &Boxed<String> -> &String -> String
",
    );
    write(
        &folder,
        "grids.nz",
        "\
let make_grid (width: usize) (cells: Vector<u32>) = Grid { width, cells }
let grid_len (g: &Grid<u32>) = g.cells.len
let first_cell g = g.cells.first.map .clone
let wrap (s: String) = Boxed.One s
let unwrap_or (b: &Boxed<String>) (fallback: &String) =
  match b with
    | .One s -> s.clone
    | .Empty -> fallback.clone
",
    );
    make(&folder, "grids");

    write(
        &folder,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\ngrids = { path = \"../grids\" }\n",
    );
    write(
        &folder,
        "app/src/lib.rs",
        r#"#[test]
fn constructs_and_passes_generic_types() {
    let g = grids::make_grid(2, vec![10, 20, 30, 40]);
    assert_eq!(g.width, 2);
    assert_eq!(grids::grid_len(&g), 4);
    assert_eq!(grids::first_cell(&g), Some(10u32));

    let gs = grids::Grid { width: 1, cells: vec!["a".to_string(), "b".to_string()] };
    assert_eq!(grids::first_cell(&gs), Some("a".to_string()));

    let b = grids::wrap("hi".into());
    assert_eq!(b, grids::Boxed::One("hi".into()));
    assert_eq!(grids::unwrap_or(&b, "none"), "hi");
    assert_eq!(grids::unwrap_or(&grids::Boxed::Empty, "none"), "none");
}
"#,
    );

    let (ok, said) = run("cargo", &folder.join("app"), &["test", "--offline", "--quiet"]);
    assert!(ok, "{said}");

    // Wrong type argument must not compile.
    write(
        &folder,
        "app/src/bad.rs",
        "fn f() { let g = grids::Grid { width: 1, cells: vec![\"a\".to_string()] }; let _ = grids::grid_len(&g); }\n",
    );
    write(&folder, "app/src/lib.rs", "mod bad;\n");
    let (ok, said) = run("cargo", &folder.join("app"), &["check", "--offline"]);
    assert!(!ok, "wrong type arg unexpectedly compiled:\n{said}");
}

#[test]
fn sorted_map_as_btree_map_works_and_misuse_fails() {
    let folder = for_test("crate-sorted-map");
    write(
        &folder,
        "ledger.nzi",
        "\
use Nozomi.SortedMap

struct Ledger deriving Clone
  totals: SortedMap<String, u32>

val make : &Vector<(String, u32)> -> SortedMap<String, u32>
val add : &mut SortedMap<String, u32> -> &String -> u32 -> ()
val keys_of : &SortedMap<String, u32> -> Vector<String>
val sum_all : &Ledger -> u32
",
    );
    write(
        &folder,
        "ledger.nz",
        "\
use Nozomi.SortedMap

let make (items: &Vector<(String, u32)>) : SortedMap<String, u32> =
  let mut m: SortedMap<String, u32> = SortedMap.new
  for (k, v) in items
    m[k] += v
  m

let add (m: &mut SortedMap<String, u32>) (k: &String) (v: u32) =
  m[k] += v

let keys_of (m: &SortedMap<String, u32>) : Vector<String> =
  m.keys |> .map .clone

let sum_all (l: &Ledger) : u32 =
  l.totals.values |> .sum
",
    );
    make(&folder, "ledger");

    write(
        &folder,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nledger = { path = \"../ledger\" }\n",
    );
    write(
        &folder,
        "app/src/lib.rs",
        r#"use std::collections::BTreeMap;

#[test]
fn btree_map_preserves_order_and_mutates() {
    let mut m: BTreeMap<String, u32> = ledger::make(&[
        ("pear".into(), 2),
        ("apple".into(), 5),
        ("pear".into(), 3),
    ]);
    assert_eq!(m.keys().cloned().collect::<Vec<_>>(), vec!["apple", "pear"]);
    assert_eq!(m["pear"], 5);

    ledger::add(&mut m, "banana", 4);
    assert_eq!(ledger::keys_of(&m), vec!["apple", "banana", "pear"]);

    let l = ledger::Ledger { totals: m };
    assert_eq!(ledger::sum_all(&l), 14);
}
"#,
    );

    let (ok, said) = run("cargo", &folder.join("app"), &["test", "--offline", "--quiet"]);
    assert!(ok, "{said}");

    // Passing a HashMap where a BTreeMap is expected must fail to compile.
    write(
        &folder,
        "app/src/bad.rs",
        "use std::collections::HashMap;\nfn f() { let m: HashMap<String, u32> = HashMap::new(); let _ = ledger::keys_of(&m); }\n",
    );
    write(&folder, "app/src/lib.rs", "mod bad;\n");
    let (ok, said) = run("cargo", &folder.join("app"), &["check", "--offline"]);
    assert!(!ok, "HashMap unexpectedly compiled for SortedMap:\n{said}");
}

#[test]
fn library_errors_work_with_question_mark_and_io_error() {
    let folder = for_test("crate-lib-errors");
    write(
        &folder,
        "ops.nzi",
        "\
val read_text : &String -> Result<String, Io.Error>
val parse_num : &String -> Result<f64, Json.Problem>
val bind_bad : &String -> Result<String, Net.Error>
",
    );
    write(
        &folder,
        "ops.nz",
        "\
let read_text (path: &String) : Result<String, Io.Error> =
  Fs.read path

let parse_num (text: &String) : Result<f64, Json.Problem> =
  match try Json.parse text with
    | .Number n -> Ok n
    | _ -> Ok 0.0

let bind_bad (addr: &String) : Result<String, Net.Error> =
  let listener = try Net.listen addr
  Ok listener.address
",
    );
    make(&folder, "ops");

    write(
        &folder,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nops = { path = \"../ops\" }\n",
    );
    write(
        &folder,
        "app/src/lib.rs",
        r#"fn read_as_io(path: &str) -> std::io::Result<String> {
    Ok(ops::read_text(path)?)
}

fn bind_as_io(addr: &str) -> std::io::Result<String> {
    Ok(ops::bind_bad(addr)?)
}

fn parse_as_dyn(text: &str) -> Result<f64, Box<dyn std::error::Error>> {
    Ok(ops::parse_num(text)?)
}

#[test]
fn library_errors_display_and_convert() {
    let io_err = read_as_io("no-such-file.txt").unwrap_err();
    assert!(!io_err.to_string().is_empty());

    let net_err = bind_as_io("not-an-address").unwrap_err();
    assert!(!net_err.to_string().is_empty());

    let json_err = parse_as_dyn("{bad").unwrap_err();
    assert!(!json_err.to_string().is_empty());
    assert_eq!(parse_as_dyn("42").unwrap(), 42.0);
}
"#,
    );

    let (ok, said) = run("cargo", &folder.join("app"), &["test", "--offline", "--quiet"]);
    assert!(ok, "{said}");

    // JsonProblem does not convert into std::io::Error via `?`.
    write(&folder, "app/src/bad.rs", "fn f() -> std::io::Result<f64> { Ok(ops::parse_num(\"1\")?) }\n");
    write(&folder, "app/src/lib.rs", "mod bad;\n");
    let (ok, said) = run("cargo", &folder.join("app"), &["check", "--offline"]);
    assert!(!ok, "JsonProblem unexpectedly converted to std::io::Error:\n{said}");
}

#[test]
fn generic_methods_work_and_misuse_and_limit_fail() {
    let folder = for_test("crate-generic-methods");
    write(
        &folder,
        "grids.nzi",
        "\
struct Grid<T> deriving Clone, Eq
  width: usize
  cells: Vector<T>

impl Grid<T>
  val new : usize -> Vector<T> -> Grid<T>
  val get : &self -> usize -> T?
  val push : &mut self -> T -> ()
  val len : &self -> usize
",
    );
    write(
        &folder,
        "grids.nz",
        "\
impl Grid<T>
  let new (width: usize) (cells: Vector<T>) = Grid { width, cells }
  let get &self (i: usize) = self.cells.get i |> .map .clone
  let push &mut self (item: T) = self.cells.push item
  let len &self = self.cells.len
",
    );
    make(&folder, "grids");

    write(
        &folder,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\ngrids = { path = \"../grids\" }\n",
    );
    write(
        &folder,
        "app/src/lib.rs",
        r#"#[test]
fn calls_generic_methods() {
    let mut g = grids::Grid::new(2, vec![10u32, 20]);
    assert_eq!(g.len(), 2);
    assert_eq!(g.get(0), Some(10));
    assert_eq!(g.get(5), None);
    g.push(30);
    assert_eq!(g.len(), 3);
    assert_eq!(g.get(2), Some(30));

    let gs = grids::Grid::new(1, vec!["a".to_string(), "b".to_string()]);
    assert_eq!(gs.get(1), Some("b".to_string()));
}
"#,
    );

    let (ok, said) = run("cargo", &folder.join("app"), &["test", "--offline", "--quiet"]);
    assert!(ok, "{said}");

    // Mutating an immutable Grid or using an unsupported type parameter must not compile.
    for (name, bad) in [
        ("immut_push", "fn f() { let g = grids::Grid::new(1, vec![1u32]); g.push(2); }"),
        (
            "unsupported_ty",
            "struct Own;\nfn f() { let g = grids::Grid { width: 1, cells: vec![Own] }; let _ = g.len(); }",
        ),
    ] {
        write(&folder, "app/src/bad.rs", bad);
        write(&folder, "app/src/lib.rs", "mod bad;\n");
        let (ok, said) = run("cargo", &folder.join("app"), &["check", "--offline"]);
        assert!(!ok, "{name} unexpectedly compiled:\n{said}");
    }

    // Too many type parameter combinations (> 512) is refused with `not-for-rust`.
    let big = small(
        "generic-method-limit",
        "struct Triple<A, B, C>\n  a: A\n  b: B\n  c: C\n\nimpl Triple<A, B, C>\n  val first : &self -> A\n",
        "impl Triple<A, B, C>\n  let first &self = self.a.clone\n",
    );
    let (ok, said) = check(&big, "a");
    assert!(!ok && said.contains("not-for-rust") && said.contains("too many combinations"), "{said}");
}

/// A team reads what it commits. The program's own code is in `nozomi.rs`, and the rest has
/// nothing that nobody uses.
#[test]
fn a_crate_is_small_enough_to_read() {
    let lines = |texts: &[String]| -> Vec<usize> { texts.iter().map(|text| text.lines().count()).collect() };
    let folder = small("small", "val twice : u32 -> u32\n", "let twice n = n * 2\n");
    make(&folder, "a");
    let files = files(&folder, "a");
    assert!(lines(&files).iter().sum::<usize>() < 1000, "{:?}", lines(&files));
    assert!(files[2].contains("fn twice_") && !files[3].contains("fn twice_"), "{}", files[2]);

    let shop = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/shop/crates");
    let [own, rest] =
        ["nozomi.rs", "runtime.rs"].map(|n| fs::read_to_string(shop.join("pricing/src").join(n)).unwrap());
    assert!(lines(&[own.clone()])[0] < 150, "{}", own.lines().count());

    for function in ["fn bills_", "fn bill_", "fn euros_", "struct Bill_", "enum Shipping_"] {
        assert!(own.contains(function) && !rest.contains(function), "{function}");
    }
}
