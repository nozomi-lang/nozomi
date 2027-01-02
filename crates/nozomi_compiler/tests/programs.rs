//! The program corpus in `tests/programs/`: every `x.nz` runs in the
//! interpreter, and in the new engine if that has all it needs, and its output must equal `x.out`, or, for a program that
//! must fail, its error message must equal `x.err`. `x.args` holds the
//! command line. Every later stage (checker, Cranelift, LLVM) must pass
//! the same corpus. Every program must type-check first.

use nozomi_compiler::build::{check_to_run, BuildError, ToRun};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::disk::{side_by_side, TEST_LIMIT};
use nozomi_compiler::eval::run_in;
use nozomi_compiler::link::Sources;
use nozomi_compiler::report::stopped_at;
use nozomi_compiler::world::{Output, RtError, World, STACK};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;

/// Runs a program, after `change` has had its way with the text.
fn run_program(path: &std::path::Path, change: fn(&str) -> String) -> Result<(), String> {
    let git = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.git");

    // It counts the files that git has here, and an unpacked archive has no git.
    if path.ends_with("git_lines.nz") && !std::path::Path::new(git).exists() {
        return Ok(());
    }

    let source = change(&std::fs::read_to_string(path).unwrap());
    let checked = match check_to_run(&path.to_string_lossy(), &source, false) {
        Ok(checked) => checked,
        Err(BuildError::Program(errors, sources)) => {
            let shown = |e: &CheckError| format!("  error[{}] at {}: {}", e.code, sources.place(&e.span), e.message);
            return Err(errors.iter().map(shown).collect::<Vec<_>>().join("\n"));
        }
        Err(BuildError::Tool(e) | BuildError::Elsewhere(e)) => return Err(e),
    };
    let ToRun { file, sources, facts, engine, .. } = checked;
    let old = captured(path, move |world| run_in(world, &file, "main", facts));
    let why = is_expected(path, &sources, &old)?;

    let Ok(engine) = engine else { return Ok(()) };
    let new = captured(path, move |world| engine.run(world));
    let new_why = is_expected(path, &sources, &new).map_err(|e| format!("in the new engine: {e}"))?;

    match why == new_why {
        true => Ok(()),
        false => Err(format!("the old engine says\n{why}and the new one\n{new_why}")),
    }
}

/// How a program ended, and what it printed.
type Ran = (Result<i32, RtError>, String);

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// Runs it with what `x.args` says, on a large stack for deep recursion, as `nozomi run` does.
fn captured(path: &Path, run: impl FnOnce(World) -> (Result<i32, RtError>, Output) + Send) -> Ran {
    let args = std::fs::read_to_string(path.with_extension("args")).unwrap_or_default();
    // Paths in `.args` are relative to the workspace root.
    let whole =
        |a: &str| if root().join(a).exists() { root().join(a).to_string_lossy().into_owned() } else { a.into() };
    let args = args.split_whitespace().map(whole).collect();
    // It reads nothing: the input of the test itself can stay open for ever.
    let world = World { input: Some(Default::default()), ..World::new(args, Output::Capture(String::new())) };
    let (result, out) = std::thread::scope(|s| {
        std::thread::Builder::new().stack_size(STACK).spawn_scoped(s, || run(world)).unwrap().join().unwrap()
    });
    let Output::Capture(out) = out else { unreachable!() };
    (result, out.replace(&format!("{}/", root().display()), ""))
}

