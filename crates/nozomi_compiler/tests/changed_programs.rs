//! Changes right programs a little, one thing at a time (`common/changes.rs`). What `check` still
//! accepts must build, and a build must do the same as `nozomi run`.
//!
//! Many changes that are right go into one program, which is built once. Only when something is
//! wrong with it, the change to blame is looked for.
//!
//! Without any of these environment variables, a few programs get the same changes each time:
//! - `NOZOMI_CHANGES_SEED`: other changes, of programs that it picks
//! - `NOZOMI_CHANGES_PROGRAMS`: how many programs (default `12`)
//! - `NOZOMI_CHANGES_SECONDS`: go on with programs for this many seconds
//! - `NOZOMI_CHANGES_EACH`: how many changes of each program are checked (default `40`)
//! - `NOZOMI_CHANGES_THREADS`: how many programs at the same time (default `4`)
//! - `NOZOMI_CHANGES_IN`: only programs with this in their path
//! - `NOZOMI_CHANGES_KIND`: only changes with this in their name
//! - `NOZOMI_CHANGES_TO`: a folder for the smallest program of each find

mod common;

use common::changes::{changed, changes, in_two_files, Change};
use common::gen::shrink_source;
use common::programs::format_build_error;
use common::{install_panic_hook, run_catching, run_catching_deep, setting, Rng};
use nozomi_compiler::build::{build, build_changes_in, build_tests_in, check, check_to_run, to_rust, BuildError};
use nozomi_compiler::disk::for_test;
use nozomi_compiler::eval::{run_checked, Output};
use nozomi_compiler::must_build::{must_build, uses_tasks};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const RUN_LIMIT: Duration = Duration::from_secs(20);
const MOST_KB: u64 = 1 << 20;
const MOST_OUTPUT: u64 = 4 << 20;
const SHRINK_BUDGET: Duration = Duration::from_secs(20);
/// Changes in one built program.
const TOGETHER: usize = 20;

/// What is changed each time.
const USUAL: [&str; 12] = [
    "examples/orders.nz",
    "examples/errors.nz",
    "examples/calculator.nz",
    "tests/modules/bank/account.nz",
    "tests/native/kept_futures.nz",
    "tests/programs/any_iterator.nz",
    "tests/programs/associated_types.nz",
    "tests/programs/borrows_in_structs.nz",
    "tests/programs/changed_through_patterns.nz",
    "tests/programs/closures_that_change.nz",
    "tests/programs/collections.nz",
    "tests/programs/entries_of_new_maps.nz",
];

/// Programs with these are only compiled: a changed one could write to a wrong file, or it prints
/// something else each time.
const OUTSIDE: [&str; 18] = [
    "std.fs",
    "std.process",
    "std.net",
    "std.env",
    "std.time",
    "Time.now",
    "std.thread",
    "std.sync",
    "std.os",
    "stdin",
    "process",
    "read_line",
    "random",
    "http",
    "tokio",
    "Thread",
    "par for",
    "par_",
];

/// What went wrong: the same causes have the same name.
#[derive(Debug, Clone, PartialEq)]
struct Fault {
    name: String,
    detail: String,
}

fn fault(name: impl Into<String>, detail: impl Into<String>) -> Option<Fault> {
    Some(Fault { name: name.into(), detail: detail.into() })
}

struct Find {
    fault: Fault,
    changes: BTreeSet<String>,
    count: usize,
    source: String,
}

#[derive(Default)]
struct Counts {
    programs: AtomicUsize,
    checked: AtomicUsize,
    accepted: AtomicUsize,
    built: AtomicUsize,
    in_pieces: AtomicUsize,
    shaped: AtomicUsize,
    compared: AtomicUsize,
}

fn add(count: &AtomicUsize, n: usize) {
    count.fetch_add(n, Ordering::Relaxed);
}

/// What becomes of the source before it is built.
#[derive(Clone, Debug, PartialEq)]
enum Shape {
    Alone,
    /// All but `main` is in a file of its own.
    InTwoFiles,
    AsATest,
    Async,
    /// It is this file of a program with several ones.
    PartOf(PathBuf),
}

/// One program, with what is known about it before it is changed.
#[derive(Clone)]
struct Program {
    shape: Shape,
    path: String,
    args: Vec<String>,
    work: PathBuf,
    runs: bool,
    /// `rustc` alone can compile it.
    is_plain: bool,
}

