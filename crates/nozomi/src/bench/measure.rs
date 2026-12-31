//! Running and timing benchmark programs: warm-up, SHA-256 output parity,
//! ABBA interleaved runs, median, p95, peak RSS, and check-tax comparison.

use super::busy::Moment;
use super::inputs::Rng;
use super::sha256::sha256;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long to measure each benchmark together with its rivals, and how many
/// ABBA rounds to run (always even, so every AB pass has a matching BA pass).
const TIME: Duration = Duration::from_millis(2500);
const MIN_ROUNDS: usize = 6;
/// The same for a report, which others will read.
const CAREFUL_TIME: Duration = Duration::from_secs(5);
const CAREFUL_ROUNDS: usize = 20;
const MAX_ROUNDS: usize = 40;
/// A program that takes longer than this runs only so many times, or one of them would
/// take minutes.
const SLOW: Duration = Duration::from_secs(2);
const SLOW_ROUNDS: usize = 4;
/// A smaller difference than this is never called one.
pub const SMALL: f64 = 0.03;
/// How much slower than the best rival a program may be without flagging a gap.
pub const GOAL: f64 = 1.10;
/// How often `Runs::ratio_range` tries again.
const TRIES: usize = 2000;

pub struct Programs {
    pub new: Program,
    pub tuned: Option<Program>,
    pub wrapping: Option<Program>,
    pub before: Option<Program>,
    pub rivals: Vec<Rival>,
    pub missing_rivals: Vec<String>,
    /// How much each of them reads in all, where the speed is known by its MB/s.
    pub bytes: Option<u64>,
}

#[derive(Clone)]
pub struct Program {
    pub path: PathBuf,
    pub args: Vec<String>,
    /// The bytes of the file, if it was built for this benchmark alone.
    pub size: Option<u64>,
    /// In a race against real tools: the folder to run in, and what to change in the
    /// output before it is compared.
    pub place: Option<(PathBuf, fn(Vec<u8>) -> Vec<u8>)>,
}

impl Program {
    /// One that was built for this benchmark alone.
    pub fn built(path: PathBuf, args: Vec<String>) -> Program {
        let size = std::fs::metadata(&path).ok().map(|m| m.len());
        Program { path, args, size, place: None }
    }

    /// A tool, or a program that does more than this benchmark.
    pub fn shared(path: PathBuf, args: Vec<String>) -> Program {
        Program { path, args, size: None, place: None }
    }

    /// With `LC_ALL=C`, `sort` and `grep` look at bytes, as Nozomi does. What a tool says about
    /// files that it skips isn't part of the race.
    fn settle(&self, command: &mut Command) {
        if let Some((folder, _)) = &self.place {
            command.current_dir(folder).env("LC_ALL", "C").stderr(Stdio::null());
        }
    }
}

/// Without the folders: a report is public.
impl std::fmt::Display for Program {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let file = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        write!(f, "{}", file(&self.path))?;
        self.args.iter().try_for_each(|a| match Path::new(a) {
            path if path.is_absolute() => write!(f, " {}", file(path)),
            _ => write!(f, " {a}"),
        })
    }
}

/// The same workload with a rival language or library.
pub struct Rival {
    pub library: String,
    pub program: Program,
}

/// The runs of one program.
#[derive(Default, Clone)]
pub struct Runs {
    /// Or bytes, in a race about size (`report::Unit`).
    pub seconds: Vec<f64>,
    pub memory: u64,
    /// The bytes of the program, if it was built for this benchmark alone.
    pub size: Option<u64>,
    /// In a race about size: the bytes without the symbols, and those packed with `gzip`.
    pub stripped: Option<u64>,
    pub packed: Option<u64>,
    /// Only on Linux, with `perf`.
    pub instructions: Option<u64>,
    /// How much it reads in one run (`Programs::bytes`).
    pub bytes: Option<u64>,
}

pub fn median(numbers: &mut [f64]) -> f64 {
    numbers.sort_unstable_by(f64::total_cmp);
    let mid = numbers.len() / 2;

    if numbers.len() % 2 == 1 {
        numbers[mid]
    } else {
        (numbers[mid - 1] + numbers[mid]) * 0.5
    }
}

