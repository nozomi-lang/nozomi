//! `my-crate = { path = "../my-crate" }` under `[rust]`: a team's own Rust crates,
//! in a Cargo workspace with a Nozomi tool next to it.

use nozomi_compiler::disk::{for_test, kept_for_test};
use nozomi_compiler::link::{link_edited, link_for_build};
use nozomi_compiler::rust_crates::{AlreadyRead, CratesFor};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;
use terminal::terminal;

mod terminal;

/// A workspace whose crates take their version, edition and dependencies from it.
/// `store` gives back a type of `money`, and `numbers` has a build script.
const TEAM: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nresolver = \"2\"\nmembers = [\"crates/*\"]\n\n\
         [workspace.package]\nversion = \"1.4.0\"\nedition = \"2021\"\n\n\
         [workspace.dependencies]\nmoney = { path = \"crates/money\" }\n",
    ),
    (
        "crates/money/Cargo.toml",
        "[package]\nname = \"money\"\nversion.workspace = true\nedition.workspace = true\n\n[features]\neuro = []\n",
    ),
    (
        "crates/money/src/lib.rs",
        "#[derive(Clone, Copy)]\npub struct Money { pub cents: u64 }\n\
         impl Money {\n    #[cfg(feature = \"euro\")]\n    \
         pub fn euro(&self) -> String { format!(\"{} EUR\", self.cents / 100) }\n}\n\
         pub fn version() -> &'static str { env!(\"CARGO_PKG_VERSION\") }\n",
    ),
    (
        "crates/store/Cargo.toml",
        "[package]\nname = \"my-store\"\nversion.workspace = true\nedition.workspace = true\n\n\
         [dependencies]\nmoney.workspace = true\n",
    ),
    (
        "crates/store/src/lib.rs",
        "use money::Money;\n#[derive(Default)]\npub struct Store { prices: Vec<Money> }\n\
         impl Store {\n    pub fn new() -> Store { Store::default() }\n    \
         pub fn add(&mut self, price: Money) { self.prices.push(price) }\n    \
         pub fn total(&self) -> Money { Money { cents: self.prices.iter().map(|p| p.cents).sum() } }\n}\n",
    ),
    (
        "crates/numbers/Cargo.toml",
        "[package]\nname = \"numbers\"\nversion.workspace = true\nedition.workspace = true\n",
    ),
    (
        "crates/numbers/build.rs",
        "fn main() {\n    let out = std::env::var(\"OUT_DIR\").unwrap();\n    \
         std::fs::write(out + \"/made.rs\", \"pub fn made() -> u32 { 41 }\").unwrap();\n}\n",
    ),
    (
        "crates/numbers/src/lib.rs",
        "include!(concat!(env!(\"OUT_DIR\"), \"/made.rs\"));\npub fn next() -> u32 { made() + 1 }\n",
    ),
    ("crates/server/Cargo.toml", "[package]\nname = \"server\"\nversion.workspace = true\n"),
    ("crates/server/src/main.rs", "fn main() {}\n"),
    (
        "tool/package.toml",
        "[package]\nname = \"tool\"\n\n[rust]\nmoney = { path = \"../crates/money\", features = [\"euro\"] }\n\
         my-store = { path = \"../crates/store\" }\nnumbers = { path = \"../crates/numbers\" }\n",
    ),
    (
        "tool/src/main.nz",
        "use Rust.money.Money\nuse Rust.my_store.Store\n\nlet main () =\n  let mut store = Store.new\n  \
         store.add Money { cents: 500 }\n  store.add Money { cents: 2500 }\n  \
         print \"#{store.total.euro} #{Rust.numbers.next} #{Rust.money.version}\"\n",
    ),
];
const PRINTED: &str = "30 EUR 42 1.4.0\n";

fn team(name: &str) -> PathBuf {
    let team = for_test(&format!("own-crates-{name}"));
    TEAM.iter().for_each(|(path, text)| write(&team, path, text));
    team.canonicalize().unwrap()
}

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

fn ok(text: &str) -> (bool, String) {
    (true, text.to_string())
}

/// What `run` prints, which must be what the built program prints.
fn printed(tool: &Path) -> String {
    let (ran, said) = nozomi(tool, &["run"]);
    assert!(ran, "{said}");
    assert_eq!(nozomi(tool, &["build"]), ok("built target/release/tool\n"));
    assert_eq!(run("target/release/tool", tool, &[]), ok(&said));
    said
}

/// Every file below a folder, with when it was written.
fn files(folder: &Path) -> BTreeMap<PathBuf, SystemTime> {
    let mut all = BTreeMap::new();

    for entry in fs::read_dir(folder).unwrap().map(|e| e.unwrap()) {
        if entry.file_type().unwrap().is_dir() {
            all.extend(files(&entry.path()));
        } else {
            all.insert(entry.path(), entry.metadata().unwrap().modified().unwrap());
        }
    }

    all
}

/// The crates that were built, and what `rustdoc` said about them.
fn built(tool: &Path) -> BTreeMap<PathBuf, SystemTime> {
    let mut all = files(&tool.join("target/nozomi"));
    all.retain(|path, _| {
        path.extension().is_some_and(|e| e == "rlib") || path.parent().unwrap().ends_with("nozomi/docs")
    });
    all
}

#[test]
fn a_tool_uses_the_crates_of_a_workspace() {
    let team = team("workspace");
    let tool = team.join("tool");
    // Cargo reads this for the tool too, which is in a folder below.
    let settings = "[build]\ntarget-dir = \"theirs\"\nbuild-dir = \"theirs\"\n\n[profile.release]\nopt-level = \"s\"\n";
    write(&team, ".cargo/config.toml", settings);
    let theirs = |team: &Path| {
        let mut files = files(team);
        files.retain(|path, _| !path.starts_with(&tool));
        files
    };
    let before = theirs(&team);

    // The paths start at `package.toml`, wherever the command runs.
    assert_eq!(nozomi(&std::env::temp_dir(), &["run", tool.join("src/main.nz").to_str().unwrap()]), ok(PRINTED));
    assert_eq!(printed(&tool), PRINTED);
    assert_eq!(nozomi(&tool, &["check"]), ok(""));
    let (is_built, said) = nozomi(&tool, &["build", "--target-cpu=native"]);
    assert!(is_built, "{said}");
    assert_eq!(theirs(&team), before);
}

/// The `{id}` of a route is for the crate, also beside a value with that name.
#[test]
fn a_route_is_no_forgotten_value() {
    let team = team("route");
    let tool = team.join("tool");
    write(&team, "crates/numbers/src/lib.rs", "pub fn route(path: &str) -> usize { path.len() }\n");
    let program = |text: &str| {
        format!("let main () =\n  let id = 7u32\n  print \"#{{id}} #{{Rust.numbers.route \"{text}\"}}\"\n")
    };

    write(&tool, "src/main.nz", &program("/notes/{id}"));
    assert_eq!(nozomi(&tool, &["check"]), ok(""));
    write(&tool, "src/main.nz", &program("note {id}"));
    let (_, said) = nozomi(&tool, &["check"]);
    assert!(said.contains("warning[plain-braces]"), "{said}");
}

/// A team that builds for other computers has that in its `.cargo`. A Nozomi program is for this one.
#[test]
fn a_target_of_the_team_is_not_for_the_program() {
    for (name, target) in
        [("one", "\"wasm32-unknown-unknown\""), ("two", "[\"wasm32-wasip1\", \"x86_64-pc-windows-gnu\"]")]
    {
        let team = team(&format!("target-{name}"));
        write(&team, ".cargo/config.toml", &format!("[build]\ntarget = {target}\n"));
        let tool = team.join("tool");
        assert_eq!(printed(&tool), PRINTED, "{name}");
        // A crate with another type is read again.
        let numbers =
            "include!(concat!(env!(\"OUT_DIR\"), \"/made.rs\"));\npub fn next() -> String { \"many\".into() }\n";
        write(&team, "crates/numbers/src/lib.rs", numbers);
        assert_eq!(printed(&tool), PRINTED.replace("42", "many"), "{name}");
    }
}

/// What a crate uses only on another system isn't downloaded for this one, but everybody has the same
/// `package.lock`.
#[test]
fn crates_for_other_systems_are_only_in_the_lock_file() {
    let team = team("systems");
    let (here, there) = if cfg!(target_os = "macos") { ("macos", "linux") } else { ("linux", "macos") };
    let needs = [(here, "tea"), (there, "steam"), ("windows", "coal")].map(|(system, name)| {
        format!("\n[target.'cfg(target_os = \"{system}\")'.dependencies]\n{name} = {{ path = \"../{name}\" }}\n")
    });
    let numbers = "[package]\nname = \"numbers\"\nversion.workspace = true\nedition.workspace = true\n";
    write(&team, "crates/numbers/Cargo.toml", &(numbers.to_string() + &needs.concat()));

    for name in ["tea", "steam", "coal"] {
        write(&team, &format!("crates/{name}/Cargo.toml"), &numbers.replace("numbers", name));
        write(&team, &format!("crates/{name}/src/lib.rs"), "pub fn cups() -> u32 { 2 }\n");
    }

    let cargo = "echo \"$*\" >> \"$TEAM/asked\"\nexec \"$REAL\" \"$@\"";
    let locked = |args: &[&str]| {
        let out = with_tools(&team, &[("cargo", cargo)]).args(args).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        fs::read_to_string(team.join("tool/package.lock")).unwrap()
    };
    let lock = locked(&["check"]);
    assert!(["tea", "steam", "coal"].iter().all(|name| lock.contains(&format!("name = \"{name}\""))), "{lock}");
    let known = fs::read_to_string(team.join("tool/target/nozomi/metadata.json")).unwrap();
    let is_known = |name: &str| known.contains(&format!("/{name}/src/lib.rs"));
    assert_eq!(["numbers", "tea", "steam", "coal"].map(is_known), [true, true, false, false]);

    fs::remove_file(team.join("tool/package.lock")).unwrap();
    assert_eq!(locked(&["update"]), lock);
    let asked = fs::read_to_string(team.join("asked")).unwrap();
    let fetched: Vec<&str> = asked.lines().filter(|line| line.contains("fetch")).collect();
    assert!(!fetched.is_empty() && fetched.iter().all(|line| line.contains("fetch --target ")), "{asked}");
}

/// Of a crate for another system, nothing is left here.
#[test]
fn a_crate_for_another_system_says_so() {
    let team = team("other-system");
    let system = if cfg!(target_os = "macos") { "linux" } else { "macos" };
    let checks = [
        ("windows".to_string(), "is only for Windows"),
        (
            format!("target_os = \"{system}\""),
            if system == "macos" { "is only for macOS" } else { "is only for Linux" },
        ),
        ("target_arch = \"wasm32\"".into(), "has nothing for this computer: it is only for `target_arch = \"wasm32\"`"),
    ];

    for (cfg, says) in checks {
        write(
            &team,
            "crates/numbers/src/lib.rs",
            &format!("//! Numbers.\n#![cfg({cfg})]\n\npub fn next() -> u32 {{ 1 }}\n"),
        );
        let (is_right, said) = nozomi(&team.join("tool"), &["check"]);
        assert!(!is_right && said.contains(&format!("the Rust crate `numbers` {says}")), "{cfg}: {said}");
    }
}

