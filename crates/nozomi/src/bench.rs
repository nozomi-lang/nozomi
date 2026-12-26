//! `nozomi bench [name…] [--against <git revision>]`: how fast the programs
//! in `benches/` are.
//!
//! Each `benches/x.nz` is an ordinary program that prints something. It is
//! compared with the program the previous run built, or with the one from
//! another git revision, and with its rivals: `benches/x.rs`, the same program
//! in Rust, and the Cargo package `benches/rivals`, which has it with the best
//! libraries. That package's program prints a line `x library` for each rival
//! it has, and runs one when it gets those two words. All must print the same.
//!
//! The old program runs again, in turns with the new one, because a time from
//! an earlier day says little about today's computer.

use nozomi_compiler::toolchain::{self, Needs, Rust};
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const USAGE: &str = "usage: nozomi bench [name…] [--against <git revision>]";
/// How long to measure each program together with what it is compared with, and
/// in how many runs.
const TIME: Duration = Duration::from_millis(2500);
const RUNS: std::ops::RangeInclusive<usize> = 5..=40;
/// A smaller difference than this is never reported.
const SMALL: f64 = 0.03;
/// How much slower than the best rival a program may be.
const GOAL: f64 = 1.10;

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
    let (mut wanted, mut against) = (Vec::new(), None);
    let mut it = args.iter();

    while let Some(a) = it.next() {
        match a.as_str() {
            "--against" => against = Some(it.next().ok_or(USAGE)?),
            a if a.starts_with('-') => return Err(USAGE.into()),
            a => wanted.push(a.to_string()),
        }
    }

    let names = names(&wanted)?;
    let rust = toolchain::find(Needs::Crates)?;
    let work = std::env::current_dir().map_err(text)?.join("target/bench");
    let (new, last) = (work.join("new"), work.join("last"));

    for folder in [&new, &last] {
        std::fs::create_dir_all(folder).map_err(text)?;
    }

    let this = std::env::current_exe().map_err(text)?;
    let old = against.map(|revision| Old::at(revision, &work, &this, &rust)).transpose()?;

    eprintln!("building {} programs…", names.len());
    let libraries = Libraries::build(&work.join("rivals"), &rust).unwrap_or_else(|e| {
        eprintln!("cannot compare with the libraries in `benches/rivals`:\n{e}");
        Libraries::default()
    });
    let built = in_parallel(&names, |name| {
        let source = PathBuf::from(format!("benches/{name}.nz"));
        let program = build(&this, &source, &new.join(name))?;

        let before = match &old {
            // An older compiler may not know what the program uses.
            Some(old) => build(&old.compiler, &old.benches.join(format!("{name}.nz")), &old.programs.join(name)).ok(),
            None => Some(last.join(name)).filter(|p| p.exists()),
        };

        let mut rivals = libraries.rivals(name);
        let rust = PathBuf::from(format!("benches/{name}.rs"));

        if rust.exists() {
            let path = build_rust(&toolchain::find(Needs::Rustc)?, &rust, &work.join(format!("{name}-rust")))?;
            rivals.insert(0, Rival { library: "Rust".into(), program: Program { path, args: Vec::new() } });
        }

        Ok(Programs { new: program, before, rivals })
    });

    let before = against.map_or("last run".to_string(), |r| r.to_string());
    println!(
        "{:<16} {:>9}  {:>6}  {:<18} {:<24} {:>8}  {}",
        "", "time", "noise", before, "the best rival", "memory", "the rival's"
    );
    let (mut fine, mut compared, mut reached) = (true, 0, 0);

    for (name, programs) in names.iter().zip(built) {
        let row = programs.and_then(|p| measure(&p));

        match row {
            Ok(times) => {
                println!("{name:<16} {}", times.row());

                if !wanted.is_empty() {
                    times.rivals.iter().for_each(|(library, runs)| println!("  {library:<14} {}", times.against(runs)));
                }

                if let Some((_, best)) = times.best_rival() {
                    compared += 1;
                    reached += (times.new.best() / best.best() <= GOAL) as usize;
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

        let _ = std::io::stdout().flush();
    }

    if compared > 1 {
        println!("\n{reached} of {compared} are at most {:.0}% slower than the best", (GOAL - 1.0) * 100.0);
    }

    Ok(fine)
}

fn text(e: std::io::Error) -> String {
    e.to_string()
}

/// The programs in `benches/`, or the wanted ones.
fn names(wanted: &[String]) -> Result<Vec<String>, String> {
    let folder = std::fs::read_dir("benches").map_err(|_| "there is no folder `benches` here")?;
    let mut all: Vec<String> = folder
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "nz"))
        .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
        .collect();
    all.sort();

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

struct Programs {
    new: PathBuf,
    before: Option<PathBuf>,
    rivals: Vec<Rival>,
}

struct Program {
    path: PathBuf,
    args: Vec<String>,
}

impl std::fmt::Display for Program {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}", self.path.display())?;
        self.args.iter().try_for_each(|a| write!(f, " {a}"))
    }
}

