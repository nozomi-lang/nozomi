//! `nozomi bench --compile [lines…]`: how long `check`, `build` and `run` take for
//! programs of 1,000 lines up to a million, next to Cargo and Go, and which step of the
//! compiler takes the time.
//!
//! The programs are made of `benches/compile`: each has a file for every hundred lines,
//! which is `part` with other names in it, and all of them use `shared`. They are the same
//! program in each language, so they have to print the same.

use super::again::Reason;
use super::busy::Moment;
use super::measure::{megabytes, wait, Runs};
use super::{text, which};
use nozomi_compiler::steps::STEPS;
use nozomi_compiler::toolchain::Rust;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How many lines the programs have, if nobody says it.
pub const LINES: [usize; 4] = [1_000, 10_000, 100_000, 1_000_000];
/// A program of up to this size is measured three times, on new copies of its files.
const SMALL: usize = 1_000;
/// What is published: how many lines a program has, and how often each command is measured.
pub const PUBLISHED: [(usize, usize); 2] = [(1_000, 5), (10_000, 3)];
const LINES_OF_PART: usize = 100;
/// So many files are one package in Go.
const PARTS_OF_PACKAGE: usize = 10;

/// A command that takes longer, or more memory, is stopped.
const MOST_TIME: Duration = Duration::from_secs(300);
const MOST_MEMORY: u64 = 12_000_000_000;

/// The steps in the order in which the compiler does them. See `nozomi_compiler::steps`.
const STEP_NAMES: [&str; 9] = ["parse", "link", "check", "lower", "ownership", "ranges", "warnings", "print", "rustc"];

/// What a command does.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Job {
    Check,
    BuildDebug,
    Build,
    Run,
}

const JOBS: [Job; 4] = [Job::Check, Job::BuildDebug, Job::Build, Job::Run];

impl Job {
    fn title(self) -> &'static str {
        match self {
            Job::Check => "look for errors",
            Job::BuildDebug => "build",
            Job::Build => "build, optimized",
            Job::Run => "run until the first line",
        }
    }
}

/// One command of one compiler.
struct Tool {
    job: Job,
    name: String,
    /// What the second time can use of the first.
    cache: &'static str,
    language: Language,
    compiler: PathBuf,
    args: &'static [&'static str],
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Language {
    Nozomi,
    Rust,
    Go,
}

const LANGUAGES: [Language; 3] = [Language::Nozomi, Language::Rust, Language::Go];

#[derive(Clone)]
enum Outcome {
    Done(Used),
    /// It took more than this.
    Stopped(String),
    Failed(String),
}

#[derive(Clone, Copy, Default)]
struct Used {
    seconds: f64,
    memory: u64,
}

/// What a tool did with a program: from nothing, and after one body has changed.
#[derive(Default)]
struct Measured {
    first: Vec<Outcome>,
    again: Vec<Outcome>,
    /// The seconds of each step, the first time.
    steps: HashMap<String, f64>,
}

/// How long the commands took with one program.
pub struct Builds {
    pub lines: usize,
    /// How much of the processors other programs used meanwhile.
    pub busy: Option<f64>,
    pub measured_again: Vec<Reason>,
    pub commands: Vec<Built>,
}

pub struct Built {
    /// Such as `nozomi build`.
    pub command: String,
    pub language: String,
    /// From nothing, and after one number in one function has changed.
    pub first: Runs,
    pub again: Runs,
}

impl Builds {
    pub fn print(&self) {
        println!("{} lines, from nothing and after a change", thousands(self.lines));

        for b in &self.commands {
            println!("  {:<22} {:>9} {:>9}", b.command, seconds(b.first.median()), seconds(b.again.median()));
        }
    }
}

