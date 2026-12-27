//! The program corpus in `tests/programs/`: every `x.nz` runs in the
//! interpreter and its output must equal `x.out`, or, for a program that
//! must fail, its error message must equal `x.err`. `x.args` holds the
//! command line. Every later stage (checker, Cranelift, LLVM) must pass
//! the same corpus. Every program must type-check first.

use nozomi_compiler::check::check_file_facts;
use nozomi_compiler::eval::{run_checked, Output};
use nozomi_compiler::link::{link, Linked};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Runs a program, after `change` has had its way with the text.
fn run_program(path: &std::path::Path, change: fn(&str) -> String) -> Result<(), String> {
    let git = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.git");

    // It counts the files that git has here, and an unpacked archive has no git.
    if path.ends_with("git_lines.nz") && !std::path::Path::new(git).exists() {
        return Ok(());
    }

    let source = change(&std::fs::read_to_string(path).unwrap());
    let Linked { file, sources, errors, .. } = link(&path.to_string_lossy(), &source);

    if !errors.is_empty() {
        let lines: Vec<String> = errors
            .iter()
            .map(|e| format!("  error[{}] at {}: {}", e.code, sources.place(&e.span), e.message))
            .collect();
        return Err(lines.join("\n"));
    }

    let (type_errors, facts) = check_file_facts(&file);

    if !type_errors.is_empty() {
        let lines: Vec<String> = type_errors
            .iter()
            .map(|e| format!("  error[{}] at {}: {}", e.code, sources.place(&e.span), e.message))
            .collect();
        return Err(format!("type errors:\n{}", lines.join("\n")));
    }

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
                    if let Err(msg) = run_program(p, change) {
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
