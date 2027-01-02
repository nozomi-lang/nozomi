//! `nozomi test`: runs the functions with `#[test]` above them, each on its
//! own, and shows what went wrong in those that fail.

mod record;
mod smallest;

use crate::report::build_failed;
use crate::{ready, Ready};
use nozomi_compiler::ast::{File, Test};
use nozomi_compiler::build::{build_tests, BuildError};
use nozomi_compiler::check::Facts;
use nozomi_compiler::disk::Work;
use nozomi_compiler::link::Sources;
use nozomi_compiler::program::{files_with_tests, main_file, same_file};
use nozomi_compiler::report::{drawn, stopped_at};
use nozomi_compiler::small_blocks::keep_blocks;
use nozomi_compiler::world::{self, Output, RtError, World};
use nozomi_compiler::{engine, eval, miri};
use smallest::{explained, Seed};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A program, and the files whose tests to run: all of them if there are none.
struct Chosen {
    main: PathBuf,
    files: Vec<PathBuf>,
}

/// How to run the tests of a program.
enum Runner {
    Engine(Arc<engine::Ready>),
    Interpreter(Box<File>, Facts),
    Program(PathBuf),
    Miri(Box<miri::Checked>),
}

/// What a test that failed said, and how it ended.
enum Failed {
    Itself(String),
    /// By a signal, or by Miri.
    Stopped(String),
}

/// What the command line says about all tests.
struct Options {
    in_miri: bool,
    promote: bool,
    /// For the inputs of `Test.check`.
    seed: u32,
}

pub fn command(args: &[String]) -> ExitCode {
    let (options, args) = match read_options(args) {
        Ok(read) => read,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::FAILURE;
        }
    };

    let is_path = |a: &&str| a.ends_with(".nz") || a.ends_with(".nzi") || Path::new(a).exists();
    let (mut paths, names): (Vec<&str>, Vec<&str>) = args.iter().map(|a| a.as_str()).partition(is_path);

    if paths.is_empty() {
        paths.push(".");
    }

    let (mut passed, mut failed, mut broken, mut promote_failed) = (0, 0, Vec::new(), false);

    for program in choose(&paths) {
        match run_in_package(&program, &names, &options) {
            Ok((good, bad, problem)) => {
                (passed, failed) = (passed + good, failed + bad);
                promote_failed |= problem;
            }
            Err(_) => broken.push(program.main),
        }
    }

    let tests = |n: usize| format!("{n} test{}", if n == 1 { "" } else { "s" });

    match (passed, failed) {
        (0, 0) if !broken.is_empty() => {}
        (0, 0) => {
            if names.is_empty() {
                let help = "a test is a function without parameters, with `#[test]` on the line above it";
                eprintln!("there is no test\n  = help: {help}");
            } else {
                eprintln!("there is no test with `{}` in its name", names.join("` or `"));
            }

            return ExitCode::FAILURE;
        }
        (_, 0) => println!("{} passed", tests(passed)),
        _ => println!("{} failed, {passed} passed", tests(failed)),
    }

    broken.iter().for_each(|main| eprintln!("the tests of `{}` didn't run", main.display()));
    ExitCode::from((failed > 0 || !broken.is_empty() || promote_failed) as u8)
}