enum Checked {
    Refused,
    Accepted,
    Wrong(Fault),
}

impl Program {
    /// The path and the source of the main file, when the other files are there.
    fn placed(&self, source: &str) -> (String, String) {
        let main = source.replacen("\nlet main ()", "\nlet async main ()", 1);

        match &self.shape {
            Shape::Alone => (self.path.clone(), source.into()),
            Shape::Async => (self.path.clone(), main),
            Shape::AsATest if source.contains("let async main") => {
                (self.path.clone(), format!("{source}\n#[test]\nlet async does_the_same () = await main\n"))
            }
            Shape::AsATest => (self.path.clone(), format!("{source}\n#[test]\nlet does_the_same () = main\n")),
            Shape::InTwoFiles => {
                let folder = self.work.join("split");
                // Without a `main`, `check` refuses it.
                let (main, rest) = in_two_files(source, "Rest").unwrap_or(("?".into(), String::new()));
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::write(folder.join("main.nz"), &main).unwrap();
                std::fs::write(folder.join("rest.nz"), rest).unwrap();

                // The crates it uses, whose paths begin at the program.
                let from = Path::new(&self.path).parent().unwrap();

                if let Ok(package) = std::fs::read_to_string(from.join("package.toml")) {
                    let package = package.replace("path = \"", &format!("path = \"{}/", from.display()));
                    std::fs::write(folder.join("package.toml"), package).unwrap();
                }

                (folder.join("main.nz").to_string_lossy().into(), main)
            }
            Shape::PartOf(file) => {
                std::fs::write(file, source).unwrap();
                (self.path.clone(), std::fs::read_to_string(&self.path).unwrap())
            }
        }
    }

    /// What `nozomi check` says.
    fn check(&self, source: &str) -> Checked {
        let (path, source) = self.placed(source);

        match run_catching("check".into(), LIMIT, move || check(&path, &source).map(|_| ())) {
            Ok(Ok(Ok(()))) => Checked::Accepted,
            Ok(Ok(Err(BuildError::Program(..)))) => Checked::Refused,
            Ok(Ok(Err(e))) => Checked::Wrong(fault("check: not in our words", format_build_error(e)).unwrap()),
            Ok(Err((at, message))) => Checked::Wrong(fault(format!("check panics at {at}"), message).unwrap()),
            Err(()) => Checked::Wrong(fault("check never ends", "").unwrap()),
        }
    }

    /// Does `rustc` take it?
    fn compiled(&self, source: &str) -> Option<Fault> {
        let ((path, source), file) = (self.placed(source), self.work.join("a.rs"));
        let rust = match run_catching("rust".into(), LIMIT, move || to_rust(&path, &source).map(|o| o.source)) {
            Ok(Ok(Ok(rust))) => rust,
            Ok(Ok(Err(e))) => return fault("only `build` refuses it", format_build_error(e)),
            Ok(Err((at, message))) => return fault(format!("build panics at {at}"), message),
            Err(()) => return fault("build never ends", ""),
        };
        std::fs::write(&file, rust).unwrap();
        let mut rustc = Command::new("rustc");
        rustc.args(["--edition", "2024", "--emit=metadata", "-A", "warnings", "--out-dir"]).arg(&self.work).arg(&file);
        let out = rustc.output().unwrap();
        (!out.status.success()).then(|| rustc_fault(&String::from_utf8_lossy(&out.stderr)))
    }

    fn built(&self, source: &str, in_pieces: bool) -> Result<PathBuf, Fault> {
        let ((path, source), work) = (self.placed(source), self.work.join("build"));
        let (bin, kept) = (self.work.join("program"), self.work.join("kept"));
        let _ = std::fs::remove_file(&bin);
        let out = bin.clone();
        let is_test = self.shape == Shape::AsATest;
        let result = run_catching("build".into(), LIMIT * 3, move || match in_pieces {
            _ if is_test => {
                build_tests_in(&path, &source, &work).map(|_| drop(std::fs::rename(work.join("program"), &out)))
            }
            true => build_changes_in(&kept, &path, &source, &work, &out).map(|_| ()),
            false => build(&path, &source, &work, &out, false).map(|_| ()),
        });

        match result {
            Ok(Ok(Ok(()))) => Ok(bin),
            Ok(Ok(Err(e))) => {
                let text = format_build_error(e);
                let line = text.lines().find(|l| l.contains("error")).or(text.lines().next()).unwrap_or_default();
                let name = line.find("error").map_or(line, |at| &line[at..]);
                Err(fault(format!("build: {}", without_names(name)), text.clone()).unwrap())
            }
            Ok(Err((at, message))) => Err(fault(format!("build panics at {at}"), message).unwrap()),
            Err(()) => Err(fault("build never ends", "").unwrap()),
        }
    }