impl Runs {
    /// The fastest run is the one that was disturbed least.
    pub fn best(&self) -> f64 {
        self.seconds.iter().copied().fold(f64::INFINITY, f64::min)
    }

    pub fn median(&self) -> f64 {
        median(&mut self.seconds.clone())
    }

    /// Millions of bytes in a second.
    pub fn speed(&self) -> Option<f64> {
        Some(self.bytes? as f64 / 1e6 / self.median())
    }

    /// The speed at the end of a row, if there is one.
    fn speed_text(&self) -> String {
        self.speed().map_or(String::new(), |speed| format!("  {speed:>6.0} MB/s"))
    }

    /// Between which two numbers `self.median() / other.median()` is, with a
    /// certainty of 95%. It draws as many runs of each as there are, at random and
    /// with repeats, and looks how much the ratio changes from draw to draw
    /// (a bootstrap). The same runs always give the same answer.
    pub fn ratio_range(&self, other: &Runs) -> (f64, f64) {
        let mut random = Rng(1);
        let mut draw = |runs: &Runs| {
            let from = &runs.seconds;
            median(&mut from.iter().map(|_| from[random.below(from.len())]).collect::<Vec<_>>())
        };
        let mut ratios: Vec<f64> = (0..TRIES).map(|_| draw(self) / draw(other)).collect();
        ratios.sort_unstable_by(f64::total_cmp);
        (ratios[TRIES / 40], ratios[TRIES - 1 - TRIES / 40])
    }

    /// How this did against `other`: a difference has to be larger than `SMALL`,
    /// and all of `ratio_range` has to be on one side.
    pub fn verdict(&self, other: &Runs) -> Verdict {
        let ratio = self.median() / other.median();
        let (low, high) = self.ratio_range(other);

        if ratio > 1.0 + SMALL && low > 1.0 {
            Verdict::Worse
        } else if ratio < 1.0 / (1.0 + SMALL) && high < 1.0 {
            Verdict::Better
        } else {
            Verdict::Same
        }
    }

    /// Nearest-rank 95th percentile.
    pub fn p95(&self) -> f64 {
        let mut all = self.seconds.clone();
        all.sort_by(f64::total_cmp);
        let rank = (all.len() * 95).div_ceil(100).saturating_sub(1);
        all[rank.min(all.len() - 1)]
    }

    /// How far the typical run is from the fastest.
    pub fn noise(&self) -> f64 {
        let mut all = self.seconds.clone();
        all.sort_by(f64::total_cmp);
        all[all.len() / 2] / self.best() - 1.0
    }
}

/// What the numbers of a race say about Nozomi.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Better,
    Worse,
    Same,
}

pub struct Times {
    pub new: Runs,
    /// The same program once more, only for a report. A difference here is noise.
    pub itself: Option<Runs>,
    /// The part of the processors that other programs used meanwhile.
    pub busy: Option<f64>,
    pub tuned: Option<Runs>,
    pub wrapping: Option<Runs>,
    pub before: Option<Runs>,
    /// The program before was the same.
    pub unchanged: bool,
    /// Each rival and its runs.
    pub rivals: Vec<(String, Runs)>,
    /// Rivals that could not run because their tool is not installed.
    pub missing_rivals: Vec<String>,
    /// Verified SHA-256 of stdout shared by every program and rival.
    pub output_sha256: String,
    /// Number of ABBA rounds measured.
    pub rounds: usize,
}

#[derive(Debug, PartialEq)]
pub enum Change {
    Same,
    Faster(f64),
    Slower(f64),
}

