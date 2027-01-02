//! `nozomi bench [name…] [--against <git revision>] [--places] [--flagship] [--report[=<dir>]]`:
//! how fast the programs in `benches/` are. `--publish` times all of them, and
//! keeps a good run in `benches/results`. `--page` writes `benches/RESULTS.md`
//! from the newest of those files.
//!
//! Each `benches/x.nz` is an ordinary program that prints something. It is
//! compared with the program the previous run built, or with the one from
//! another git revision, and with its rivals: the same job in plain languages,
//! `benches/x.rs`, `x.cpp`, `x.go` and `x.py`, and the tuned Rust and the C++ libraries of
//! the Cargo package `benches/rivals`. For our own work, there are also whole tools (`rg`,
//! `jq`), which aren't published there. Every rival must produce the exact same output,
//! verified by SHA-256 before timing.
//!
//! The tools in `comparisons` race against the real ones, such as `sort`. They are a
//! group of their own, and `real_tools` has them.
//!
//! The programs of the package `benches/crates` use Rust crates. They race against Rust with
//! the same crates, and are never published.
//!
//! If `benches/x.wrapping.nz` exists next to `benches/x.nz`, it is timed in the
//! same ABBA rounds to measure the always-on overflow check tax against
//! hand-tuned wrapping (`+%`).

mod again;
mod busy;
mod chart;
mod compile;
mod groups;
mod inputs;
mod languages;
mod measure;
mod page;
mod places;
mod publish;
mod real_tools;
mod report;
mod sha256;
mod sizes;
mod tuned;

use groups::Kind;
use inputs::Input;
use languages::Target;
use measure::{measure, Program, Programs, Rival, Times, GOAL};
use nozomi_compiler::git::git;
use nozomi_compiler::release::PLACE;
use nozomi_compiler::toolchain::{self, Needs, Rust};
use places::{may_be_luck, was_luck, Places, PLACES};
use report::{Entry, Hardware, Report};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const USAGE: &str = "usage: nozomi bench [name…] [--against <git revision>] [--places] [--flagship] [--report[=<dir>]]
       nozomi bench --compile [lines…] [--against <git revision>]
       nozomi bench --publish
       nozomi bench --page";

/// The flags of the tuned programs in a report. An older compiler may not know
/// them.
const TUNED_FLAGS: &[&str] = &["--target-cpu=native", "--lto=fat"];

/// The package of `benches` whose programs use Rust crates.
const WITH_CRATES: &str = "crates";