    /// Is a program that `check` accepted wrong?
    fn tried(&self, source: &str, counts: Option<&Counts>) -> Option<Fault> {
        if !self.runs {
            return match self.is_plain {
                true => self.compiled(source),
                false => self.built(source, false).err(),
            };
        }

        let bin = match self.built(source, false) {
            Ok(bin) => bin,
            // `rustc` itself says more about it.
            Err(e) => return self.is_plain.then(|| self.compiled(source)).flatten().or(Some(e)),
        };
        let mut program = Command::new(&bin);
        program.args(&self.args);

        if self.shape == Shape::AsATest {
            let others = source.lines().filter(|l| *l == "#[test]").count();
            program.args([others.to_string(), "10 1".into()]);
        }

        let (built, run) = match (ended(program), self.run(source)) {
            (Some(built), Some(Some(run))) => (built, run),
            (None, Some(Some(run))) if run.out.len() as u64 >= MOST_OUTPUT => return None,
            (None, Some(Some(_))) => return fault("only the build never ends", ""),
            (Some(_), None) => return fault("only `run` never ends", ""),
            _ => return None,
        };
        counts.iter().for_each(|c| add(&c.compared, 1));
        let shown = || {
            let lines = |out: &str| out.lines().map(String::from).chain(["(the end)".into()]).collect::<Vec<_>>();
            let first = lines(&run.out).into_iter().zip(lines(&built.out)).find(|(a, b)| a != b);
            let (a, b) = first.unwrap_or_default();
            format!("run: {a}\nbuild: {b}\nrun: {:?} {}\nbuild: {:?} {}", run.code, run.err, built.code, built.err)
        };

        // A build has more memory for the same thing.
        let is_too_much = run.err.contains("too many numbers to count") || built.err.contains("too much memory");

        match () {
            _ if is_too_much => None,
            _ if built.code.is_none() => fault("the build is killed", shown()),
            _ if run.panicked => fault(format!("`run` panics: {}", run.err), shown()),
            _ if (run.code == Some(0)) != (built.code == Some(0)) => fault("only one fails", shown()),
            _ if run.out != built.out => fault("other output", shown()),
            _ if !built.err.contains(run.err.lines().next().unwrap_or_default()) => fault("other error", shown()),
            _ => None,
        }
    }

    /// What `nozomi run` does. `None` if it never ends, `Some(None)` if it would build.
    fn run(&self, source: &str) -> Option<Option<Ended>> {
        let file = self.work.join("run.nz");
        let said = self.work.join("run.txt");
        let _ = std::fs::remove_file(&said);
        // A test does what `main` does.
        let shape = if self.shape == Shape::AsATest { Shape::Alone } else { self.shape.clone() };
        let (path, source) = Program { shape, ..self.clone() }.placed(source);
        std::fs::write(&file, source).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", "interprets_one", "--ignored", "--nocapture"]);
        child.env("NOZOMI_CHANGED", &file).env("NOZOMI_CHANGED_PATH", &path);
        child.env("NOZOMI_CHANGED_ARGS", self.args.join("\n"));
        let ended = ended(child)?;

        match std::fs::read_to_string(&said) {
            Ok(text) if text.is_empty() => Some(None),
            Ok(text) => {
                let (head, out) = text.split_once("\0").unwrap();
                let (code, panicked) = (if head == "ok" { 0 } else { 1 }, head.starts_with("panic"));
                let err = head.split_once(' ').map_or("", |e| e.1).to_string();
                Some(Some(Ended { code: Some(code), out: out.into(), err, panicked }))
            }
            Err(_) => {
                let why = ended.err.lines().next().unwrap_or("it is killed").to_string();
                Some(Some(Ended { panicked: true, err: why, ..ended }))
            }
        }
    }
}

