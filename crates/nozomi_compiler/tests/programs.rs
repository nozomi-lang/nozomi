//! The program corpus in `tests/programs/`: every `x.nz` runs in the
//! interpreter and its output must equal `x.out`, or, for a program that
//! must fail, its error message must equal `x.err`. `x.args` holds the
//! command line. Every later stage (checker, Cranelift, LLVM) must pass
//! the same corpus. Every program must type-check first.

use nozomi_compiler::build::{check_to_run, BuildError, ToRun};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::disk::TEST_LIMIT;
use nozomi_compiler::eval::{run_checked, Output};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Mutex;

/// Runs a program, after `change` has had its way with the text.
fn run_program(path: &std::path::Path, change: fn(&str) -> String) -> Result<(), String> {
    let git = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.git");

    // It counts the files that git has here, and an unpacked archive has no git.
    if path.ends_with("git_lines.nz") && !std::path::Path::new(git).exists() {
        return Ok(());
    }

    let source = change(&std::fs::read_to_string(path).unwrap());
    let ToRun { file, sources, facts, .. } = match check_to_run(&path.to_string_lossy(), &source, false) {
        Ok(checked) => checked,
        Err(BuildError::Program(errors, sources)) => {
            let shown = |e: &CheckError| format!("  error[{}] at {}: {}", e.code, sources.place(&e.span), e.message);
            return Err(errors.iter().map(shown).collect::<Vec<_>>().join("\n"));
        }
        Err(BuildError::Tool(e) | BuildError::Elsewhere(e)) => return Err(e),
    };

    let args: Vec<String> = std::fs::read_to_string(path.with_extension("args"))
        .map(|s| s.split_whitespace().map(String::from).collect())
        .unwrap_or_default();
    // Paths in `.args` are relative to the workspace root.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let args: Vec<String> = args
        .into_iter()
        .map(|a| if root.join(&a).exists() { root.join(&a).to_string_lossy().into_owned() } else { a })
        .collect();
    // Deep recursion needs a large stack, as `nozomi run` gives it.
    let (result, out) = std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(1 << 30)
            .spawn_scoped(s, || run_checked(&file, args, Output::Capture(String::new()), facts))
            .unwrap()
            .join()
            .unwrap()
    });
    let Output::Capture(out) = out else { unreachable!() };
    let out = out.replace(&format!("{}/", root.display()), "");

    match (result, std::fs::read_to_string(path.with_extension("err"))) {
        (Err(e), Ok(expected)) => {
            if e.msg.trim() == expected.trim() {
                Ok(())
            } else {
                Err(format!("expected the error\n  {}\ngot\n  {}", expected.trim(), e.msg))
            }
        }
        (Err(e), Err(_)) => {
            Err(format!("run-time error: {} at {}\noutput so far:\n{out}", e.msg, sources.place(&e.span)))
        }
        (Ok(_), Ok(expected)) => {
            Err(format!("expected the error `{}`, but the program finished:\n{out}", expected.trim()))
        }
        (Ok(_), Err(_)) => {
            let expected = std::fs::read_to_string(path.with_extension("out")).unwrap_or_default();

            if out == expected {
                Ok(())
            } else {
                Err(format!("--- expected\n{expected}--- got\n{out}"))
            }
        }
    }
}

/// The same, but a program that hangs is an error. Its thread runs on until the test ends.
fn run_in_time(path: &std::path::Path, change: fn(&str) -> String) -> Result<(), String> {
    let (send, ended) = channel();
    let own = path.to_path_buf();
    std::thread::spawn(move || send.send(run_program(&own, change)));
    ended.recv_timeout(TEST_LIMIT).unwrap_or_else(|e| Err(format!("it gave no result within {TEST_LIMIT:?}: {e}")))
}

fn programs_in(dir: &str) -> Vec<PathBuf> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(dir);
    let entries = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
    entries.filter(|p| p.extension().is_some_and(|e| e == "nz")).collect()
}

fn run_all(mut paths: Vec<PathBuf>, change: fn(&str) -> String) {
    paths.sort();
    assert!(!paths.is_empty());
    // A few at a time.
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some(p) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(msg) = run_in_time(p, change) {
                        failures.lock().unwrap().push(format!("== {}\n{msg}", p.display()));
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    assert!(failures.is_empty(), "{} of {} programs failed:\n{}", failures.len(), paths.len(), failures.join("\n"));
}

#[test]
fn programs_run_and_print_what_they_should() {
    let mut paths = programs_in("tests/programs");
    // A program in several files is a folder with a `main.nz`.
    let modules = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/modules");
    paths.extend(std::fs::read_dir(modules).unwrap().map(|e| e.unwrap().path().join("main.nz")).filter(|p| p.exists()));
    run_all(paths, str::to_string);
}

/// `nozomi fmt` never changes what a program does.
#[test]
fn formatted_programs_print_the_same() {
    let mut paths = programs_in("tests/programs");
    paths.extend(programs_in("examples"));
    run_all(paths, nozomi_syntax::format::format);
}

/// All files of a program are formatted, and it prints the same: `nozomi fmt` sees one file
/// at a time, so it can't know what the others say.
#[test]
fn formatted_programs_in_several_files_print_the_same() {
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/modules");
    let copies = nozomi_compiler::disk::for_test("formatted-modules");
    copy_formatted(&tests, &copies);
    let mains = std::fs::read_dir(&copies).unwrap().map(|e| e.unwrap().path().join("main.nz"));
    run_all(mains.filter(|p| p.exists()).collect(), str::to_string);
}

fn copy_formatted(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();

    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let copy = to.join(path.file_name().unwrap());

        if path.is_dir() {
            copy_formatted(&path, &copy);
        } else {
            let text = std::fs::read_to_string(&path).unwrap();
            let is_code = path.extension().is_some_and(|e| e == "nz" || e == "nzi");
            std::fs::write(copy, if is_code { nozomi_syntax::format::format(&text) } else { text }).unwrap();
        }
    }
}

/// The guide says which steps of a chain are lazy, so the program that shows it
/// has to have them all.
#[test]
fn the_order_of_every_step_is_shown() {
    let std = include_str!("../../../std/types/vector.nzi");
    let shown = include_str!("../../../tests/programs/order_of_steps.nz");
    let methods =
        std.lines().filter(|line| line.contains(": &self ->")).filter_map(|line| line.trim().strip_prefix("val "));
    let names: Vec<_> = methods.map(|line| line.split([' ', '<']).next().unwrap()).collect();
    let missing: Vec<_> = names.iter().filter(|name| !shown.contains(&format!("|> .{name}"))).collect();

    assert!(names.len() > 30, "found only {names:?}");
    assert!(missing.is_empty(), "tests/programs/order_of_steps.nz doesn't show {missing:?}");
}