pub fn command(args: &[String]) -> ExitCode {
    match bench(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn bench(args: &[String]) -> Result<bool, String> {
    let mut wanted = Vec::new();
    let mut against = None;
    let mut flagship_only = false;
    let mut at_places = false;
    let mut report_dir: Option<Option<PathBuf>> = None;
    let publish = args.iter().any(|a| a == "--publish");
    let mut it = args.iter();

    if args.iter().any(|a| a == "--page") {
        if args.len() > 1 {
            return Err("`--page` only writes the page again, so it goes alone".into());
        }

        println!("wrote {}", publish::write_page()?.display());
        return Ok(true);
    }

    if args.iter().any(|a| a == "--compile") {
        return compile_times(args);
    }

    if publish && args.len() > 1 {
        return Err("`--publish` times all the programs, so it goes alone".into());
    }

    while let Some(a) = it.next() {
        match a.as_str() {
            "--against" => against = Some(it.next().ok_or(USAGE)?),
            "--flagship" => flagship_only = true,
            "--places" if cfg!(target_os = "macos") => at_places = true,
            "--places" => return Err("only on a Mac can `--places` move a program so far".into()),
            "--report" | "--publish" => report_dir = Some(None),
            a if a.starts_with("--report=") => {
                let dir = &a["--report=".len()..];
                if dir.is_empty() {
                    return Err(USAGE.into());
                }
                report_dir = Some(Some(PathBuf::from(dir)));
            }
            a if a.starts_with('-') => return Err(USAGE.into()),
            a => wanted.push(a.to_string()),
        }
    }

    let is_all = wanted.is_empty();
    let known = if flagship_only { Vec::new() } else { real_tools::names() };
    let (races, wanted) =
        if is_all { (known, wanted) } else { wanted.into_iter().partition(|name| known.contains(name)) };
    let mut names = if is_all || !wanted.is_empty() { names(&wanted, flagship_only)? } else { Vec::new() };

    if publish {
        publish::check_first()?;
        names.retain(|name| languages::has_rival(name) || tuned::has_tuned(name));

        if names.is_empty() {
            return Err(
                "there is nothing to publish: no program in `benches` has a rival in Rust, C++, Go or Python".into()
            );
        }
    }

    // Before the first run writes anything.
    let (commit, uncommitted_changes) = publish::commit();
    let rust = toolchain::find(Needs::Crates)?;
    let target = Target::for_arch(&nozomi_compiler::release::arch(&rust)?)?;
    let work = std::env::current_dir().map_err(text)?.join("target/bench");
    let (new, last, tuned_dir, wrap_dir, inputs_dir) =
        (work.join("new"), work.join("last"), work.join("tuned"), work.join("wrapping"), work.join("inputs"));

    for folder in [&new, &last, &tuned_dir, &wrap_dir, &inputs_dir] {
        std::fs::create_dir_all(folder).map_err(text)?;
    }

    let this = std::env::current_exe().map_err(text)?;
    let old = against.map(|revision| Old::at(revision, &work, &this, &rust)).transpose()?;

    // The first, so that what is wrong with it shows before the long wait.
    let mut builds = Vec::new();

    for (lines, rounds) in compile::PUBLISHED.into_iter().filter(|_| publish) {
        let name = format!("--compile {lines}");
        eprintln!("building {} lines…", compile::thousands(lines));
        let measure = || compile::builds(lines, rounds, &rust, &work);
        let (built, measured_again) =
            again::until_good(&name, again::wait_until_quiet, measure, publish::spoiled_builds)?;
        let built = compile::Builds { measured_again, ..built? };
        built.print();
        builds.push(built);
    }

    // Measure tuned flags for `--flagship` and `--report` (not ordinary `nozomi bench`,
    // which stays fast for inner-loop compiler work).
    let want_tuned = flagship_only || report_dir.is_some();
    let tuned_available = want_tuned && probe_tuned(&this, &work);

    if want_tuned && !tuned_available {
        eprintln!("note: tuned flags ({}) are not available in this compiler", TUNED_FLAGS.join(" "));
    }

    // Once, before building and measuring.
    let inputs: Vec<Result<Input, String>> = names.iter().map(|name| Input::of(name, &inputs_dir)).collect();

    eprintln!("building {} programs…", names.len() + races.len());
    let libraries = if names.is_empty() {
        Ok(Libraries::default())
    } else {
        Libraries::build(&work.join("rivals"), &rust, &target)
    };
    let libraries = match libraries {
        Ok(libraries) => libraries,
        Err(e) if publish => return Err(format!("there is no tuned Rust without `benches/rivals`:\n{e}")),
        Err(e) => {
            eprintln!("cannot compare with the libraries in `benches/rivals`:\n{e}");
            Libraries::default()
        }
    };

    if publish {
        libraries.check(&names)?;
    }

    let pairs: Vec<(&String, &Result<Input, String>)> = names.iter().zip(&inputs).collect();
    let built = in_parallel(&pairs, |(name, input)| -> Result<Programs, String> {
        let input = input.as_ref()?;
        let extra_args = input.args.clone();
        let file = inputs::program(name);
        let source = source_of(Path::new("benches"), file);
        let program_path = build(&this, &source, &new.join(name), target.nozomi)?;

        let tuned = if tuned_available {
            Some(Program::built(build(&this, &source, &tuned_dir.join(name), TUNED_FLAGS)?, extra_args.clone()))
        } else {
            None
        };

        let wrapping_source = PathBuf::from(format!("benches/{file}.wrapping.nz"));
        let wrapping = if wrapping_source.exists() {
            Some(Program::built(
                build(&this, &wrapping_source, &wrap_dir.join(name), target.nozomi)?,
                extra_args.clone(),
            ))
        } else {
            None
        };

        let before = match &old {
            // An older compiler may not know what the program uses.
            Some(old) => build(&old.compiler, &source_of(&old.benches, file), &old.programs.join(name), &[])
                .ok()
                .map(|path| Program::built(path, extra_args.clone())),
            None if publish => None,
            None => Some(last.join(name)).filter(|p| p.exists()).map(|path| Program::built(path, extra_args.clone())),
        };

        let (mut rivals, mut missing_rivals) = languages::rivals(&target, name, &extra_args, &work)?;

        rivals.extend(libraries.rivals(name, &extra_args));

        if !publish {
            let (tools, missing) = tools(name, input.path.as_deref());
            rivals.extend(tools);
            missing_rivals.extend(missing);
        }

        let new = Program::built(program_path, extra_args);
        Ok(Programs { new, tuned, wrapping, before, rivals, missing_rivals, bytes: input.bytes })
    });
    let races = real_tools::ready(&races, &work, |source, out| build(&this, source, out, &[]));

    let before_label = against.map_or("last run".to_string(), |r| r.to_string());
    println!(
        "{:<16} {:>9}  {:>9}  {:>6}  {:<18} {:<24} {:>9}  {:>8}  {}",
        "", "median", "p95", "noise", before_label, "the best rival", "check tax", "memory", "the rival's"
    );
    let (mut fine, mut compared, mut reached) = (true, 0, 0);
    let mut entries = Vec::new();
    let mut sizes = Vec::new();
    let careful = report_dir.is_some();
    let verbose = !is_all || flagship_only || report_dir.is_some();

    let benchmarks = names.iter().zip(&built).map(|(name, programs)| (name, programs, None));
    let races = races.iter().map(|tool| (&tool.name, &tool.programs, Some(tool)));

    for (name, programs, tool) in benchmarks.chain(races) {
        let (row, measured_again) = match programs {
            Ok(p) if publish => {
                let spoiled = |times: &Times| publish::spoiled(name, times);
                again::until_good(name, again::wait_until_quiet, || measure(p, careful), spoiled)?
            }
            Ok(p) => (measure(p, careful), Vec::new()),
            Err(message) => (Err(message.clone()), Vec::new()),
        };

        // What is published is the program as it is built.
        let may_move = cfg!(target_os = "macos") && !publish && tool.is_none();
        let raced = match (programs, &row) {
            (Ok(programs), Ok(times)) if may_move && (at_places || times.change().is_some_and(|c| may_be_luck(&c))) => {
                Some(race_at_places(name, programs, &this, old.as_ref(), target.nozomi, &work)?)
            }
            _ => None,
        };

        match &row {
            Ok(times) => {
                let luck =
                    raced.as_ref().is_some_and(|(new, before)| before.as_ref().is_some_and(|b| was_luck(new, b)));
                println!("{name:<16} {}", times.row(luck));

                if let Some((new, before)) = &raced {
                    println!("  {:<14} {}", "places", new.text());

                    if let Some(before) = before {
                        println!("  {:<14} {}", "places before", before.text());
                    }
                }

                if verbose {
                    print_details(times, want_tuned && tool.is_none());
                }

                if let Some((_, best)) = times.best_rival() {
                    compared += 1;
                    reached += (times.new.median() / best.median() <= GOAL) as usize;
                }

                if tool.is_none() && (old.is_none() || !last.join(name).exists()) {
                    keep(&new, &last, name)?;
                }
            }
            Err(message) => {
                println!("{name:<16} {message}");
                fine = false;
            }
        }

        if want_tuned && sizes::has_size(name) {
            if let (Ok(programs), Ok(times)) = (programs, &row) {
                sizes.push(sizes::of(name, programs, times, &work));
            }
        }

        let entry = match tool {
            Some(tool) => tool.entry(row),
            None => Entry::timed(name, row),
        };
        entries.push(Entry { measured_again, ..entry });
        let _ = std::io::stdout().flush();
    }

    if compared > 1 {
        println!("\n{reached} of {compared} are at most {:.0}% slower than the best", (GOAL - 1.0) * 100.0);
    }

    if want_tuned && is_all {
        sizes.extend(sizes::hello(&target, &work, |source, out| build(&this, source, out, target.nozomi).map(drop)));
    }

    fine &= sizes.iter().all(|entry| entry.times.is_ok());
    sizes::print(&sizes);
    entries.extend(sizes);

    if let Some(custom_dir) = report_dir {
        let out_dir = custom_dir.unwrap_or_else(|| work.join("report"));
        let version = env!("CARGO_PKG_VERSION");
        let report = Report {
            nozomi_version: version.into(),
            measured: publish::now(),
            commit,
            uncommitted_changes,
            built_with: built_with(&target),
            tuned_flags: TUNED_FLAGS.iter().map(|f| f.to_string()).collect(),
            tuned_available,
            hardware: Hardware::collect(&format!("nozomi {version}"), &rust.version, libraries.versions(!publish)),
            entries,
            builds,
        };
        let (json_path, md_path) = report::write_reports(&out_dir, &report)?;
        println!("\nwrote report:\n  {}\n  {}", json_path.display(), md_path.display());
        let problems = publish::problems(&report);

        if publish && problems.is_empty() {
            println!("  {}\n  {}", publish::keep(&report)?.display(), publish::write_page()?.display());
        } else if publish {
            return Err(format!(
                "this run isn't good enough to publish, so nothing in `benches` was changed:\n{}",
                publish::list(&problems)
            ));
        } else if !problems.is_empty() {
            println!("\nthis run isn't good enough to publish:\n{}", publish::list(&problems));
        }
    }

    Ok(fine)
}

/// The new program at several places, and the one before if there is one.
fn race_at_places(
    name: &str,
    programs: &Programs,
    this: &Path,
    old: Option<&Old>,
    flags: &[&str],
    work: &Path,
) -> Result<(Places, Option<Places>), String> {
    let file = inputs::program(name);
    let folder = work.join("places");
    std::fs::create_dir_all(&folder).map_err(text)?;
    let new = moved(&programs.new, this, &source_of(Path::new("benches"), file), &folder.join(name), flags)?;
    let mut all = vec![new];

    if let Some(before) = &programs.before {
        all.push(match old {
            Some(old) => moved(
                before,
                &old.compiler,
                &source_of(&old.benches, file),
                &folder.join(format!("{name}-before")),
                &[],
            )?,
            // The compiler of the last run is gone, so its program stays where it is.
            None => vec![before.clone()],
        });
    }

    let mut raced = places::race(&all)?.into_iter();
    Ok((raced.next().unwrap(), raced.next()))
}

/// A program at each of `PLACES`. An older compiler may not know how to move one, and then there
/// is only the program itself.
fn moved(
    program: &Program,
    compiler: &Path,
    source: &Path,
    out: &Path,
    flags: &[&str],
) -> Result<Vec<Program>, String> {
    let places: Vec<usize> = PLACES.into_iter().filter(|place| *place > 0).collect();
    let built = in_parallel(&places, |place| {
        let out = PathBuf::from(format!("{}-{place}", out.display()));
        let mut build = Command::new(compiler);
        build.arg("build").arg(source).arg("-o").arg(&out).args(flags).env(PLACE, place.to_string());
        run(&mut build).map(|()| out)
    });
    let same = std::fs::read(&program.path).map_err(text)?;
    let mut all = vec![program.clone()];

    for path in built {
        let path = path.map_err(|e| format!("doesn't build at another place:\n{e}"))?;

        if std::fs::read(&path).map_err(text)? != same {
            all.push(Program { path, ..program.clone() });
        }
    }

    Ok(all)
}

fn print_details(times: &Times, want_tuned: bool) {
    if let Some(itself) = &times.itself {
        println!("  {:<14} {}", "itself", times.against(itself));
    }

    if want_tuned {
        match &times.tuned {
            Some(tuned) => println!("  {:<14} {}", "tuned", times.against(tuned)),
            None => println!("  {:<14} not available", "tuned"),
        }
    }

    if let Some(wrap) = &times.wrapping {
        println!("  {:<14} {}", "wrapping +%", times.against(wrap));
    }

    for (library, runs) in &times.rivals {
        println!("  {library:<14} {}", times.against(runs));
    }

    for missing in &times.missing_rivals {
        println!("  {missing:<14} not installed");
    }
}

fn text(e: std::io::Error) -> String {
    e.to_string()
}

/// The program `file` of the folder `benches`, or of its package with Rust crates.
fn source_of(benches: &Path, file: &str) -> PathBuf {
    let plain = benches.join(format!("{file}.nz"));
    if plain.exists() {
        plain
    } else {
        benches.join(WITH_CRATES).join(format!("{file}.nz"))
    }
}

/// The programs in `benches/`, or the wanted ones. `*.wrapping.nz` files are
/// check-tax companions, not standalone benchmarks.
fn names(wanted: &[String], flagship_only: bool) -> Result<Vec<String>, String> {
    let folder = std::fs::read_dir("benches").map_err(|_| "there is no folder `benches` here")?;
    let with_crates = std::fs::read_dir(Path::new("benches").join(WITH_CRATES));
    let mut all: Vec<String> = folder
        .chain(with_crates.into_iter().flatten())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "nz"))
        .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
        .filter(|stem| !stem.ends_with(".wrapping"))
        .flat_map(inputs::benchmarks)
        .collect();
    all.sort();

    if flagship_only {
        let present: Vec<String> =
            inputs::FLAGSHIP.iter().map(|f| f.name.to_string()).filter(|n| all.contains(n)).collect();

        if present.is_empty() {
            return Err("there are no flagship benchmarks in `benches/`".into());
        }

        if let Some(name) = wanted.iter().find(|w| !present.contains(w)) {
            return Err(format!("there is no flagship benchmark `{name}`; there are: {}", present.join(", ")));
        }

        return Ok(present.into_iter().filter(|n| wanted.is_empty() || wanted.contains(n)).collect());
    }

    if let Some(name) = wanted.iter().find(|w| !all.contains(w)) {
        return Err(format!("there is no `benches/{name}.nz`; there are: {}", all.join(", ")));
    }

    all.retain(|n| wanted.is_empty() || wanted.contains(n));
    Ok(all)
}

