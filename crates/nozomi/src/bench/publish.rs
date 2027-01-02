//! `nozomi bench --publish`: which runs are good enough for others to read, the
//! files that keep them, and the page that is written from the newest one.

use super::again::Reason;
use super::compile::{Builds, Built};
use super::groups::{self, Kind};
use super::languages::is_plain;
use super::measure::{Runs, Times, Verdict};
use super::page;
use super::report::{self, Commands, Entry, Hardware, Report, Unit};
use nozomi_compiler::git::git_here;
use nozomi_compiler::json::{self, Json};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const RESULTS: &str = "benches/results";
const PAGE: &str = "benches/RESULTS.md";
const CHARTS: &str = "benches/charts";

/// How much of the processors other programs may use while a benchmark is timed.
pub const BUSY: f64 = 0.10;

const NOT_COMMITTED: &str =
    "There are changes that aren't committed, so nobody else can run the same. Commit them first.";
const NO_COMMIT: &str = "This folder has no commit in git, so nobody else can run the same.";

/// Why nobody should trust a run. A good one has no reasons.
pub fn problems(report: &Report) -> Vec<String> {
    let mut all = Vec::new();

    if report.commit.is_none() {
        all.push(NO_COMMIT.to_string());
    } else if report.uncommitted_changes {
        all.push(NOT_COMMITTED.to_string());
    }

    let good: Vec<(&str, &Times)> =
        report.entries.iter().filter_map(|e| Some((e.name.as_str(), e.times.as_ref().ok()?))).collect();

    for entry in &report.entries {
        let Ok(times) = &entry.times else { continue };
        let name = &entry.name;

        // These have a group of their own, and anybody can see which tool it was.
        if let Some(commands) = &entry.commands {
            if let Some((tool, _)) = times.rivals.iter().find(|r| commands.of(&r.0).is_none()) {
                all.push(format!("`{name}` was raced against `{tool}`, and doesn't say how."));
            }

            continue;
        }

        let libraries = || times.rivals.iter().map(|r| &r.0).chain(&times.missing_rivals).filter(|r| !is_plain(r));

        if let Some(tool) = libraries().find(|rival| groups::kind(name, rival) == Kind::Tool) {
            all.push(format!("`{name}` was raced against `{tool}`, a whole tool that does far more."));
        } else if let Some(library) = libraries().next().filter(|_| report.hardware.libraries.is_empty()) {
            all.push(format!("`{name}` was raced against `{library}`, and nothing says which version it was."));
        }
    }

    let failed = report.entries.iter().filter(|e| e.times.is_err());
    all.extend(failed.map(|e| format!("`{}` didn't run to its end.", e.name)));
    // The size of a program doesn't depend on the run.
    let sizes = report.entries.iter().filter(|e| e.unit == Unit::Size).map(|e| e.name.as_str()).collect::<Vec<_>>();
    let timed = || good.iter().filter(|g| !sizes.contains(&g.0));

    if timed().any(|(_, times)| times.busy.is_none()) {
        all.push("This system doesn't say how busy the computer was.".into());
    }

    // One line is enough: the worst.
    let worst = timed().max_by(|a, b| a.1.busy.partial_cmp(&b.1.busy).unwrap());
    all.extend(worst.and_then(|(name, times)| too_busy(name, times.busy)));
    all.extend(report.builds.iter().find_map(|builds| Some(spoiled_builds(builds)?.1)));

    for (name, times) in timed() {
        match &times.itself {
            None => all.push(format!("`{name}` wasn't raced against itself.")),
            Some(itself) => all.extend(too_noisy(name, times, itself)),
        }
    }

    all
}

/// Why these times can't be published. The rivals have no say in it.
pub fn spoiled(name: &str, times: &Times) -> Option<(Reason, String)> {
    let busy = || Some((Reason::Busy, too_busy(name, times.busy)?));
    let noisy = || Some((Reason::AgainstItself, too_noisy(name, times, times.itself.as_ref()?)?));
    busy().or_else(noisy)
}

/// The same for how long it took to build a program.
pub fn spoiled_builds(builds: &Builds) -> Option<(Reason, String)> {
    Some((Reason::Busy, too_busy(&format!("--compile {}", builds.lines), builds.busy)?))
}

pub fn percent(part: f64) -> String {
    format!("{:.0}% of the processors", part * 100.0)
}