/// A change counts when it is larger than the noise of both.
pub fn change(new: &Runs, before: &Runs) -> Change {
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

/// ABBA execution schedule: alternates forward (`0..count`) and reverse
/// (`(0..count).rev()`) passes so linear thermal or load drift cancels out.
pub fn abba_schedule(count: usize, rounds: usize) -> Vec<Vec<usize>> {
    let even_rounds = rounds + (rounds % 2);
    (0..even_rounds)
        .map(|round| if round % 2 == 0 { (0..count).collect() } else { (0..count).rev().collect() })
        .collect()
}

/// Takes the slow programs out of all rounds after the first few.
fn leave_out_slow(schedule: &mut [Vec<usize>], slow: &[bool]) {
    schedule.iter_mut().skip(SLOW_ROUNDS).for_each(|order| order.retain(|at| !slow[*at]));
}

/// Text in a color of the terminal.
fn painted(code: u8, text: String) -> String {
    if std::io::stdout().is_terminal() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text
    }
}

pub fn megabytes(memory: u64) -> String {
    format!("{:>5.1} MB", memory as f64 / 1e6)
}

impl Times {
    pub fn best_rival(&self) -> Option<&(String, Runs)> {
        self.rivals.iter().min_by(|a, b| a.1.median().total_cmp(&b.1.median()))
    }

    /// Overhead of always-on checks vs hand-tuned wrapping (`+%`) as a fraction
    /// (e.g. `0.12` means checked is 12% slower than wrapping).
    pub fn check_tax(&self) -> Option<f64> {
        let wrapping = self.wrapping.as_ref()?;
        Some(self.new.median() / wrapping.median() - 1.0)
    }

    /// The check tax as text, or that it is lost in the noise.
    pub fn check_tax_text(&self) -> Option<String> {
        let clear = self.is_clear(self.wrapping.as_ref()?);
        Some(if clear { format!("{:+.1}%", self.check_tax()? * 100.0) } else { "unclear".into() })
    }

    /// Whether the difference with a rival is more than noise.
    pub fn is_clear(&self, rival: &Runs) -> bool {
        self.new.verdict(rival) != Verdict::Same
    }

    /// How Nozomi did against a rival, in words.
    pub fn verdict(&self, rival: &Runs) -> &'static str {
        match self.new.verdict(rival) {
            Verdict::Better => "faster",
            Verdict::Worse => "slower",
            Verdict::Same => "no clear difference",
        }
    }

    /// Returns `(rival_name, ratio)` if Nozomi clearly trails the best rival by more than `GOAL`.
    pub fn gap_above_goal(&self) -> Option<(&str, f64)> {
        let (name, best) = self.best_rival()?;
        let ratio = self.new.median() / best.median();
        (ratio > GOAL && self.is_clear(best)).then_some((name.as_str(), ratio))
    }

    /// A rival's time and memory, and how many times more Nozomi takes of each.
    pub fn against(&self, rival: &Runs) -> String {
        let ratio = self.new.median() / rival.median();
        let (med, p95, noise) = (rival.median() * 1000.0, rival.p95() * 1000.0, rival.noise() * 100.0);
        format!(
            "{med:>7.1} ms  {p95:>7.1} ms  {noise:>5.1}%  {ratio:.2}x  {}{}",
            self.memory_against(rival),
            rival.speed_text()
        )
    }

    /// A rival's memory, and how many times more Nozomi has. It is empty where
    /// memory isn't measured.
    pub fn memory_against(&self, rival: &Runs) -> String {
        if rival.memory == 0 {
            return String::new();
        }

        format!("{}  {:.2}x", megabytes(rival.memory), self.new.memory as f64 / rival.memory as f64)
    }

    /// How the program did against the one before it.
    pub fn change(&self) -> Option<Change> {
        self.before.as_ref().filter(|_| !self.unchanged).map(|before| change(&self.new, before))
    }

    /// `was_luck` is about the difference from the program before.
    pub fn row(&self, was_luck: bool) -> String {
        let painted = |code: u8, text: String| painted(code, format!("{text:<18}"));

        let before = match self.change() {
            _ if self.unchanged => painted(2, "same program".into()),
            None => painted(2, "-".into()),
            Some(Change::Same) => painted(0, "same".into()),
            Some(Change::Faster(x)) if was_luck => painted(0, format!("{x:.2}x faster, luck")),
            Some(Change::Slower(x)) if was_luck => painted(0, format!("{x:.2}x slower, luck")),
            Some(Change::Faster(x)) => painted(32, format!("{x:.2}x faster")),
            Some(Change::Slower(x)) => painted(31, format!("{x:.2}x slower")),
        };

        let rival = self.best_rival().map_or(format!("{:<24}", "-"), |(library, runs)| {
            let ratio = self.new.median() / runs.median();
            let color = if ratio > GOAL { 31 } else { 0 };
            self::painted(color, format!("{:<24}", format!("{ratio:.2}x {library}")))
        });

        let tax = format!("{:>9}", self.check_tax_text().unwrap_or("-".into()));

        let (med, p95, noise) = (self.new.median() * 1000.0, self.new.p95() * 1000.0, self.new.noise() * 100.0);
        let rival_memory = self.best_rival().map_or("-".into(), |(_, runs)| self.memory_against(runs));
        format!(
            "{med:>6.1} ms  {p95:>6.1} ms  {noise:>5.1}%  {before} {rival} {tax}  {}  {rival_memory}{}",
            megabytes(self.new.memory),
            self.new.speed_text()
        )
    }
}