/// What the page says about building. `nozomi check` isn't there, since it builds nothing.
pub fn builds(lines: usize, rounds: usize, rust: &Rust, work: &Path) -> Result<Builds, String> {
    let this = std::env::current_exe().map_err(text)?;
    let tools = tools(&this, None, rust);
    let of = |job| tools.iter().filter(move |t| t.job == job);
    let tools: Vec<&Tool> = [Job::Build, Job::BuildDebug, Job::Run].into_iter().flat_map(of).collect();
    let work = work.join("compile");
    let start = Moment::now();
    let result = measure(lines, rounds, &tools, &Templates::read()?, &work);
    let busy = start.and_then(|start| start.used_by_others());

    if work.exists() {
        std::fs::remove_dir_all(&work).map_err(text)?;
    }

    let (measured, _) = result?;
    let commands = tools.iter().zip(measured).map(|(tool, m)| {
        let runs = |all: &[Outcome]| {
            let seconds = all.iter().map(|outcome| match outcome {
                Outcome::Done(used) => Ok(used.seconds),
                Outcome::Stopped(why) | Outcome::Failed(why) => Err(format!("`{}`: {why}", tool.name)),
            });
            Ok::<_, String>(Runs { seconds: seconds.collect::<Result<_, _>>()?, ..Runs::default() })
        };
        let language = format!("{:?}", tool.language);
        Ok(Built { command: tool.name.clone(), language, first: runs(&m.first)?, again: runs(&m.again)? })
    });
    let commands = commands.collect::<Result<_, String>>()?;
    Ok(Builds { lines, busy, measured_again: Vec::new(), commands })
}

/// `before` is the compiler of an older revision, and what that is called.
pub fn command(lines: &[usize], before: Option<(&str, &Path)>, rust: &Rust, work: &Path) -> Result<bool, String> {
    let this = std::env::current_exe().map_err(text)?;
    let templates = Templates::read()?;
    let tools = tools(&this, before, rust);
    let work = work.join("compile");
    let mut too_big: Vec<&str> = Vec::new();
    let mut all_ok = true;

    for language in [Language::Rust, Language::Go] {
        if !tools.iter().any(|t| t.language == language) {
            println!("{language:?} isn't installed, so there is nothing of it here.");
        }
    }

    for &lines in lines {
        let left: Vec<&Tool> = tools.iter().filter(|t| !too_big.contains(&t.name.as_str())).collect();
        eprintln!("measuring {} lines…", thousands(lines));
        let rounds = if lines <= SMALL { 3 } else { 1 };
        let result = measure(lines, rounds, &left, &templates, &work);
        // A program of a million lines isn't left behind, also when something failed.
        let removed = if work.exists() { std::fs::remove_dir_all(&work).map_err(text) } else { Ok(()) };
        let (measured, written) = result?;
        removed?;
        print(lines, &written, &left, &measured);

        for (tool, m) in left.iter().zip(&measured) {
            all_ok &= !m.first.iter().chain(&m.again).any(|o| matches!(o, Outcome::Failed(_)));

            if m.first.iter().any(|o| !matches!(o, Outcome::Done(_))) {
                too_big.push(&tool.name);
            }
        }
    }

    Ok(all_ok)
}

fn tools(this: &Path, before: Option<(&str, &Path)>, rust: &Rust) -> Vec<Tool> {
    let cargo = PathBuf::from(rust.cargo().get_program());
    let mut tools = Vec::new();

    for job in JOBS {
        let mut add = |name: &str, language, compiler: &Path, cache, args| {
            tools.push(Tool { job, name: name.into(), cache, language, compiler: compiler.into(), args });
        };
        let nozomi: &[&str] = match job {
            Job::Check => &["check"],
            Job::BuildDebug => &["build", "--debug"],
            Job::Build => &["build"],
            Job::Run => &["run"],
        };
        let written = format!("nozomi {}", nozomi.join(" "));
        // Both builds find the compiled part of the runtime again, and a debug build also its pieces.
        let builds = matches!(job, Job::BuildDebug | Job::Build);
        add(&written, Language::Nozomi, this, if builds { "yes" } else { "no" }, nozomi);

        if let Some((revision, compiler)) = before {
            add(
                &format!("{written} ({revision})"),
                Language::Nozomi,
                compiler,
                if builds { "?" } else { "no" },
                nozomi,
            );
        }

        match job {
            Job::Check => add("cargo check", Language::Rust, &cargo, "yes", &["check"]),
            Job::BuildDebug => add("cargo build", Language::Rust, &cargo, "yes", &["build"]),
            Job::Build => add("cargo build --release", Language::Rust, &cargo, "yes", &["build", "--release"]),
            Job::Run => add("cargo run", Language::Rust, &cargo, "yes", &["run"]),
        }

        let Some(go) = which("go") else { continue };

        match job {
            Job::Check => add("go vet", Language::Go, &go, "yes", &["vet", "./..."]),
            // Go always optimizes.
            Job::BuildDebug => {}
            Job::Build => add("go build", Language::Go, &go, "yes", &["build", "-o", "big", "."]),
            Job::Run => add("go run", Language::Go, &go, "yes", &["run", "."]),
        }
    }

    tools
}