fn too_busy(name: &str, busy: Option<f64>) -> Option<String> {
    let busy = busy.filter(|busy| *busy > BUSY)?;
    Some(format!(
        "The computer was busy: other programs used {} while `{name}` was timed, and {:.0}% is the most that is allowed.",
        percent(busy),
        BUSY * 100.0
    ))
}

fn too_noisy(name: &str, times: &Times, itself: &Runs) -> Option<String> {
    let ratio = times.new.median() / itself.median();
    (times.new.verdict(itself) != Verdict::Same).then(|| {
        format!(
            "`{name}` was raced against itself, and one of the two took {:.2}x as long. So the computer was too \
             noisy, and the other differences could be noise too.",
            ratio.max(1.0 / ratio)
        )
    })
}

/// Finds out before the long wait what would be wrong after it.
pub fn check_first() -> Result<(), String> {
    let (commit, changes) = commit();

    if commit.is_none() {
        return Err(NO_COMMIT.into());
    }

    if changes {
        return Err(NOT_COMMITTED.into());
    }

    Ok(())
}

/// The commit of this folder, and whether something in it was changed since. What
/// `--publish` writes doesn't count.
pub fn commit() -> (Option<String>, bool) {
    let git = |args: &[&str]| {
        let out = git_here().args(args).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let own = [RESULTS, PAGE, CHARTS].map(|path| format!(":(exclude){path}"));
    let status = git(&["status", "--porcelain", "--", ".", &own[0], &own[1], &own[2]]);
    (git(&["rev-parse", "--verify", "--quiet", "HEAD"]), status.is_some_and(|s| !s.is_empty()))
}

/// The time in UTC, such as `2026-01-02T03:04:05Z`.
pub fn now() -> String {
    date(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs()))
}

fn date(seconds: u64) -> String {
    let (mut days, time) = (seconds / 86400, seconds % 86400);
    let mut year = 1970;
    let leap = |year: u64| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);

    while days >= 365 + leap(year) as u64 {
        days -= 365 + leap(year) as u64;
        year += 1;
    }

    let mut month = 1;

    for length in [31, 28 + leap(year) as u64, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < length {
            break;
        }

        days -= length;
        month += 1;
    }

    format!("{year}-{month:02}-{:02}T{:02}:{:02}:{:02}Z", days + 1, time / 3600, time / 60 % 60, time % 60)
}

/// Keeps a good run as a file of its own.
pub fn keep(report: &Report) -> Result<PathBuf, String> {
    let folder = Path::new(RESULTS).join(&report.nozomi_version);
    let (day, time) = report.measured.split_once('T').ok_or("the run has no date")?;
    let file = folder.join(format!("{day}-{}.json", time[..5].replace(':', "")));
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    std::fs::write(&file, report::render_json(report)).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Writes the page and its charts from the newest result file.
pub fn write_page() -> Result<PathBuf, String> {
    let (file, report) = newest()?;
    let problems = problems(&report);

    if !problems.is_empty() {
        return Err(format!("{} can't become a page:\n{}", file.display(), list(&problems)));
    }

    let link = file.strip_prefix("benches").unwrap_or(&file).to_string_lossy().replace('\\', "/");
    let page = page::write(&report, &link);
    let error = |e: std::io::Error| format!("cannot write the page: {e}");
    std::fs::create_dir_all(CHARTS).map_err(error)?;

    // A benchmark that is gone has no chart.
    for old in files(Path::new(CHARTS), "svg") {
        if !page.charts.iter().any(|(name, _)| old.file_name().is_some_and(|n| n == name.as_str())) {
            std::fs::remove_file(old).map_err(error)?;
        }
    }

    for (name, svg) in &page.charts {
        std::fs::write(Path::new(CHARTS).join(name), svg).map_err(error)?;
    }

    std::fs::write(PAGE, page.markdown).map_err(error)?;
    Ok(PAGE.into())
}

pub fn list(problems: &[String]) -> String {
    problems.iter().map(|p| format!("  - {p}")).collect::<Vec<_>>().join("\n")
}

fn files(folder: &Path, kind: &str) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().filter_map(|e| Some(e.ok()?.path()));
    entries.filter(|p| p.extension().is_some_and(|e| e == kind)).collect()
}