#[derive(Debug, Clone)]
struct Ended {
    code: Option<i32>,
    out: String,
    err: String,
    panicked: bool,
}

/// Not more than this: a program that prints for ever is then stopped.
fn read(from: impl Read + Send + 'static) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let (mut all, mut from) = (Vec::new(), from.take(MOST_OUTPUT));
        let _ = from.read_to_end(&mut all);
        String::from_utf8_lossy(&all).into_owned()
    })
}

/// Runs it, unless it takes too long or too much memory.
fn ended(mut command: Command) -> Option<Ended> {
    let mut child =
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("cannot start it");
    let (out, err) = (read(child.stdout.take().unwrap()), read(child.stderr.take().unwrap()));
    let (started, mut looked) = (Instant::now(), Instant::now());

    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }

        let is_big = looked.elapsed() > Duration::from_millis(300) && {
            looked = Instant::now();
            let ps = Command::new("ps").args(["-o", "rss=", "-p", &child.id().to_string()]).output();
            ps.is_ok_and(|p| String::from_utf8_lossy(&p.stdout).trim().parse().is_ok_and(|kb: u64| kb > MOST_KB))
        };

        if is_big || started.elapsed() > RUN_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }

        std::thread::sleep(Duration::from_millis(5));
    };

    let (out, err) = (out.join().unwrap(), err.join().unwrap());
    let is_endless = (out.len().max(err.len()) as u64) >= MOST_OUTPUT;
    (!is_endless).then_some(Ended { code: status.code(), out, err, panicked: false })
}

/// `error[E0382]: borrow of moved value: _`
fn without_names(text: &str) -> String {
    let parts = text.split('`').enumerate();
    parts.map(|(i, part)| if i % 2 == 0 { part } else { "_" }).collect()
}

fn rustc_fault(said: &str) -> Fault {
    let first = said.lines().find(|l| l.starts_with("error")).unwrap_or("rustc fails");
    fault(format!("rustc: {}", without_names(first)), said).unwrap()
}

struct Search<'a> {
    program: &'a Program,
    counts: &'a Counts,
    finds: &'a Mutex<BTreeMap<String, Find>>,
}