/// `careful` is for a report: more runs, and Nozomi against itself.
pub fn measure(programs: &Programs, careful: bool) -> Result<Times, String> {
    let rust_of = |p: &Path| std::fs::read(p.with_extension("rs")).ok();
    let unchanged = programs.before.as_ref().is_some_and(|b| rust_of(&b.path) == rust_of(&programs.new.path));
    let before = programs.before.as_ref().filter(|_| !unchanged);

    let mut all: Vec<(&str, &Program)> = vec![("Nozomi", &programs.new)];

    if let Some(tuned) = &programs.tuned {
        all.push(("Nozomi (tuned)", tuned));
    }

    if let Some(wrapping) = &programs.wrapping {
        all.push(("Nozomi (wrapping +%)", wrapping));
    }

    if let Some(before) = before {
        all.push(("before", before));
    }

    for rival in &programs.rivals {
        all.push((rival.library.as_str(), &rival.program));
    }

    // In the middle, so that an unfair place in the order shows too.
    let itself = careful.then_some(all.len().div_ceil(2));

    if let Some(place) = itself {
        all.insert(place, ("Nozomi (itself)", &programs.new));
    }

    let (output_sha256, warm_up) = same_output(&all)?;
    let round_time: Duration = warm_up.iter().sum();
    let slow: Vec<bool> = warm_up.iter().map(|time| *time > SLOW).collect();
    let (time, least) = if careful { (CAREFUL_TIME, CAREFUL_ROUNDS) } else { (TIME, MIN_ROUNDS) };
    let raw_count = (time.as_secs_f64() / round_time.as_secs_f64().max(1e-6)) as usize;
    let clamped = raw_count.clamp(least, MAX_ROUNDS);
    let mut schedule = abba_schedule(all.len(), clamped);
    leave_out_slow(&mut schedule, &slow);
    let rounds = schedule.len();
    let mut runs: Vec<Runs> = all.iter().map(|_| Runs { bytes: programs.bytes, ..Runs::default() }).collect();

    let start = Moment::now();

    for order in &schedule {
        for &idx in order {
            let (time, memory, _) = once(all[idx].1)?;
            // As exact as the result file has it.
            runs[idx].seconds.push(time.as_micros().max(1) as f64 / 1e6);
            runs[idx].memory = runs[idx].memory.max(memory);
        }
    }

    // As exact as the result file has it.
    let busy = start.and_then(|start| start.used_by_others()).map(|part| (part * 1e4).round() / 1e4);

    if careful {
        for ((_, program), runs) in all.iter().zip(&mut runs) {
            runs.size = program.size;
            runs.instructions = instructions(program);
        }
    }

    let itself = itself.map(|place| runs.remove(place));
    let mut iter = runs.into_iter();
    let new = iter.next().unwrap();
    let tuned = programs.tuned.as_ref().and_then(|_| iter.next());
    let wrapping = programs.wrapping.as_ref().and_then(|_| iter.next());
    let before = before.and_then(|_| iter.next());
    let rivals = programs.rivals.iter().map(|r| r.library.clone()).zip(iter).collect();

    Ok(Times {
        new,
        itself,
        busy,
        tuned,
        wrapping,
        before,
        unchanged,
        rivals,
        missing_rivals: programs.missing_rivals.clone(),
        output_sha256,
        rounds,
    })
}