/// The team has a crate of others with a change of its own.
#[test]
fn a_patch_of_the_team_counts() {
    let team = team("patch");
    let folder = team.display();
    let tea = |cups: &str| format!("pub fn cups() -> {cups}\npub fn kind() -> &'static str {{ KIND }}\n");
    write(&team, "tea/Cargo.toml", "[package]\nname = \"tea\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    write(&team, "tea/src/lib.rs", &(tea("u32 { 1 }") + "const KIND: &str = \"theirs\";\n"));

    for args in [&["init", "-q"][..], &["add", "."], &["commit", "-qm", "1"]] {
        let user = ["-c", "user.name=tea", "-c", "user.email=tea@example.org"];
        let (done, said) = run("git", &team.join("tea"), &[&user, args].concat());
        assert!(done, "{said}");
    }

    let workspace = TEAM[0].1.replace("[workspace.package]", "exclude = [\"tea\", \"ours\"]\n\n[workspace.package]");
    let patch = format!("\n[patch.\"file://{folder}/tea\"]\ntea = {{ path = \"ours/tea\" }}\n");
    write(&team, "ours/tea/Cargo.toml", "[package]\nname = \"tea\"\nversion = \"1.1.0\"\nedition = \"2021\"\n");
    write(&team, "ours/tea/src/lib.rs", &(tea("u32 { 2 }") + "const KIND: &str = \"ours\";\n"));
    let numbers = format!("[package]\nname = \"numbers\"\nversion = \"1.0.0\"\nedition = \"2021\"\n\n[dependencies]\ntea = {{ git = \"file://{folder}/tea\" }}\n");
    write(&team, "crates/numbers/Cargo.toml", &numbers);
    write(&team, "crates/numbers/src/lib.rs", "pub use tea::{cups, kind};\n");
    write(&team, "tool/src/main.nz", "let main () = print \"#{Rust.numbers.cups} #{Rust.numbers.kind}\"\n");
    let tool = team.join("tool");
    write(&team, "Cargo.toml", &workspace);
    assert_eq!(printed(&tool), "1 theirs\n");

    // `package.lock` has the other one, which `--locked` doesn't change.
    write(&team, "Cargo.toml", &(workspace.clone() + &patch));
    let (ran, said) = nozomi(&tool, &["run", "--locked"]);
    assert!(!ran && said.contains("`--locked` doesn't change it"), "{said}");
    assert_eq!(printed(&tool), "2 ours\n");
    assert_eq!(nozomi(&tool, &["run", "--locked"]), ok("2 ours\n"));

    // It is a crate of the team like the others.
    write(&team, "ours/tea/src/lib.rs", &(tea("String { \"three\".into() }") + "const KIND: &str = \"new\";\n"));
    assert_eq!(printed(&tool), "three new\n");
    write(&team, "Cargo.toml", &workspace);
    assert_eq!(printed(&tool), "1 theirs\n");

    // One that doesn't fit is a warning, and one for a crate that the program doesn't have is none.
    write(&team, "ours/tea/Cargo.toml", "[package]\nname = \"tea\"\nversion = \"2.0.0\"\nedition = \"2021\"\n");
    write(&team, "ours/milk/Cargo.toml", "[package]\nname = \"milk\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    write(&team, "ours/milk/src/lib.rs", "");
    write(&team, "crates/numbers/Cargo.toml", &numbers.replace("tea\" }", "tea\", version = \"1\" }"));
    write(&team, "Cargo.toml", &(workspace + &patch + "milk = { path = \"ours/milk\" }\n"));
    let warning = "warning: the patch `tea 2.0.0` isn't used: other crates need `tea 1.0.0`\n";
    // The first one tries to use it, and the second one knows.
    assert_eq!(nozomi(&tool, &["check"]), ok(warning));
    assert_eq!(nozomi(&tool, &["check"]), ok(warning));
    assert_eq!(nozomi(&tool, &["run"]), ok(&format!("1 theirs\n{warning}")));
}

#[test]
fn crates_that_did_not_change_are_kept() {
    let team = team("change");
    let tool = team.join("tool");
    assert_eq!(printed(&tool), PRINTED);
    let first = built(&tool);
    assert!(first.keys().any(|path| path.ends_with("docs/money.docs")), "{first:?}");
    assert_eq!(nozomi(&tool, &["check"]), ok(""));
    assert_eq!(nozomi(&tool, &["run"]), ok(PRINTED));
    let unchanged = built(&tool);
    let rlibs = |all: &BTreeMap<PathBuf, SystemTime>| {
        all.clone().into_iter().filter(|(p, _)| p.extension().is_some_and(|e| e == "rlib")).collect::<Vec<_>>()
    };
    // The docs are read once more after a release build, which has crates of its own.
    assert_eq!(rlibs(&unchanged), rlibs(&first));
    assert_eq!(nozomi(&tool, &["check"]), ok(""));
    assert_eq!(nozomi(&tool, &["run"]), ok(PRINTED));
    assert_eq!(built(&tool), unchanged);
}

#[test]
fn a_change_in_a_crate_is_seen_and_the_rest_is_kept() {
    let team = team("seen");
    let tool = team.join("tool");
    assert_eq!(printed(&tool), PRINTED);
    let numbers = |tool: &Path| {
        let mut all = built(tool);
        all.retain(|p, _| {
            let name = p.file_name().unwrap().to_string_lossy();
            name.starts_with("libnumbers") && name.ends_with(".rlib")
        });
        all
    };
    let first = numbers(&tool);
    assert!(!first.is_empty());

    // `store` uses it too, and `numbers` doesn't.
    let money = fs::read_to_string(team.join("crates/money/src/lib.rs")).unwrap();
    write(&team, "crates/money/src/lib.rs", &money.replace("cents / 100", "cents / 10"));
    assert_eq!(printed(&tool), "300 EUR 42 1.4.0\n");
    assert_eq!(numbers(&tool), first);

    // A name that is gone is an error at once.
    write(&team, "crates/numbers/src/lib.rs", "pub fn last() -> u32 { 7 }\n");

    for command in ["check", "run", "build"] {
        let (worked, said) = nozomi(&tool, &[command]);
        assert!(!worked && said.contains("src/main.nz:8:") && said.contains("next"), "{command}: {said}");
    }

    let main = fs::read_to_string(tool.join("src/main.nz")).unwrap();
    write(&tool, "src/main.nz", &main.replace("numbers.next", "numbers.last"));
    write(&team, "Cargo.toml", &TEAM[0].1.replace("1.4.0", "1.5.0"));
    assert_eq!(printed(&tool), "300 EUR 7 1.5.0\n");
}

/// Nozomi keeps what `rustdoc` says about each crate, and makes it again without a word.
#[test]
fn what_is_known_of_the_crates_can_be_damaged_or_old() {
    let team = team("damaged");
    let tool = team.join("tool");
    // Only the crate says that this isn't there.
    let main = fs::read_to_string(tool.join("src/main.nz")).unwrap();
    write(&tool, "src/main.nz", &main.replace("store.total.euro", "store.total.eura"));
    let docs = tool.join("target/nozomi/docs");
    let (worked, expected) = nozomi(&tool, &["check"]);
    assert!(!worked && expected.contains("a `Rust.money.Money` has no field or method `eura`"), "{expected}");
    let file = docs.join("money.docs");
    let whole = fs::read(&file).unwrap();
    let other = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = whole.clone();
        change(&mut bytes);
        bytes
    };
    let broken = [
        vec![],
        other(&|bytes| bytes.truncate(whole.len() / 2)),
        other(&|bytes| bytes[whole.len() / 2] ^= 1),
        // One that is whole, but of another crate.
        fs::read(docs.join("numbers.docs")).unwrap(),
    ];

    for (n, bytes) in broken.iter().enumerate() {
        fs::write(&file, bytes).unwrap();
        assert_eq!(nozomi(&tool, &["check"]), (false, expected.clone()), "case {n}");
        assert!(fs::read(&file).unwrap() == whole, "case {n}");
    }

    // An older Nozomi kept the JSON.
    let old = ["money.json", "money.txt"].map(|name| docs.join(name));
    old.iter().for_each(|file| fs::write(file, "{}").unwrap());
    fs::remove_file(&file).unwrap();
    assert_eq!(nozomi(&tool, &["check"]), (false, expected));
    assert!(file.exists() && old.iter().all(|file| !file.exists()));
}

/// For a future that only its crate can name, `rustdoc` has to show what is private: much, and
/// little of it matters.
#[test]
fn what_is_private_is_read_once_and_not_kept() {
    let team = team("private");
    let tool = team.join("tool");
    let later = "mod inside {\n    pub struct Later<T>(pub T);\n    impl<T> std::future::Future for Later<T> {\n        \
                 type Output = u32;\n        \
                 fn poll(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context) -> std::task::Poll<u32> {\n            \
                 std::task::Poll::Ready(7)\n        }\n    }\n}\n\
                 pub fn later() -> inside::Later<u32> { inside::Later(7) }\n";
    write(&team, "crates/numbers/src/lib.rs", later);
    write(&tool, "src/main.nz", "let async main () = print (await Rust.numbers.later)\n");
    assert_eq!(printed(&tool), "7\n");
    assert!(!tool.join("target/nozomi/target/private").exists());

    let docs = tool.join("target/nozomi/docs");
    let kept = files(&docs);
    assert!(kept.keys().all(|file| file.extension().is_none_or(|end| end != "json")), "{kept:?}");
    assert_eq!(nozomi(&tool, &["check"]), ok(""));
    assert_eq!(nozomi(&tool, &["check"]), ok(""));
    assert!(!tool.join("target/nozomi/target/private").exists());
}