/// The same program with a library that is known to be fast.
struct Rival {
    library: String,
    program: Program,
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

    fn rivals(&self, name: &str) -> Vec<Rival> {
        let rival = |(name, library): &(String, String)| Rival {
            library: library.clone(),
            program: Program { path: self.program.clone(), args: vec![name.clone(), library.clone()] },
        };
        self.all.iter().filter(|l| l.0 == name).map(rival).collect()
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
fn build(compiler: &Path, source: &Path, out: &Path) -> Result<PathBuf, String> {
    let rust = Command::new(compiler).arg("build").arg("--rust").arg(source).output().map_err(text)?;
    std::fs::write(out.with_extension("rs"), rust.stdout).map_err(text)?;
    run(Command::new(compiler).arg("build").arg(source).arg("-o").arg(out))
        .map_err(|e| format!("doesn't build:\n{e}"))?;
    Ok(out.to_path_buf())
}

fn build_rust(rust: &Rust, source: &Path, out: &Path) -> Result<PathBuf, String> {
    run(rust.rustc().args(["--edition=2021", "-Copt-level=3", "-Cpanic=abort", "-o"]).arg(out).arg(source))
        .map_err(|e| format!("the Rust doesn't build:\n{e}"))?;
    Ok(out.to_path_buf())
}

/// Half of the processors: `rustc` uses several itself.
fn in_parallel<T: Send>(names: &[String], work: impl Fn(&str) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).div_ceil(2);
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, T)>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads.min(names.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(name) = names.get(i) else { break };
                let result = work(name);
                done.lock().unwrap().push((i, result));
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

// ---- measuring

/// The runs of one program.
#[derive(Default)]
struct Runs {
    seconds: Vec<f64>,
    memory: u64,
}

impl Runs {
    /// The fastest run is the one that was disturbed least.
    fn best(&self) -> f64 {
        self.seconds.iter().copied().fold(f64::INFINITY, f64::min)
    }
    /// How far the typical run is from the fastest.
    fn noise(&self) -> f64 {
        let mut all = self.seconds.clone();
        all.sort_by(f64::total_cmp);
        all[all.len() / 2] / self.best() - 1.0
    }
}

struct Times {
    new: Runs,
    before: Option<Runs>,
    /// The program before was the same.
    unchanged: bool,
    /// Each library and its runs.
    rivals: Vec<(String, Runs)>,
}

#[derive(Debug, PartialEq)]
enum Change {
    Same,
    Faster(f64),
    Slower(f64),
}

/// A change counts when it is larger than the noise of both.
fn change(new: &Runs, before: &Runs) -> Change {
    let ratio = new.best() / before.best();
    let least = 1.0 + SMALL.max(new.noise()).max(before.noise());

    if ratio > least {
        Change::Slower(ratio)
    } else if ratio < 1.0 / least {
        Change::Faster(1.0 / ratio)
    } else {
        Change::Same
    }
}

/// Text in a color of the terminal.
fn painted(code: u8, text: String) -> String {
    if std::io::stdout().is_terminal() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text
    }
}

fn megabytes(memory: u64) -> String {
    format!("{:>5.1} MB", memory as f64 / 1e6)
}

impl Times {
    fn best_rival(&self) -> Option<&(String, Runs)> {
        self.rivals.iter().min_by(|a, b| a.1.best().total_cmp(&b.1.best()))
    }