fn read_options(args: &[String]) -> Result<(Options, Vec<&String>), String> {
    let mut options =
        Options { in_miri: false, promote: false, seed: RandomState::new().build_hasher().finish() as u32 % 1_000_000 };
    let mut others = Vec::new();
    let mut args = args.iter();

    while let Some(arg) = args.next() {
        let (name, value) = arg.split_once('=').map_or((arg.as_str(), None), |(name, value)| (name, Some(value)));

        match name {
            "--check-unsafe" if value.is_none() => options.in_miri = true,
            "--promote" if value.is_none() => options.promote = true,
            "--seed" => {
                let seed = value.or_else(|| args.next().map(|a| a.as_str())).and_then(|seed| seed.parse().ok());
                options.seed = seed.ok_or("`--seed` needs the number that a failed test shows: `--seed 2751`")?;
            }
            _ if arg.starts_with("--") => return Err(crate::unknown_option_message("test", arg, crate::TEST_OPTIONS)),
            _ => others.push(arg),
        }
    }

    Ok((options, others))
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

/// The folder of the package that a program is in, if it has a `package.toml`.
fn package_folder(main: &Path) -> Option<PathBuf> {
    let main = main.canonicalize().ok()?;
    main.ancestors().skip(1).find(|folder| folder.join("package.toml").is_file()).map(Path::to_path_buf)
}

/// Run the tests of a program in the folder of its package, as `cargo test` does, so that a
/// test that reads a file next to it finds it from any folder.
fn run_in_package(program: &Chosen, names: &[&str], options: &Options) -> Result<(usize, usize, bool), ExitCode> {
    let Some(folder) = package_folder(&program.main) else { return run_all(program, names, options) };
    let Ok(original) = std::env::current_dir() else { return run_all(program, names, options) };
    // The paths of the program, from the package's folder.
    let from_folder = |path: &Path| path.canonicalize().ok()?.strip_prefix(&folder).ok().map(Path::to_path_buf);
    let Some(main) = from_folder(&program.main) else { return run_all(program, names, options) };
    let files = program.files.iter().map(|f| from_folder(f).unwrap_or_else(|| f.clone())).collect();
    let inside = Chosen { main, files };

    if std::env::set_current_dir(&folder).is_err() {
        return run_all(program, names, options);
    }
    let result = run_all(&inside, names, options);
    _ = std::env::set_current_dir(original);
    result
}

/// Run the tests of one program: how many passed, how many failed, and whether `--promote` failed.
fn run_all(program: &Chosen, names: &[&str], options: &Options) -> Result<(usize, usize, bool), ExitCode> {
    let path = &*program.main.to_string_lossy();
    let source = std::fs::read_to_string(path).map_err(|e| {
        eprintln!("{path}: {e}");
        ExitCode::FAILURE
    })?;
    let work = Work::new("test");
    let prepared = prepare(path, &source, &work.folder, options.in_miri);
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
        let (failed, promote_failed) = run_each(&runner, &tests, &sources, &work.folder, options);
        (tests.len() - failed, failed, promote_failed)
    });
    result
}

fn prepare(path: &str, source: &str, work: &Path, in_miri: bool) -> Result<(Runner, Vec<Test>, Sources), ExitCode> {
    if in_miri {
        let mut program = miri::tests(path, source, work).map_err(build_failed)?;
        let (tests, sources) = (std::mem::take(&mut program.built.tests), program.built.sources.clone());
        return Ok((Runner::Miri(Box::new(program)), tests, sources));
    }

    match ready(path, source, true)? {
        Ready::Run(engine, file, sources) => return Ok((Runner::Engine(engine), file.tests, sources)),
        Ready::Interpret(file, sources, facts) => {
            let tests = file.tests.clone();
            return Ok((Runner::Interpreter(file, facts), tests, sources));
        }
        Ready::Build => {}
    }

    let (program, tests, sources) = build_tests(path, source, work).map_err(build_failed)?;
    Ok((Runner::Program(program), tests, sources))
}