/// `--compile`: how long the compiler itself takes.
fn compile_times(args: &[String]) -> Result<bool, String> {
    let (mut lines, mut against) = (Vec::new(), None);
    let mut it = args.iter().filter(|a| *a != "--compile");

    while let Some(a) = it.next() {
        match a.replace(['_', ','], "").parse() {
            _ if a == "--against" => against = Some(it.next().ok_or(USAGE)?),
            Ok(n) if n > 0 => lines.push(n),
            _ => return Err(format!("`--compile` takes numbers of lines, as in `--compile 10000`, and not `{a}`")),
        }
    }

    if lines.is_empty() {
        lines = compile::LINES.to_vec();
    }

    lines.sort();
    let rust = toolchain::find(Needs::Rustc)?;
    let work = std::env::current_dir().map_err(text)?.join("target/bench");
    let this = std::env::current_exe().map_err(text)?;
    let old = against.map(|revision| Ok::<_, String>((revision, Old::at(revision, &work, &this, &rust)?)));
    let old = old.transpose()?;
    compile::command(&lines, old.as_ref().map(|(name, old)| (name.as_str(), old.compiler.as_path())), &rust, &work)
}

/// The new programs are what the next run compares with.
fn keep(new: &Path, last: &Path, name: &str) -> Result<(), String> {
    for file in [name.to_string(), format!("{name}.rs")] {
        std::fs::copy(new.join(&file), last.join(&file)).map_err(text)?;
    }

    Ok(())
}

