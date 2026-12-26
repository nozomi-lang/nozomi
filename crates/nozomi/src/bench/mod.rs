//! `nozomi bench [name…] [--against <git revision>] [--flagship] [--report[=<dir>]]`:
//! how fast the programs in `benches/` are. `--publish` times all of them, and
//! keeps a good run in `benches/results`. `--page` writes `benches/RESULTS.md`
//! from the newest of those files.
//!
//! Each `benches/x.nz` is an ordinary program that prints something. It is
//! compared with the program the previous run built, or with the one from
//! another git revision, and with its rivals: `benches/x.rs`, the Cargo package
//! `benches/rivals` (Rust and C++ libraries), and external tools (`rg`, `jq`,
//! Go, Python) for the flagship benchmarks. Every rival must produce the exact
//! same output, verified by SHA-256 before timing.
//!
//! If `benches/x.wrapping.nz` exists next to `benches/x.nz`, it is timed in the
//! same ABBA rounds to measure the always-on overflow check tax against
//! hand-tuned wrapping (`+%`).

mod busy;
mod chart;
mod groups;
mod inputs;
mod measure;
mod page;
mod publish;
mod report;
mod sha256;

use measure::{measure, Program, Programs, Rival, Times, GOAL};
use nozomi_compiler::toolchain::{self, Needs, Rust};
use report::{Entry, Hardware, Report};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const USAGE: &str = "usage: nozomi bench [name…] [--against <git revision>] [--flagship] [--report[=<dir>]]
       nozomi bench --publish
       nozomi bench --page";

