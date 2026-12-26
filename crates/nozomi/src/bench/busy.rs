//! How much of the computer other programs use while a benchmark is timed.

use super::measure::Usage;
use std::time::Instant;

/// The processors count their work in hundredths of a second, on macOS and on
/// Linux.
const TICKS: f64 = 100.0;

/// What all the processors have done so far, and what of it was for us.
pub struct Moment {
    at: Instant,
    ticks: u32,
    ours: f64,
}

impl Moment {
    /// Nothing, on a system that doesn't say it.
    pub fn now() -> Option<Moment> {
        Some(Moment { at: Instant::now(), ticks: ticks()?, ours: ours()? })
    }

    /// The part of all processors that others used since then, from 0 to 1.
    pub fn used_by_others(&self) -> Option<f64> {
        let now = Moment::now()?;
        let processors = std::thread::available_parallelism().ok()?.get() as f64;
        let all = f64::from(now.ticks.wrapping_sub(self.ticks)) / TICKS;
        let could = (now.at - self.at).as_secs_f64() * processors;
        Some(((all - (now.ours - self.ours)) / could).clamp(0.0, 1.0))
    }
}

/// The name of the program that works the most, except this one.
pub fn busiest() -> Option<String> {
    let out = std::process::Command::new("ps").args(["-Ao", "pcpu=,pid=,comm="]).output().ok()?;
    first_of(&String::from_utf8_lossy(&out.stdout), std::process::id())
}

fn first_of(list: &str, own: u32) -> Option<String> {
    let programs = list.lines().filter_map(|line| {
        let (used, rest) = line.trim().split_once(' ')?;
        let (id, path) = rest.trim().split_once(' ')?;
        let used: f64 = used.replace(',', ".").parse().ok()?;
        (id.parse() != Ok(own)).then(|| (used, path.trim().rsplit('/').next().unwrap_or(path)))
    });
    programs.max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, name)| name.to_string())
}

/// Seconds of work by this program and all that it started.
#[cfg(unix)]
fn ours() -> Option<f64> {
    extern "C" {
        fn getrusage(who: i32, usage: *mut Usage) -> i32;
    }
    let (own, children) = (0, -1);
    let mut sum = 0.0;

    for who in [own, children] {
        let mut usage = Usage::default();
        // SAFETY: the pointer is to a value that lives here.
        (unsafe { getrusage(who, &mut usage) } == 0).then_some(())?;
        sum += usage.seconds();
    }

    Some(sum)
}

#[cfg(not(unix))]
fn ours() -> Option<f64> {
    None
}

#[cfg(target_os = "macos")]
fn ticks() -> Option<u32> {
    extern "C" {
        fn mach_host_self() -> u32;
        fn host_statistics(host: u32, what: i32, out: *mut u32, count: *mut u32) -> i32;
    }
    const PROCESSOR_LOAD: i32 = 3;
    let (mut out, mut count) = ([0u32; 4], 4);
    // SAFETY: `out` has room for the four numbers that `count` promises.
    let result = unsafe { host_statistics(mach_host_self(), PROCESSOR_LOAD, out.as_mut_ptr(), &mut count) };
    let [user, system, _idle, nice] = out;
    (result == 0).then(|| user.wrapping_add(system).wrapping_add(nice))
}

#[cfg(target_os = "linux")]
fn ticks() -> Option<u32> {
    linux_ticks(&std::fs::read_to_string("/proc/stat").ok()?)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn ticks() -> Option<u32> {
    None
}

/// `cpu user nice system idle iowait irq softirq steal …`: all but the two in
/// which nothing was done.
#[cfg(any(target_os = "linux", test))]
fn linux_ticks(stat: &str) -> Option<u32> {
    let line = stat.lines().next()?.strip_prefix("cpu ")?;
    let all: Vec<u64> = line.split_whitespace().take(8).filter_map(|n| n.parse().ok()).collect();
    let [user, nice, system, _idle, _waiting, rest @ ..] = all.as_slice() else { return None };
    Some((user + nice + system + rest.iter().sum::<u64>()) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_counts_all_but_waiting() {
        let stat = "cpu  100 20 30 5000 700 4 5 6 90 0\ncpu0 1 1 1 1 1 1 1 1 0 0\n";
        assert_eq!(linux_ticks(stat), Some(165));
        assert_eq!(linux_ticks("intr 5"), None);
    }

    #[test]
    fn the_busiest_program_is_another_one() {
        let list = "  0.5     1 /sbin/launchd\n 99.0    42 /bin/nozomi\n 31.2   300 /Apps/Photo Tool.app/Photo Tool\n";
        assert_eq!(first_of(list, 42).as_deref(), Some("Photo Tool"));
        assert_eq!(first_of("%CPU\n", 42), None);
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        assert!(busiest().is_some());
    }

    #[test]
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn our_own_work_is_not_that_of_others() {
        let start = Moment::now().unwrap();
        let mut n = 0u64;

        while start.at.elapsed().as_millis() < 300 {
            n = std::hint::black_box(n + 1);
        }

        let ours = ours().unwrap() - start.ours;
        assert!(ours > 0.05, "{ours}");
        assert!((0.0..=1.0).contains(&start.used_by_others().unwrap()));
    }
}