// ---- building

/// Probes whether this compiler understands `TUNED_FLAGS`. Passes the source
/// path first so an older `nozomi build` that ignores unknown leading flags
/// still rejects them cleanly.
fn probe_tuned(compiler: &Path, work: &Path) -> bool {
    let probe_dir = work.join("probe-tuned");

    if std::fs::create_dir_all(&probe_dir).is_err() {
        return false;
    }

    let source = probe_dir.join("probe.nz");
    let out = probe_dir.join("probe");

    if std::fs::write(&source, "let main () = print \"ok\"\n").is_err() {
        return false;
    }

    let status = Command::new(compiler).arg("build").arg(&source).arg("-o").arg(&out).args(TUNED_FLAGS).output();

    let Ok(built) = status else { return false };

    if !built.status.success() {
        return false;
    }

    Command::new(&out).output().is_ok_and(|o| o.status.success() && o.stdout == b"ok\n")
}

/// The finished tools that do the same as a benchmark, and those that aren't installed.
/// They can do far more, so they are only for our own work here.
fn tools(name: &str, input: Option<&Path>) -> (Vec<Rival>, Vec<String>) {
    let Some(input) = input else { return (Vec::new(), Vec::new()) };
    let (tool, program, args): (_, _, &[&str]) = match name {
        "log_search" => (
            "ripgrep",
            "rg",
            &["--no-config", "--no-filename", "--color=never", "--threads=1", "-F", "ERROR: upstream timeout"],
        ),
        "json_filter" => (
            "jq",
            "jq",
            &["-r", "select(.level == \"error\" and .latency_ms >= 250) | \"\\(.id) \\(.service) \\(.latency_ms)\""],
        ),
        _ => return (Vec::new(), Vec::new()),
    };
    let Some(path) = which(program) else { return (Vec::new(), vec![tool.into()]) };
    let args = args.iter().map(|a| a.to_string()).chain([input.to_string_lossy().into_owned()]).collect();
    (vec![Rival { library: tool.into(), program: Program::shared(path, args) }], Vec::new())
}

fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(program)).find(|p| p.is_file())
}

/// A program of `benches/rivals`, and what it calls the benchmark and the library.
struct Library {
    program: PathBuf,
    benchmark: String,
    name: String,
}

/// The programs of the package `benches/rivals`. An allocator is for a whole program, so each has its own.
const PROGRAMS: [&str; 3] = ["rivals", "our_allocator", "with_mimalloc"];

/// What the package `benches/rivals` has.
#[derive(Default)]
struct Libraries {
    program: PathBuf,
    all: Vec<Library>,
}

impl Libraries {
    fn build(target: &Path, rust: &Rust, cpu: &Target) -> Result<Libraries, String> {
        let manifest = Path::new("benches/rivals/Cargo.toml");

        if !manifest.exists() {
            return Ok(Libraries::default());
        }

        let mut cargo = rust.cargo();
        cargo.envs(cpu.libraries.iter().copied());
        cargo.args(["build", "--release", "--quiet", "--manifest-path"]).arg(manifest);
        run(cargo.arg("--target-dir").arg(target))?;
        let mut all = Vec::new();

        for program in PROGRAMS.map(|name| target.join("release").join(name)) {
            let out = Command::new(&program).output().map_err(text)?;
            let library = |l: &str| {
                let (benchmark, name) = l.split_once(' ')?;
                Some(Library { program: program.clone(), benchmark: benchmark.into(), name: name.into() })
            };
            all.extend(String::from_utf8_lossy(&out.stdout).lines().filter_map(library));
        }

        Ok(Libraries { program: target.join("release/rivals"), all })
    }