/// The files of `benches/compile`.
struct Templates {
    part: HashMap<Language, String>,
    shared: HashMap<Language, String>,
}

impl Templates {
    fn read() -> Result<Templates, String> {
        let read = |name: &str| {
            let all = LANGUAGES.map(|language| {
                let path = format!("benches/compile/{name}.{}", language.extension());
                let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read `{path}`: {e}"))?;
                Ok((language, text))
            });
            all.into_iter().collect::<Result<HashMap<_, _>, String>>()
        };
        Ok(Templates { part: read("part")?, shared: read("shared")? })
    }

    /// The text of part `n`. `edit` is a number in one of its functions.
    fn part(&self, language: Language, n: usize, edit: usize) -> String {
        let text = self.part[&language].replace("NNNN", &number(n)).replace("EDIT", &edit.to_string());
        text.replace("PACKAGE", &package(n))
    }
}

impl Language {
    fn extension(self) -> &'static str {
        match self {
            Language::Nozomi => "nz",
            Language::Rust => "rs",
            Language::Go => "go",
        }
    }
}

fn number(part: usize) -> String {
    format!("{part:04}")
}

fn package(part: usize) -> String {
    format!("group{:04}", part / PARTS_OF_PACKAGE)
}

/// A program on the disk.
struct Source {
    language: Language,
    folder: PathBuf,
    parts: usize,
    lines: usize,
}

impl Source {
    fn write(language: Language, parts: usize, templates: &Templates, folder: &Path) -> Result<Source, String> {
        let mut source = Source { language, folder: folder.to_path_buf(), parts, lines: 0 };
        let shared = templates.shared[&language].clone();

        match language {
            Language::Nozomi => {
                source.put("shared.nz", shared)?;
                // With this, what a build keeps is in `target` here.
                std::fs::write(folder.join("package.toml"), "[package]\nname = \"big\"\n").map_err(text)?;
            }
            Language::Rust => {
                source.put("src/shared.rs", shared)?;
                let package = "[package]\nname = \"big\"\nedition = \"2021\"\n\n[workspace]\n";
                std::fs::write(folder.join("Cargo.toml"), package).map_err(text)?;
            }
            Language::Go => {
                source.put("shared/shared.go", shared)?;
                std::fs::write(folder.join("go.mod"), "module big\n\ngo 1.21\n").map_err(text)?;
            }
        }

        for n in 0..parts {
            source.put(&source.path(n), templates.part(language, n, 3))?;
        }

        source.put(source.main_file(), main_text(language, parts))?;
        Ok(source)
    }

    fn put(&mut self, name: &str, text: String) -> Result<(), String> {
        let path = self.folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap_or(&self.folder)).map_err(|e| e.to_string())?;
        self.lines += text.lines().count();
        std::fs::write(&path, text).map_err(|e| format!("cannot write `{}`: {e}", path.display()))
    }

    fn main_file(&self) -> &'static str {
        match self.language {
            Language::Nozomi => "main.nz",
            Language::Rust => "src/main.rs",
            Language::Go => "main.go",
        }
    }

    fn path(&self, part: usize) -> String {
        match self.language {
            Language::Nozomi => format!("part{}.nz", number(part)),
            Language::Rust => format!("src/part{}.rs", number(part)),
            Language::Go => format!("{}/part{}.go", package(part), number(part)),
        }
    }

    /// Puts a number in the body of one function in the middle of the program.
    fn set(&self, templates: &Templates, edit: usize) -> Result<(), String> {
        let part = self.parts / 2;
        std::fs::write(self.folder.join(self.path(part)), templates.part(self.language, part, edit)).map_err(text)
    }
}