/// Gives what stopped the program, as a user sees it, or "".
fn is_expected(path: &Path, sources: &Sources, (result, out): &Ran) -> Result<String, String> {
    match (result, std::fs::read_to_string(path.with_extension("err"))) {
        (Err(e), Ok(expected)) => {
            if e.msg.trim() == expected.trim() {
                Ok(stopped_at(sources, e))
            } else {
                Err(format!("expected the error\n  {}\ngot\n  {}", expected.trim(), e.msg))
            }
        }
        (Err(e), Err(_)) => {
            Err(format!("run-time error: {} at {}\noutput so far:\n{out}", e.msg, sources.place(&e.span)))
        }
        // `main` gave the error back, and there can be a help for its type.
        (Ok(1), Ok(expected))
            if out.lines().rev().find(|line| !line.starts_with("  = help: "))
                == Some(&format!("error: {}", expected.trim())) =>
        {
            Ok(String::new())
        }
        (Ok(_), Ok(expected)) => {
            Err(format!("expected the error `{}`, but the program finished:\n{out}", expected.trim()))
        }
        (Ok(_), Err(_)) => {
            let expected = std::fs::read_to_string(path.with_extension("out")).unwrap_or_default();

            if *out == expected {
                Ok(String::new())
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
    let only = nozomi_compiler::disk::filter_only(&mut paths);
    paths.sort();
    assert!(!paths.is_empty(), "NOZOMI_ONLY={:?} matched no program", only.unwrap_or_default());
    let run = |p: &PathBuf| run_in_time(p, change).map_err(|msg| format!("== {}\n{msg}", p.display()));
    let failures: Vec<String> = side_by_side(&paths, run).into_iter().filter_map(Result::err).collect();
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

/// Some of `tests/native` can't run in the old engine, but in the new one. In `threads_meet.nz` two
/// threads wait for each other, and the engine has one. And it doesn't notice an order that
/// contradicts itself, which Rust's sort only may notice.
#[test]
fn programs_for_the_build_run_in_the_new_engine() {
    let run = |path: &PathBuf| {
        let source = std::fs::read_to_string(path).unwrap();
        let Ok(ToRun { sources, engine: Ok(engine), .. }) = check_to_run(&path.to_string_lossy(), &source, false)
        else {
            return Ok(false);
        };
        let ran = captured(path, move |world| engine.run(world));

        // It ends in another way than the build.
        if let Ok(expected) = std::fs::read_to_string(path.with_extension("run.err")) {
            let error = ran.0.err().map(|e| e.msg).unwrap_or_default();
            let ends_so = error.contains(expected.trim());
            return if ends_so { Ok(true) } else { Err(format!("== {}\n{error}", path.display())) };
        }

        is_expected(path, &sources, &ran).map(|_| true).map_err(|msg| format!("== {}\n{msg}", path.display()))
    };
    let mut paths = programs_in("tests/native");
    paths.retain(|path| !["threads_meet.nz", "order_contradicts_itself.nz"].iter().any(|name| path.ends_with(name)));
    let only = nozomi_compiler::disk::filter_only(&mut paths);
    if let Some(only) = &only {
        assert!(!paths.is_empty(), "NOZOMI_ONLY={only:?} matched no program in tests/native");
    }
    let ran: Result<Vec<bool>, String> = side_by_side(&paths, run).into_iter().collect();
    let count = ran.unwrap_or_else(|msg| panic!("{msg}")).into_iter().filter(|ran| *ran).count();
    if only.is_none() {
        assert!(count >= 80, "only {count} of them ran");
    }
}

/// The program with a trait for each type of the library that has a method of every name that a
/// file of the library calls on something.
fn with_every_name(source: &str) -> String {
    let std = root().join("std");
    let folders = [std.join("core"), std].map(|dir| std::fs::read_dir(dir).unwrap());
    let files = folders.into_iter().flatten().map(|e| e.unwrap().path());
    let mut names = std::collections::BTreeSet::new();

    for file in files.filter(|p| p.extension().is_some_and(|e| e == "nz")) {
        let text = std::fs::read_to_string(file).unwrap();
        let code = text.lines().filter(|l| !l.trim_start().starts_with("//"));
        let called = code.flat_map(|l| l.split('.').skip(1)).map(|after| {
            let end = after.find(|c: char| !c.is_ascii_alphanumeric() && c != '_');
            after[..end.unwrap_or(after.len())].to_string()
        });
        names.extend(called.filter(|name| name.starts_with(|c: char| c.is_ascii_lowercase())));
    }

    // The program itself calls `Map.new` and has traits with some of them, and a word of the
    // language is no name.
    names.retain(|name| !["new", "drop", "await"].contains(&name.as_str()));
    names.retain(|name| !source.contains(&format!("  val {name} :")));
    assert!(names.len() > 300, "{names:?}");
    let all = |line: fn(&str) -> String| names.iter().map(|name| line(name)).collect::<String>();
    let mut text = format!("{source}\ntrait Every\n{}", all(|name| format!("  val {name} : &self -> ()\n")));

    for (params, of) in [
        ("<T>", "Vector<T>"),
        ("<K, V>", "Map<K, V>"),
        ("<T>", "Set<T>"),
        ("<K: Ord, V>", "SortedMap<K, V>"),
        ("<T>", "Deque<T>"),
        ("<T: Ord>", "Heap<T>"),
        ("<T>", "Option<T>"),
        ("", "String"),
        ("", "u32"),
        ("", "usize"),
        ("", "char"),
    ] {
        text += &format!("\nimpl{params} Every for {of}\n{}", all(|name| format!("  let {name} &self = ()\n")));
    }

    text
}

#[test]
fn the_library_finds_no_method_of_the_program() {
    let path = root().join("tests/programs/library_keeps_its_methods.nz");
    run_in_time(&path, with_every_name).unwrap_or_else(|msg| panic!("== {}\n{msg}", path.display()));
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

/// These are about what the new engine has, so the old one may not take them over without a word.
#[test]
fn the_new_engine_has_all_that_these_need() {
    let programs = ["atomic_values", "duration_values", "flipped_bits", "std_random", "wide_values"];
    let native = ["dyn_in_types", "dyn_values", "dyn_with_own_drop"];
    let all = programs.map(|name| ("programs", name)).into_iter().chain(native.map(|name| ("native", name)));

    for (folder, name) in all {
        let path = root().join("tests").join(folder).join(name).with_extension("nz");
        let source = std::fs::read_to_string(&path).unwrap();
        let Ok(checked) = check_to_run(&path.to_string_lossy(), &source, false) else { panic!("{name}") };
        assert_eq!(checked.engine.err(), None, "{name}");
    }
}