    fn rivals(&self, name: &str, extra_args: &[String]) -> Vec<Rival> {
        let rival = |library: &Library| {
            let mut args = vec![name.to_string(), library.name.clone()];
            args.extend(extra_args.iter().cloned());
            Rival { library: library.name.clone(), program: Program::shared(library.program.clone(), args) }
        };
        self.all.iter().filter(|l| l.benchmark == name).map(rival).collect()
    }

    /// The page says which race has a tuned Rust, and that has to be true.
    fn check(&self, names: &[String]) -> Result<(), String> {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let has =
            |name: &str| self.all.iter().any(|l| l.benchmark == name && groups::kind(name, &l.name) == Kind::Tuned);

        match tuned::mismatches(&names, has).as_slice() {
            [] => Ok(()),
            wrong => Err(format!("`tuned.rs` and `benches/rivals` don't agree about {}", wrong.join(", "))),
        }
    }

    /// The libraries that the package uses, each with its version, and the whole tools.
    fn versions(&self, with_tools: bool) -> Vec<(String, String)> {
        let out = Command::new(&self.program).arg("versions").output();
        let text = out.map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default();
        let libraries =
            text.lines().filter_map(|l| l.split_once(' ')).map(|(name, version)| (name.into(), version.into()));
        let tools = ["rg", "jq"].iter().filter(|_| with_tools);
        let tools = tools.map(|tool| (tool.to_string(), report::tool_version(tool, &["--version"])));
        libraries.chain(tools).collect()
    }
}

/// Where the programs of another git revision come from.
struct Old {
    compiler: PathBuf,
    benches: PathBuf,
    programs: PathBuf,
}

impl Old {
    /// In Nozomi's own repository, the compiler of that revision builds today's
    /// benchmarks. Anywhere else, this compiler builds the benchmarks of that
    /// revision.
    fn at(revision: &str, work: &Path, this: &Path, rust: &Rust) -> Result<Old, String> {
        let git = |args: &[&str]| -> Result<Vec<u8>, String> {
            let out = git().args(args).output().map_err(|e| format!("cannot run git: {e}"))?;

            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("fatal: ").to_string());
            }