/// `main` says that it has started, and then uses all the parts.
fn main_text(language: Language, parts: usize) -> String {
    let all = || (0..parts).map(number);

    match language {
        Language::Nozomi => {
            let mods: String = all().map(|n| format!("mod Part{n}\n")).collect();
            let calls: String = all().map(|n| format!("  sum = Part{n}.run{n} sum\n")).collect();
            format!(
                "mod Shared\n{mods}\nlet main () =\n  print \"start\"\n  let mut sum: u64 = 1\n{calls}  print sum\n"
            )
        }
        Language::Rust => {
            let mods: String = all().map(|n| format!("mod part{n};\n")).collect();
            let calls: String = all().map(|n| format!("    sum = part{n}::run{n}(sum);\n")).collect();
            let start = "    println!(\"start\");\n    let mut sum = 1;\n";
            format!("mod shared;\n{mods}\nfn main() {{\n{start}{calls}    println!(\"{{sum}}\");\n}}\n")
        }
        Language::Go => {
            let uses = (0..parts).step_by(PARTS_OF_PACKAGE).map(|n| format!("\t\"big/{}\"\n", package(n)));
            let calls: String = (0..parts).map(|n| format!("\tsum = {}.Run{}(sum)\n", package(n), number(n))).collect();
            let start = "\tfmt.Println(\"start\")\n\tsum := uint64(1)\n";
            let uses: String = uses.collect();
            format!("package main\n\nimport (\n\t\"fmt\"\n\n{uses})\n\nfunc main() {{\n{start}{calls}\tfmt.Println(sum)\n}}\n")
        }
    }
}

type Written = Vec<(Language, usize)>;

/// What each tool did, and how many lines the program has in each language.
fn measure(
    lines: usize,
    rounds: usize,
    tools: &[&Tool],
    templates: &Templates,
    work: &Path,
) -> Result<(Vec<Measured>, Written), String> {
    let parts = (lines / LINES_OF_PART).max(1);
    let mut all: Vec<Measured> = tools.iter().map(|_| Measured::default()).collect();
    let mut written = Vec::new();
    let mut printed: Option<(&str, String)> = None;

    for round in 0..rounds {
        for language in LANGUAGES {
            let own = || tools.iter().enumerate().filter(move |(_, t)| t.language == language);

            if own().next().is_none() {
                continue;
            }

            let folder = work.join(format!("{language:?}"));
            let source = Source::write(language, parts, templates, &folder)?;

            if round == 0 {
                written.push((language, source.lines));
            }

            for (i, tool) in own() {
                source.set(templates, 3)?;
                let cache = work.join("cache");
                std::fs::create_dir_all(&cache).map_err(text)?;
                let steps = cache.join("steps");
                prepare(tool, &cache)?;
                let (first, _) = tool.run(&folder, &cache, &steps)?;
                let is_done = matches!(first, Outcome::Done(_));
                all[i].first.push(first);

                if round == 0 {
                    all[i].steps = read_steps(&steps);
                }

                if is_done {
                    source.set(templates, 4)?;
                    let (again, output) = tool.run(&folder, &cache, &steps)?;

                    match &printed {
                        _ if tool.job != Job::Run || !matches!(again, Outcome::Done(_)) => {}
                        Some((other, before)) if *before != output => {
                            return Err(format!("`{}` prints something else than `{other}`", tool.name));
                        }
                        Some(_) => {}
                        None => printed = Some((&tool.name, output)),
                    }

                    all[i].again.push(again);
                }

                std::fs::remove_dir_all(&cache).map_err(text)?;
                let target = folder.join("target");

                if target.exists() {
                    std::fs::remove_dir_all(&target).map_err(text)?;
                }
            }

            std::fs::remove_dir_all(&folder).map_err(text)?;
        }
    }

    Ok((all, written))
}

/// Go compiles its library the first time that a program uses it. Rust's is compiled, so
/// that doesn't count.
fn prepare(tool: &Tool, cache: &Path) -> Result<(), String> {
    if tool.language != Language::Go {
        return Ok(());
    }

    let what = if tool.job == Job::Check { "vet" } else { "build" };
    super::run(tool.command(cache).args([what, "fmt", "strings"]))
}

impl Tool {
    fn command(&self, cache: &Path) -> Command {
        let mut command = Command::new(&self.compiler);

        match self.language {
            Language::Go => drop(command.env("GOCACHE", cache).env("GOFLAGS", "")),
            Language::Rust => {
                command.env("CARGO_TARGET_DIR", cache).env_remove("RUSTFLAGS").env_remove("CARGO_ENCODED_RUSTFLAGS");
            }
            // It keeps the programs that it built, also those of an older run.
            Language::Nozomi => drop(command.env("NOZOMI_CACHE", cache.join("nozomi"))),
        }

        command
    }