    /// A rival's time and memory, and how many times more Nozomi takes of each.
    fn against(&self, rival: &Runs) -> String {
        let ratio = self.new.best() / rival.best();
        let (time, noise) = (rival.best() * 1000.0, rival.noise() * 100.0);
        format!("{time:>7.1} ms  {noise:>5.1}%  {ratio:.2}x  {}", self.memory_against(rival))
    }

    /// A rival's memory, and how many times more Nozomi has. It is empty where
    /// memory isn't measured.
    fn memory_against(&self, rival: &Runs) -> String {
        if rival.memory == 0 {
            return String::new();
        }

        format!("{}  {:.2}x", megabytes(rival.memory), self.new.memory as f64 / rival.memory as f64)
    }

    fn row(&self) -> String {
        let painted = |code: u8, text: String| painted(code, format!("{text:<18}"));

        let before = match &self.before {
            _ if self.unchanged => painted(2, "same program".into()),
            None => painted(2, "-".into()),
            Some(before) => match change(&self.new, before) {
                Change::Same => painted(0, "same".into()),
                Change::Faster(x) => painted(32, format!("{x:.2}x faster")),
                Change::Slower(x) => painted(31, format!("{x:.2}x slower")),
            },
        };

        let rival = self.best_rival().map_or(format!("{:<24}", "-"), |(library, runs)| {
            let ratio = self.new.best() / runs.best();
            let color = if ratio > GOAL { 31 } else { 0 };
            self::painted(color, format!("{:<24}", format!("{ratio:.2}x {library}")))
        });
        let (time, noise) = (self.new.best() * 1000.0, self.new.noise() * 100.0);
        let rival_memory = self.best_rival().map_or("-".into(), |(_, runs)| self.memory_against(runs));
        format!("{time:>6.1} ms  {noise:>5.1}%  {before} {rival} {}  {rival_memory}", megabytes(self.new.memory))
    }
}

fn measure(programs: &Programs) -> Result<Times, String> {
    let rust_of = |p: &Path| std::fs::read(p.with_extension("rs")).ok();
    let unchanged = programs.before.as_ref().is_some_and(|b| rust_of(b) == rust_of(&programs.new));
    let before = programs.before.as_ref().filter(|_| !unchanged);
    let plain = |path: &PathBuf| Program { path: path.clone(), args: Vec::new() };
    let mine: Vec<Program> = std::iter::once(&programs.new).chain(before).map(plain).collect();
    let all: Vec<&Program> = mine.iter().chain(programs.rivals.iter().map(|r| &r.program)).collect();

    // Once to warm up, and to see that they agree.
    let mut expected: Option<Vec<u8>> = None;
    let mut round = Duration::ZERO;

    for program in &all {
        let (time, _, output) = once(program)?;
        round += time;

        match &expected {
            None => expected = Some(output),
            Some(e) if *e != output => return Err(format!("prints something else than {program}")),
            _ => {}
        }
    }

    let count = (TIME.as_secs_f64() / round.as_secs_f64().max(1e-6)) as usize;
    let mut runs: Vec<Runs> = all.iter().map(|_| Runs::default()).collect();

    for _ in 0..count.clamp(*RUNS.start(), *RUNS.end()) {
        for (program, runs) in all.iter().zip(&mut runs) {
            let (time, memory, _) = once(program)?;
            runs.seconds.push(time.as_secs_f64());
            runs.memory = runs.memory.max(memory);
        }
    }

    let mut runs = runs.into_iter();
    let new = runs.next().unwrap();
    let before = before.and_then(|_| runs.next());
    let rivals = programs.rivals.iter().map(|r| r.library.clone()).zip(runs).collect();
    Ok(Times { new, before, unchanged, rivals })
}

/// One run: how long it took, the most memory it had, and what it printed.
fn once(program: &Program) -> Result<(Duration, u64, Vec<u8>), String> {
    let start = Instant::now();
    let mut child = Command::new(&program.path)
        .args(&program.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    let mut output = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut output).map_err(text)?;
    let (ok, memory) = wait(child)?;
    let time = start.elapsed();

    if !ok {
        return Err(format!("{program} failed"));
    }

    Ok((time, memory, output))
}

/// Waits for a program: did it succeed, and the most bytes of memory it had.
#[cfg(unix)]
fn wait(child: std::process::Child) -> Result<(bool, u64), String> {
    /// The C `struct rusage` of 64-bit systems: two times of two words each,
    /// then the memory, then 13 more counters.
    #[repr(C)]
    struct Usage {
        times: [i64; 4],
        memory: i64,
        rest: [i64; 13],
    }
    extern "C" {
        fn wait4(pid: i32, status: *mut i32, options: i32, usage: *mut Usage) -> i32;
    }
    let (mut status, mut usage) = (0, Usage { times: [0; 4], memory: 0, rest: [0; 13] });
    // SAFETY: both pointers are to values that live here, and nothing else waits
    // for this child.
    let pid = unsafe { wait4(child.id() as i32, &mut status, 0, &mut usage) };

    if pid < 0 {
        return Err(text(std::io::Error::last_os_error()));
    }

    let unit = if cfg!(target_os = "macos") { 1 } else { 1024 };
    Ok((status == 0, usage.memory as u64 * unit))
}
#[cfg(not(unix))]
fn wait(mut child: std::process::Child) -> Result<(bool, u64), String> {
    Ok((child.wait().map_err(text)?.success(), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(ms: &[f64]) -> Runs {
        Runs { seconds: ms.iter().map(|m| m / 1000.0).collect(), memory: 0 }
    }

    #[test]
    fn only_a_change_above_the_noise_counts() {
        let steady = runs(&[100.0, 100.5, 101.0]);
        assert_eq!(change(&runs(&[102.0, 102.0, 103.0]), &steady), Change::Same);
        assert!(matches!(change(&runs(&[120.0, 121.0, 122.0]), &steady), Change::Slower(x) if x > 1.19 && x < 1.21));
        assert!(matches!(change(&runs(&[50.0, 50.0, 51.0]), &steady), Change::Faster(x) if x > 1.99 && x < 2.01));
        // The typical run is 30% from the fastest, so 20% says nothing.
        assert_eq!(change(&runs(&[120.0, 156.0, 160.0]), &steady), Change::Same);
    }

    #[test]
    fn a_row_shows_the_memory_of_the_fastest_rival() {
        let with = |ms, memory| Runs { memory, ..runs(&[ms]) };
        let rivals = vec![("small".into(), with(200.0, 10_000_000)), ("fast".into(), with(50.0, 53_000_000))];
        let times = Times { new: with(100.0, 106_000_000), before: None, unchanged: false, rivals };
        let row = times.row();
        assert!(row.contains("2.00x fast") && row.ends_with("106.0 MB   53.0 MB  2.00x"), "{row}");
        assert!(times.against(&times.rivals[0].1).ends_with(" 10.0 MB  10.60x"));

        let alone = Times { new: with(100.0, 106_000_000), before: None, unchanged: false, rivals: vec![] };
        assert!(alone.row().ends_with("106.0 MB  -"), "{}", alone.row());
    }
}