/// Runs each program once. All have to print the same, and this is its SHA-256. The
/// second one is how long each took.
pub fn same_output(programs: &[(&str, &Program)]) -> Result<(String, Vec<Duration>), String> {
    let mut expected: Option<(String, Vec<u8>)> = None;
    let mut times = Vec::new();

    for (label, program) in programs {
        let (time, _, output) = once(program)?;
        times.push(time);
        let output = match &program.place {
            Some((_, same)) => same(output),
            None => output,
        };
        let digest = sha256(&output);

        match &expected {
            None => expected = Some((digest, output)),
            Some((want_hash, want_bytes)) if *want_hash != digest || *want_bytes != output => {
                return Err(format!(
                    "prints something else than {label} (sha256 {} != {})",
                    &digest[..12],
                    &want_hash[..12]
                ));
            }
            _ => {}
        }
    }

    Ok((expected.map(|(hash, _)| hash).unwrap_or_default(), times))
}

/// One run: how long it took, peak RSS in bytes, and what it printed.
pub fn once(program: &Program) -> Result<(Duration, u64, Vec<u8>), String> {
    let mut command = Command::new(&program.path);
    command.args(&program.args).stdin(Stdio::null()).stdout(Stdio::piped());
    program.settle(&mut command);
    let start = Instant::now();
    let mut child = command.spawn().map_err(|e| format!("cannot run {program}: {e}"))?;
    let mut output = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut output).map_err(|e| e.to_string())?;
    let (ok, memory) = wait(child)?;
    let time = start.elapsed();

    if !ok {
        return Err(format!("{program} failed"));
    }

    Ok((time, memory, output))
}

/// How many instructions of the processor a program takes, without those of the
/// system. That hardly changes from run to run, so one is enough.
#[cfg(target_os = "linux")]
fn instructions(program: &Program) -> Option<u64> {
    let work = nozomi_compiler::disk::Work::new("perf");
    std::fs::create_dir_all(&work.folder).ok()?;
    let counts = work.folder.join("counts");
    let mut perf = Command::new("perf");
    perf.args(["stat", "-x,", "-e", "instructions:u", "-o"]).arg(&counts).arg("--");
    perf.arg(&program.path).args(&program.args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    program.settle(&mut perf);
    let worked = perf.status().is_ok_and(|status| status.success());
    let text = std::fs::read_to_string(&counts);
    worked.then(|| counted(&text.ok()?))?
}

#[cfg(not(target_os = "linux"))]
fn instructions(_: &Program) -> Option<u64> {
    None
}

/// The sum of the lines that `perf stat -x,` writes: a processor with two kinds
/// of cores has one for each. A line without a number wasn't counted.
#[cfg(any(target_os = "linux", test))]
fn counted(text: &str) -> Option<u64> {
    let lines = text.lines().filter(|l| l.contains("instructions"));
    lines.filter_map(|l| l.split(',').next()?.trim().parse::<u64>().ok()).reduce(|a, b| a + b)
}

/// The C `struct rusage` of 64-bit systems: two times of two words each, then
/// the memory, then 13 more counters.
#[repr(C)]
#[derive(Default)]
pub struct Usage {
    times: [i64; 4],
    memory: i64,
    rest: [i64; 13],
}

impl Usage {
    /// The time that processors worked for the program and for the system.
    pub fn seconds(&self) -> f64 {
        let [user, user_micros, system, system_micros] = self.times;
        // macOS fills only half of the word for the millionths.
        (user + system) as f64 + f64::from(user_micros as i32) / 1e6 + f64::from(system_micros as i32) / 1e6
    }
}

/// Waits for a program: did it succeed, and the most bytes of memory it had.
#[cfg(unix)]
pub fn wait(child: std::process::Child) -> Result<(bool, u64), String> {
    extern "C" {
        fn wait4(pid: i32, status: *mut i32, options: i32, usage: *mut Usage) -> i32;
    }
    let (mut status, mut usage) = (0, Usage::default());
    // SAFETY: both pointers are to values that live here, and nothing else waits
    // for this child.
    let pid = unsafe { wait4(child.id() as i32, &mut status, 0, &mut usage) };

    if pid < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }

    let unit = if cfg!(target_os = "macos") { 1 } else { 1024 };
    Ok((status == 0, usage.memory as u64 * unit))
}