/// `nozomi build` with other tools before the real ones, which they call as `$REAL`.
fn build_with(team: &Path, tools: &[(&str, &str)]) -> (bool, String) {
    let out = with_tools(team, tools).arg("build").output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn with_tools(team: &Path, tools: &[(&str, &str)]) -> Command {
    let all = std::env::var_os("PATH").unwrap();
    let real = |tool: &str| std::env::split_paths(&all).map(|p| p.join(tool)).find(|p| p.is_file()).unwrap();

    for (tool, script) in tools {
        write(team, &format!("bin/{tool}"), &format!("#!/bin/sh\nREAL='{}'\n{script}\n", real(tool).display()));
        fs::set_permissions(team.join("bin").join(tool), fs::Permissions::from_mode(0o755)).unwrap();
    }

    let path = std::env::join_paths([team.join("bin")].into_iter().chain(std::env::split_paths(&all)));
    let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    command.current_dir(team.join("tool")).env_remove("RUSTUP_TOOLCHAIN");
    command.env("PATH", path.unwrap()).env("NOZOMI_CACHE", team.join("cache")).env("TEAM", team);
    command
}

/// What a person sees, who gets the errors on a terminal.
fn seen(command: Command) -> String {
    seen_while(command, |_| ())
}

/// `heard` gets all that was said so far, each time that there is more.
fn seen_while(mut command: Command, mut heard: impl FnMut(&str)) -> String {
    let (mut person, terminal) = terminal();
    let mut child = command.env("TERM", "xterm").stderr(terminal).stdout(Stdio::null()).spawn().unwrap();
    // The child has the only one left, so reading ends with it.
    drop(command);
    let (mut said, mut part) = (Vec::new(), [0; 1024]);

    // Linux ends it with an error.
    while let Ok(n @ 1..) = person.read(&mut part) {
        said.extend(&part[..n]);
        heard(&String::from_utf8_lossy(&said));
    }

    assert!(child.wait().unwrap().success());
    String::from_utf8(said).unwrap()
}

/// Cargo tells a person which crates it builds, and so does Nozomi. A program that reads the
/// errors gets none of that.
#[test]
fn a_person_who_waits_sees_what_happens() {
    let team = team("waits");
    // It is slow only once.
    let cargo = "case \"$*\" in *' build '*) if mkdir \"$TEAM/first\" 2>/dev/null; then \
                 echo '   Compiling slow v1.0.0' >&2; sleep 3; fi;; esac\nexec \"$REAL\" \"$@\"";
    let rustdoc = "case \"$*\" in *'--crate-name core '*) sleep 6;; esac\nexec \"$REAL\" \"$@\"";
    let check = || {
        let mut command = with_tools(&team, &[("cargo", cargo), ("rustdoc", rustdoc)]);
        command.arg("check");
        command
    };
    let said = seen(check());
    let steps = ["building the Rust crates: slow", "reading Rust's own library, the first time on this computer"];
    let places = steps.map(|step| said.find(step).unwrap_or_else(|| panic!("{step}: {said:?}")));
    assert!(places.is_sorted(), "{said:?}");
    // Nothing of it stays.
    assert!(said.ends_with("\r\u{1b}[K") && !said.contains('\n'), "{said:?}");
    let began = std::time::Instant::now();
    let said = seen(check());
    assert!(said.is_empty() || began.elapsed().as_secs() >= 1, "it was quick: {said:?}");

    let nozomi = team.join("tool/target/nozomi");
    let other = File::create(nozomi.join("lock")).unwrap();
    other.lock().unwrap();
    fs::remove_dir_all(nozomi.join("docs")).unwrap();
    let says_so = |said: &str| said.contains("waiting for another command that builds Rust crates");
    let waiting = seen_while(check(), |said| {
        if says_so(said) {
            other.unlock().unwrap();
        }
    });
    assert!(says_so(&waiting), "{waiting:?}");

    fs::remove_dir_all(nozomi).unwrap();
    let out = check().output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
}

/// `rustdoc` gets a `core` without the functions of other processors. If it can't read that, it reads
/// the one of the toolchain, and nobody has to know.
#[test]
fn a_core_that_cannot_be_read_is_not_the_end() {
    let team = team("other-core");
    let rustdoc =
        "for file; do :; done\ncase \"$*\" in *'--crate-name core '*) echo \"$file\" >> \"$TEAM/read\";; esac\n\
                   case \"$file\" in \"$TEAM/cache/\"*) echo 'error: no such module' >&2; exit 1;; esac\n\
                   exec \"$REAL\" \"$@\"";

    for _ in 0..2 {
        let out = with_tools(&team, &[("rustdoc", rustdoc)]).arg("check").output().unwrap();
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        // What is kept is enough for the next project.
        let read = fs::read_to_string(team.join("read")).unwrap();
        let is_ours: Vec<bool> = read.lines().map(|file| Path::new(file).starts_with(team.join("cache"))).collect();
        assert_eq!(is_ours, [true, false], "{read}");
        fs::remove_dir_all(team.join("tool/target/nozomi")).unwrap();
    }

    let left = files(&team.join("cache")).into_keys().find(|file| file.ends_with("core/src/lib.rs"));
    assert_eq!(left, None);
}

/// A command that runs beside a build must not take the project for a new one: it would first look at
/// the program without its crates, and could say something else about a mistake.
#[test]
fn a_project_that_is_built_again_is_not_a_new_one() {
    let team = team("beside");
    let cargo = "case \"$*\" in *' build '*) cp \"$TEAM/tool/target/nozomi/built.txt\" \"$TEAM/beside.txt\";; esac\n\
                 exec \"$REAL\" \"$@\"";
    let check = || {
        let mut command = with_tools(&team, &[("cargo", cargo)]);
        command.env_remove("NOZOMI_CACHE").arg("check").output().unwrap()
    };
    // The first time there is nothing to copy.
    assert!(check().status.success() && !team.join("beside.txt").exists());
    assert!(check().status.success());
    // It is there, but if this one had been stopped, the next one would ask Cargo again.
    assert_eq!(fs::read_to_string(team.join("beside.txt")).unwrap(), "");
}

/// The first time, `rustdoc` reads Rust's own library beside Cargo. If the crates have a mistake,
/// nobody waits for that, and nothing of it stays.
#[test]
fn a_mistake_in_a_crate_stops_reading_rusts_library() {
    let team = team("stops");
    write(&team, "crates/numbers/src/lib.rs", "pub fn next() -> u32 { missing }\n");
    let rustdoc = "while [ \"$1\" != -o ]; do shift; done\nmkdir \"$2\"\necho half > \"$2/core.json\"\n\
                   echo $$ >> \"$TEAM/started\"\nexec sleep 100";
    // It builds the crates when the others have started, or after ten seconds.
    let cargo = "case \"$*\" in *' build '*)\n  i=0\n  \
                 while [ $i -lt 100 ] && [ $(cat \"$TEAM/started\" | wc -l) -lt 3 ]; \
                 do sleep 0.1; i=$((i+1)); done;;\nesac\nexec \"$REAL\" \"$@\"";
    let began = std::time::Instant::now();
    let (built, said) = build_with(&team, &[("rustdoc", rustdoc), ("cargo", cargo)]);
    assert!(!built && said.contains("cannot find value `missing`"), "{said}");
    assert!(began.elapsed().as_secs() < 90, "it waited for `rustdoc`");

    let started = fs::read_to_string(team.join("started")).expect("`rustdoc` starts before the crates are built");
    assert_eq!(started.lines().count(), 3, "`core`, `alloc` and `std` are read side by side");

    for id in started.lines() {
        let is_there = Command::new("kill").args(["-0", id]).output().unwrap();
        assert!(!is_there.status.success(), "`rustdoc` still runs");
    }

    let left = files(&team.join("cache"));
    assert!(!left.keys().any(|file| file.ends_with("core.json")), "{left:?}");
}

/// Also if the program names something of that library before it names a crate.
#[test]
fn rusts_library_is_read_while_cargo_builds() {
    let team = team("library-beside");
    // Each waits until Cargo builds, or ten seconds.
    let rustdoc = "case \"$*\" in *'--crate-name core '*|*'--crate-name alloc '*|*'--crate-name std '*)\n  \
                   echo one >> \"$TEAM/started\"\n  i=0\n  \
                   while [ $i -lt 100 ] && ! [ -e \"$TEAM/builds\" ]; do sleep 0.1; i=$((i+1)); done\n  \
                   [ $i -lt 100 ] || echo one >> \"$TEAM/alone\";;\nesac\nexec \"$REAL\" \"$@\"";
    let cargo = "case \"$*\" in *' build '*) touch \"$TEAM/builds\";; esac\nexec \"$REAL\" \"$@\"";
    let tools = [("rustdoc", rustdoc), ("cargo", cargo)];
    let main = fs::read_to_string(team.join("tool/src/main.nz")).unwrap();
    let main = format!("use Rust.std.collections.BinaryHeap\n\nlet size (h: BinaryHeap<u32>) = h.len\n\n{main}");

    // A mistake that needs neither comes before all that.
    write(&team, "tool/src/main.nz", &main.replace("store.total", "stoer.total"));
    let (built, said) = build_with(&team, &tools);
    assert!(!built && said.contains("did you mean `store`?"), "{said}");
    assert!(!team.join("started").exists() && !team.join("builds").exists());

    write(&team, "tool/src/main.nz", &main);
    let (built, said) = build_with(&team, &tools);
    assert!(built, "{said}");
    assert_eq!(fs::read_to_string(team.join("started")).unwrap().lines().count(), 3);
    assert!(!team.join("alone").exists(), "Cargo waited for `rustdoc`");
}

/// `rustdoc` uses one processor for a crate.
#[test]
fn several_crates_are_read_at_the_same_time() {
    let team = team("beside");
    // Each waits for another one, or ten seconds.
    let rustdoc = "case \"$*\" in *'--crate-name core '*|*'--crate-name alloc '*|*'--crate-name std '*) \
                   exec \"$REAL\" \"$@\";; esac\n\
                   echo one >> \"$TEAM/started\"\ni=0\n\
                   while [ $i -lt 100 ] && [ $(wc -l < \"$TEAM/started\") -lt 2 ]; do sleep 0.1; i=$((i+1)); done\n\
                   [ $i -lt 100 ] || echo one >> \"$TEAM/alone\"\nexec \"$REAL\" \"$@\"";
    let (built, said) = build_with(&team, &[("rustdoc", rustdoc)]);
    assert!(built, "{said}");
    assert!(team.join("started").exists());
    assert!(!team.join("alone").exists(), "a crate waited for the one before it");
}

/// An editor checks a program while someone builds it.
#[test]
fn commands_at_the_same_time_learn_about_the_crates() {
    let tool = team("together").join("tool");

    for _ in 0..3 {
        let commands = ["check", "run", "check", "check"];
        let all = std::thread::scope(|threads| {
            commands.map(|c| threads.spawn(|| nozomi(&tool, &[c]))).map(|one| one.join().unwrap())
        });
        assert_eq!(all, [ok(""), ok(PRINTED), ok(""), ok("")]);
        let docs = tool.join("target/nozomi/docs");
        assert!(files(&docs).keys().all(|file| !file.to_string_lossy().contains(".new-")));
        fs::remove_dir_all(docs).unwrap();
    }
}

/// The first line of the error, and the help.
fn problem(tool: &Path, listed: &str, used: &str) -> [String; 2] {
    write(tool, "package.toml", &format!("[package]\nname = \"tool\"\n\n[rust]\n{listed}\n"));
    write(tool, "src/main.nz", &format!("use Rust.{used}\n\nlet main () = print \"hi\"\n"));
    let (worked, said) = nozomi(tool, &["check"]);
    assert!(!worked, "{listed} worked: {said}");
    let line = |start: &str| said.lines().find_map(|l| l.trim().strip_prefix(start)).unwrap_or(&said).to_string();
    [line("error[rust-crate]: "), line("= help: ")]
}

/// The first build of the crates can take minutes, and this needs none of them.
#[test]
fn a_mistake_that_needs_no_crate_comes_before_they_are_built() {
    let tool = team("before").join("tool");
    let good = fs::read_to_string(tool.join("src/main.nz")).unwrap();
    let wrong = [
        (good.replace("Store.new", "Stoer.new"), "`Stoer` is not defined"),
        (good.replace("store.total", "stoer.total"), "did you mean `store`?"),
        (good.replace("let mut store", "let mut = store"), "error[syntax]"),
    ];

    for (text, message) in &wrong {
        write(&tool, "src/main.nz", text);

        for command in ["check", "run", "build"] {
            let (worked, said) = nozomi(&tool, &[command]);
            assert!(!worked && said.contains(message), "{command}:\n{text}\n{said}");
            assert!(!said.contains("building the Rust crates"), "{command}:\n{said}");
            assert!(!tool.join("target/nozomi/Cargo.toml").exists(), "{command} asked Cargo");
        }
    }

    // If the crate had a derive with this name, the mistake would be the `use`.
    write(&tool, "src/main.nz", &good.replace("let main", "struct Site deriving Money\n  at: u32\n\nlet main"));
    let first = nozomi(&tool, &["check"]);
    assert!(!first.0 && first.1.contains("`Money` can't be derived"), "{}", first.1);
    assert_eq!(nozomi(&tool, &["check"]), first);

    // A name that a crate may give says nothing yet.
    write(&tool, "src/main.nz", &good.replace("my_store.Store", "my_store.*"));
    assert_eq!(nozomi(&tool, &["run"]), ok(PRINTED));
}

/// The first command, which has yet to build the crates, says the same as the next one.
#[test]
fn a_derive_in_a_use_is_the_same_mistake_each_time() {
    let team = team("derive");
    let toml = "[package]\nname = \"parts\"\nversion = \"1.0.0\"\nedition = \"2021\"\n\n[lib]\nproc-macro = true\n";
    write(&team, "crates/parts/Cargo.toml", toml);
    let part = "#[proc_macro_derive(Part)]\n\
                pub fn part(_: proc_macro::TokenStream) -> proc_macro::TokenStream { Default::default() }\n";
    write(&team, "crates/parts/src/lib.rs", part);
    let tool = team.join("tool");
    write(&tool, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nparts = { path = \"../crates/parts\" }\n");
    write(
        &tool,
        "src/main.nz",
        "use Rust.parts.Part\n\nenum Size deriving Part\n  | Small\n\nlet main () = print \"hi\"\n",
    );
    let first = nozomi(&tool, &["check"]);
    assert!(!first.0 && first.1.contains("`Rust.parts.Part` is a derive"), "{}", first.1);
    assert_eq!(nozomi(&tool, &["check"]), first);
}

#[test]
fn a_wrong_folder_is_an_error() {
    let team = team("wrong");
    let tool = team.join("tool");
    fs::create_dir(team.join("empty")).unwrap();
    let start = "the path starts at the folder of `package.toml`";
    let wrong = [
        (
            "money = { path = \"../crates/monney\" }",
            "money.Money",
            ["there is no folder `../crates/monney`, which `[rust]` gives for the crate `money`", start],
        ),
        (
            "[rust.money]\npath = \"../empty\"",
            "money.Money",
            ["there is no `Cargo.toml` in `../empty`, which `[rust]` gives for the crate `money`", start],
        ),
        (
            "money = { path = \"..\" }",
            "money.Money",
            [
                "`..`, which `[rust]` gives for the crate `money`, is a whole Cargo workspace",
                "give the folder of one of its crates",
            ],
        ),
        (
            "cash = { path = \"../crates/money\" }",
            "cash.Money",
            [
                "the crate in `../crates/money` is called `money`, and not `cash`",
                "write `money = { path = \"../crates/money\" }`, and `use Rust.money`",
            ],
        ),
        (
            "my_store = { path = \"../crates/store\" }",
            "my_store.Store",
            [
                "the crate in `../crates/store` is called `my-store`, and not `my_store`",
                "write `my-store = { path = \"../crates/store\" }`, and `use Rust.my_store`",
            ],
        ),
        (
            "server = { path = \"../crates/server\" }",
            "server.run",
            [
                "the crate `server` in `../crates/server` is a program, and has no library that others can use",
                "move what others need to its `src/lib.rs`",
            ],
        ),
    ];

    for (listed, used, expected) in wrong {
        assert_eq!(problem(&tool, listed, used), expected, "{listed}");
    }

    // Another name is fine when it is said.
    write(&tool, "package.toml", "[rust]\ncash = { package = \"money\", path = \"../crates/money\" }\n");
    write(&tool, "src/main.nz", "use Rust.cash.Money\n\nlet main () = print Money { cents: 5 }.cents\n");
    assert_eq!(nozomi(&tool, &["run"]), ok("5\n"));
}

/// `rustup` would take another Rust in the folder of the team than where the command
/// runs, and `rustc` can't use the crates of another version.
#[test]
fn one_rust_builds_the_program_and_its_crates() {
    let team = team("toolchain");
    write(&team, "rust-toolchain.toml", "[toolchain]\nchannel = \"nozomi-has-no-such-rust\"\n");
    let main = team.join("tool/src/main.nz");
    assert_eq!(nozomi(&std::env::temp_dir(), &["run", main.to_str().unwrap()]), ok(PRINTED));
}

#[test]
fn the_example_works() {
    let shop = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/shop").canonicalize().unwrap();
    let copy = for_test("own-crates-shop");

    // Someone may have built it.
    for path in files(&shop).into_keys().filter(|path| !path.iter().any(|part| part == "target")) {
        let path = path.strip_prefix(&shop).unwrap();
        write(&copy, path.to_str().unwrap(), &fs::read_to_string(shop.join(path)).unwrap());
    }

    let report = copy.join("report");
    let all = fs::read_to_string(shop.join("report/src/main.out")).unwrap();
    assert_eq!(nozomi(&report, &["run", "../orders.txt"]), ok(&all));
    assert_eq!(nozomi(&report, &["build"]), ok("built target/release/report\n"));
    assert_eq!(run("target/release/report", &report, &["../orders.txt"]), ok(&all));
    let late = "dee    €79.99  sent 12 days ago\nto be paid: €0.00\n";
    assert_eq!(nozomi(&report, &["run", "../orders.txt", "--late"]), ok(late));
    write(&copy, "wrong.txt", "ada 12\n");
    let wrong = "error: `ada 12` isn't an order\n".to_string();
    assert_eq!(nozomi(&report, &["run", "../wrong.txt"]), (false, wrong));
    assert_eq!(nozomi(&report, &["lint", "--pedantic"]), ok(""));
    let lock = |folder: &Path| fs::read_to_string(folder.join("report/package.lock")).unwrap();
    assert_eq!(lock(&copy), lock(&shop));
}

/// `examples/purse` uses six crates, whose first build takes long, so it isn't with the other examples.
#[test]
fn the_purse_adds_up() {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/purse").canonicalize().unwrap();
    let folder = kept_for_test("purse");

    for path in files(&from).into_keys().filter(|path| !path.iter().any(|part| part == "target")) {
        let path = path.strip_prefix(&from).unwrap();
        write(&folder, path.to_str().unwrap(), &fs::read_to_string(from.join(path)).unwrap());
    }

    let (is_good, out) = nozomi(&folder, &["test", "--locked"]);
    assert!(is_good && out.ends_with("16 tests passed\n"), "{out}");
    let (is_built, out) = nozomi(&folder, &["build", "--locked"]);
    assert!(is_built, "{out}");

    let file = folder.join("target/purse.db");
    _ = fs::remove_file(&file);
    let purse =
        |args: &[&str]| run("target/release/purse", &folder, &[&["--file", file.to_str().unwrap()], args].concat());
    let csv = "day,amount,category,note,tags\n2024-05-01,3.50,food,\"tea, green\",work\n2024-05-02,20,travel,train,\n";
    write(&folder, "in.csv", csv);
    assert_eq!(purse(&["import", "in.csv"]), ok("2 entries are new\n"));
    assert_eq!(purse(&["budget", "food", "4"]), ok("food: at most 4.00 in a month\n"));
    assert_eq!(purse(&["export", "--format", "csv", "--tag", "work"]), ok(&csv[..csv.find("2024-05-02").unwrap()]));

    let report = "2024-05 23.50 in total, 23.50 more than the month before\n\n\
                  travel       20.00  ························  1 times\n\
                  food          3.50  █████████████████████···  88 % of 4.00\n";
    assert_eq!(purse(&["report", "2024-05"]), ok(report));
    assert_eq!(purse(&["remove", "7"]), (false, "error: there is no entry 7\n".into()));
}

/// Types in types in types, as `typenum` has them: more than other JSON may have.
#[test]
fn a_crate_can_have_deep_types() {
    let folder = for_test("own-crates-deep");
    let deep = format!("{}u8{}", "Option<".repeat(100), ">".repeat(100));
    write(&folder, "deep/Cargo.toml", "[package]\nname = \"deep\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    let code = format!("pub fn make() -> {deep} {{ None }}\npub fn is_empty(x: {deep}) -> bool {{ x.is_none() }}\n");
    write(&folder, "deep/src/lib.rs", &code);
    write(&folder, "tool/package.toml", "[package]\nname = \"tool\"\n\n[rust]\ndeep = { path = \"../deep\" }\n");
    write(&folder, "tool/src/main.nz", "let main () = print (Rust.deep.is_empty Rust.deep.make)\n");
    assert_eq!(printed(&folder.join("tool")), "true\n");
}

/// Only what needs the types of that crate is missing, and one line says why.
#[test]
fn a_crate_that_cannot_be_read_is_a_warning() {
    let team = team("unread");
    let tool = team.join("tool");
    let money = team.join("crates/money/src/lib.rs");
    let code = fs::read_to_string(&money).unwrap();
    fs::write(&money, format!("#[cfg(doc)]\ncompile_error!(\"no docs here\");\n{code}")).unwrap();
    let store = "use money::Money;\npub struct Store;\nimpl Store {\n    \
                 pub fn new() -> Store { Store }\n    pub fn count(&self) -> u32 { 3 }\n    \
                 pub fn first(&self) -> Money { Money { cents: 1 } }\n    \
                 pub fn last(&self) -> Money { Money { cents: 2 } }\n}\n";
    write(&team, "crates/store/src/lib.rs", store);
    let main = "use Rust.my_store.Store\n\nlet main () =\n  let xs = [4u32, 5]\n  \
                print \"#{Store.new.count} #{xs.first:?} #{xs.last:?}\"\n";
    write(&tool, "src/main.nz", main);
    let why = "the types of the Rust crate `money` can't be used, because `rustdoc` can't read it: error: no docs here";
    let (worked, said) = nozomi(&tool, &["check"]);
    assert!(worked && said.matches("no docs here").count() == 1 && said.contains(why), "{said}");

    // One that the program names is an error.
    write(&tool, "src/main.nz", "use Rust.money.Money\n\nlet main () = print Money { cents: 5 }.cents\n");
    let (worked, said) = nozomi(&tool, &["check"]);
    assert!(!worked && said.contains("`rustdoc` can't read the crate `money`") && !said.contains("warning"), "{said}");
}

/// Nozomi keeps what a program prints for a while, and a crate doesn't know that.
#[test]
fn what_was_printed_comes_out_when_a_crate_ends_the_program() {
    let folder = for_test("own-crates-ends").canonicalize().unwrap();
    write(&folder, "ends/Cargo.toml", "[package]\nname = \"ends\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    write(
        &folder,
        "ends/src/lib.rs",
        "pub fn say() { println!(\"from Rust\") }\npub fn quit() { std::process::exit(4) }\n\
         pub fn quit_in_a_thread() { let _ = std::thread::spawn(quit).join(); }\n",
    );
    write(&folder, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nends = { path = \"ends\" }\n");
    write(
        &folder,
        "src/main.nz",
        "use Rust.ends.{say, quit, quit_in_a_thread}\n\nlet main (how: String) =\n  print \"one\"\n  say\n  \
         print \"two\"\n  if how == \"thread\" then quit_in_a_thread\n  if how == \"here\" then quit\n  print \"three\"\n",
    );
    assert_eq!(nozomi(&folder, &["build"]), ok("built target/release/tool\n"));

    for (how, code, own) in [("here", 4, "one two"), ("thread", 4, "one two"), ("not", 0, "one two three")] {
        for (program, args) in
            [(env!("CARGO_BIN_EXE_nozomi"), &["run", "src/main.nz", how][..]), ("target/release/tool", &[how])]
        {
            let mut command = Command::new(program);
            let out = command.args(args).current_dir(&folder).env_remove("RUSTUP_TOOLCHAIN").output().unwrap();
            let (printed, said) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            // Where the line from Rust is among them is up to both buffers.
            let (from_rust, from_here): (Vec<_>, Vec<_>) = printed.lines().partition(|line| *line == "from Rust");
            assert_eq!((from_here.join(" "), from_rust.len()), (own.to_string(), 1), "{program} {how}: {said}");
            assert_eq!(out.status.code(), Some(code), "{program} {how}");
        }
    }
}

/// The macros and build scripts that the program has are used for the docs too.
#[test]
fn the_crates_are_read_where_they_are_built() {
    let team = team("read-together");
    let tool = team.join("tool");
    let kept = |name: &str| tool.join("target/nozomi/docs").join(format!("{name}.docs")).exists();
    // A crate that shows another one, which nothing asks for.
    let add = |path: &str, text: &str| {
        let before = fs::read_to_string(team.join(path)).unwrap();
        write(&team, path, &(before + text));
    };
    add("crates/numbers/Cargo.toml", "\n[dependencies]\nmy-store = { path = \"../store\" }\n");
    add("crates/numbers/src/lib.rs", "pub use my_store as shop;\n");
    write(&tool, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nnumbers = { path = \"../crates/numbers\" }\n");
    write(&tool, "src/main.nz", "let main () = print Rust.numbers.next\n");

    assert_eq!(nozomi(&tool, &["check"]), ok(""));
    assert!(kept("numbers") && !kept("my_store") && !kept("money"));
    assert!(!tool.join("target/nozomi/target/docs").exists());

    // Then something does.
    write(&tool, "src/main.nz", "let main () = print Rust.numbers.shop.Store.new.total.cents\n");
    assert_eq!(printed(&tool), "0\n");
    assert!(kept("my_store") && kept("money"));
    assert!(!tool.join("target/nozomi/target/docs").exists());
}

/// `rustdoc` writes both to one file.
#[test]
fn two_versions_of_a_crate_are_both_read() {
    let folder = for_test("own-crates-two-versions");
    let manifest = |name: &str, version: &str, uses: &str| {
        format!("[package]\nname = \"{name}\"\nversion = \"{version}\"\nedition = \"2021\"\n\n[dependencies]\n{uses}\n")
    };

    for (user, version, method) in [("one", "1.0.0", "first"), ("two", "2.0.0", "second")] {
        write(&folder, &format!("{user}/shape/Cargo.toml"), &manifest("shape", version, ""));
        let shape =
            format!("pub struct Shape;\nimpl Shape {{ pub fn {method}(&self) -> u8 {{ {} }} }}\n", &version[..1]);
        write(&folder, &format!("{user}/shape/src/lib.rs"), &shape);
        write(&folder, &format!("{user}/Cargo.toml"), &manifest(user, "1.0.0", "shape = { path = \"shape\" }"));
        write(&folder, &format!("{user}/src/lib.rs"), "pub use shape::Shape;\npub fn make() -> Shape { Shape }\n");
    }

    let listed = "[package]\nname = \"tool\"\n\n[rust]\none = { path = \"../one\" }\ntwo = { path = \"../two\" }\n";
    write(&folder, "tool/package.toml", listed);
    write(&folder, "tool/src/main.nz", "let main () = print \"#{Rust.one.make.first} #{Rust.two.make.second}\"\n");
    assert_eq!(printed(&folder.join("tool")), "1 2\n");
}

/// The type of a literal can only be written in the literal.
#[test]
fn a_literal_beside_a_rust_value_gets_its_type_after_the_digits() {
    let team = team("literal");
    let tool = team.join("tool");
    let equal = |to: &str| {
        format!(
            "impl PartialEq<{to}> for Amount {{ fn eq(&self, x: &{to}) -> bool {{ self.0 as i128 == *x as i128 }} }}\n"
        )
    };
    let amount = format!("pub struct Amount(pub u64);\n{}{}{}", equal("u8"), equal("u64"), equal("u32"));
    write(&team, "crates/numbers/src/lib.rs", &amount);
    let said = |compared: &str| {
        let main = format!("use Rust.numbers.Amount\n\nlet main () =\n  let n = Amount 4096\n  {compared}\n");
        write(&tool, "src/main.nz", &main);
        nozomi(&tool, &["check"])
    };
    let help = "= help: it can be `u32`, `u64` and `u8`: write it after the digits, as in `4096u32`";

    let (worked, text) = said("print (n == 4096)");
    assert!(!worked && text.contains(help), "{text}");
    assert_eq!(said("print (n == 4096u32)"), ok(""));

    let (worked, text) = said("let x = 4096\n  print (n == x)");
    assert!(!worked && text.contains(help), "{text}");
}

/// Nothing that the whole program shares is made at its first use.
#[test]
fn a_value_that_only_a_running_program_makes_is_made_in_main() {
    let team = team("shared");
    let tool = team.join("tool");
    let source = "pub struct Word(String);\nimpl Word { pub fn new(text: &str) -> Word { Word(text.into()) } }\n";
    write(&team, "crates/numbers/src/lib.rs", source);

    let constants = [
        "const WORD: Rust.numbers.Word = Rust.numbers.Word.new \"tea\"",
        "const WORD: Rust.std.sync.OnceLock<u32> = Rust.std.sync.OnceLock.new",
        "const WORD: Rust.std.sync.LazyLock<u32> = Rust.std.sync.LazyLock.new fun () -> 3u32",
    ];

    for constant in constants {
        write(&tool, "src/main.nz", &format!("{constant}\n\nlet main () =\n  _ = &WORD\n  print \"tea\"\n"));

        for command in ["check", "run", "build"] {
            let (worked, text) = nozomi(&tool, &[command]);
            assert!(!worked && text.contains("error[const-call]: a `const` can't "), "{text}");
            assert!(text.contains("= help: make it in `main` and pass it along"), "{text}");
        }
    }
}

/// Rust itself looks for the only `impl` that fits.
#[test]
fn a_type_with_the_wrong_default_says_what_to_write() {
    let team = team("defaults");
    let tool = team.join("tool");
    let lengths = "\
pub struct Metres<T = f32>(pub T);
pub struct Feet<T = f32>(pub T);

pub trait Raw<T> { fn raw(of: T) -> Self; }
impl<T> Raw<Metres<T>> for Feet<T> { fn raw(of: Metres<T>) -> Self { Feet(of.0) } }

pub trait Made<T> { fn made(of: T) -> Self; }
impl<T, U: Raw<T>> Made<T> for U { fn made(of: T) -> Self { U::raw(of) } }

pub trait Again<T> { fn again(of: T) -> Self; }
impl<T, U: Made<T>> Again<T> for U { fn again(of: T) -> Self { U::made(of) } }
";
    write(&team, "crates/numbers/src/lib.rs", lengths);
    let with = |command: &str, function: &str, binding: &str| {
        let main = format!(
            "use Rust.numbers.{{Again, Feet, Made, Metres}}\n\n\
             let main () =\n  let {binding} = Feet.{function} (Metres 2.5f64)\n  print feet.0\n"
        );
        write(&tool, "src/main.nz", &main);
        nozomi(&tool, &[command])
    };

    // The only impl of `Raw` for a `Feet` says which one it is.
    assert_eq!(with("run", "made", "feet: Feet<f64>"), ok("2.5\n"));
    assert_eq!(with("run", "made", "feet"), ok("2.5\n"));

    let (worked, error) = with("check", "made", "feet: Feet<f32>");
    assert!(!worked && error.contains("--> src/main.nz:4:25"), "{error}");
    assert!(error.contains("= help: it is there for `Rust.numbers.Feet<f64>`"), "{error}");

    // One trait further, only Rust knows it.
    assert_eq!(with("run", "again", "feet: Feet<f64>"), ok("2.5\n"));

    let (worked, error) = with("run", "again", "feet");
    let help = "= help: `Feet` alone is the type with its default: for another one, write `let x: Feet<…> = …`";
    assert!(!worked && error.contains(help), "{error}");
}

/// Nozomi's own ranges are of integers.
#[test]
fn a_range_for_rust_is_written_in_the_call() {
    let team = team("ranges");
    let tool = team.join("tool");
    let with_keys =
        "pub fn keys(range: impl std::ops::RangeBounds<String>) -> bool { range.contains(&\"b\".into()) }\n";
    write(&team, "crates/numbers/src/lib.rs", with_keys);
    let said = |body: &str| {
        write(&tool, "src/main.nz", &format!("use Rust.numbers.keys\n\nlet main () =\n{body}"));
        nozomi(&tool, &["run"])
    };

    assert_eq!(said("  print (keys (\"a\"..=\"b\"))\n"), ok("true\n"));

    let (worked, error) = said("  let range = \"a\"..=\"b\"\n  print (keys range)\n");
    let help = "= help: a Rust function can take this one, if it is written out in the call";
    assert!(!worked && error.contains(help), "{error}");
}

/// Rust has two traits with this name.
#[test]
fn a_missing_write_says_what_is_written() {
    let team = team("written");
    let tool = team.join("tool");
    let crate_with_both =
        "pub fn text(_: &mut impl std::fmt::Write) {}\npub fn bytes(_: &mut impl std::io::Write) {}\n";
    write(&team, "crates/numbers/src/lib.rs", crate_with_both);
    let said = |started: &str, call: &str| {
        let main = format!("use Rust.numbers\n\nlet main () =\n  let mut out{started}\n  numbers.{call} &mut out\n");
        write(&tool, "src/main.nz", &main);
        nozomi(&tool, &["check"])
    };
    let (text, bytes) = (" = \"\"", ": Vector<u8> = []");

    assert_eq!(said(text, "text"), ok(""));
    assert_eq!(said(bytes, "bytes"), ok(""));

    let (worked, error) = said(bytes, "text");
    assert!(!worked && error.contains("= help: this writes text: it can write into a `String`"), "{error}");

    let (worked, error) = said(text, "bytes");
    assert!(!worked && error.contains("= help: this writes bytes: it can write into a `Vector<u8>`"), "{error}");
}

/// An `impl Iterator` and an `impl Display` have no type that a program can name.
#[test]
fn the_edits_for_a_value_without_a_name() {
    let team = team("nameless");
    let tool = team.join("tool");
    let trees = "\
#[derive(Clone)]
pub struct Tree { pub size: u32 }
pub struct Wood { trees: Vec<Tree> }
impl Wood {
    pub fn new() -> Wood { Wood { trees: (1..4).map(|size| Tree { size }).collect() } }
    pub fn trees(&self) -> impl Iterator<Item = &Tree> { self.trees.iter() }
}
pub fn shown(n: u32) -> impl std::fmt::Display { format!(\"<{n}>\") }
";
    write(&team, "crates/numbers/src/lib.rs", trees);
    let said = |command: &str, function: &str, end: &str| {
        let main = format!(
            "use Rust.numbers.{{Tree, Wood, shown}}\n\n{function}\n\n\
             let main () =\n  let wood = Wood.new\n  print (trees_of &wood).len\n{end}"
        );
        write(&tool, "src/main.nz", &main);
        nozomi(&tool, &[command])
    };
    let fixed = |function: &str| {
        said("fix", function, "");
        assert_eq!(nozomi(&tool, &["run"]), ok("3\n"));
        fs::read_to_string(tool.join("src/main.nz")).unwrap()
    };

    let text = fixed("let trees_of (wood: &Wood) = wood.trees");
    assert!(text.contains("let trees_of (wood: &Wood) : Vector<&Tree> = wood.trees\n"), "{text}");

    // A type that is there stays, and the trees of a wood that is gone need copies.
    let text = fixed("let trees_of (wood: &Wood) : Vector<Tree> = wood.trees");
    assert!(text.contains(": Vector<Tree> = wood.trees |> .map .clone\n"), "{text}");
    let text = fixed("let trees_of (_: &Wood) =\n  let wood = Wood.new\n  wood.trees");
    assert!(text.contains("\n  wood.trees |> .map .clone\n"), "{text}");

    let text = "  let text: String = shown 3\n  print text\n";
    let (worked, error) = said("check", "let trees_of (wood: &Wood) : Vector<Tree> = []", text);
    assert!(!worked && error.contains("+   let text: String = \"#{shown 3}\"\n"), "{error}");
}

/// The docs of a crate have all its names, and the program only those that it writes right.
#[test]
fn a_misspelt_name_of_a_crate_gets_the_right_one() {
    let folder = for_test("own-crates-names").canonicalize().unwrap();
    write(&folder, "rooms/Cargo.toml", "[package]\nname = \"rooms\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    write(
        &folder,
        "rooms/src/lib.rs",
        r#"pub struct Room(Lamp);
impl Room {
    pub fn furnished() -> Room { Room(Lamp) }
    pub fn ventilate(&self) -> u32 { 1 }
    pub fn steps(&self) -> Steps { Steps }
    pub fn lamp(&self) -> &Lamp { &self.0 }
    pub fn turn(&self) -> u32 { 2 }
    pub fn fun(&self) -> u32 { 3 }
    #[doc(hidden)]
    pub fn demolish(&self) {}
}
impl std::ops::Deref for Room {
    type Target = Lamp;
    fn deref(&self) -> &Lamp { &self.0 }
}

pub struct Bell(pub u32);
impl std::io::Write for Bell {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> { Ok(bytes.len()) }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

pub struct Steps;
impl Iterator for Steps {
    type Item = u32;
    fn next(&mut self) -> Option<u32> { None }
}

pub trait Weighed {
    fn weight(&self) -> u32;
}
impl Weighed for u32 {
    fn weight(&self) -> u32 { *self }
}

#[derive(Clone)]
pub struct Lamp;
impl Lamp {
    pub fn brightness(&self) -> u32 { 7 }
}

pub trait Heated {
    fn temperature(&self) -> u32 { 20 }
}
impl Heated for Room {}

pub struct Shelf<T>(Vec<T>);
impl<T> Shelf<T> {
    pub fn holding(item: T) -> Shelf<T> { Shelf(vec![item]) }
}
impl Shelf<u32> {
    pub fn heaviest(&self) -> u32 { self.0[0] }
}

pub trait Measured {
    fn centimetres(&self) -> u32;
}
impl Measured for u32 {
    fn centimetres(&self) -> u32 { self * 100 }
}

pub mod doors {
    pub fn unlocked() -> u32 { 3 }
}
"#,
    );
    let tool = folder.join("tool");
    write(&tool, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nrooms = { path = \"../rooms\" }\n");
    let helps = |program: &str| -> Vec<String> {
        let uses = "use Rust.rooms\nuse Rust.rooms.{Bell, Room, Shelf, Measured}\n\n";
        write(&tool, "src/main.nz", &format!("{uses}let main () =\n  let room = Room.furnished\n{program}"));
        let (_, said) = nozomi(&tool, &["check"]);
        let helps = said.lines().filter_map(|l| l.trim().strip_prefix("= help: "));
        helps.map(String::from).collect()
    };

    let near = [
        ("  print room.ventlate\n", "did you mean `ventilate`?"),
        ("  print room.tun\n", "did you mean `turn`?"),
        // What a `Room` leads to, and a trait.
        ("  print room.brightnes\n", "did you mean `brightness`?"),
        ("  print room.temprature\n", "did you mean `temperature`?"),
        ("  let other = Room.furnishd\n", "did you mean `Rust.rooms.Room.furnished`?"),
        ("  print (Shelf.holding 3u32).heavest\n", "did you mean `heaviest`?"),
        ("  print 3u32.centimeters\n", "did you mean `centimetres`?"),
        ("  print rooms.doors.unloked\n", "did you mean `unlocked`?"),
        // The right name, whose trait has no `use` here.
        (
            "  let mut bell = Bell 0\n  bell.wirte_all []\n",
            "did you mean `write_all`? It needs `use Rust.std.io.Write` in this file",
        ),
        (
            "  let mut bell = Bell 0\n  bell.write_all []\n",
            "a Rust trait has it: add `use Rust.std.io.Write` to this file",
        ),
        ("  print 3u32.weight\n", "a Rust trait has it: add `use Rust.rooms.Weighed` to this file"),
        ("  let other = room.lamp.clne\n", "did you mean `clone`?"),
        ("  let text = \"a\".repat 3\n", "did you mean `repeat`?"),
    ];

    for (program, help) in near {
        assert!(helps(program).contains(&help.to_string()), "{program}: {:?}", helps(program));
    }

    // Something that isn't there, or not in this way.
    let none = [
        "  room.demolsh\n",
        "  let other = room.furnishd\n",
        "  print (Room.ventlate room)\n",
        "  print (Shelf.holding \"a\").heavest\n",
        "  print \"a\".centimeters\n",
        // An iterator of a crate has the methods of a Vector here.
        "  print \"#{room.steps.step_by 2:?}\"\n",
        "  print \"#{room.steps.size_hnt:?}\"\n",
    ];

    for program in none {
        assert!(!helps(program).iter().any(|help| help.starts_with("did you mean")), "{program}: {:?}", helps(program));
    }

    // It is a guess, so nobody writes it.
    helps("  print room.ventlate\n");
    let (_, said) = nozomi(&tool, &["fix"]);
    assert!(said.contains("ventilate"), "{said}");
    assert!(fs::read_to_string(tool.join("src/main.nz")).unwrap().contains("ventlate"));
    helps("  print rooms.doors.unloked\n");
    let (_, said) = nozomi(&tool, &["fix"]);
    assert!(said.contains("+   print rooms.doors.unlocked"), "{said}");
}

/// Not the function, but the argument that has another type, and the `let` whose value is no Room yet.
#[test]
fn an_error_leads_to_the_argument_or_the_let() {
    let folder = for_test("own-crates-places").canonicalize().unwrap();
    write(&folder, "mazes/Cargo.toml", "[package]\nname = \"mazes\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    write(
        &folder,
        "mazes/src/lib.rs",
        r#"pub trait Maze {
    type Place;
}
pub struct Garden;
#[derive(Clone, Copy)]
pub struct Tile(pub u32);
impl Maze for Garden {
    type Place = Tile;
}
pub fn way<M: Maze>(_maze: &M, _start: M::Place, _steps: u32) -> u32 { 1 }

pub struct Lamp;
impl Lamp {
    pub fn brightness(&self) -> u32 { 7 }
}
pub struct Room(Lamp);
impl Room {
    pub fn lit(on: bool) -> Result<Room, String> { if on { Ok(Room(Lamp)) } else { Err("dark".into()) } }
}
impl std::ops::Deref for Room {
    type Target = Lamp;
    fn deref(&self) -> &Lamp { &self.0 }
}
"#,
    );
    let tool = folder.join("tool");
    write(&tool, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nmazes = { path = \"../mazes\" }\n");
    let said = |program: &str| {
        let start = "use Rust.mazes.{Garden, Room, way}\n\nlet main () : Result<(), String> =\n";
        write(&tool, "src/main.nz", &format!("{start}{program}  Ok ()\n"));
        nozomi(&tool, &["check"]).1
    };

    let place = said("  print (way &Garden \"a\" 3)\n");
    assert!(place.contains("main.nz:4:22") && place.contains("found `String`"), "{place}");
    let room = said("  let room = Room.lit true\n  print room.brightness\n");
    assert!(room.contains("where `room` gets its value"), "{room}");
}

/// A crate can give its types a trait of another crate, with more types in its brackets.
#[test]
fn a_bound_with_types_of_two_crates_is_known() {
    let folder = for_test("own-crates-bounds").canonicalize().unwrap();
    let manifest = |name: &str, more: &str| {
        format!("[package]\nname = \"{name}\"\nversion = \"1.0.0\"\nedition = \"2021\"\n{more}")
    };
    write(&folder, "runs/Cargo.toml", &manifest("runs", ""));
    write(
        &folder,
        "runs/src/lib.rs",
        r#"pub trait Runs<Job> {
    fn run(&mut self, job: Job) -> u32;
}
impl<R: Runs<Job>, Job> Runs<Job> for &mut R {
    fn run(&mut self, job: Job) -> u32 { (**self).run(job) }
}
"#,
    );
    write(&folder, "hub/Cargo.toml", &manifest("hub", "[dependencies]\nruns = { path = \"../runs\" }\n"));
    write(
        &folder,
        "hub/src/lib.rs",
        r#"use runs::Runs;

pub struct Work<T>(pub T);

#[derive(Clone)]
pub struct Engine(pub u32);
impl<T> Runs<Work<T>> for Engine {
    fn run(&mut self, _: Work<T>) -> u32 { self.0 }
}
impl Runs<Work<u8>> for u64 {
    fn run(&mut self, job: Work<u8>) -> u32 { *self as u32 + job.0 as u32 }
}

/// Its borrow runs too.
#[derive(Clone)]
pub struct Belt(pub u32);
impl Runs<Work<u8>> for Belt {
    fn run(&mut self, _: Work<u8>) -> u32 { self.0 }
}
impl Runs<Work<u8>> for &Belt {
    fn run(&mut self, _: Work<u8>) -> u32 { self.0 * 2 }
}

pub fn start<R: Runs<Work<u8>>>(mut runs: R) -> u32 { runs.run(Work(1)) }

pub struct Filter(String);
impl<S: AsRef<str>> From<S> for Filter {
    fn from(text: S) -> Filter { Filter(text.as_ref().into()) }
}
pub fn shown(filter: impl Into<Filter>) -> String { filter.into().0 }
"#,
    );
    let tool = folder.join("tool");
    write(&tool, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nhub = { path = \"../hub\" }\n");
    let does = |command: &str, call: &str| {
        let main = format!(
            "use Rust.hub.{{Belt, Engine, shown, start}}\n\nstruct Money\n  cents: u32\n\n\
             let main () =\n  let mut engine = Engine 3u32\n  let belt = Belt 4u32\n  print ({call})\n  \
             print \"#{{engine.0}} #{{belt.0}}\"\n"
        );
        write(&tool, "src/main.nz", &main);
        nozomi(&tool, &[command])
    };

    let right = [
        ("start engine.clone", "3"),
        ("start (&mut engine)", "3"),
        ("start belt.clone", "4"),
        ("start &belt", "8"),
        ("start 5u64", "6"),
        ("shown \"one\"", "one"),
    ];

    for (call, printed) in right {
        assert_eq!(does("run", call), ok(&format!("{printed}\n3 4\n")), "{call}");
    }

    let wrong = [
        ("start &engine", "`&Rust.hub.Engine` doesn't implement `Runs`"),
        ("start 5u32", "`u32` doesn't implement `Runs<Work>`"),
        ("start \"one\"", "`String` doesn't implement `Runs<Work>`"),
        ("start Money { cents: 1 }", "`Money` doesn't implement `Runs<Work>`"),
        ("shown (1u8, 2u8)", "`(u8, u8)` doesn't implement `Into<hub::Filter>`"),
        ("shown 5u32", "`u32` doesn't implement `Into<hub::Filter>`"),
    ];

    for (call, message) in wrong {
        let (worked, said) = does("check", call);
        assert!(!worked && said.contains(message), "{call}: {said}");
    }
}

/// What a crate gives as an `impl Count` has only a `&mut dyn Count` as its type.
#[test]
fn a_trait_in_the_place_of_a_type_gets_its_dyn() {
    let team = team("trait-as-type");
    let tool = team.join("tool");
    let counter = "\
pub trait Count { fn next_one(&mut self) -> u32; }
struct Up(u32);
impl Count for Up { fn next_one(&mut self) -> u32 { self.0 += 1; self.0 } }
pub fn counter() -> impl Count { Up(0) }
";
    write(&team, "crates/numbers/src/lib.rs", counter);
    let program = |ty: &str, given: &str| {
        format!(
            "use Rust.numbers.{{Count, counter}}\n\nlet twice (c: {ty}) = c.next_one + c.next_one\n\n\
             let main () =\n  let mut c = counter\n  print (twice {given})\n"
        )
    };
    write(&tool, "src/main.nz", &program("&mut Count", "&mut c"));
    nozomi(&tool, &["fix"]);
    assert_eq!(fs::read_to_string(tool.join("src/main.nz")).unwrap(), program("&mut dyn Count", "(dyn &mut c)"));
    assert_eq!(nozomi(&tool, &["run"]), ok("3\n"));
}

/// Values of several types in one list, which a trait of a crate has in its boxes.
#[test]
fn a_list_can_have_the_boxes_of_a_trait() {
    let folder = for_test("own-crates-boxes").canonicalize().unwrap();
    write(&folder, "rules/Cargo.toml", "[package]\nname = \"rules\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    let rules = "\
pub trait Rule: Send + Sync { fn cents(&self, base: u64) -> u64; }
struct Flat;
impl Rule for Flat { fn cents(&self, _: u64) -> u64 { 5 } }
pub fn usual() -> Vec<Box<dyn Rule>> { vec![Box::new(Flat)] }
pub fn boxed(rule: impl Rule + 'static) -> Box<dyn Rule> { Box::new(rule) }
#[derive(Clone, Copy, Debug)]
pub enum Kind { Letter, Parcel }
#[derive(Debug)]
pub struct Item { pub kind: Kind }
pub struct Table;
impl Table {
    pub fn read() -> Table { Table }
    pub fn of_json(_: &str) -> Table { Table }
    pub fn rows(&self) -> u32 { 2 }
    pub fn columns(&self) -> u32 { 3 }
}
";
    write(&folder, "rules/src/lib.rs", rules);
    let tool = folder.join("tool");
    write(&tool, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nrules = { path = \"../rules\" }\n");
    let program = |add: &str, rest: &str| {
        format!(
            "use Rust.rules.{{Item, Rule, Table, boxed, usual}}\n\nstruct Share\n  percent: u64\n\nimpl Rule for Share\n  \
             let cents &self (base: u64) : u64 = base * self.percent / 100\n\nstruct Desk\n  rules: Vector<Box<dyn Rule>>\n\n\
             impl Desk\n  let add &mut self (share: Share) = self.rules.push {add}\n\nlet main () =\n  \
             let mut desk = Desk {{ rules: usual }}\n  desk.add Share {{ percent: 20 }}\n  \
             print \"#{{desk.rules.map (fun rule -> rule.cents 200):?}}\"\n{rest}"
        )
    };
    // No list of the program names `Kind`, and the field of `Item` says which enum it is.
    let right = program("(boxed share)", "  print \"#{Item { kind: .Letter }:?}\"\n");
    write(&tool, "src/main.nz", &right);
    let printed = "[5, 40]\nItem { kind: Letter }\n";
    assert_eq!(nozomi(&tool, &["run"]), ok(printed));
    assert_eq!(nozomi(&tool, &["build"]), ok("built target/release/tool\n"));
    assert_eq!(run("target/release/tool", &tool, &[]), ok(printed));

    let only_rust = "only Rust puts a value in a `Box<dyn Rule>`: give it to a function of a crate, such as \
                     `pub fn boxed(x: impl Rule + 'static) -> Box<dyn Rule>`";

    for (add, rest, message, help) in [
        ("share", "", "expected `dyn Rust.rules.Rule`, found `Share`", only_rust),
        ("(dyn &share)", "", "expected a `Box` with a `dyn Rust.rules.Rule`, found a borrow", only_rust),
        (
            "(boxed share)",
            "  let kind = .Letter\n",
            "nothing says here that `.Letter` is one of `Rust.rules.Kind`",
            "write `use Rust.rules.Kind` above, and `Kind.Letter` here",
        ),
        (
            "(boxed share)",
            "  let t = Table.new\n",
            "`Rust.rules.Table.new` isn't defined",
            "`Table` has `read` and `of_json`",
        ),
        (
            "(boxed share)",
            "  print Table.read.height\n",
            "a `Rust.rules.Table` has no field or method `height`",
            "it has `rows` and `columns`",
        ),
    ] {
        write(&tool, "src/main.nz", &program(add, rest));
        let (worked, said) = nozomi(&tool, &["check"]);
        assert!(!worked && said.contains(&format!("]: {message}\n")), "{message}\n{said}");
        assert!(said.contains(&format!("= help: {help}\n")), "{help}\n{said}");
    }
}

/// Without `package.toml`, Cargo couldn't say anything about the crates.
#[test]
fn a_program_is_linked_again_without_cargo() {
    let team = team("read-once");
    let path = team.join("tool/src/main.nz");
    let (path, text) = (path.to_str().unwrap(), std::fs::read_to_string(&path).unwrap());
    let first = link_for_build(path, &text, false, None, CratesFor::Run);
    assert!(first.errors.is_empty(), "{:?}", first.errors);
    std::fs::remove_file(team.join("tool/package.toml")).unwrap();

    // It needs less of the crates now, and more.
    let text = text
        .replace("store.total.euro", "Money { cents: 100 }.euro")
        .replace("store.add", "_ = store.total\n  store.add");
    let again = |read| link_edited(path, &text, false, &[], CratesFor::Run, read);
    let second = again(first.read);
    assert!(second.errors.is_empty(), "{:?}", second.errors);
    let third = again(second.read);
    assert!(third.errors.is_empty(), "{:?}", third.errors);
    assert!(!again(AlreadyRead::default()).errors.is_empty());
}

/// A crate with a server and its clients, and a tool that uses it.
fn with_prices(folder: PathBuf) -> PathBuf {
    write(
        &folder,
        "prices/Cargo.toml",
        "[package]\nname = \"prices\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n\
         tokio = { version = \"1\", features = [\"net\", \"io-util\", \"rt\", \"time\"] }\n",
    );
    write(
        &folder,
        "prices/src/lib.rs",
        r#"use std::{io, net::SocketAddr, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub struct Server(SocketAddr);

/// Answers each client with the length of what it says.
pub async fn serve() -> io::Result<Server> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let server = Server(listener.local_addr()?);
    tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut said = [0; 64];
                while let Ok(count @ 1..) = client.read(&mut said).await {
                    client.write_all(count.to_string().as_bytes()).await.unwrap();
                }
            });
        }
    });
    Ok(server)
}

impl Server {
    pub fn address(&self) -> String { self.0.to_string() }

    pub async fn price(&self, name: &str) -> io::Result<String> {
        let mut client = TcpStream::connect(self.0).await?;
        client.write_all(name.as_bytes()).await?;
        tokio::time::sleep(Duration::from_millis(2)).await;
        let mut said = [0; 64];
        let count = client.read(&mut said).await?;
        Ok(String::from_utf8_lossy(&said[..count]).into())
    }

    /// It starts a task without being `async` itself.
    pub fn warm_up(&self) { tokio::spawn(TcpStream::connect(self.0)); }
}
"#,
    );
    write(&folder, "tool/package.toml", "[package]\nname = \"tool\"\n\n[rust]\nprices = { path = \"../prices\" }\n");
    folder
}

/// A crate that is built on Tokio, and a program that waits for it next to sockets and times
/// of its own. Nothing is built before, as on a new computer.
#[test]
fn a_crate_can_be_built_on_tokio() {
    let folder = with_prices(for_test("own-crates-tokio"));
    write(
        &folder,
        "tool/src/main.nz",
        r##"use Rust.prices.{Server, serve}

let async ask (address: &String) : Result<String, Net.Error> =
  let socket = try await Net.connect address
  try await socket.write_text "a cup"
  let mut buffer = []
  let bytes = try await socket.read &mut buffer
  Ok (String.from_utf8 bytes |> .unwrap_or "?")

let async all () : Result<(), String> =
  let server = try (await serve |> .map_err fun e -> "#{e}")
  server.warm_up
  print "#{await server.price "tea":?}"
  let (theirs, ours) = await join (server.price "coffee") (ask server.address)
  print "#{theirs:?} #{ours:?}"
  let (_, price) = await join (Time.sleep (millis 5)) (server.price "a pot")
  print "#{price:?}"
  let sum: Atomic<u32> = Atomic.new 0
  par for name in ["a", "bb", "ccc", "dddd"]
    let price: u32 = await server.price name |> .unwrap |> .parse |> .unwrap
    _ = sum.fetch_add price .Relaxed
  print "#{sum.load .Relaxed}"
  Ok ()

let async main () : Result<(), String> = await all
"##,
    );
    assert_eq!(printed(&folder.join("tool")), "Ok \"3\"\nOk \"6\" Ok \"5\"\nOk \"5\"\n10\n");
}

/// Also while the tasks of the crate still wait.
#[test]
fn a_program_ends_with_a_crate_on_tokio() {
    let tool = with_prices(kept_for_test("own-crates-tokio-ends")).join("tool");
    let gives = r##"use Rust.prices.serve

let async main () : Result<u8, String> =
  _ = try (await serve |> .map_err fun e -> "#{e}")
  print "it runs"
  Ok 7
"##;
    // The task still waits for the crate then.
    let exits = r##"use Rust.prices.{Server, serve}

let async asks (server: Server) =
  while true
    _ = await server.price "tea"

let async main () =
  let server = await serve |> .unwrap
  await Task.scope fun tasks ->
    tasks.spawn (asks server)
    _ = await Time.sleep (millis 20)
    print "it runs"
    Process.exit 7
"##;

    for source in [gives, exits] {
        write(&tool, "src/main.nz", source);
        assert_eq!(nozomi(&tool, &["build"]), ok("built target/release/tool\n"));

        for (program, args) in [(env!("CARGO_BIN_EXE_nozomi"), &["run"][..]), ("target/release/tool", &[])] {
            let mut command = Command::new(program);
            let out = command.args(args).current_dir(&tool).env_remove("RUSTUP_TOOLCHAIN").output().unwrap();
            let (printed, said) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            assert_eq!((&*printed, out.status.code()), ("it runs\n", Some(7)), "{program} {source}: {said}");
        }
    }
}

/// What a crate lends to other threads is let go of once at most, also if one of them fails half way.
#[test]
fn a_function_that_fails_while_it_changes_something_ends_the_program() {
    let folder = for_test("own-crates-half-way").canonicalize().unwrap();
    write(&folder, "lists/Cargo.toml", "[package]\nname = \"lists\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    write(
        &folder,
        "lists/src/lib.rs",
        r#"#[derive(Clone, Debug)]
pub struct Loud(pub u32);
impl Loud { pub fn new(number: u32) -> Loud { Loud(number) } }
impl Drop for Loud { fn drop(&mut self) { eprintln!("dropped {}", self.0) } }
pub fn on_threads<T: Send>(all: &mut [T], change: impl Fn(&mut T) + Sync) {
    std::thread::scope(|s| all.iter_mut().for_each(|x| { s.spawn(|| change(x)); }));
}
pub fn catching(change: impl Fn(&mut Vec<Loud>)) {
    let mut all = vec![Loud(1), Loud(2)];
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| change(&mut all)));
}
"#,
    );
    write(&folder, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nlists = { path = \"lists\" }\n");
    let source = r##"use Rust.lists.{Loud, catching, on_threads}

let main (how: String) =
  let mut rows = [["a"], ["b"], ["c"]]

  if how == "threads" then
    on_threads (&mut rows) fun row ->
      row.push "half"
      print row[5]

  if how == "values" then
    catching fun all ->
      all.push (Loud.new 3)
      all.swap 0 7

  if how == "longer" then
    on_threads (&mut rows) fun row -> row.push "end"

  print "#{rows:?}"
"##;
    write(&folder, "src/main.nz", source);
    assert_eq!(nozomi(&folder, &["build"]), ok("built target/release/tool\n"));

    for (how, why) in [("threads", "index 5 is out of bounds"), ("values", "index 7 is out of bounds"), ("longer", "")]
    {
        for (program, args) in
            [(env!("CARGO_BIN_EXE_nozomi"), &["run", "src/main.nz", how][..]), ("target/release/tool", &[how])]
        {
            let mut command = Command::new(program);
            let out = command.args(args).current_dir(&folder).env_remove("RUSTUP_TOOLCHAIN").output().unwrap();
            let (printed, said) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));

            if why.is_empty() {
                assert_eq!(printed, "[[\"a\", \"end\"], [\"b\", \"end\"], [\"c\", \"end\"]]\n", "{program}: {said}");
                continue;
            }

            assert!(printed.is_empty() && said.contains(why), "{program} {how}: {printed}{said}");
            // It ends by itself, without a signal.
            assert!(out.status.code().is_some_and(|code| code != 0), "{program} {how}: {said}");
            (1..=3)
                .for_each(|n| assert!(said.matches(&format!("dropped {n}")).count() <= 1, "{program} {how}: {said}"));
        }
    }
}

/// `rustdoc` shows `impl<I: Flow> IntoFlow for I` once more at each type of another crate.

/// A `within`, a `join`, a `race` and a `Time.sleep` do the same in a function that a crate
/// awaits on its own threads as in a task of Nozomi.
#[test]
fn handlers_wait_as_tasks_do() {
    let folder = kept_for_test("own-crates-handlers");
    let desk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/rust-crates/desk");

    for file in ["Cargo.toml", "src/lib.rs", "src/labels.rs", "src/services.rs", "src/states.rs", "src/told.rs"] {
        write(&folder, &format!("desk/{file}"), &fs::read_to_string(desk.join(file)).unwrap());
    }

    let listed = "[package]\nname = \"tool\"\n\n[rust]\ndesk = { path = \"../desk\" }\ntokio = \"1\"\n";
    write(&folder, "tool/package.toml", listed);
    write(&folder, "tool/src/main.nz", include_str!("fixtures/handler-waits.nz"));
    assert_eq!(printed(&folder.join("tool")), include_str!("fixtures/handler-waits.out"));
}

#[test]
fn a_trait_of_one_crate_is_for_all_types_of_another() {
    let folder = for_test("own-crates-blanket");
    let manifest = |name: &str, uses: &str| {
        format!("[package]\nname = \"{name}\"\nversion = \"1.0.0\"\nedition = \"2021\"\n\n[dependencies]\n{uses}\n")
    };
    let flow = "pub trait Flow { type Item; fn next(&mut self) -> Option<Self::Item>; }\n\
                pub trait IntoFlow { type Item; fn start(self) -> Option<Self::Item>; }\n\
                impl<I: Flow> IntoFlow for I {\n    type Item = I::Item;\n    \
                fn start(mut self) -> Option<I::Item> { self.next() }\n}\n\
                pub fn first<T: IntoFlow>(of: T) -> Option<T::Item> { of.start() }\n";
    let rows = "pub struct Rows<F> { made: Vec<F> }\n\
                impl<F> flow::Flow for Rows<F> {\n    type Item = F;\n    \
                fn next(&mut self) -> Option<F> { self.made.pop() }\n}\n\
                pub fn rows<F>(made: Vec<F>) -> Rows<F> { Rows { made } }\n";
    write(&folder, "flow/Cargo.toml", &manifest("flow", ""));
    write(&folder, "flow/src/lib.rs", flow);
    write(&folder, "rows/Cargo.toml", &manifest("rows", "flow = { path = \"../flow\" }"));
    write(&folder, "rows/src/lib.rs", rows);
    let listed = "[package]\nname = \"tool\"\n\n[rust]\nflow = { path = \"../flow\" }\nrows = { path = \"../rows\" }\n";
    write(&folder, "tool/package.toml", listed);
    write(&folder, "tool/src/main.nz", "let main () = print \"#{Rust.flow.first (Rust.rows.rows [1u32, 2]):?}\"\n");
    assert_eq!(printed(&folder.join("tool")), "Some 2\n");
}

/// The errors of `anyhow` and `eyre` have their causes only in `{:#}`, and nothing can ask for them
/// once the program is over.
#[test]
fn an_error_that_ends_the_program_says_what_caused_it() {
    let folder = for_test("own-crates-causes").canonicalize().unwrap();
    write(&folder, "faults/Cargo.toml", "[package]\nname = \"faults\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    write(
        &folder,
        "faults/src/lib.rs",
        r#"use std::fmt;

/// An error and what was said about it.
#[derive(Debug)]
pub struct Fault(Vec<String>);

impl<E: std::error::Error> From<E> for Fault {
    fn from(e: E) -> Fault {
        Fault(vec![e.to_string()])
    }
}
impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let said = if f.alternate() { self.0.join(": ") } else { self.0[0].clone() };
        f.write_str(&said)
    }
}

pub fn open(name: &str) -> Result<u32, Fault> {
    let mut fault = Fault::from(name.parse::<u32>().unwrap_err());
    fault.0.insert(0, format!("can't open {name}"));
    Err(fault)
}
"#,
    );
    let tool = folder.join("tool");
    write(&tool, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nfaults = { path = \"../faults\" }\n");
    let whole = "error: can't open it: invalid digit found in string\n";

    // Of a `main`, of a script, of a `main` that only has its text, and of a task.
    let programs = [
        ("let main () =\n  if let Err e = open \"it\" then print \"#{e}\"\n  print (try open \"it\")\n", whole),
        ("print \"can't open it\"\nprint (try open \"it\")\n", whole),
        ("let main () : Result<(), Error> =\n  print \"can't open it\"\n  print (try open \"it\")\n", whole),
        (
            "let async late () =\n  print (try open \"it\")\n\nlet async main () =\n  await Task.scope fun tasks ->\n    \
             tasks.spawn_isolated late\n  print \"can't open it\"\n",
            "error: a task failed: can't open it: invalid digit found in string\n",
        ),
    ];

    for (program, error) in programs {
        write(&tool, "src/main.nz", &format!("use Rust.faults.open\n\n{program}"));
        assert_eq!(nozomi(&tool, &["build"]), ok("built target/release/tool\n"), "{program}");

        for (of, args) in [(env!("CARGO_BIN_EXE_nozomi"), &["run"][..]), ("target/release/tool", &[])] {
            let out = Command::new(of).args(args).current_dir(&tool).env_remove("RUSTUP_TOOLCHAIN").output().unwrap();
            let (printed, said) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            assert_eq!((&*printed, &*said), ("can't open it\n", error), "{of} {program}");
        }
    }
}

/// As in `rusqlite`, a tuple is a list of values if each part of it is a value.
#[test]
fn the_help_names_the_part_that_a_crate_does_not_take() {
    let folder = for_test("own-crates-parts").canonicalize().unwrap();
    write(&folder, "rows/Cargo.toml", "[package]\nname = \"rows\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    write(
        &folder,
        "rows/src/lib.rs",
        r#"pub trait Value {}
impl Value for u32 {}
impl Value for String {}
impl Value for &str {}
impl<T: Value> Value for Option<T> {}

pub trait Values {}
impl<A: Value, B: Value> Values for (A, B) {}

pub fn add(_: impl Values) {}

/// It leads to its bytes.
#[derive(Clone)]
pub struct Body(Vec<u8>);

impl std::ops::Deref for Body {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}
pub fn body() -> Body {
    Body(vec![1])
}
"#,
    );
    let tool = folder.join("tool");
    write(&tool, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nrows = { path = \"../rows\" }\n");
    let copy = "what is in it leads to a `Vector<u8>`: write `(*x).clone` for a copy of that";
    let programs = [
        ("let main () = add (1u32, Money { cents: 2 })", "it would if `Money` implemented `Value`"),
        ("let main () = add (1u32, Some (Money { cents: 2 }))", "it would if `Money` implemented `Value`"),
        ("let main () = add (Some 1u32, [1u32])", "it would if `Vector<u32>` implemented `Value`"),
        ("let bytes () : Result<Vector<u8>, String> = Ok body\n\nlet main () = print bytes.is_ok", copy),
        ("let bytes () : Vector<u8>? = Some body\n\nlet main () = print bytes.is_some", copy),
    ];

    for (program, help) in programs {
        let text = format!("use Rust.rows.{{add, body}}\n\nstruct Money\n  cents: u32\n\n{program}\n");
        write(&tool, "src/main.nz", &text);
        let (_, said) = nozomi(&tool, &["check"]);
        let hints: Vec<&str> = said.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).collect();
        assert!(hints.contains(&help), "{program}: {said}");
    }
}

/// A prelude can have a trait without its name, for Rust's `use bits::prelude::*`.
#[test]
fn the_help_says_where_a_crate_has_a_name() {
    let folder = for_test("own-crates-place").canonicalize().unwrap();
    write(&folder, "bits/Cargo.toml", "[package]\nname = \"bits\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    write(
        &folder,
        "bits/src/lib.rs",
        r#"pub mod prelude {
    pub use crate::vec::BitVec;
    pub use crate::view::BitView as _;
}
pub mod vec {
    pub struct BitVec;
    pub struct Part;
}
pub mod view {
    pub trait BitView {}
    pub struct Part;
}
"#,
    );
    let tool = folder.join("tool");
    write(&tool, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nbits = { path = \"../bits\" }\n");
    let programs = [
        ("prelude.BitView", Some("it is `Rust.bits.view.BitView`")),
        ("BitVec", Some("it is `Rust.bits.prelude.BitVec`")),
        ("prelude.BitVek", Some("did you mean `BitVec`?")),
        // There are two of them.
        ("prelude.Part", None),
    ];

    for (name, help) in programs {
        write(&tool, "src/main.nz", &format!("use Rust.bits.{name}\n\nlet main () = print 1\n"));
        let (_, said) = nozomi(&tool, &["check"]);
        let hint = said.lines().find_map(|l| l.trim().strip_prefix("= help: "));
        assert_eq!(hint, help, "{name}: {said}");
    }
}

/// No line of the program names one of these crates.
#[test]
fn the_help_adds_a_name_of_a_crate_that_is_only_listed() {
    let folder = for_test("own-crates-listed").canonicalize().unwrap();

    for (name, code) in [
        ("hashes", "pub struct Sha256;\npub struct Digest;\nimpl Sha256 { pub fn new() -> Sha256 { Sha256 } }\n"),
        ("marks", "pub mod inside { pub struct Mark; }\npub use inside::Mark;\npub struct Digest;\n"),
    ] {
        let manifest = format!("[package]\nname = \"{name}\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
        write(&folder, &format!("{name}/Cargo.toml"), &manifest);
        write(&folder, &format!("{name}/src/lib.rs"), code);
    }

    let tool = folder.join("tool");
    let crates = "hashes = { path = \"../hashes\" }\nmarks = { path = \"../marks\" }\n";
    write(&tool, "package.toml", &format!("[package]\nname = \"tool\"\n\n[rust]\n{crates}"));
    let programs = [
        ("let main () =\n  _ = Sha256.new", Some("use Rust.hashes.Sha256")),
        ("let see (_mark: &Mark) = print \"a\"\n\nlet main () = print \"a\"", Some("use Rust.marks.Mark")),
        // Both have one.
        ("let see (_digest: &Digest) = print \"a\"\n\nlet main () = print \"a\"", None),
        ("let see (_mark: &Merk) = print \"a\"\n\nlet main () = print \"a\"", None),
    ];

    // Nothing builds the crates for the help of an error.
    write(
        &tool,
        "src/main.nz",
        "use Rust.hashes.Digest\n\nlet see (_digest: &Digest) = print \"a\"\n\nlet main () = print \"a\"\n",
    );
    let (worked, said) = nozomi(&tool, &["check"]);
    assert!(worked, "{said}");

    for (program, line) in programs {
        write(&tool, "src/main.nz", &format!("{program}\n"));
        let (_, said) = nozomi(&tool, &["check"]);
        assert!(said.contains("error["), "{program}: {said}");
        let help = line.map(|line| format!("it is from Rust: add `{line}`"));
        let hint =
            said.lines().find_map(|l| l.trim().strip_prefix("= help: it is from")).map(|l| format!("it is from{l}"));
        assert_eq!(hint, help, "{program}: {said}");

        if let Some(line) = line {
            nozomi(&tool, &["fix"]);
            let fixed = fs::read_to_string(tool.join("src/main.nz")).unwrap();
            assert_eq!(fixed, format!("{line}\n\n{program}\n"));
        }
    }
}

#[test]
fn the_help_says_how_to_make_what_a_crate_wants() {
    let folder = for_test("own-crates-makes").canonicalize().unwrap();
    write(&folder, "fails/Cargo.toml", "[package]\nname = \"fails\"\nversion = \"1.0.0\"\nedition = \"2021\"\n");
    write(
        &folder,
        "fails/src/lib.rs",
        r#"#[derive(Debug)]
pub struct Error(String);

impl Error {
    pub fn msg<M: std::fmt::Display>(message: M) -> Error {
        Error(message.to_string())
    }
}

#[derive(Debug, PartialEq)]
pub struct Half(pub u16, pub u16);

impl From<(u16, u16)> for Half {
    fn from((a, b): (u16, u16)) -> Half {
        Half(a, b)
    }
}

impl From<Error> for Half {
    fn from(_: Error) -> Half {
        Half(0, 0)
    }
}
"#,
    );
    let tool = folder.join("tool");
    write(&tool, "package.toml", "[package]\nname = \"tool\"\n\n[rust]\nfails = { path = \"../fails\" }\n");
    let order = "Nozomi's `cmp` gives a number. With `use Rust.std.cmp.Ord`, `Ord.cmp a b` gives an `Ordering`";
    let programs = [
        ("let half (n: u32) : Result<u32, Error> = fail \"odd\"", "make one with `Error.msg`"),
        ("let half (n: u32) : Result<u32, Error> = Err \"odd\"", "make one with `Error.msg`"),
        ("let order (a: u32) (b: u32) : Ordering = a.cmp b", order),
        ("let add (a: u32) (b: u32) : Half = (1, 2).into", "make one with `Half.from`"),
        ("let same (a: Half) = a == (3, 4).into", "make one with `Half.from`"),
        ("let same (a: Half) = a == (3, 4)", "make one with `Half.from`"),
        (
            "let half (pair: Result<(u16, u16), String>) = Half.from pair",
            "it may be an `Err`: `try` takes the value out, in a function that can return that",
        ),
        (
            "let half (pair: (u16, u16)?) = Half.from pair",
            "it may be `None`: `try` takes the value out, in a function that can return that",
        ),
        ("let find (all: &VecDeque<u32>) = all.binary_search_by fun n -> n.cmp 4", order),
    ];

    for (program, help) in programs {
        let uses = "use Rust.fails.{Error, Half}\nuse Rust.std.cmp.Ordering\nuse Rust.std.collections.VecDeque\n";
        write(&tool, "src/main.nz", &format!("{uses}\n{program}\n\nlet main () = print \"\"\n"));
        let (_, said) = nozomi(&tool, &["check"]);
        let hints: Vec<&str> = said.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).collect();
        assert!(hints.contains(&help), "{program}: {said}");
    }
}

/// Cargo takes longer than all the rest of a check, and can only say that nothing changed.
#[test]
fn cargo_is_asked_when_something_changed_in_a_folder() {
    let team = team("asked");
    let tool = team.join("tool");
    let asked = team.join("asked");
    let listed = TEAM[10].1.replace("numbers = { path = \"../crates/numbers\" }\n", "");
    write(&tool, "package.toml", &listed);
    write(&team, "crates/money/src/more.rs", "pub fn more() -> u32 { 1 }\n");
    write(&team, "crates/money/src/text", "one");
    let money = format!("pub mod more;\npub const TEXT: &str = include_str!(\"text\");\n{}", TEAM[2].1);
    write(&team, "crates/money/src/lib.rs", &money);
    let main = TEAM[11].1.replace("#{Rust.numbers.next}", "#{Rust.money.more.more} #{Rust.money.TEXT}");
    write(&tool, "src/main.nz", &main);

    let said_by = |command: &str, variables: &[(&str, &str)]| {
        let late = "[ ! -f \"$TEAM/late\" ] || touch \"$TEAM/crates/money/src/more.rs\"";
        let cargo = format!("echo \"$@\" >> \"$TEAM/asked\"\n\"$REAL\" \"$@\" || exit\n{late}");
        let mut nozomi = with_tools(&team, &[("cargo", &cargo)]);
        // The crates of Rust's library are read already. In a folder for all projects, Cargo is always asked.
        nozomi.env_remove("NOZOMI_CACHE").env_remove("CARGO_TARGET_DIR").envs(variables.iter().copied());
        let out = nozomi.arg(command).output().unwrap();
        let has_asked = asked.exists();
        _ = fs::remove_file(&asked);
        (has_asked, String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
    };
    let check = || said_by("check", &[]);
    let (yes, no) = ((true, String::new()), (false, String::new()));
    assert_eq!(check(), yes);
    assert_eq!(check(), no);

    write(&tool, "src/main.nz", &format!("{main}  print \"more\"\n"));
    assert_eq!(check(), no);

    // A file of a crate, one of its modules, and what it has in it as a text.
    write(&team, "crates/money/src/more.rs", "pub fn most() -> u32 { 1 }\n");
    let (has_asked, said) = check();
    assert!(has_asked && said.contains("more"), "{said}");
    write(&team, "crates/money/src/more.rs", "pub fn more() -> u32 { 2 }\n");
    write(&team, "crates/money/src/text", "two");
    assert_eq!(check(), yes);
    assert_eq!(said_by("run", &[]).1, "30 EUR 2 two 1.4.0\nmore\n");
    assert_eq!(check(), no);

    // The crate of a crate, the workspace, and settings of Cargo in a folder above.
    for (path, text) in [
        ("crates/store/src/lib.rs", TEAM[4].1.to_string() + "pub fn other() {}\n"),
        ("crates/store/Cargo.toml", TEAM[3].1.to_string() + "\n[features]\nfast = []\n"),
        ("Cargo.toml", TEAM[0].1.replace("1.4.0", "1.5.0")),
        (".cargo/config.toml", "[net]\nretry = 1\n".into()),
    ] {
        write(&team, path, &text);
        assert_eq!(check(), yes, "{path}");
        assert_eq!(check(), no, "{path}");
    }

    assert_eq!(said_by("check", &[("CARGO_PROFILE_RELEASE_DEBUG", "1")]), yes);
    assert_eq!(check(), yes);
    assert_eq!(check(), no);
    assert_eq!(said_by("run", &[]).1, "30 EUR 2 two 1.5.0\nmore\n");

    // Cargo may not have seen what was written while it worked.
    write(&team, "late", "");
    write(&team, "crates/money/src/text", "three");
    assert_eq!(check(), yes);
    fs::remove_file(team.join("late")).unwrap();
    assert_eq!([check(), check()], [yes.clone(), no.clone()]);

    // Only Cargo knows what a variable or a build script does.
    write(&team, "crates/store/src/lib.rs", &format!("{}pub const A: Option<&str> = option_env!(\"A\");\n", TEAM[4].1));
    assert_eq!([check(), check()], [yes.clone(), yes.clone()]);
    write(&team, "crates/store/src/lib.rs", TEAM[4].1);
    assert_eq!([check(), check()], [yes.clone(), no]);
    write(&team, "crates/store/build.rs", "fn main() {}\n");
    assert_eq!([check(), check()], [yes.clone(), yes]);
}

/// As SQLite, which has an `i64` and no `usize`.
#[test]
fn a_number_that_a_crate_does_not_take_names_those_that_it_does() {
    let team = team("taken-numbers");
    let tool = team.join("tool");
    let stored = "pub trait Stored { fn stored(&self) -> i64; }\n\
                  impl Stored for i64 { fn stored(&self) -> i64 { *self } }\n\
                  impl Stored for u8 { fn stored(&self) -> i64 { i64::from(*self) } }\n\
                  pub fn store<T: Stored>(of: T) -> i64 { of.stored() }\n";
    write(&team, "crates/numbers/src/lib.rs", stored);
    let said = |number: &str| {
        write(&tool, "src/main.nz", &format!("use Rust.numbers.store\n\nlet main () = print (store {number})\n"));
        nozomi(&tool, &["check"])
    };

    assert_eq!(said("3i64"), ok(""));

    let (worked, error) = said("3u32");
    let help = "= help: `i64` and `u8` do: `i64.from x` makes a `i64` of it, and `u32.try_from x` goes back";
    assert!(!worked && error.contains(help), "{error}");

    let (worked, error) = said("\"tea\".len");
    let help = "= help: `i64` and `u8` do: `i64.try_from x` makes a `i64` of it, and `usize.try_from x` goes back";
    assert!(!worked && error.contains(help), "{error}");
}

/// One line in `package.toml` is missing, and not one for each use.
#[test]
fn a_crate_that_is_not_listed_is_one_error() {
    let team = team("not-listed");
    let tool = team.join("tool");
    let other = "use Rust.serde.Serialize\n\nstruct Tea deriving Rust.serde.Serialize\n  name: String\n\n\
                 let of (tea: &Tea) = Rust.serde_json.to_string tea |> .is_ok\n";
    write(&tool, "src/tea.nz", other);
    write(
        &tool,
        "src/main.nz",
        "mod Tea\n\nuse Crate.Tea.Tea\nuse Rust.serde_json.Value\n\nlet main () = print (Tea.of Tea { name: \"mint\" })\n",
    );
    let (worked, error) = nozomi(&tool, &["check"]);
    assert!(!worked && error.contains("\n2 errors\n"), "{error}");
    assert!(error.contains("= help: add it with `nozomi add serde --features derive`; one other place"), "{error}");
    assert!(error.contains("= help: add it with `nozomi add serde_json`; one other place needs this too\n"), "{error}");
}
