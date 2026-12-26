//! Running and timing benchmark programs: warm-up, SHA-256 output parity,
//! ABBA interleaved runs, median, p95, peak RSS, and check-tax comparison.

use super::sha256::sha256;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long to measure each benchmark together with its rivals, and how many
/// ABBA rounds to run (always even, so every AB pass has a matching BA pass).
const TIME: Duration = Duration::from_millis(2500);
const MIN_ROUNDS: usize = 6;
const MAX_ROUNDS: usize = 40;
/// A smaller difference than this is never reported against a prior run.
const SMALL: f64 = 0.03;
/// How much slower than the best rival a program may be without flagging a gap.
pub const GOAL: f64 = 1.10;

pub struct Programs {
    pub new: Program,
    pub tuned: Option<Program>,
    pub wrapping: Option<Program>,
    pub before: Option<Program>,
    pub rivals: Vec<Rival>,
    pub missing_rivals: Vec<String>,
}

#[derive(Clone)]
pub struct Program {
    pub path: PathBuf,
    pub args: Vec<String>,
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
    pub seconds: Vec<f64>,
    pub memory: u64,
}

impl Runs {
    /// The fastest run is the one that was disturbed least.
    pub fn best(&self) -> f64 {
        self.seconds.iter().copied().fold(f64::INFINITY, f64::min)
    }

