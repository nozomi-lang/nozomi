//! `nozomi test`: runs the functions with `#[test]` above them, each on its
//! own, and shows what went wrong in those that fail.

use crate::report::{build_failed, drawn_error, stopped_at};
use crate::{ready, Ready};
use nozomi_compiler::ast::{File, Test};
use nozomi_compiler::build::{build_tests, BuildError};
use nozomi_compiler::check::Facts;
use nozomi_compiler::link::Sources;
use nozomi_compiler::program::{files_with_tests, main_file, same_file};
use nozomi_compiler::small_blocks::keep_blocks;
use nozomi_compiler::{eval, miri};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// A program, and the files whose tests to run: all of them if there are none.
struct Chosen {
    main: PathBuf,
    files: Vec<PathBuf>,
}

/// How to run the tests of a program.
enum Runner {
    Interpreter(Box<File>, Facts),
    Program(PathBuf),
    Miri(Box<miri::Checked>),
}

pub fn command(args: &[String]) -> ExitCode {
    let (flags, args): (Vec<&String>, Vec<&String>) = args.iter().partition(|a| a.starts_with("--"));

    if let Some(flag) = flags.iter().find(|f| **f != "--check-unsafe") {
        eprintln!("`nozomi test` has no `{flag}`");
        return ExitCode::FAILURE;
    }

    let is_path = |a: &&str| a.ends_with(".nz") || a.ends_with(".nzi") || Path::new(a).exists();
    let (mut paths, names): (Vec<&str>, Vec<&str>) = args.iter().map(|a| a.as_str()).partition(is_path);

    if paths.is_empty() {
        paths.push(".");
    }

    let (mut passed, mut failed, mut broken) = (0, 0, Vec::new());

    for program in choose(&paths) {
        match run_all(&program, &names, !flags.is_empty()) {
            Ok((good, bad)) => (passed, failed) = (passed + good, failed + bad),
            Err(_) => broken.push(program.main),
        }
    }

    let tests = |n: usize| format!("{n} test{}", if n == 1 { "" } else { "s" });

    match (passed, failed) {
        (0, 0) if !broken.is_empty() => {}
        (0, 0) => {
            let named = format!(" with `{}` in its name", names.join("` or `"));
            eprintln!("there is no test{}", if names.is_empty() { "" } else { &named });
            return ExitCode::FAILURE;
        }
        (_, 0) => println!("{} passed", tests(passed)),
        _ => println!("{} failed, {passed} passed", tests(failed)),
    }

    broken.iter().for_each(|main| eprintln!("the tests of `{}` didn't run", main.display()));
    ExitCode::from((failed > 0 || !broken.is_empty()) as u8)
}

fn choose(paths: &[&str]) -> Vec<Chosen> {
    let mut chosen: Vec<Chosen> = Vec::new();
    let mut add = |file: PathBuf, is_folder: bool| {
        let main = main_file(&file).unwrap_or(file.clone());
        // The main file stands for the whole program.
        let files = if main == file && !is_folder { vec![] } else { vec![file] };

        match chosen.iter_mut().find(|c| c.main == main) {
            Some(c) if files.is_empty() || c.files.is_empty() => c.files.clear(),
            Some(c) => c.files.extend(files),
            None => chosen.push(Chosen { main, files }),
        }
    };

    for path in paths.iter().map(Path::new) {
        if path.is_dir() {
            // `./order.nz` is `order.nz` in every message.
            let named = |file: PathBuf| file.strip_prefix(".").map(Path::to_path_buf).unwrap_or(file);
            files_with_tests(path).into_iter().for_each(|file| add(named(file), true));
        } else {
            add(path.with_extension("nz"), false);
        }
    }

    chosen
}