            Ok(out.stdout)
        };
        let line = |out: Vec<u8>| String::from_utf8_lossy(&out).trim().to_string();
        let commit = line(git(&["rev-parse", "--verify", &format!("{revision}^{{commit}}")])?);
        let root = line(git(&["rev-parse", "--show-toplevel"])?);
        let here = line(git(&["rev-parse", "--show-prefix"])?);
        let folder = work.join(&commit[..12]);
        let files = folder.join("files");

        if !files.exists() {
            let archive = folder.join("files.tar");
            std::fs::create_dir_all(&folder).map_err(text)?;
            git(&["-C", &root, "archive", "-o", &archive.to_string_lossy(), &commit])?;
            // Unpacked under another name, so that a stopped run isn't taken for
            // a finished one.
            let partial = folder.join("partial");
            std::fs::create_dir_all(&partial).map_err(text)?;
            run(Command::new("tar").arg("-xf").arg(&archive).arg("-C").arg(&partial))?;
            std::fs::rename(&partial, &files).map_err(text)?;
        }

        let programs = folder.join("programs");
        std::fs::create_dir_all(&programs).map_err(text)?;
        let manifest = files.join("crates/nozomi/Cargo.toml");

        if !manifest.exists() {
            return Ok(Old { compiler: this.to_path_buf(), benches: files.join(here).join("benches"), programs });
        }

        let target = folder.join("target");
        eprintln!("building the compiler of {revision}…");
        let mut cargo = rust.cargo();
        cargo.args(["build", "--release", "--quiet", "--manifest-path"]).arg(&manifest);
        run(cargo.arg("--target-dir").arg(&target))?;
        Ok(Old { compiler: target.join("release/nozomi"), benches: "benches".into(), programs })
    }
}

fn run(command: &mut Command) -> Result<(), String> {
    let out = command.output().map_err(|e| format!("cannot run {:?}: {e}", command.get_program()))?;

    if out.status.success() {
        return Ok(());
    }

    Err(String::from_utf8_lossy(&out.stderr).trim_end().to_string())
}

/// Builds a program, and keeps its Rust next to it.
fn build(compiler: &Path, source: &Path, out: &Path, extra_flags: &[&str]) -> Result<PathBuf, String> {
    let rust = Command::new(compiler).arg("build").arg("--rust").arg(source).output().map_err(text)?;
    std::fs::write(out.with_extension("rs"), rust.stdout).map_err(text)?;
    run(Command::new(compiler).arg("build").arg(source).arg("-o").arg(out).args(extra_flags))
        .map_err(|e| format!("doesn't build:\n{e}"))?;
    Ok(out.to_path_buf())
}

/// For the report: how the programs were built.
fn built_with(target: &Target) -> Vec<(String, String)> {
    let nozomi = [
        ("Nozomi", [&["nozomi build"][..], target.nozomi].concat().join(" ")),
        ("Nozomi, tuned", format!("nozomi build {}", TUNED_FLAGS.join(" "))),
    ];
    let all = nozomi.into_iter().chain(target.built_with());
    all.map(|(name, how)| (name.to_string(), how)).collect()
}

/// Half of the processors: `rustc` uses several itself.
fn in_parallel<I: Sync, T: Send>(items: &[I], work: impl Fn(&I) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).div_ceil(2);
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, T)>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads.min(items.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(i) else { break };
                let result = work(item);
                done.lock().unwrap().push((i, result));
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

#[test]
fn the_rivals_use_the_same_x86_instructions() {
    let arm = built_with(&Target::for_arch("aarch64").unwrap());
    assert!(arm.iter().all(|(_, command)| !command.contains("v3")));
    let commands = built_with(&Target::for_arch("x86_64").unwrap());
    for (name, flag) in [
        ("Nozomi", "--target-cpu=x86-64-v3"),
        ("Rust", "-Ctarget-cpu=x86-64-v3"),
        ("Rust (LTO)", "-Ctarget-cpu=x86-64-v3"),
        ("Tuned Rust", "-Ctarget-cpu=x86-64-v3"),
        ("C++", "-march=x86-64-v3"),
        ("Go", "GOAMD64=v3"),
    ] {
        let command = &commands.iter().find(|c| c.0 == name).unwrap().1;
        assert!(command.contains(flag), "{name}: {command}");
    }
}

/// A program that isn't in the list would never race, and nobody would see it.
#[test]
fn every_program_with_rivals_is_asked_for_them() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benches/rivals/Cargo.toml");
    let text = std::fs::read_to_string(manifest).unwrap();
    let names = text.lines().filter_map(|line| line.strip_prefix("name = ")).map(|name| name.trim_matches('"'));
    let mut names: Vec<&str> = names.collect();
    names.sort();
    let mut listed = PROGRAMS;
    listed.sort();
    assert_eq!(names, listed);
}