fn newest() -> Result<(PathBuf, Report), String> {
    let versions = std::fs::read_dir(RESULTS).into_iter().flatten().filter_map(|e| Some(e.ok()?.path()));
    let mut all = Vec::new();

    for file in versions.flat_map(|folder| files(&folder, "json")) {
        let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let report = json::parse(&text).and_then(|json| read(&json));
        all.push((
            file.clone(),
            report.ok_or_else(|| format!("{} isn't a result file of this version", file.display()))?,
        ));
    }

    all.into_iter()
        .max_by(|a, b| (&a.1.measured, &a.0).cmp(&(&b.1.measured, &b.0)))
        .ok_or(format!("there is no result file in `{RESULTS}`: `nozomi bench --publish` measures and writes one"))
}

// ---- reading a result file

pub fn read(json: &Json) -> Option<Report> {
    if json.get("schema_version")?.i64()? != report::SCHEMA {
        return None;
    }

    let hardware = json.get("hardware")?;
    let text = |json: &Json, key: &str| Some(json.get(key)?.str()?.to_string());
    let texts = |json: &Json| -> Option<Vec<(String, String)>> {
        json.clone().fields().into_iter().map(|(k, v)| Some((k, v.str()?.to_string()))).collect()
    };
    Some(Report {
        nozomi_version: text(json, "nozomi_version")?,
        measured: text(json, "measured")?,
        commit: json.get("commit")?.str().map(String::from),
        uncommitted_changes: json.get("uncommitted_changes")?.is_true(),
        built_with: texts(json.get("built_with")?)?,
        tuned_flags: json.get("tuned_flags")?.items().iter().filter_map(|f| Some(f.str()?.to_string())).collect(),
        tuned_available: json.get("tuned_available")?.is_true(),
        hardware: Hardware {
            os: text(hardware, "os")?,
            os_version: text(hardware, "os_version")?,
            arch: text(hardware, "arch")?,
            cpu: text(hardware, "cpu")?,
            cores: hardware.get("cores")?.usize()?,
            memory_bytes: hardware.get("memory_bytes")?.usize()? as u64,
            tools: texts(hardware.get("tools")?)?,
            libraries: texts(hardware.get("libraries")?)?,
        },
        entries: json.get("benchmarks")?.items().iter().map(read_entry).collect::<Option<_>>()?,
        // Older runs have none.
        builds: json.get("builds").map_or(&[][..], Json::items).iter().map(read_builds).collect::<Option<_>>()?,
    })
}

fn read_reasons(json: &Json) -> Option<Vec<Reason>> {
    let all = json.get("measured_again").map_or(&[][..], Json::items);
    all.iter().map(|reason| Reason::named(reason.str()?)).collect()
}

fn read_builds(json: &Json) -> Option<Builds> {
    let read = |(command, json): (String, Json)| {
        let runs = |key: &str| read_runs(json.get(key)?, Unit::Time);
        Some(Built {
            command,
            language: json.get("language")?.str()?.into(),
            first: runs("first")?,
            again: runs("change")?,
        })
    };
    Some(Builds {
        lines: json.get("lines")?.usize()?,
        busy: json.get("others_busy_pct").and_then(Json::number).map(|pct| pct / 100.0),
        measured_again: read_reasons(json)?,
        commands: json.get("commands")?.clone().fields().into_iter().map(read).collect::<Option<_>>()?,
    })
}

fn read_entry(json: &Json) -> Option<Entry> {
    let text = |key: &str| json.get(key).and_then(Json::str).map(String::from);
    let mut entry = Entry {
        name: text("name")?,
        group: text("group")?,
        title: text("title")?,
        caveats: text("caveats"),
        flagship: json.get("flagship")?.is_true(),
        unit: Unit::Time,
        times: Err(text("error").unwrap_or_default()),
        measured_again: read_reasons(json)?,
        commands: read_commands(json),
    };

    if text("status")? != "ok" {
        return Some(entry);
    }

    entry.unit = Unit::named(json.get("nozomi")?.get("unit")?.str()?)?;
    let mut rivals = Vec::new();
    let mut missing_rivals = Vec::new();

    for (name, rival) in json.get("rivals")?.clone().fields() {
        match rival.get("status")?.str()? {
            "ok" => rivals.push((name, read_runs(&rival, entry.unit)?)),
            _ => missing_rivals.push(name),
        }
    }

    let runs = |key: &str| json.get(key).and_then(|runs| read_runs(runs, entry.unit));
    entry.times = Ok(Times {
        new: runs("nozomi")?,
        itself: runs("itself"),
        busy: json.get("others_busy_pct").and_then(Json::number).map(|pct| pct / 100.0),
        tuned: runs("tuned"),
        wrapping: runs("wrapping"),
        before: None,
        unchanged: false,
        rivals,
        missing_rivals,
        output_sha256: text("sha256")?,
        rounds: json.get("rounds")?.usize()?,
    });
    Some(entry)
}

