//! All projects of a computer have one folder in which Cargo builds their crates. A program must
//! never see that: whatever others built there, it is the same as with an empty folder.
#![cfg(unix)]

use nozomi_compiler::disk::for_test;
use nozomi_compiler::rust_crates::cache;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;
use terminal::terminal;

mod terminal;

/// What it says depends on its version and features, on flags, variables and `rustc`. And
/// `cups` has another type each time, which only a program with the right docs can use.
const TEA: &str = "include!(concat!(env!(\"OUT_DIR\"), \"/made.rs\"));
pub fn tea() -> String {
    let fast = cfg!(target_feature = \"sha3\") || cfg!(target_feature = \"avx2\");
    format!(\"{} strong={} fast={fast} {MADE}\", env!(\"CARGO_PKG_VERSION\"), cfg!(strong))
}
#[cfg(feature = \"milk\")]
pub fn cups() -> String { \"with milk\".into() }
#[cfg(not(feature = \"milk\"))]
pub fn cups() -> CUPS { 2 as CUPS }
";
const BUILD: &str = "use std::{env, fs, process::Command};
fn main() {
    println!(\"cargo:rerun-if-env-changed=SUGAR\");
    let out = env::var(\"OUT_DIR\").unwrap();
    let rust = Command::new(env::var(\"RUSTC\").unwrap()).arg(\"--version\").output().unwrap().stdout;
    let made = format!(\"sugar={:?} {}\", env::var(\"SUGAR\").ok(), String::from_utf8(rust).unwrap().trim());
    fs::write(out.clone() + \"/made.rs\", format!(\"const MADE: &str = {made:?};\")).unwrap();
    for i in 0..env::var(\"FILES\").map_or(0, |n| n.parse().unwrap()) {
        fs::write(format!(\"{out}/{i}.txt\"), \"tea\").unwrap();
    }
}
";
const MAIN: &str = "let main () = print \"#{Rust.tea.tea}, #{Rust.tea.cups}\"\n";

/// A cache, and a repository with two versions of a crate.
struct Computer(PathBuf);

/// A project: what `package.toml` says about the crate, how it is built, and with what variables.
#[derive(Clone, Copy)]
struct Project<'a> {
    tea: &'a str,
    build: &'a [&'a str],
    vars: &'a [(&'a str, &'a str)],
}
const PLAIN: Project = Project { tea: "tag = \"v1\"", build: &["build"], vars: &[] };

fn write(file: PathBuf, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn said(out: Output) -> String {
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{text}");
    text
}

impl Computer {
    fn new(name: &str) -> Computer {
        let computer = Computer(for_test(&format!("shared-crates-{name}")));
        let tea = computer.0.join("tea");
        let git = |args: &[&str]| {
            let mut git = Command::new("git");
            git.args(["-c", "user.name=tea", "-c", "user.email=tea@example.org"]).args(args).current_dir(&tea);
            said(git.env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap());
        };
        write(tea.join("build.rs"), BUILD);

        for (version, cups) in [("1", "u32"), ("2", "f64")] {
            let toml = format!("[package]\nname = \"tea\"\nversion = \"{version}.0.0\"\n\n[features]\nmilk = []\n");
            write(tea.join("Cargo.toml"), &toml);
            write(tea.join("src/lib.rs"), &TEA.replace("CUPS", cups));

            if version == "1" {
                git(&["init", "-q"]);
            }

            git(&["add", "."]);
            git(&["commit", "-qm", version]);
            git(&["tag", &format!("v{version}")]);
        }

        // Rust's own library and the runtime aren't what is tested here, and take long.
        let own = computer.0.join("cache");
        fs::create_dir_all(&own).unwrap();

        for thing in fs::read_dir(cache()).into_iter().flatten().map(|entry| entry.unwrap()) {
            let name = thing.file_name().into_string().unwrap();

            if name == "runtimes" || name.starts_with("rustc-") {
                std::os::unix::fs::symlink(thing.path(), own.join(name)).unwrap();
            }
        }

        computer
    }
    fn shared(&self) -> PathBuf {
        self.0.join("cache/crates")
    }

    fn nozomi(&self, name: &str, project: Project, args: &[&str]) -> Command {
        let folder = self.0.join(name);

        if !folder.exists() {
            let tea = format!("tea = {{ git = \"file://{}\", {} }}", self.0.join("tea").display(), project.tea);
            write(folder.join("package.toml"), &format!("[package]\nname = \"shop\"\n\n[rust]\n{tea}\n"));
            write(folder.join("src/main.nz"), MAIN);
        }

        let mut nozomi = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        nozomi.args(args).current_dir(folder).env("NOZOMI_CACHE", self.0.join("cache"));
        // `cargo test` has some of these, and the user can have settings.
        for name in ["RUSTUP_TOOLCHAIN", "CARGO_TARGET_DIR", "RUSTFLAGS"] {
            nozomi.env_remove(name);
        }

        nozomi.env("CARGO_HOME", self.0.join("home")).envs(project.vars.iter().copied());
        nozomi
    }

    /// What `run` and the built program print, and what is known about the crate.
    fn printed(&self, name: &str, project: Project) -> [String; 3] {
        let run = said(self.nozomi(name, project, &["run"]).output().unwrap());
        said(self.nozomi(name, project, project.build).output().unwrap());
        let folder = self.0.join(name);
        let built = said(Command::new(folder.join("target/release/shop")).output().unwrap());
        let docs = files(&folder.join("target/nozomi/docs"));
        // Only the editor reads the places.
        let (places, docs): (Vec<_>, Vec<_>) =
            docs.iter().partition(|file| file.extension().is_some_and(|end| end == "places"));
        assert_eq!((places.len(), docs.len()), (1, 1), "{name}");
        let docs = fs::read_to_string(docs[0]).unwrap();
        // The last line is about this project.
        [run, built, docs[..docs.rfind('\n').unwrap()].to_string()]
    }
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();

    for entry in fs::read_dir(folder).into_iter().flatten().map(|entry| entry.unwrap()) {
        if entry.file_type().unwrap().is_dir() {
            all.extend(files(&entry.path()));
        } else {
            all.push(entry.path());
        }
    }

    all
}

/// Two projects with one folder, each twice, and each with an empty one. The text is what the other
/// one must print; `None` if it depends on the computer.
fn the_other_one_changes_nothing(name: &str, other: Project, has: Option<&str>) {
    let computer = Computer::new(name);
    let both = [PLAIN, other];
    let mut shared = Vec::new();

    for round in ["first", "again"] {
        shared.push([0, 1].map(|i| computer.printed(&format!("{round}-{i}"), both[i])));
    }

    // Nobody changed the project of another one.
    shared.push([0, 1].map(|i| computer.printed(&format!("first-{i}"), both[i])));

    let alone = [0, 1].map(|i| {
        fs::remove_dir_all(computer.shared()).unwrap();
        computer.printed(&format!("alone-{i}"), both[i])
    });

    for (round, shared) in shared.iter().enumerate() {
        assert!(*shared == alone, "round {round}:\n{:#?}\n{:#?}", shared, alone);
    }

    assert!(alone[0][0].starts_with("1.0.0 strong=false ") && alone[0][0].ends_with(", 2\n"), "{}", alone[0][0]);
    assert!(has.is_none_or(|text| alone[1][0].contains(text)), "{}", alone[1][0]);
}

#[test]
fn another_version_is_another_crate() {
    the_other_one_changes_nothing("version", Project { tea: "tag = \"v2\"", ..PLAIN }, Some("2.0.0 "));
}

#[test]
fn other_features_are_another_crate() {
    let tea = "tag = \"v1\", features = [\"milk\"]";
    the_other_one_changes_nothing("features", Project { tea, ..PLAIN }, Some(", with milk\n"));
}

#[test]
fn other_flags_are_another_crate() {
    let strong = Project { vars: &[("RUSTFLAGS", "--cfg strong")], ..PLAIN };
    the_other_one_changes_nothing("flags", strong, Some("strong=true"));
}

#[test]
fn a_project_asks_cargo_again_when_its_flags_change() {
    let computer = Computer::new("changed");
    let strong = Project { vars: &[("CARGO_BUILD_RUSTFLAGS", "--cfg strong")], ..PLAIN };

    for (project, says) in [(PLAIN, "strong=false"), (strong, "strong=true"), (PLAIN, "strong=false")] {
        let [run, built, _] = computer.printed("shop", project);
        assert!(run.contains(says) && built == run, "{says}: {run}{built}");
    }
}

#[test]
fn another_variable_is_another_crate() {
    let sweet = Project { vars: &[("SUGAR", "much")], ..PLAIN };
    the_other_one_changes_nothing("variable", sweet, Some("sugar=Some(\"much\")"));
}

#[test]
fn crates_that_are_joined_with_the_program_are_others() {
    the_other_one_changes_nothing("lto", Project { build: &["build", "--lto=fat"], ..PLAIN }, None);
}

#[test]
fn crates_that_are_joined_faster_are_others_too() {
    the_other_one_changes_nothing("thin", Project { build: &["build", "--lto=thin"], ..PLAIN }, None);
}

#[test]
fn another_target_is_another_crate() {
    the_other_one_changes_nothing("target", Project { build: &["build", "--target-cpu=native"], ..PLAIN }, None);
}

/// Needs a second Rust, and does nothing without.
#[test]
fn another_rust_is_another_crate() {
    let list = Command::new("rustup").args(["toolchain", "list"]).output();
    let list = list.map(|out| String::from_utf8(out.stdout).unwrap()).unwrap_or_default();
    let used = String::from_utf8(Command::new("rustc").arg("--version").output().unwrap().stdout).unwrap();
    let number = |line: &str| {
        let number = line.split('-').next()?;
        let minor: u32 = number.strip_prefix("1.")?.split('.').next()?.parse().ok()?;
        (minor >= 95 && !used.contains(number)).then(|| number.to_string())
    };
    let Some(other) = list.lines().find_map(number) else {
        return eprintln!("there is no other Rust here");
    };
    let project = Project { vars: &[("RUSTUP_TOOLCHAIN", &other)], ..PLAIN };
    the_other_one_changes_nothing("rust", project, Some(&format!("rustc {other} ")));
}

/// The second project builds nothing and reads nothing, for any processor.
#[test]
fn a_second_project_finds_the_crate_and_its_docs() {
    finds_the_crate_and_its_docs(Computer::new("second"), PLAIN, 1);
}
#[test]
fn a_second_project_finds_the_crate_for_its_processor() {
    let project = Project { build: &["build", "--target-cpu=native"], ..PLAIN };
    // `run` has another one.
    finds_the_crate_and_its_docs(Computer::new("second-cpu"), project, 2);
}
fn finds_the_crate_and_its_docs(computer: Computer, project: Project, builds: usize) {
    let first = computer.printed("first", project);
    let times = |folder: &str| -> BTreeMap<PathBuf, _> {
        let mut all = files(&computer.shared().join(folder));
        all.retain(|file| file.extension().is_some_and(|end| end == "docs" || end == "rlib"));
        all.into_iter().map(|file| (file.clone(), file.metadata().unwrap().modified().unwrap())).collect()
    };
    // Cargo writes the one of the project itself, which has nothing in it, for each.
    let tea = || times("build").into_iter().filter(|(file, _)| file.to_string_lossy().contains("tea"));
    let (crates, docs) = (tea().collect::<Vec<_>>(), times("docs"));
    assert_eq!((crates.len(), docs.len()), (builds, 1), "{crates:?} {docs:?}");
    assert_eq!(computer.printed("second", project), first);
    assert_eq!((tea().collect::<Vec<_>>(), times("docs")), (crates, docs));

    // Broken files are made again, and missing ones too.
    let kept = files(&computer.shared().join("docs"));
    assert_eq!(kept.len(), 2, "{kept:?}");

    for (i, file) in kept.iter().enumerate() {
        let whole = fs::read(file).unwrap();
        fs::write(file, &whole[..whole.len() / 2]).unwrap();
        assert_eq!(computer.printed(&format!("broken{i}"), project), first);
        assert!(fs::read(file).unwrap() == whole, "{file:?}");
        fs::remove_file(file).unwrap();
        assert_eq!(computer.printed(&format!("missing{i}"), project), first);
        assert!(fs::read(file).unwrap() == whole, "{file:?}");
    }
}

/// It has its own copies, so it needs neither the folder nor anyone who works there.
#[test]
fn a_project_that_is_built_does_not_need_the_folder() {
    let computer = Computer::new("built");
    let first = computer.printed("shop", PLAIN);
    let lock = File::create(computer.shared().join("lock")).unwrap();
    lock.lock().unwrap();
    write(computer.0.join("shop/src/main.nz"), &MAIN.replace("print \"", "print \"more "));
    let changed = [0, 1].map(|i| format!("more {}", first[i]));
    assert_eq!(computer.printed("shop", PLAIN)[..2], changed);

    // A new one waits, and says so.
    let (mut person, terminal) = terminal();
    let mut check = computer.nozomi("new", PLAIN, &["check"]);
    let mut child = check.env("TERM", "xterm").stderr(terminal).stdout(Stdio::null()).spawn().unwrap();
    drop(check);
    let (mut seen, mut some) = (Vec::new(), [0; 1024]);
    while !String::from_utf8_lossy(&seen).contains("waiting for another command that builds Rust crates") {
        let read = person.read(&mut some).unwrap_or(0);
        assert!(read > 0, "it didn't wait: {:?}", String::from_utf8_lossy(&seen));
        seen.extend(&some[..read]);
    }
    assert!(child.try_wait().unwrap().is_none());
    lock.unlock().unwrap();
    // Linux ends it with an error.
    _ = person.read_to_end(&mut seen);
    assert!(child.wait().unwrap().success());

    fs::remove_dir_all(computer.shared()).unwrap();
    write(computer.0.join("shop/src/main.nz"), MAIN);
    assert_eq!(computer.printed("shop", PLAIN), first);
    assert!(files(&computer.shared().join("build")).is_empty(), "it asked Cargo");
}

/// Stopped while it copies, a command leaves nothing that the next one takes for whole.
#[test]
fn a_command_can_be_stopped_while_it_copies() {
    let computer = Computer::new("stopped");
    let many = Project { vars: &[("FILES", "4000")], ..PLAIN };
    let mut check = computer.nozomi("shop", many, &["check"]).spawn().unwrap();
    let copies = computer.0.join("shop/target/nozomi/crates/out");
    let names = || -> Vec<String> {
        let all = fs::read_dir(&copies).into_iter().flatten();
        all.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect()
    };

    while !names().iter().any(|name| name.ends_with(".part")) {
        assert!(check.try_wait().unwrap().is_none(), "it was faster than this test");
        std::thread::sleep(Duration::from_millis(1));
    }

    check.kill().unwrap();
    check.wait().unwrap();
    let left = names();
    assert!(left.len() == 1 && left[0].ends_with(".part"), "{left:?}");
    let printed = computer.printed("shop", many);
    assert!(printed[0].starts_with("1.0.0 "), "{}", printed[0]);
    assert!(names().iter().all(|name| !name.ends_with(".part")), "{:?}", names());
    let out = copies.join(&names()[0]);
    assert_eq!(files(&out).len(), 4001);
}

/// Whoever chose a folder for all that Cargo builds gets it there, and nothing of theirs goes away.
#[test]
fn a_folder_of_the_user_counts() {
    let computer = Computer::new("user");
    let theirs = computer.0.join("theirs");
    write(theirs.join("mine.txt"), "mine");
    let first = computer.printed("own", PLAIN);
    fs::remove_dir_all(computer.shared()).unwrap();
    let is_used = || files(&theirs).iter().any(|file| file.extension().is_some_and(|end| end == "rlib"));

    for name in ["CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"] {
        let project = Project { vars: &[(name, theirs.to_str().unwrap())], ..PLAIN };
        assert_eq!(computer.printed(name, project), first);
        assert!(is_used(), "{name}");
        fs::remove_dir_all(&theirs).unwrap();
        // It has copies here too.
        assert_eq!(computer.printed(name, project), first);
        assert!(!is_used(), "{name}");
    }

    write(computer.0.join("home/config.toml"), &format!("[build]\nbuild-dir = \"{}\"\n", theirs.display()));
    assert_eq!(computer.printed("settings", PLAIN), first);
    assert!(is_used());
    assert!(!computer.shared().join("build/release").exists());
}