/// Run the tests of one program: how many passed, and how many failed.
fn run_all(program: &Chosen, names: &[&str], in_miri: bool) -> Result<(usize, usize), ExitCode> {
    let path = &*program.main.to_string_lossy();
    let source = std::fs::read_to_string(path).map_err(|e| {
        eprintln!("{path}: {e}");
        ExitCode::FAILURE
    })?;
    let work = std::env::temp_dir().join(format!("nozomi-test-{}", std::process::id()));
    let prepared = prepare(path, &source, &work, in_miri);
    let result = prepared.map(|(runner, tests, sources)| {
        let is_chosen = |test: &Test| {
            // An example can be in `order.nzi`.
            let file = Path::new(sources.locate(&test.span).0).with_extension("nz");
            let file = &file.to_string_lossy();
            let is_here =
                program.files.is_empty() || program.files.iter().any(|f| same_file(&f.to_string_lossy(), file));
            is_here && (names.is_empty() || names.iter().any(|name| test.name.contains(name)))
        };
        let tests: Vec<(usize, &Test)> = tests.iter().enumerate().filter(|(_, t)| is_chosen(t)).collect();
        let failed = run_each(&runner, &tests, &sources, &work);
        (tests.len() - failed, failed)
    });
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn prepare(path: &str, source: &str, work: &Path, in_miri: bool) -> Result<(Runner, Vec<Test>, Sources), ExitCode> {
    if in_miri {
        let mut program = miri::tests(path, source, work).map_err(build_failed)?;
        let (tests, sources) = (std::mem::take(&mut program.built.tests), program.built.sources.clone());
        return Ok((Runner::Miri(Box::new(program)), tests, sources));
    }

    if let Ready::Interpret(file, sources, facts) = ready(path, source, true)? {
        let tests = file.tests.clone();
        return Ok((Runner::Interpreter(file, facts), tests, sources));
    }

    let (program, tests, sources) = build_tests(path, source, work).map_err(build_failed)?;
    Ok((Runner::Program(program), tests, sources))
}

/// Run these tests on every core, and give how many failed.
fn run_each(runner: &Runner, tests: &[(usize, &Test)], sources: &Sources, work: &Path) -> usize {
    let (next, results) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let run = || {
        keep_blocks();

        while let Some((number, test)) = tests.get(next.fetch_add(1, Ordering::Relaxed)) {
            let said = runner.run(*number, test, sources, work);
            results.lock().unwrap().push((*number, *test, said));
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..cores.min(tests.len()) {
            // The interpreter needs a deep stack for a deep recursion.
            let thread = std::thread::Builder::new().stack_size(1 << 30);
            thread.spawn_scoped(scope, run).expect("cannot start a thread for the tests");
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.0);
    let mut failed = 0;

    for (_, test, said) in results {
        let Err(said) = said else { continue };
        println!("`{}` failed, {}\n{}\n", test.name, sources.place(&test.span), said.trim_end());
        failed += 1;
    }

    failed
}

impl Runner {
    /// What a test printed, if it failed.
    fn run(&self, number: usize, test: &Test, sources: &Sources, work: &Path) -> Result<(), String> {
        match self {
            Runner::Interpreter(file, facts) => {
                let (result, mut said) = eval::run_test(file, &test.name, facts.clone());

                match result {
                    Ok(0) => return Ok(()),
                    Ok(_) => {}
                    Err(e) => said.push_str(&stopped_at(sources, &e)),
                }

                Err(said)
            }
            Runner::Program(program) => {
                let (file, out) = output(work, number)?;
                let error = out.try_clone().map_err(|e| e.to_string())?;
                let mut command = Command::new(program);
                let command = command.arg(number.to_string()).stdin(Stdio::null()).stdout(out).stderr(error);
                let status = command.status().map_err(|e| format!("cannot run the test: {e}"))?;

                match status.success() {
                    true => Ok(()),
                    false if status.code() == Some(1) => Err(read(&file)),
                    false => Err(format!("{}it was stopped: {status}", read(&file))),
                }
            }
            Runner::Miri(program) => {
                let (file, mut out) = output(work, number)?;
                let own = out.try_clone().map_err(|e| e.to_string())?;
                let mut say = |line: &str| drop(writeln!(out, "{line}"));

                match program.run(&[number.to_string()], own.into(), &mut say) {
                    Ok((0, None)) => Ok(()),
                    Ok((_, None)) => Err(read(&file)),
                    Ok((_, Some(e))) => Err(read(&file) + &drawn_error(&program.built.sources, &e)),
                    Err(BuildError::Tool(problem) | BuildError::Elsewhere(problem)) => Err(problem),
                    Err(BuildError::Program(..)) => Err("Miri can't run it".into()),
                }
            }
        }
    }
}

/// A file for everything that a test prints.
fn output(work: &Path, number: usize) -> Result<(PathBuf, std::fs::File), String> {
    let path = work.join(format!("test-{number}.txt"));
    let made = std::fs::create_dir_all(work).and_then(|_| std::fs::File::create(&path));
    made.map(|file| (path, file)).map_err(|e| format!("cannot keep what the test prints: {e}"))
}

fn read(path: &Path) -> String {
    String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default()).into_owned()
}