fn read_commands(json: &Json) -> Option<Commands> {
    let text = |json: &Json, key: &str| Some(json.get(key)?.str()?.to_string());
    let rivals = json.get("rivals")?.clone().fields().into_iter();
    Some(Commands {
        source: text(json, "source")?,
        lines: json.get("lines")?.usize()?,
        nozomi: text(json.get("nozomi")?, "command")?,
        rivals: rivals.filter_map(|(name, r)| Some((name, text(&r, "command")?, text(&r, "version")?))).collect(),
    })
}

fn read_runs(json: &Json, unit: Unit) -> Option<Runs> {
    let number = |key: &str| json.get(key).and_then(Json::usize).map(|n| n as u64);
    let samples: Vec<f64> = json.get("samples")?.items().iter().filter_map(Json::number).collect();
    let good = !samples.is_empty() && samples.iter().all(|s| *s > 0.0) && json.get("unit")?.str()? == unit.name();
    good.then(|| Runs {
        seconds: samples.iter().map(|s| s / unit.scale()).collect(),
        memory: number("peak_rss_bytes").unwrap_or(0),
        size: number("size_bytes"),
        stripped: number("stripped_bytes"),
        packed: number("gzip_bytes"),
        instructions: number("instructions"),
        bytes: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_become_a_date() {
        assert_eq!(date(0), "1970-01-01T00:00:00Z");
        assert_eq!(date(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(date(1_798_761_599), "2026-12-31T23:59:59Z");
    }

    #[test]
    fn times_of_a_busy_computer_can_not_be_published() {
        let runs = |ms: f64| Runs { seconds: vec![ms / 1000.0; 20], ..Runs::default() };
        let text = include_str!("../../tests/fixtures/bench/result.json");
        let mut report = read(&json::parse(text).unwrap()).unwrap();
        let times = report.entries[0].times.as_mut().unwrap();
        assert_eq!(spoiled("x", times), None);
        times.itself = Some(runs(20.0));
        assert!(matches!(spoiled("x", times), Some((Reason::AgainstItself, _))));
        times.busy = Some(0.2);
        assert!(matches!(spoiled("x", times), Some((Reason::Busy, _))));
        assert_eq!(spoiled_builds(&report.builds[0]), None);
        report.builds[0].busy = Some(0.2);
        assert!(matches!(spoiled_builds(&report.builds[0]), Some((Reason::Busy, _))));
    }

    #[test]
    fn the_page_says_how_often_a_benchmark_was_measured_again() {
        let text = include_str!("../../tests/fixtures/bench/result.json");
        let mut report = read(&json::parse(text).unwrap()).unwrap();
        let row = "| Measured again | 4 times: 3 because the computer was busy, 1 because Nozomi against itself \
                   showed a difference |";
        assert!(page::write(&report, "x.json").markdown.contains(row));
        report.builds.clear();
        report.entries[0].measured_again.truncate(1);
        let row = "| Measured again | once, because the computer was busy |";
        assert!(page::write(&report, "x.json").markdown.contains(row));
        report.entries[0].measured_again.clear();
        assert!(page::write(&report, "x.json").markdown.contains("| Measured again | never |"));
    }

    #[test]
    fn a_result_file_is_read_as_it_was_written() {
        let text = include_str!("../../tests/fixtures/bench/result.json");
        let report = read(&json::parse(text).unwrap()).unwrap();
        assert_eq!(report.entries[0].measured_again, [Reason::Busy, Reason::Busy, Reason::AgainstItself]);
        assert_eq!(problems(&report), Vec::<String>::new());
        let written = report::render_json(&report);
        let again = read(&json::parse(&written).unwrap()).unwrap();
        assert_eq!(report::render_json(&again), written);
        assert_eq!(page::write(&again, "x.json").markdown, page::write(&report, "x.json").markdown);
    }
}