    pub fn median(&self) -> f64 {
        let mut all = self.seconds.clone();
        all.sort_by(f64::total_cmp);
        let mid = all.len() / 2;

        if all.len() % 2 == 1 {
            all[mid]
        } else {
            (all[mid - 1] + all[mid]) * 0.5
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

pub struct Times {
    pub new: Runs,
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

/// Whether two medians are further apart than the noise of both.
fn clear(a: &Runs, b: &Runs) -> bool {
    let ratio = a.median() / b.median();
    ratio.max(1.0 / ratio) > 1.0 + SMALL.max(a.noise()).max(b.noise())
}

/// ABBA execution schedule: alternates forward (`0..count`) and reverse
/// (`(0..count).rev()`) passes so linear thermal or load drift cancels out.
pub fn abba_schedule(count: usize, rounds: usize) -> Vec<Vec<usize>> {
    let even_rounds = rounds + (rounds % 2);
    (0..even_rounds)
        .map(|round| if round % 2 == 0 { (0..count).collect() } else { (0..count).rev().collect() })
        .collect()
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
        let clear = clear(&self.new, self.wrapping.as_ref()?);
        Some(if clear { format!("{:+.1}%", self.check_tax()? * 100.0) } else { "unclear".into() })
    }

    /// Whether the difference with a rival is more than noise.
    pub fn is_clear(&self, rival: &Runs) -> bool {
        clear(&self.new, rival)
    }

    /// How Nozomi did against a rival, in words.
    pub fn verdict(&self, rival: &Runs) -> &'static str {
        let ratio = self.new.median() / rival.median();

        if !self.is_clear(rival) {
            "no clear difference"
        } else if ratio < 1.0 {
            "faster"
        } else if ratio <= GOAL {
            "at most 10% slower"
        } else {
            "slower"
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
        format!("{med:>7.1} ms  {p95:>7.1} ms  {noise:>5.1}%  {ratio:.2}x  {}", self.memory_against(rival))
    }

    /// A rival's memory, and how many times more Nozomi has. It is empty where
    /// memory isn't measured.
    pub fn memory_against(&self, rival: &Runs) -> String {
        if rival.memory == 0 {
            return String::new();
        }

        format!("{}  {:.2}x", megabytes(rival.memory), self.new.memory as f64 / rival.memory as f64)
    }

    pub fn row(&self) -> String {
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
            let ratio = self.new.median() / runs.median();
            let color = if ratio > GOAL { 31 } else { 0 };
            self::painted(color, format!("{:<24}", format!("{ratio:.2}x {library}")))
        });

        let tax = format!("{:>9}", self.check_tax_text().unwrap_or("-".into()));

        let (med, p95, noise) = (self.new.median() * 1000.0, self.new.p95() * 1000.0, self.new.noise() * 100.0);
        let rival_memory = self.best_rival().map_or("-".into(), |(_, runs)| self.memory_against(runs));
        format!(
            "{med:>6.1} ms  {p95:>6.1} ms  {noise:>5.1}%  {before} {rival} {tax}  {}  {rival_memory}",
            megabytes(self.new.memory)
        )
    }
}

pub fn measure(programs: &Programs) -> Result<Times, String> {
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

    // Warm-up pass: run every program once and enforce SHA-256 + byte-level output parity.
    let mut expected: Option<(String, Vec<u8>)> = None;
    let mut round_time = Duration::ZERO;

    for (label, program) in &all {
        let (time, _, output) = once(program)?;
        round_time += time;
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

    let output_sha256 = expected.map(|(h, _)| h).unwrap_or_default();
    let raw_count = (TIME.as_secs_f64() / round_time.as_secs_f64().max(1e-6)) as usize;
    let clamped = raw_count.clamp(MIN_ROUNDS, MAX_ROUNDS);
    let schedule = abba_schedule(all.len(), clamped);
    let rounds = schedule.len();
    let mut runs: Vec<Runs> = all.iter().map(|_| Runs::default()).collect();

    for order in &schedule {
        for &idx in order {
            let (time, memory, _) = once(all[idx].1)?;
            runs[idx].seconds.push(time.as_secs_f64());
            runs[idx].memory = runs[idx].memory.max(memory);
        }
    }

    let mut iter = runs.into_iter();
    let new = iter.next().unwrap();
    let tuned = programs.tuned.as_ref().and_then(|_| iter.next());
    let wrapping = programs.wrapping.as_ref().and_then(|_| iter.next());
    let before = before.and_then(|_| iter.next());
    let rivals = programs.rivals.iter().map(|r| r.library.clone()).zip(iter).collect();

    Ok(Times {
        new,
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

/// One run: how long it took, peak RSS in bytes, and what it printed.
fn once(program: &Program) -> Result<(Duration, u64, Vec<u8>), String> {
    let start = Instant::now();
    let mut child = Command::new(&program.path)
        .args(&program.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    let mut output = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut output).map_err(|e| e.to_string())?;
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
        return Err(std::io::Error::last_os_error().to_string());
    }

    let unit = if cfg!(target_os = "macos") { 1 } else { 1024 };
    Ok((status == 0, usage.memory as u64 * unit))
}

#[cfg(not(unix))]
fn wait(mut child: std::process::Child) -> Result<(bool, u64), String> {
    Ok((child.wait().map_err(|e| e.to_string())?.success(), 0))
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
        let times = Times {
            new: with(100.0, 106_000_000),
            tuned: None,
            wrapping: None,
            before: None,
            unchanged: false,
            rivals,
            missing_rivals: vec![],
            output_sha256: "0".repeat(64),
            rounds: 6,
        };
        let row = times.row();
        assert!(row.contains("2.00x fast") && row.ends_with("106.0 MB   53.0 MB  2.00x"), "{row}");
        assert!(times.against(&times.rivals[0].1).ends_with(" 10.0 MB  10.60x"));

        let alone = Times {
            new: with(100.0, 106_000_000),
            tuned: None,
            wrapping: None,
            before: None,
            unchanged: false,
            rivals: vec![],
            missing_rivals: vec![],
            output_sha256: "0".repeat(64),
            rounds: 6,
        };
        assert!(alone.row().ends_with("106.0 MB  -"), "{}", alone.row());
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
    fn median_p95_and_check_tax_are_accurate() {
        let sample = runs(&[10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0]);
        assert!((sample.median() * 1000.0 - 55.0).abs() < 1e-6);
        assert!((sample.p95() * 1000.0 - 100.0).abs() < 1e-6);

        let times = Times {
            new: runs(&[115.0, 115.0]),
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
        assert!(times.row().contains("+15.0%"), "{}", times.row());
        assert_eq!(times.gap_above_goal(), Some(("Rust", 1.15)));
        assert_eq!(times.verdict(&times.rivals[0].1), "slower");
    }

    #[test]
    fn noise_is_neither_a_win_nor_a_loss() {
        // The typical run of both is 30% from its fastest.
        let times = |new: f64| Times {
            new: runs(&[new / 1.3, new, new]),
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
        let program = Program {
            path: "/home/someone/target/bench/rivals".into(),
            args: vec!["log_search".into(), "/home/someone/target/bench/inputs/log.txt".into()],
        };
        assert_eq!(program.to_string(), "rivals log_search log.txt");
    }
}