/// The flags of the tuned programs in a report. An older compiler may not know
/// them.
const TUNED_FLAGS: &[&str] = &["--target-cpu=native", "--lto=fat"];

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

    if publish && args.len() > 1 {
        return Err("`--publish` times all the programs, so it goes alone".into());
    }

    while let Some(a) = it.next() {
        match a.as_str() {
            "--against" => against = Some(it.next().ok_or(USAGE)?),
            "--flagship" => flagship_only = true,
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

    let names = names(&wanted, flagship_only)?;

    if publish {
        publish::check_first()?;
    }

    // Before the first run writes anything.
    let (commit, uncommitted_changes) = publish::commit();
    let rust = toolchain::find(Needs::Crates)?;
    let work = std::env::current_dir().map_err(text)?.join("target/bench");
    let (new, last, tuned_dir, wrap_dir, inputs_dir) =
        (work.join("new"), work.join("last"), work.join("tuned"), work.join("wrapping"), work.join("inputs"));

    for folder in [&new, &last, &tuned_dir, &wrap_dir, &inputs_dir] {
        std::fs::create_dir_all(folder).map_err(text)?;
    }

    let this = std::env::current_exe().map_err(text)?;
    let old = against.map(|revision| Old::at(revision, &work, &this, &rust)).transpose()?;

    // Measure tuned flags for `--flagship` and `--report` (not ordinary `nozomi bench`,
    // which stays fast for inner-loop compiler work).
    let want_tuned = flagship_only || report_dir.is_some();
    let tuned_available = want_tuned && probe_tuned(&this, &work);

    if want_tuned && !tuned_available {
        eprintln!("note: tuned flags ({}) are not available in this compiler", TUNED_FLAGS.join(" "));
    }

    // Generate deterministic inputs once before building/measuring.
    let input_paths: Vec<Option<PathBuf>> =
        names.iter().map(|name| inputs::ensure_input(name, &inputs_dir)).collect::<Result<_, _>>()?;

    eprintln!("building {} programs…", names.len());
    let libraries = Libraries::build(&work.join("rivals"), &rust).unwrap_or_else(|e| {
        eprintln!("cannot compare with the libraries in `benches/rivals`:\n{e}");
        Libraries::default()
    });
    let go_dir = work.join("rivals-go");

    let pairs: Vec<(&String, &Option<PathBuf>)> = names.iter().zip(&input_paths).collect();
    let built = in_parallel(&pairs, |(name, input)| {
        let extra_args: Vec<String> = input.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let source = PathBuf::from(format!("benches/{name}.nz"));
        let program_path = build(&this, &source, &new.join(name), &[])?;

        let tuned = if tuned_available {
            Some(Program::built(build(&this, &source, &tuned_dir.join(name), TUNED_FLAGS)?, extra_args.clone()))
        } else {
            None
        };

        let wrapping_source = PathBuf::from(format!("benches/{name}.wrapping.nz"));
        let wrapping = if wrapping_source.exists() {
            Some(Program::built(build(&this, &wrapping_source, &wrap_dir.join(name), &[])?, extra_args.clone()))
        } else {
            None
        };

        let before = match &old {
            // An older compiler may not know what the program uses.
            Some(old) => build(&old.compiler, &old.benches.join(format!("{name}.nz")), &old.programs.join(name), &[])
                .ok()
                .map(|path| Program::built(path, extra_args.clone())),
            None if publish => None,
            None => Some(last.join(name)).filter(|p| p.exists()).map(|path| Program::built(path, extra_args.clone())),
        };

        let mut rivals = libraries.rivals(name, &extra_args);
        let rust_source = PathBuf::from(format!("benches/{name}.rs"));

        if rust_source.exists() {
            let rustc = toolchain::find(Needs::Rustc)?;

            for (i, (library, file, flags)) in RUST_RIVALS.iter().enumerate() {
                let path = build_rust(&rustc, &rust_source, &work.join(format!("{name}-{file}")), flags)?;
                let program = Program::built(path, extra_args.clone());
                rivals.insert(i, Rival { library: library.to_string(), program });
            }
        }

        let (ext_rivals, missing_rivals) = external_rivals(name, input.as_deref(), &go_dir)?;
        rivals.extend(ext_rivals);

        Ok(Programs { new: Program::built(program_path, extra_args), tuned, wrapping, before, rivals, missing_rivals })
    });

    let before_label = against.map_or("last run".to_string(), |r| r.to_string());
    println!(
        "{:<16} {:>9}  {:>9}  {:>6}  {:<18} {:<24} {:>9}  {:>8}  {}",
        "", "median", "p95", "noise", before_label, "the best rival", "check tax", "memory", "the rival's"
    );
    let (mut fine, mut compared, mut reached) = (true, 0, 0);
    let mut entries = Vec::with_capacity(names.len());
    let careful = report_dir.is_some();
    let verbose = !wanted.is_empty() || flagship_only || report_dir.is_some();

    for (name, programs) in names.iter().zip(built) {
        let row = programs.and_then(|p| measure(&p, careful));

        match &row {
            Ok(times) => {
                println!("{name:<16} {}", times.row());

                if verbose {
                    print_details(times, want_tuned);
                }

                if let Some((_, best)) = times.best_rival() {
                    compared += 1;
                    reached += (times.new.median() / best.median() <= GOAL) as usize;
                }

                if old.is_none() || !last.join(name).exists() {
                    keep(&new, &last, name)?;
                }
            }
            Err(message) => {
                println!("{name:<16} {message}");
                fine = false;
            }
        }

        if let Some(reason) = row.as_ref().ok().filter(|_| publish).and_then(|times| publish::spoiled(name, times)) {
            return Err(format!(
                "stopped here, because this run can't be published any more. Nothing in `benches` was changed.\n  - {reason}"
            ));
        }

        entries.push(Entry::timed(name, row));
        let _ = std::io::stdout().flush();
    }

    if compared > 1 {
        println!("\n{reached} of {compared} are at most {:.0}% slower than the best", (GOAL - 1.0) * 100.0);
    }

    if let Some(custom_dir) = report_dir {
        let out_dir = custom_dir.unwrap_or_else(|| work.join("report"));
        let version = env!("CARGO_PKG_VERSION");
        let report = Report {
            nozomi_version: version.into(),
            measured: publish::now(),
            commit,
            uncommitted_changes,
            built_with: built_with(),
            tuned_flags: TUNED_FLAGS.iter().map(|f| f.to_string()).collect(),
            tuned_available,
            hardware: Hardware::collect(&format!("nozomi {version}"), &rust.version, libraries.versions()),
            entries,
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

/// The programs in `benches/`, or the wanted ones. `*.wrapping.nz` files are
/// check-tax companions, not standalone benchmarks.
fn names(wanted: &[String], flagship_only: bool) -> Result<Vec<String>, String> {
    let folder = std::fs::read_dir("benches").map_err(|_| "there is no folder `benches` here")?;
    let mut all: Vec<String> = folder
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "nz"))
        .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
        .filter(|stem| !stem.ends_with(".wrapping"))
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

/// External CLI / multi-language rivals for flagship benchmarks. Missing tools
/// are returned in `missing` so they are always reported as "not installed".
fn external_rivals(name: &str, input: Option<&Path>, go_dir: &Path) -> Result<(Vec<Rival>, Vec<String>), String> {
    let mut rivals = Vec::new();
    let mut missing = Vec::new();
    let input_arg = input.map(|p| p.to_string_lossy().into_owned());

    match name {
        "log_search" => {
            if let Some(arg) = &input_arg {
                if let Some(rg) = which("rg") {
                    rivals.push(Rival {
                        library: "ripgrep".into(),
                        program: Program::shared(
                            rg,
                            vec![
                                "--no-config".into(),
                                "--no-filename".into(),
                                "--color=never".into(),
                                "--threads=1".into(),
                                "-F".into(),
                                "ERROR: upstream timeout".into(),
                                arg.clone(),
                            ],
                        ),
                    });
                } else {
                    missing.push("ripgrep".into());
                }
            }
        }
        "json_filter" => {
            if let Some(arg) = &input_arg {
                if let Some(jq) = which("jq") {
                    rivals.push(Rival {
                        library: "jq".into(),
                        program: Program::shared(
                            jq,
                            vec![
                                "-r".into(),
                                "select(.level == \"error\" and .latency_ms >= 250) | \"\\(.id) \\(.service) \\(.latency_ms)\""
                                    .into(),
                                arg.clone(),
                            ],
                        ),
                    });
                } else {
                    missing.push("jq".into());
                }
            }
        }
        "word_freq" | "csv_stats" => {
            let go_source = PathBuf::from(format!("benches/rivals/go/{name}/main.go"));

            if go_source.exists() {
                if let Some(go) = which("go") {
                    std::fs::create_dir_all(go_dir).map_err(text)?;
                    let bin = go_dir.join(name);
                    run(Command::new(&go)
                        .args(["build", "-C", "benches/rivals/go", "-o"])
                        .arg(&bin)
                        .arg(format!("./{name}")))
                    .map_err(|e| format!("the Go rival doesn't build:\n{e}"))?;
                    rivals.push(Rival {
                        library: "Go".into(),
                        program: Program::built(bin, input_arg.iter().cloned().collect()),
                    });
                } else {
                    missing.push("Go".into());
                }
            }

            let py_source = PathBuf::from(format!("benches/rivals/py/{name}.py"));

            if py_source.exists() {
                if let Some(py) = which("python3") {
                    let mut args = vec![py_source.to_string_lossy().into_owned()];
                    args.extend(input_arg.iter().cloned());
                    rivals.push(Rival { library: "Python".into(), program: Program::shared(py, args) });
                } else {
                    missing.push("Python".into());
                }
            }
        }
        _ => {}
    }

    Ok((rivals, missing))
}

fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(program)).find(|p| p.is_file())
}

/// What the package `benches/rivals` has.
#[derive(Default)]
struct Libraries {
    program: PathBuf,
    /// The name of a benchmark and a library.
    all: Vec<(String, String)>,
}

impl Libraries {
    fn build(target: &Path, rust: &Rust) -> Result<Libraries, String> {
        let manifest = Path::new("benches/rivals/Cargo.toml");

        if !manifest.exists() {
            return Ok(Libraries::default());
        }

        let mut cargo = rust.cargo();
        cargo.args(["build", "--release", "--quiet", "--manifest-path"]).arg(manifest);
        run(cargo.arg("--target-dir").arg(target))?;
        let program = target.join("release/rivals");
        let out = Command::new(&program).output().map_err(text)?;
        let line = |l: &str| l.split_once(' ').map(|(name, library)| (name.to_string(), library.to_string()));
        Ok(Libraries { program, all: String::from_utf8_lossy(&out.stdout).lines().filter_map(line).collect() })
    }

    fn rivals(&self, name: &str, extra_args: &[String]) -> Vec<Rival> {
        let rival = |(name, library): &(String, String)| {
            let mut args = vec![name.clone(), library.clone()];
            args.extend(extra_args.iter().cloned());
            Rival { library: library.clone(), program: Program::shared(self.program.clone(), args) }
        };
        self.all.iter().filter(|l| l.0 == name).map(rival).collect()
    }

    /// The libraries that the package uses, each with its version.
    fn versions(&self) -> Vec<(String, String)> {
        let out = Command::new(&self.program).arg("versions").output();
        let text = out.map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default();
        text.lines().filter_map(|l| l.split_once(' ')).map(|(name, version)| (name.into(), version.into())).collect()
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
            let out = Command::new("git").args(args).output().map_err(|e| format!("cannot run git: {e}"))?;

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

/// `benches/x.rs` is built twice, and the faster one counts: joining it all with
/// LTO makes some programs faster and others slower.
const RUST_RIVALS: [(&str, &str, &[&str]); 2] =
    [("Rust", "rust", &[]), ("Rust (LTO)", "rust-lto", &["-Clto=fat", "-Ccodegen-units=1"])];

const RUST_FLAGS: [&str; 3] = ["--edition=2021", "-Copt-level=3", "-Cpanic=abort"];

/// For the report: how the programs were built.
fn built_with() -> Vec<(String, String)> {
    let nozomi =
        [("Nozomi", "nozomi build".into()), ("Nozomi, tuned", format!("nozomi build {}", TUNED_FLAGS.join(" ")))];
    let rust = RUST_RIVALS
        .iter()
        .map(|(name, _, flags)| (*name, format!("rustc {}", [&RUST_FLAGS, *flags].concat().join(" "))));
    let others = [
        ("Rust libraries", "cargo build --release".into()),
        ("C++", "c++ -std=c++20 -O3".into()),
        ("Go", "go build".into()),
    ];
    let all = nozomi.into_iter().chain(rust).chain(others);
    all.map(|(name, how): (&str, String)| (name.to_string(), how)).collect()
}

fn build_rust(rust: &Rust, source: &Path, out: &Path, flags: &[&str]) -> Result<PathBuf, String> {
    run(rust.rustc().args(RUST_FLAGS).args(flags).arg("-o").arg(out).arg(source))
        .map_err(|e| format!("the Rust doesn't build:\n{e}"))?;
    Ok(out.to_path_buf())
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
