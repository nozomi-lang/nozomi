//! `examples/short` has programs that each show one thing, with the same in Rust next to them.
//! They are for people to read, so all that they show is the real text:
//!
//! - `x.out` is what `x.nz` prints, and what `x.rs` does.
//! - `x.err` is the whole error. Without a `x.out`, the compiler refuses `x.nz`, and `rustc`
//!   refuses `x.rs`.

use nozomi_compiler::disk::side_by_side;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A copy of the examples, for the files that a program makes and what Cargo builds.
fn copy(name: &str) -> PathBuf {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/short");
    let to = std::env::temp_dir().join(format!("nozomi-short-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&to);

    for folder in ["", "rust_crate"] {
        fs::create_dir_all(to.join(folder)).unwrap();

        for entry in fs::read_dir(from.join(folder)).unwrap().map(|entry| entry.unwrap()) {
            if entry.path().is_file() {
                fs::copy(entry.path(), to.join(folder).join(entry.file_name())).unwrap();
            }
        }
    }

    to
}

/// The programs in Nozomi, without the ending of their name.
fn programs(folder: &Path) -> Vec<PathBuf> {
    let paths = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path());
    let mut programs: Vec<PathBuf> = paths
        .filter(|path| path.extension().is_some_and(|end| end == "nz"))
        .map(|path| path.with_extension(""))
        .collect();
    programs.push(folder.join("rust_crate/main"));
    programs.sort();
    programs
}

fn text(program: &Path, ending: &str) -> Option<String> {
    fs::read_to_string(program.with_extension(ending)).ok()
}

/// Whether it ended well, what it printed, and its errors.
fn run(program: &str, folder: &Path, args: &[&str]) -> (bool, String, String) {
    let mut command = Command::new(program);
    // `cargo test` chooses a Rust for all that it starts.
    command.args(args).current_dir(folder).env_remove("RUSTUP_TOOLCHAIN");
    let out = command.output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (out.status.success(), text(&out.stdout), text(&out.stderr))
}

fn nozomi(folder: &Path, args: &[&str]) -> (bool, String, String) {
    run(env!("CARGO_BIN_EXE_nozomi"), folder, args)
}

#[test]
fn each_is_short_and_says_what_it_shows() {
    let folder = copy("read");

    for program in programs(&folder) {
        let source = text(&program, "nz").unwrap();
        let name = program.display();
        assert!(source.starts_with("/// "), "{name} doesn't say what it shows");
        assert!(source.lines().count() <= 25, "{name} has more than 25 lines");
        assert!(source.lines().all(|line| line.chars().count() <= 100), "{name} has a long line");
        assert!(text(&program, "rs").is_some(), "{name} has no Rust next to it");
    }

    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn each_does_what_it_shows() {
    let folder = copy("nozomi");
    let all = programs(&folder);

    side_by_side(&all, |program| does_what_it_shows(program));

    fs::remove_dir_all(folder).unwrap();
}

fn does_what_it_shows(program: &Path) {
    let folder = program.parent().unwrap();
    let name = program.file_name().unwrap().to_str().unwrap();
    let file = format!("{name}.nz");
    let args = text(program, "args").unwrap_or_default();
    let args: Vec<&str> = args.split_whitespace().collect();
    let (out, error) = (text(program, "out"), text(program, "err").unwrap_or_default());
    let shown = (error.is_empty(), out.clone().unwrap_or_default(), error.clone());

    assert_eq!(nozomi(folder, &[&["run", &file], &args[..]].concat()), shown, "{name}");

    if out.is_none() {
        assert_eq!(nozomi(folder, &["check", &file]), shown, "{name}");
        return;
    }

    assert_eq!(nozomi(folder, &["lint", "--pedantic", &file]), (true, String::new(), String::new()), "{name}");

    let built = folder.join(format!("{name}_built"));
    let (is_built, _, problem) = nozomi(folder, &["build", &file, "-o", built.to_str().unwrap()]);
    assert!(is_built, "{name}: {problem}");
    let (is_good, printed, problem) = run(built.to_str().unwrap(), folder, &args);
    assert_eq!((is_good, &printed), (shown.0, &shown.1), "{name}: {problem}");
    // A program that was built doesn't have its source, so it only says where the error is.
    assert!(error.starts_with(problem.trim_end()), "{name}: {problem}");
}

#[test]
fn the_rust_next_to_each_does_the_same() {
    let folder = copy("rust");
    // Cargo builds only one at a time if each is asked for by itself.
    run("cargo", &folder, &["build", "--quiet", "--locked", "--bins"]);

    side_by_side(&programs(&folder), |program| {
        let name = program.strip_prefix(&folder).unwrap().iter().next().unwrap().to_str().unwrap();

        let Some(shown) = text(program, "out") else {
            let (is_good, _, problem) =
                run("cargo", &folder, &["check", "--quiet", "--bin", name, "--features", "refused"]);
            assert!(!is_good && problem.contains("error[E"), "{name}: {problem}");
            return;
        };

        let args = text(program, "args").unwrap_or_default();
        let cargo = ["run", "--quiet", "--locked", "--bin", name, "--"];
        let args: Vec<&str> = cargo.into_iter().chain(args.split_whitespace()).collect();
        let (is_good, printed, problem) = run("cargo", &folder, &args);
        assert_eq!((is_good, printed), (text(program, "err").is_none(), shown), "{name}: {problem}");
        assert!(!problem.contains("warning"), "{name}: {problem}");
    });

    // Without the checks of a debug build, a number that gets too large goes on.
    let (is_good, printed, _) = run("cargo", &folder, &["run", "--quiet", "--release", "--bin", "overflow"]);
    assert!(is_good && printed.ends_with("may not: -2147483648\n"), "{printed}");

    fs::remove_dir_all(folder).unwrap();
}