impl Search<'_> {
    fn found(&self, fault: Fault, by: &str, source: &str) {
        let is_new = {
            let mut finds = self.finds.lock().unwrap();

            if let Some(find) = finds.get_mut(&fault.name) {
                find.count += 1;
                find.changes.insert(by.into());
            }

            !finds.contains_key(&fault.name)
        };

        if !is_new {
            return;
        }

        let small = shrink_source(source.to_string(), SHRINK_BUDGET, true, |s| match self.program.check(s) {
            Checked::Wrong(f) => f.name == fault.name,
            Checked::Refused => false,
            Checked::Accepted => self.program.tried(s, None).is_some_and(|f| f.name == fault.name),
        });
        let file = Path::new(&self.program.path).file_name().unwrap().to_string_lossy().into_owned();
        let small = format!("// {file}: {by}\n{small}");
        eprintln!("--- {}\n{}\n{small}", fault.name, fault.detail.lines().take(12).collect::<Vec<_>>().join("\n"));
        let name = fault.name.clone();
        let find = Find { fault, changes: [by.to_string()].into(), count: 1, source: small };
        self.finds.lock().unwrap().entry(name).or_insert(find);
    }

    /// Tries these together. When something is wrong, it looks for the change that does it.
    fn try_together(&self, base: &str, mut group: Vec<Change>) -> Option<String> {
        loop {
            if group.is_empty() {
                return None;
            }

            let source = changed(base, &group);

            match self.program.check(&source) {
                Checked::Accepted => {}
                Checked::Wrong(fault) => {
                    self.found(fault, &group.iter().map(|c| c.kind).collect::<Vec<_>>().join(" + "), &source);
                    return None;
                }
                // Right alone, but not together.
                Checked::Refused if group.len() == 1 => return None,
                Checked::Refused => {
                    let rest = group.split_off(group.len() / 2);
                    let first = self.try_together(base, group);
                    return self.try_together(base, rest).or(first);
                }
            }

            add(&self.counts.built, 1);
            let Some(fault) = self.program.tried(&source, Some(self.counts)) else { return Some(source) };

            // Which one does it alone?
            let is_guilty = |c: &Change| {
                let source = changed(base, [c]);
                self.program.tried(&source, None).map(|f| (f, source))
            };
            let guilty: Vec<_> = group.iter().map(is_guilty).collect();

            if guilty.iter().all(Option::is_none) {
                let kinds: Vec<_> = group.iter().map(|c| c.kind).collect();
                self.found(fault, &kinds.join(" + "), &source);
                return None;
            }

            let mut rest = Vec::new();

            for (c, g) in group.into_iter().zip(guilty) {
                match g {
                    Some((fault, source)) => self.found(fault, c.kind, &source),
                    None => rest.push(c),
                }
            }

            group = rest;
        }
    }

    /// The program in another shape.
    fn shaped(&self, source: &str, shape: Shape) {
        let is_async = source.contains("let async main");

        if shape == Shape::InTwoFiles && in_two_files(source, "Rest").is_none() || shape == Shape::Async && is_async {
            return;
        }

        let by = format!("{shape:?}");
        let program = Program { shape, ..self.program.clone() };
        let search = Search { program: &program, ..*self };
        add(&self.counts.shaped, 1);

        match program.check(source) {
            Checked::Wrong(fault) => search.found(fault, &by, source),
            Checked::Refused => {
                let (path, main) = program.placed(source);
                let said = check(&path, &main).err().map(format_build_error).unwrap_or_default();
                let first = said.lines().find(|l| l.contains("error")).unwrap_or_default();
                eprintln!("{} is refused as {by}: {first}", self.program.path);
            }
            Checked::Accepted => {
                if let Some(fault) = program.tried(source, Some(self.counts)) {
                    search.found(fault, &by, source);
                }
            }
        }
    }

    /// The last program that is right.
    fn change(&self, base: &str, rng: &mut Rng, each: usize, rounds: usize) -> Option<String> {
        let mut all = changes(base);

        if let Ok(kind) = std::env::var("NOZOMI_CHANGES_KIND") {
            all.retain(|c| c.kind.contains(&kind));
        }

        // Each kind as often as the others.
        let mut kinds: BTreeMap<&str, Vec<Change>> = BTreeMap::new();
        all.into_iter().for_each(|c| kinds.entry(c.kind).or_default().push(c));
        let mut accepted = Vec::new();

        for _ in 0..each {
            if kinds.is_empty() {
                break;
            }

            let at = rng.below(kinds.len());
            let kind = *kinds.keys().nth(at).unwrap();
            let of_kind = kinds.get_mut(kind).unwrap();
            let change = of_kind.swap_remove(rng.below(of_kind.len()));

            if of_kind.is_empty() {
                kinds.remove(kind);
            }

            let source = changed(base, [&change]);
            add(&self.counts.checked, 1);

            match self.program.check(&source) {
                Checked::Refused => {}
                Checked::Wrong(fault) => self.found(fault, change.kind, &source),
                Checked::Accepted => {
                    add(&self.counts.accepted, 1);
                    accepted.push(change);
                }
            }
        }

        let mut next = None;

        while !accepted.is_empty() {
            let (mut group, mut rest): (Vec<Change>, Vec<Change>) = (Vec::new(), Vec::new());

            for c in accepted {
                match group.len() < TOGETHER && group.iter().all(|g| g.is_apart(&c)) {
                    true => group.push(c),
                    false => rest.push(c),
                }
            }

            next = self.try_together(base, group).or(next);
            accepted = rest;
        }

        let next = next?;

        if self.program.runs && rng.chance(1, 3) {
            self.in_pieces(base, &next);
        }

        if rounds > 1 {
            return self.change(&next, rng, each, rounds - 1).or(Some(next));
        }

        Some(next)
    }

    /// Builds the program, and then only what is new in the changed one.
    fn in_pieces(&self, base: &str, next: &str) {
        let kept = self.program.work.join("kept");
        let _ = std::fs::remove_dir_all(&kept);
        let has_pieces = || {
            let mut builds = std::fs::read_dir(&kept).into_iter().flatten().flatten();
            builds.any(|build| build.path().join("compiled/list").exists())
        };

        if self.program.built(base, true).is_err() || !has_pieces() {
            return;
        }

        add(&self.counts.in_pieces, 1);

        match self.program.built(next, true) {
            Err(fault) => self.found(fault, "in pieces", next),
            Ok(_) if !has_pieces() => self.found(fault("it does not build in pieces", "").unwrap(), "in pieces", next),
            Ok(_) => {}
        }
    }
}