    /// Runs it in the folder of a program. Also gives what it printed.
    fn run(&self, folder: &Path, cache: &Path, steps: &Path) -> Result<(Outcome, String), String> {
        let mut command = self.command(cache);
        command.args(self.args).current_dir(folder);

        if self.language == Language::Nozomi {
            command.arg("main.nz").env(STEPS, steps);
        }

        if matches!((self.language, self.job), (Language::Nozomi, Job::BuildDebug | Job::Build)) {
            command.arg("-o").arg(cache.join("big"));
        }

        let messages = cache.join("messages");
        let errors = std::fs::File::create(&messages).map_err(text)?;
        let start = Instant::now();
        let started = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(errors).spawn();
        let mut child = started.map_err(|e| format!("cannot run {:?}: {e}", self.compiler))?;
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let id = child.id();
        let (done, is_done) = mpsc::channel::<()>();

        std::thread::scope(|s| {
            let guard = s.spawn(move || guard(id, start, &is_done));
            let mut output = String::new();
            out.read_line(&mut output).map_err(text)?;
            let first_line = start.elapsed();
            out.read_to_string(&mut output).map_err(text)?;
            let (ok, memory) = wait(child)?;
            let all = start.elapsed();
            drop(done);

            let outcome = match guard.join().unwrap() {
                Some(why) => Outcome::Stopped(why),
                None if !ok => {
                    let messages = std::fs::read(&messages).map_err(text)?;
                    let messages = String::from_utf8_lossy(&messages);
                    Outcome::Failed(messages.lines().find(|l| l.starts_with("error")).unwrap_or("it failed").into())
                }
                None => {
                    let time = if self.job == Job::Run { first_line } else { all };
                    // `cargo run` becomes the program that it built.
                    let is_program = self.job == Job::Run && self.language == Language::Rust;
                    let memory = if is_program { 0 } else { memory };
                    Outcome::Done(Used { seconds: time.as_secs_f64(), memory })
                }
            };
            Ok((outcome, output))
        })
    }
}

/// Stops a command that takes too much, with everything that it started, and says why.
fn guard(id: u32, start: Instant, is_done: &mpsc::Receiver<()>) -> Option<String> {
    while is_done.recv_timeout(Duration::from_millis(500)) == Err(mpsc::RecvTimeoutError::Timeout) {
        let list = Command::new("ps").args(["-Ao", "pid=,ppid=,rss="]).output().ok()?;
        let (all, memory) = family(id, &String::from_utf8_lossy(&list.stdout));

        let why = if start.elapsed() > MOST_TIME {
            format!("over {} min", MOST_TIME.as_secs() / 60)
        } else if memory > MOST_MEMORY {
            format!("over {} GB", MOST_MEMORY / 1_000_000_000)
        } else {
            continue;
        };

        let ids = all.iter().map(|id| id.to_string());
        _ = Command::new("kill").arg("-9").args(ids).stderr(Stdio::null()).status();
        return Some(why);
    }

    None
}

/// A process and all that it started, and the bytes they have together. `list` has a line
/// for each process: its number, the one that started it, and kilobytes.
fn family(id: u32, list: &str) -> (Vec<u32>, u64) {
    let processes = list.lines().filter_map(|line| {
        let mut parts = line.split_whitespace().map(str::parse::<u64>);
        Some((parts.next()?.ok()? as u32, parts.next()?.ok()? as u32, parts.next()?.ok()?))
    });
    let processes: Vec<(u32, u32, u64)> = processes.collect();
    let mut all = vec![id];
    let mut i = 0;

    while let Some(&parent) = all.get(i) {
        all.extend(processes.iter().filter(|p| p.1 == parent).map(|p| p.0));
        i += 1;
    }

    let memory = processes.iter().filter(|p| all.contains(&p.0)).map(|p| p.2 * 1024).sum();
    (all, memory)
}

fn read_steps(file: &Path) -> HashMap<String, f64> {
    let mut all = HashMap::new();

    for line in std::fs::read_to_string(file).unwrap_or_default().lines() {
        if let Some((name, seconds)) = line.split_once(' ').and_then(|(name, s)| Some((name, s.parse::<f64>().ok()?))) {
            *all.entry(name.to_string()).or_insert(0.0) += seconds;
        }
    }

    all
}

/// The middle one, or the first that didn't end well.
fn middle(all: &[Outcome]) -> Option<Outcome> {
    let mut used = Vec::new();

    for outcome in all {
        match outcome {
            Outcome::Done(u) => used.push(*u),
            other => return Some(other.clone()),
        }
    }

    used.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
    used.get(used.len() / 2).copied().map(Outcome::Done)
}