/// Run these tests on every core, and give how many failed and whether `--promote` failed.
fn run_each(
    runner: &Runner,
    tests: &[(usize, &Test)],
    sources: &Sources,
    work: &Path,
    options: &Options,
) -> (usize, bool) {
    let (next, results) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    // Miri takes about a second for a large input.
    let in_miri = matches!(runner, Runner::Miri(_));
    let most_cases = if in_miri { 10 } else { u32::MAX };
    let has_checks = sources.files().any(|(path, ..)| path == "std/test.nz");
    let seed_num = options.seed;
    let promote = options.promote;
    let run = || {
        keep_blocks();

        while let Some((number, test)) = tests.get(next.fetch_add(1, Ordering::Relaxed)) {
            let run = |asked: &str, until| runner.run(*number, test, sources, work, asked, until);
            let command =
                format!("nozomi test {}{} --seed {seed_num}", test.name, if in_miri { " --check-unsafe" } else { "" });
            let seed = Seed { number: seed_num, command };
            let asked = if promote {
                format!("{most_cases} {} promote", seed.number)
            } else {
                format!("{most_cases} {}", seed.number)
            };
            let (said, recorded) = match run(&asked, None) {
                Ok(out) => {
                    let (_, recorded) = if promote { record::take_records(out) } else { (out, Vec::new()) };
                    (Ok(()), recorded)
                }
                Err(Failed::Itself(said)) => {
                    let (said, recorded) = if promote { record::take_records(said) } else { (said, Vec::new()) };
                    let said = explained(said, &seed, |asked, until| {
                        run(asked, until).map(|_| ()).map_err(|(Failed::Itself(said) | Failed::Stopped(said))| said)
                    });
                    (Err(record::explained(said)), recorded)
                }
                // It had no time to say what its input was.
                Err(Failed::Stopped(said)) => {
                    let (said, recorded) = if promote { record::take_records(said) } else { (said, Vec::new()) };
                    let said = if has_checks { format!("{}\n{}", said.trim_end(), seed.again()) } else { said };
                    (Err(said), recorded)
                }
            };
            results.lock().unwrap().push((*number, *test, said, recorded));
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..cores.min(tests.len()) {
            // The interpreter needs a deep stack for a deep recursion.
            let thread = std::thread::Builder::new().stack_size(world::STACK);
            thread.spawn_scoped(scope, run).expect("cannot start a thread for the tests");
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.0);
    let mut failed = 0;
    let mut all_records = Vec::new();

    for (_, test, said, recorded) in results {
        all_records.extend(recorded);
        let Err(said) = said else { continue };
        println!("`{}` failed, {}\n{}\n", test.name, sources.place(&test.span), said.trim_end());
        failed += 1;
    }

    let mut promote_failed = false;

    if promote && !all_records.is_empty() {
        let (promoted, problems) = record::promote(sources, &all_records);
        for place in promoted {
            println!("promoted {place}");
        }
        for problem in problems {
            eprintln!("{problem}");
            promote_failed = true;
        }
    }

    (failed, promote_failed)
}

impl Runner {
    /// What a test printed. `asked` is for `Test.check` and `--promote`. If the test still
    /// runs after `until`, it is stopped.
    fn run(
        &self,
        number: usize,
        test: &Test,
        sources: &Sources,
        work: &Path,
        asked: &str,
        until: Option<Instant>,
    ) -> Result<String, Failed> {
        match self {
            Runner::Engine(engine) => {
                let world = World::new(vec![], Output::Capture(String::new()));
                ended(engine.run_test(number, world), sources)
            }
            Runner::Interpreter(file, facts) => ended(eval::run_test(file, &test.name, facts.clone()), sources),
            Runner::Program(program) => {
                let (file, out) = output(work, number).map_err(Failed::Itself)?;
                let error = out.try_clone().map_err(|e| Failed::Itself(e.to_string()))?;
                let mut command = Command::new(program);
                let command = command.args([&number.to_string(), asked]).stdin(Stdio::null()).stdout(out).stderr(error);
                let status = command.spawn().and_then(|child| wait(child, until));
                let status = status.map_err(|e| Failed::Itself(format!("cannot run the test: {e}")))?;

                match status.success() {
                    true => Ok(read(&file)),
                    false if status.code() == Some(1) => Err(Failed::Itself(read(&file))),
                    false => Err(Failed::Stopped(format!("{}it was stopped: {status}", read(&file)))),
                }
            }
            Runner::Miri(program) => {
                let (file, mut out) = output(work, number).map_err(Failed::Itself)?;
                let own = out.try_clone().map_err(|e| Failed::Itself(e.to_string()))?;
                let mut say = |line: &str| drop(writeln!(out, "{line}"));

                match program.run(&[number.to_string(), asked.into()], own.into(), &mut say) {
                    Ok((0, None)) => Ok(read(&file)),
                    Ok((_, None)) => Err(Failed::Itself(read(&file))),
                    Ok((_, Some(e))) => Err(Failed::Stopped(read(&file) + &drawn(&program.built.sources, &e, "error"))),
                    Err(BuildError::Tool(problem) | BuildError::Elsewhere(problem)) => Err(Failed::Itself(problem)),
                    Err(BuildError::Program(..)) => Err(Failed::Itself("Miri can't run it".into())),
                }
            }
        }
    }
}

fn ended((result, mut said): (Result<i32, RtError>, String), sources: &Sources) -> Result<String, Failed> {
    match result {
        Ok(0) => return Ok(said),
        Ok(_) => {}
        Err(e) => said.push_str(&stopped_at(sources, &e)),
    }

    Err(Failed::Itself(said))
}

fn wait(mut child: Child, until: Option<Instant>) -> std::io::Result<ExitStatus> {
    let Some(until) = until else { return child.wait() };

    while Instant::now() < until {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }

        std::thread::sleep(Duration::from_millis(1));
    }

    child.kill()?;
    child.wait()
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