#[cfg(not(unix))]
pub fn wait(mut child: std::process::Child) -> Result<(bool, u64), String> {
    Ok((child.wait().map_err(|e| e.to_string())?.success(), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(ms: &[f64]) -> Runs {
        Runs { seconds: ms.iter().map(|m| m / 1000.0).collect(), ..Runs::default() }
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
        let times = Times {
            new: with(100.0, 106_000_000),
            itself: None,
            busy: None,
            tuned: None,
            wrapping: None,
            before: None,
            unchanged: false,
            rivals,
            missing_rivals: vec![],
            output_sha256: "0".repeat(64),
            rounds: 6,
        };
        let row = times.row(false);
        assert!(row.contains("2.00x fast") && row.ends_with("106.0 MB   53.0 MB  2.00x"), "{row}");
        assert!(times.against(&times.rivals[0].1).ends_with(" 10.0 MB  10.60x"));

        let alone = Times {
            new: with(100.0, 106_000_000),
            itself: None,
            busy: None,
            tuned: None,
            wrapping: None,
            before: None,
            unchanged: false,
            rivals: vec![],
            missing_rivals: vec![],
            output_sha256: "0".repeat(64),
            rounds: 6,
        };
        assert!(alone.row(false).ends_with("106.0 MB  -"), "{}", alone.row(false));
    }

    #[test]
    fn a_row_says_that_a_difference_was_luck() {
        let times = Times {
            new: runs(&[112.0, 112.0]),
            itself: None,
            busy: None,
            tuned: None,
            wrapping: None,
            before: Some(runs(&[100.0, 100.0])),
            unchanged: false,
            rivals: vec![],
            missing_rivals: vec![],
            output_sha256: "0".repeat(64),
            rounds: 6,
        };
        assert!(times.row(false).contains("1.12x slower  "), "{}", times.row(false));
        assert!(times.row(true).contains("1.12x slower, luck"), "{}", times.row(true));
    }

    #[test]
    fn abba_schedule_alternates_forward_and_reverse_in_even_rounds() {
        let sched = abba_schedule(3, 5);
        assert_eq!(sched.len(), 6);
        assert_eq!(sched[0], vec![0, 1, 2]);
        assert_eq!(sched[1], vec![2, 1, 0]);
        assert_eq!(sched[2], vec![0, 1, 2]);
        assert_eq!(sched[3], vec![2, 1, 0]);
        assert_eq!(sched[4], vec![0, 1, 2]);
        assert_eq!(sched[5], vec![2, 1, 0]);
    }

    #[test]
    fn a_slow_program_runs_only_a_few_times() {
        let mut schedule = abba_schedule(3, 20);
        leave_out_slow(&mut schedule, &[false, true, false]);
        let runs = |program| schedule.iter().flatten().filter(|at| **at == program).count();
        assert_eq!([runs(0), runs(1), runs(2)], [20, SLOW_ROUNDS, 20]);
        assert_eq!(schedule[SLOW_ROUNDS + 1], [2, 0]);
    }

    #[test]
    fn median_p95_and_check_tax_are_accurate() {
        let sample = runs(&[10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0]);
        assert!((sample.median() * 1000.0 - 55.0).abs() < 1e-6);
        assert!((sample.p95() * 1000.0 - 100.0).abs() < 1e-6);

        let times = Times {
            new: runs(&[115.0, 115.0]),
            itself: None,
            busy: None,
            tuned: None,
            wrapping: Some(runs(&[100.0, 100.0])),
            before: None,
            unchanged: false,
            rivals: vec![("Rust".into(), runs(&[100.0, 100.0]))],
            missing_rivals: vec![],
            output_sha256: "a".repeat(64),
            rounds: 6,
        };
        let tax = times.check_tax().unwrap();
        assert!((tax - 0.15).abs() < 1e-6);
        assert!(times.row(false).contains("+15.0%"), "{}", times.row(false));
        assert_eq!(times.gap_above_goal(), Some(("Rust", 1.15)));
        assert_eq!(times.verdict(&times.rivals[0].1), "slower");
    }

    #[test]
    fn noise_is_neither_a_win_nor_a_loss() {
        // The typical run of both is 30% from its fastest.
        let times = |new: f64| Times {
            new: runs(&[new / 1.3, new, new]),
            itself: None,
            busy: None,
            tuned: None,
            wrapping: Some(runs(&[100.0 / 1.3, 100.0, 100.0])),
            before: None,
            unchanged: false,
            rivals: vec![("Rust".into(), runs(&[100.0 / 1.3, 100.0, 100.0]))],
            missing_rivals: vec![],
            output_sha256: "a".repeat(64),
            rounds: 6,
        };

        for close in [80.0, 120.0] {
            let times = times(close);
            assert_eq!(times.verdict(&times.rivals[0].1), "no clear difference");
            assert_eq!(times.gap_above_goal(), None);
            assert_eq!(times.check_tax_text().unwrap(), "unclear");
        }

        let (fast, slow) = (times(50.0), times(200.0));
        assert_eq!(fast.verdict(&fast.rivals[0].1), "faster");
        assert_eq!(slow.verdict(&slow.rivals[0].1), "slower");
        assert_eq!(slow.check_tax_text().unwrap(), "+100.0%");
    }

    #[test]
    fn a_program_is_shown_without_its_folders() {
        let program = Program::shared(
            "/home/someone/target/bench/rivals".into(),
            vec!["log_search".into(), "/home/someone/target/bench/inputs/log.txt".into()],
        );
        assert_eq!(program.to_string(), "rivals log_search log.txt");
    }

    #[test]
    fn a_range_shows_how_sure_a_ratio_is() {
        let around = |ms: f64, spread: f64| {
            runs(&[1.0, -0.8, 0.6, -0.4, 0.2, 0.0, -0.2, 0.4, -0.6, 0.8].map(|x| ms * (1.0 + x * spread)))
        };
        let (low, high) = around(200.0, 0.01).ratio_range(&around(100.0, 0.01));
        assert!(1.97 < low && low < 2.0 && 2.0 < high && high < 2.03, "{low} {high}");
        assert_eq!((low, high), around(200.0, 0.01).ratio_range(&around(100.0, 0.01)));

        let (low, high) = around(105.0, 0.3).ratio_range(&around(100.0, 0.3));
        assert!(low < 0.95 && high > 1.15, "{low} {high}");
        assert_eq!(around(105.0, 0.3).verdict(&around(100.0, 0.3)), Verdict::Same);
        assert_eq!(around(105.0, 0.01).verdict(&around(100.0, 0.01)), Verdict::Worse);
        assert_eq!(around(100.0, 0.01).verdict(&around(105.0, 0.01)), Verdict::Better);
        // Steady, but too small to matter.
        assert_eq!(around(102.0, 0.001).verdict(&around(100.0, 0.001)), Verdict::Same);
    }

    #[test]
    fn instructions_are_read_from_perf() {
        let one = "# started on Sat Dec 26\n\n12345,,instructions:u,1000,100.00,,\n";
        let two = "100,,cpu_atom/instructions:u/,5,50.00,,\n20,,cpu_core/instructions:u/,5,50.00,,\n";
        assert_eq!(counted(one), Some(12345));
        assert_eq!(counted(two), Some(120));
        assert_eq!(counted("<not supported>,,instructions:u,0,100.00,,\n"), None);
    }
}