fn print(lines: usize, written: &Written, tools: &[&Tool], measured: &[Measured]) {
    let size = |language| written.iter().find(|w| w.0 == language).map(|w| thousands(w.1));
    let others = [Language::Rust, Language::Go].into_iter();
    let others: Vec<String> = others.filter_map(|l| Some(format!("{} of {l:?}", size(l)?))).collect();
    let others = if others.is_empty() { String::new() } else { format!(" ({})", others.join(", ")) };
    println!("\n{} lines of Nozomi{others}", size(Language::Nozomi).unwrap_or_default());
    let width = tools.iter().map(|t| t.name.len()).max().unwrap_or(0) + 4;
    println!(
        "\n{:<width$}{:>9} {:>10} {:>11}   {:>9} {:>10}   cache",
        "", "first", "memory", "a line", "change", "memory"
    );

    for job in JOBS {
        let rows: Vec<_> = tools.iter().zip(measured).filter(|(t, _)| t.job == job).collect();

        if !rows.is_empty() {
            println!("{}", job.title());
        }

        for (tool, m) in rows {
            let a_line = match middle(&m.first) {
                Some(Outcome::Done(used)) => format!("{:.1} µs", used.seconds * 1e6 / lines as f64),
                _ => "-".into(),
            };
            let name = format!("  {}", tool.name);
            println!("{name:<width$}{} {a_line:>11}   {}   {}", cells(&m.first), cells(&m.again), tool.cache);
        }
    }

    print_steps(width, tools, measured);
}

fn cells(all: &[Outcome]) -> String {
    match middle(all) {
        Some(Outcome::Done(used)) => {
            let memory = if used.memory > 0 { megabytes(used.memory) } else { "-".into() };
            format!("{:>9} {memory:>10}", seconds(used.seconds))
        }
        Some(Outcome::Stopped(why)) => format!("{why:>20}"),
        Some(Outcome::Failed(why)) => format!("failed: {why}"),
        None => format!("{:>9} {:>10}", "-", "-"),
    }
}

/// How many seconds each step took the first time. The rest is what no step has: reading
/// what was asked, showing warnings, and giving the memory back.
fn print_steps(width: usize, tools: &[&Tool], measured: &[Measured]) {
    let rows: Vec<_> = tools.iter().zip(measured).filter(|(_, m)| !m.steps.is_empty()).collect();

    if rows.is_empty() {
        return;
    }

    let head: String = STEP_NAMES.iter().chain(&["rest"]).map(|name| format!("{name:>10}")).collect();
    println!("\n{:<width$}{head}", "seconds in each step");

    for (tool, m) in rows {
        let steps = STEP_NAMES.map(|name| m.steps.get(name).copied());
        let known: f64 = m.steps.values().sum();
        let rest = match m.first.first() {
            Some(Outcome::Done(used)) => Some((used.seconds - known).max(0.0)),
            _ => None,
        };
        let cells = steps.into_iter().chain([rest]);
        let cells: String = cells.map(|s| s.map_or(format!("{:>10}", "-"), |s| format!("{s:>10.3}"))).collect();
        println!("  {:<1$}{cells}", tool.name, width - 2);
    }
}

pub fn seconds(s: f64) -> String {
    if s < 1.0 {
        format!("{:.0} ms", s * 1e3)
    } else {
        format!("{s:.2} s")
    }
}

/// `1,000,000`
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let groups: Vec<&str> =
        digits.as_bytes().rchunks(3).rev().map(|g| std::str::from_utf8(g).unwrap_or_default()).collect();
    groups.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_family_has_all_that_a_process_started() {
        let list = "  1 0 900\n 10 1 5\n 11 10 6\n 12 11 7\n 13 1 800\n";
        assert_eq!(family(10, list), (vec![10, 11, 12], 18 * 1024));
        assert_eq!(family(99, list), (vec![99], 0));
    }

    #[test]
    fn a_stopped_run_counts_more_than_the_others() {
        let done = |seconds| Outcome::Done(Used { seconds, memory: 1 });
        assert!(matches!(middle(&[done(3.0), done(1.0), done(2.0)]), Some(Outcome::Done(u)) if u.seconds == 2.0));
        assert!(matches!(middle(&[done(3.0), Outcome::Stopped("over 5 min".into())]), Some(Outcome::Stopped(_))));
        assert!(middle(&[]).is_none());
    }

    #[test]
    fn numbers_are_easy_to_read() {
        assert_eq!([thousands(7), thousands(1_000), thousands(1_020_304)], ["7", "1,000", "1,020,304"]);
    }
}