/// A program, or one file of a program in a folder.
struct Unit {
    main: PathBuf,
    file: PathBuf,
    folder: Option<PathBuf>,
}

fn programs() -> Vec<Unit> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let only = std::env::var("NOZOMI_CHANGES_IN").unwrap_or_default();
    let inside = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().map(|f| f.unwrap().path());
    let is_nozomi = |f: &PathBuf| f.extension().is_some_and(|e| e == "nz");
    let mut all = Vec::new();

    for folder in ["tests/programs", "tests/native", "tests/rust-crates", "examples"] {
        let files = inside(root.join(folder)).filter(is_nozomi);
        all.extend(files.map(|file| Unit { main: file.clone(), file, folder: None }));
    }

    for folder in inside(root.join("tests/modules")).chain(inside(root.join("examples"))) {
        let main = ["main.nz", "src/main.nz"].map(|main| folder.join(main)).into_iter().find(|main| main.exists());

        if let Some(main) = main {
            let files = files_in(&folder).into_iter().filter(is_nozomi);
            all.extend(files.map(|file| Unit { main: main.clone(), file, folder: Some(folder.clone()) }));
        }
    }

    all.retain(|u| u.file.to_string_lossy().contains(&only));
    all.sort_by(|a, b| a.file.cmp(&b.file));
    all
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    let is_own = |f: &PathBuf| !f.ends_with("target") && !f.ends_with(".nozomi");
    let all = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).filter(is_own);
    all.flat_map(|f| if f.is_dir() { files_in(&f) } else { vec![f] }).collect()
}

fn try_program(
    unit: &Unit,
    seed: u64,
    each: usize,
    work: PathBuf,
    counts: &Counts,
    finds: &Mutex<BTreeMap<String, Find>>,
) {
    let source = std::fs::read_to_string(&unit.file).unwrap();
    let args = std::fs::read_to_string(unit.main.with_extension("args")).unwrap_or_default();
    let mut texts = vec![source.clone()];
    std::fs::create_dir_all(&work).unwrap();
    let work = work.canonicalize().unwrap();
    let mut program = Program {
        shape: Shape::Alone,
        path: unit.main.to_string_lossy().into(),
        args: args.lines().map(String::from).collect(),
        work,
        runs: true,
        is_plain: true,
    };

    if let Some(folder) = &unit.folder {
        let copied = |file: &Path| program.work.join("all").join(file.strip_prefix(folder).unwrap());

        for file in files_in(folder) {
            let to = copied(&file);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::copy(&file, to).unwrap();
            texts.extend(std::fs::read_to_string(&file).ok());
        }

        let (main, file) = (copied(&unit.main), copied(&unit.file));
        program.path = main.to_string_lossy().into();
        program.shape = Shape::PartOf(file);
    }

    program.runs = !OUTSIDE.iter().any(|word| texts.iter().any(|t| t.contains(word))) && args.is_empty();
    let Checked::Accepted = program.check(&source) else { return };
    program.is_plain = program.compiled(&source).is_none();

    if let Some(fault) = program.tried(&source, None) {
        return eprintln!("{} is left out: {fault:?}", unit.file.display());
    }

    add(&counts.programs, 1);
    let mut rng = Rng::for_program(seed, &unit.file.file_name().unwrap().to_string_lossy(), 0);
    let search = Search { program: &program, counts, finds };
    let last = search.change(&source, &mut rng, each, 2).unwrap_or(source);

    if program.shape == Shape::Alone {
        let has_main = last.contains("let main") || last.contains("let async main");

        for shape in [Shape::InTwoFiles, Shape::AsATest, Shape::Async].into_iter().filter(|_| has_main) {
            if each == 0 || rng.chance(1, 3) {
                search.shaped(&last, shape);
            }
        }
    }

    let _ = std::fs::remove_dir_all(&program.work);
}

#[test]
fn changed_programs_build_and_do_the_same() {
    install_panic_hook();
    let number = |name, or: usize| setting(name).map_or(or, |n| n as usize);
    let seed = setting("NOZOMI_CHANGES_SEED").unwrap_or(1);
    let seconds = setting("NOZOMI_CHANGES_SECONDS");
    let most = if seconds.is_some() { usize::MAX } else { number("NOZOMI_CHANGES_PROGRAMS", 12) };
    let each = number("NOZOMI_CHANGES_EACH", 40);
    let work = for_test(&format!("test-changed-{seed}-{}", std::process::id()));
    let mut all = programs();
    let is_usual =
        !["SEED", "PROGRAMS", "SECONDS", "IN"].iter().any(|n| std::env::var(format!("NOZOMI_CHANGES_{n}")).is_ok());

    if is_usual {
        all.retain(|u| USUAL.iter().any(|name| u.file.ends_with(name)));
        assert_eq!(all.len(), USUAL.len(), "a program of `USUAL` has another name now");
    }

    let mut rng = Rng::from_seed(seed);
    (1..all.len()).rev().for_each(|i| all.swap(i, rng.below(i + 1)));

    let (next, counts, finds, started) = (AtomicUsize::new(0), Counts::default(), Mutex::default(), Instant::now());

    std::thread::scope(|s| {
        for _ in 0..number("NOZOMI_CHANGES_THREADS", 4) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let is_late = seconds.is_some_and(|n| started.elapsed().as_secs() >= n);

                if i >= most.min(all.len()) || is_late {
                    break;
                }

                try_program(&all[i], seed, each, work.join(i.to_string()), &counts, &finds);
            });
        }
    });

    let _ = std::fs::remove_dir_all(&work);
    let n = |count: &AtomicUsize| count.load(Ordering::Relaxed);
    eprintln!(
        "{} programs, {} changes checked, {} accepted, {} programs built, {} in pieces, {} in another shape, \
         {} compared, in {} s",
        n(&counts.programs),
        n(&counts.checked),
        n(&counts.accepted),
        n(&counts.built),
        n(&counts.in_pieces),
        n(&counts.shaped),
        n(&counts.compared),
        started.elapsed().as_secs(),
    );
    let finds = finds.into_inner().unwrap();

    for (i, find) in finds.values().enumerate() {
        eprintln!("{:4} times  {}  by {:?}", find.count, find.fault.name, find.changes);

        if let Ok(to) = std::env::var("NOZOMI_CHANGES_TO") {
            let detail: String = find.fault.detail.lines().map(|l| format!("// {l}\n")).collect();
            let text = format!("// {}\n{}\n{detail}", find.fault.name, find.source);
            std::fs::create_dir_all(&to).unwrap();
            std::fs::write(Path::new(&to).join(format!("{seed}-{i}.nz")), text).unwrap();
        }
    }

    assert!(finds.is_empty(), "{} kinds of faults", finds.len());
}

/// Not a test: a program of its own that interprets one, so that it can be stopped.
#[test]
#[ignore]
fn interprets_one() {
    let Ok(file) = std::env::var("NOZOMI_CHANGED") else { return };
    let (file, path) = (PathBuf::from(file), std::env::var("NOZOMI_CHANGED_PATH").unwrap());
    let args = std::env::var("NOZOMI_CHANGED_ARGS").unwrap();
    let source = std::fs::read_to_string(&file).unwrap();
    let said = file.with_extension("txt");
    install_panic_hook();
    let run = check_to_run(&path, &source, false).unwrap_or_else(|e| panic!("{}", format_build_error(e)));

    if run.uses_rust || run.changes_copy || must_build(&run.file) || uses_tasks(&run.file) {
        return std::fs::write(said, "").unwrap();
    }

    let args = args.lines().map(String::from).collect();
    // `nozomi run` has such a stack too.
    let result = run_catching_deep(1 << 30, "run".into(), LIMIT, move || {
        let (result, out) = run_checked(&run.file, args, Output::Capture(String::new()), run.facts);
        let Output::Capture(said) = out else { unreachable!() };
        (result.map_err(|e| e.msg), said)
    });
    let text = match result {
        Ok(Ok((Ok(_), out))) => format!("ok\0{out}"),
        Ok(Ok((Err(e), out))) => format!("error {e}\0{out}"),
        Ok(Err((at, message))) => format!("panic {at}: {message}\0"),
        Err(()) => return,
    };
    std::fs::write(said, text).unwrap();
}
