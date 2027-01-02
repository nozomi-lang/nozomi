//! The results as `report.json` and `report.md`, to be published. They say what
//! computer it was, but never its name, its user or a folder.

use super::again::Reason;
use super::compile::Builds;
use super::groups;
use super::inputs;
use super::languages::is_plain;
use super::measure::{Runs, Times, Verdict, GOAL};
use super::page;
use super::publish;
use nozomi_compiler::json::quoted;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// It goes up when a field of `report.json` gets another meaning or goes away.
/// `benches/METHOD.md` describes the file.
pub const SCHEMA: i64 = 2;

/// One run of `nozomi bench`.
pub struct Report {
    pub nozomi_version: String,
    /// The time in UTC.
    pub measured: String,
    pub commit: Option<String>,
    pub uncommitted_changes: bool,
    /// Each kind of program, and the command that builds it.
    pub built_with: Vec<(String, String)>,
    pub tuned_flags: Vec<String>,
    pub tuned_available: bool,
    pub hardware: Hardware,
    pub entries: Vec<Entry>,
    /// How long it took to build programs, in a run of all benchmarks.
    pub builds: Vec<Builds>,
}

/// What a race is about.
#[derive(Clone, Copy, PartialEq)]
pub enum Unit {
    Time,
    Size,
}

impl Unit {
    pub fn name(self) -> &'static str {
        match self {
            Unit::Time => "ms",
            Unit::Size => "bytes",
        }
    }

    pub fn named(name: &str) -> Option<Unit> {
        [Unit::Time, Unit::Size].into_iter().find(|u| u.name() == name)
    }

    /// How many of this unit one of `Runs::seconds` is.
    pub fn scale(self) -> f64 {
        match self {
            Unit::Time => 1000.0,
            Unit::Size => 1.0,
        }
    }

    pub fn show(self, value: f64) -> String {
        match self {
            Unit::Time if value < 0.01 => format!("{:.2} ms", value * 1000.0),
            Unit::Time => format!("{:.1} ms", value * 1000.0),
            Unit::Size if value < 1e6 => format!("{:.0} KB", value / 1e3),
            Unit::Size => format!("{:.1} MB", value / 1e6),
        }
    }

    /// What Nozomi is, next to a rival.
    pub fn word(self, verdict: Verdict) -> &'static str {
        match (verdict, self) {
            (Verdict::Same, _) => "no clear difference",
            (Verdict::Better, Unit::Time) => "faster",
            (Verdict::Worse, Unit::Time) => "slower",
            (Verdict::Better, Unit::Size) => "smaller",
            (Verdict::Worse, Unit::Size) => "larger",
        }
    }
}

pub struct Hardware {
    pub os: String,
    pub os_version: String,
    pub arch: String,
    pub cpu: String,
    pub cores: usize,
    pub memory_bytes: u64,
    pub tools: Vec<(String, String)>,
    /// Those that the rivals use.
    pub libraries: Vec<(String, String)>,
}

pub struct Entry {
    pub name: String,
    pub group: String,
    pub title: String,
    pub caveats: Option<String>,
    pub flagship: bool,
    pub unit: Unit,
    pub times: Result<Times, String>,
    pub measured_again: Vec<Reason>,
    /// Only in a race against real tools.
    pub commands: Option<Commands>,
}

/// What was run against a real tool, as one would type it.
#[derive(Clone)]
pub struct Commands {
    /// The file with the program in Nozomi, and how many lines it has.
    pub source: String,
    pub lines: usize,
    pub nozomi: String,
    /// The name of each tool, its command, and what it says about its version.
    pub rivals: Vec<(String, String, String)>,
}

impl Commands {
    /// The command and the version of a tool.
    pub fn of(&self, tool: &str) -> Option<(&str, &str)> {
        self.rivals.iter().find(|r| r.0 == tool).map(|r| (&*r.1, &*r.2))
    }
}

impl Entry {
    pub fn timed(name: &str, times: Result<Times, String>) -> Entry {
        let (group, title) = groups::find(name);
        let flagship = inputs::find(name);
        let has_library = times.as_ref().is_ok_and(|t| t.rivals.iter().any(|(rival, _)| !is_plain(rival)));
        Entry {
            name: name.into(),
            group: group.into(),
            title: title.into(),
            caveats: flagship.map(|f| [f.caveats, if has_library { f.libraries } else { "" }].join(" ").trim().into()),
            flagship: flagship.is_some(),
            unit: Unit::Time,
            times,
            measured_again: Vec::new(),
            commands: None,
        }
    }
}

impl Hardware {
    pub fn collect(nozomi_version: &str, rustc_version: &str, libraries: Vec<(String, String)>) -> Hardware {
        let os = std::env::consts::OS.to_string();
        let arch = std::env::consts::ARCH.to_string();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let (os_version, cpu, memory_bytes) = platform_info();

        let mut tools =
            vec![("nozomi".to_string(), nozomi_version.to_string()), ("rustc".to_string(), rustc_version.to_string())];

        for (label, bin, args) in [
            ("c++", "c++", &["--version"][..]),
            ("go", "go", &["version"][..]),
            ("python3", "python3", &["--version"][..]),
        ] {
            tools.push((label.to_string(), tool_version(bin, args)));
        }

        Hardware { os, os_version, arch, cpu, cores, memory_bytes, tools, libraries }
    }

    pub fn memory_gib(&self) -> f64 {
        self.memory_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
    }
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or("").trim().to_string()
}

fn run_line(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status.success().then(|| first_line(&String::from_utf8_lossy(&out.stdout)))
}

pub fn tool_version(program: &str, args: &[&str]) -> String {
    run_line(program, args).filter(|s| !s.is_empty()).unwrap_or_else(|| "not installed".to_string())
}

fn platform_info() -> (String, String, u64) {
    #[cfg(target_os = "macos")]
    {
        let os_ver = run_line("sw_vers", &["-productVersion"]).unwrap_or_else(|| "unknown".into());
        let cpu = run_line("sysctl", &["-n", "machdep.cpu.brand_string"]).unwrap_or_else(|| "unknown".into());
        let mem = run_line("sysctl", &["-n", "hw.memsize"]).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        (os_ver, cpu, mem)
    }

    #[cfg(target_os = "linux")]
    {
        let os_ver = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|text| {
                text.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|s| s.trim_matches('"').to_string())
            })
            .or_else(|| run_line("uname", &["-sr"]))
            .unwrap_or_else(|| "unknown".into());
        let cpu = std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|text| {
                text.lines().find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    (k.trim() == "model name").then(|| v.trim().to_string())
                })
            })
            .unwrap_or_else(|| std::env::consts::ARCH.into());
        let mem = std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|text| {
                text.lines().find_map(|l| {
                    let rest = l.strip_prefix("MemTotal:")?.trim();
                    let kb = rest.split_whitespace().next()?.parse::<u64>().ok()?;
                    Some(kb * 1024)
                })
            })
            .unwrap_or(0);
        (os_ver, cpu, mem)
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        ("unknown".into(), std::env::consts::ARCH.into(), 0)
    }
}

pub fn write_reports(dir: &Path, report: &Report) -> Result<(PathBuf, PathBuf), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let json_path = dir.join("report.json");
    let md_path = dir.join("report.md");
    std::fs::write(&json_path, render_json(report)).map_err(|e| e.to_string())?;
    std::fs::write(&md_path, render_markdown(report)).map_err(|e| e.to_string())?;
    Ok((json_path, md_path))
}

fn number(n: Option<u64>) -> String {
    n.map_or("null".into(), |n| n.to_string())
}

/// The numbers of one program, without the braces around them.
fn runs_json(runs: &Runs, unit: Unit) -> String {
    let digits = if unit == Unit::Time { 3 } else { 0 };
    let show = |value: f64| format!("{:.digits$}", value * unit.scale());
    let samples: Vec<String> = runs.seconds.iter().map(|s| show(*s)).collect();
    format!(
        "\"median\":{},\"unit\":\"{}\",\"p95\":{},\"peak_rss_bytes\":{},\"size_bytes\":{},\"instructions\":{},\"samples\":[{}]{}{}",
        show(runs.median()),
        unit.name(),
        show(runs.p95()),
        runs.memory,
        number(runs.size),
        number(runs.instructions),
        samples.join(","),
        runs.speed().map_or(String::new(), |speed| format!(",\"mb_per_second\":{speed:.1}")),
        sizes_json(runs, unit)
    )
}

/// How Nozomi did against another program: its number divided by the other's.
fn against_json(nozomi: &Runs, other: &Runs, unit: Unit) -> String {
    let (low, high) = nozomi.ratio_range(other);
    format!(
        "\"ratio\":{:.4},\"ratio_low\":{low:.4},\"ratio_high\":{high:.4},\"verdict\":\"{}\"",
        nozomi.median() / other.median(),
        unit.word(nozomi.verdict(other))
    )
}

fn object(fields: &[(String, String)], indent: &str) -> String {
    let lines: Vec<String> = fields.iter().map(|(k, v)| format!("{indent}  {}: {}", quoted(k), quoted(v))).collect();
    if lines.is_empty() {
        "{}".into()
    } else {
        format!("{{\n{}\n{indent}}}", lines.join(",\n"))
    }
}

/// The two other sizes, in a race about size.
fn sizes_json(runs: &Runs, unit: Unit) -> String {
    match unit {
        Unit::Time => String::new(),
        Unit::Size => {
            format!(",\"stripped_bytes\":{},\"gzip_bytes\":{}", number(runs.stripped), number(runs.packed))
        }
    }
}

pub fn render_json(report: &Report) -> String {
    let (hardware, problems) = (&report.hardware, publish::problems(report));
    let list = |texts: &[String]| texts.iter().map(|t| quoted(t)).collect::<Vec<_>>().join(", ");
    let mut out = String::new();
    out.push_str("{\n");
    let _ = writeln!(out, "  \"schema_version\": {SCHEMA},");
    let _ = writeln!(out, "  \"nozomi_version\": {},", quoted(&report.nozomi_version));
    let _ = writeln!(out, "  \"measured\": {},", quoted(&report.measured));
    let _ = writeln!(out, "  \"commit\": {},", report.commit.as_ref().map_or("null".into(), |c| quoted(c)));
    let _ = writeln!(out, "  \"uncommitted_changes\": {},", report.uncommitted_changes);
    let _ = writeln!(out, "  \"publishable\": {},", problems.is_empty());
    let _ = writeln!(out, "  \"problems\": [{}],", list(&problems));
    let _ = writeln!(out, "  \"goal_ratio\": {GOAL:.2},");
    let _ = writeln!(out, "  \"built_with\": {},", object(&report.built_with, "  "));
    let _ = writeln!(out, "  \"tuned_flags\": [{}],", list(&report.tuned_flags));
    let _ = writeln!(out, "  \"tuned_available\": {},", report.tuned_available);

    out.push_str("  \"hardware\": {\n");
    let _ = writeln!(out, "    \"os\": {},", quoted(&hardware.os));
    let _ = writeln!(out, "    \"os_version\": {},", quoted(&hardware.os_version));
    let _ = writeln!(out, "    \"arch\": {},", quoted(&hardware.arch));
    let _ = writeln!(out, "    \"cpu\": {},", quoted(&hardware.cpu));
    let _ = writeln!(out, "    \"cores\": {},", hardware.cores);
    let _ = writeln!(out, "    \"memory_bytes\": {},", hardware.memory_bytes);
    let _ = writeln!(out, "    \"tools\": {},", object(&hardware.tools, "    "));
    let _ = writeln!(out, "    \"libraries\": {}\n  }},", object(&hardware.libraries, "    "));

    if !report.builds.is_empty() {
        let builds: Vec<String> = report.builds.iter().map(builds_json).collect();
        let _ = writeln!(out, "  \"builds\": [\n{}\n  ],", builds.join(",\n"));
    }

    let entries: Vec<String> = report.entries.iter().map(entry_json).collect();
    let _ = writeln!(out, "  \"benchmarks\": [\n{}\n  ]\n}}", entries.join(",\n"));
    out
}

fn busy_json(busy: Option<f64>) -> String {
    busy.map_or("null".into(), |busy| format!("{:.2}", busy * 100.0))
}

fn reasons_json(all: &[Reason]) -> String {
    let all: Vec<String> = all.iter().map(|reason| quoted(reason.name())).collect();
    format!("[{}]", all.join(","))
}

fn builds_json(builds: &Builds) -> String {
    let runs = |runs: &Runs| {
        let samples: Vec<String> = runs.seconds.iter().map(|s| format!("{:.3}", s * 1000.0)).collect();
        format!("{{\"median\":{:.3},\"unit\":\"ms\",\"samples\":[{}]}}", runs.median() * 1000.0, samples.join(","))
    };
    let commands = builds.commands.iter().map(|b| {
        let (first, again) = (runs(&b.first), runs(&b.again));
        format!(
            "        {}: {{\"language\":{},\"first\":{first},\"change\":{again}}}",
            quoted(&b.command),
            quoted(&b.language)
        )
    });
    format!(
        "    {{\n      \"lines\": {},\n      \"others_busy_pct\": {},\n      \"measured_again\": {},\n      \"commands\": {{\n{}\n      }}\n    }}",
        builds.lines,
        busy_json(builds.busy),
        reasons_json(&builds.measured_again),
        commands.collect::<Vec<_>>().join(",\n")
    )
}

fn entry_json(entry: &Entry) -> String {
    let unit = entry.unit;
    let mut fields = vec![
        ("name", quoted(&entry.name)),
        ("group", quoted(&entry.group)),
        ("title", quoted(&entry.title)),
        ("caveats", entry.caveats.as_ref().map_or("null".into(), |c| quoted(c))),
        ("flagship", entry.flagship.to_string()),
        ("measured_again", reasons_json(&entry.measured_again)),
    ];
    let commands = entry.commands.as_ref();

    if let Some(commands) = commands {
        fields.extend([("source", quoted(&commands.source)), ("lines", commands.lines.to_string())]);
    }

    match &entry.times {
        Ok(times) => {
            let compared =
                |runs: &Runs| format!("{{{},{}}}", against_json(&times.new, runs, unit), runs_json(runs, unit));
            let or = |runs: &Option<Runs>, none: &str| runs.as_ref().map_or(none.to_string(), compared);
            let best = times.best_rival();
            fields.extend([
                ("status", "\"ok\"".into()),
                ("rounds", times.rounds.to_string()),
                ("sha256", quoted(&times.output_sha256)),
                ("others_busy_pct", busy_json(times.busy)),
                ("nozomi", {
                    let command = commands.map(|c| format!("\"command\":{},", quoted(&c.nozomi)));
                    format!("{{{}{}}}", command.unwrap_or_default(), runs_json(&times.new, unit))
                }),
                ("itself", or(&times.itself, "null")),
                ("tuned", or(&times.tuned, "\"not available\"")),
                ("wrapping", or(&times.wrapping, "null")),
                ("check_tax_pct", times.check_tax().map_or("null".into(), |tax| format!("{:.2}", tax * 100.0))),
                ("best_rival", best.map_or("null".into(), |(name, _)| quoted(name))),
                ("needs_tracking_issue", times.gap_above_goal().is_some().to_string()),
            ]);

            let rivals = times.rivals.iter().map(|(name, runs)| {
                let command = commands.and_then(|c| c.of(name));
                let command = command.map(|(command, version)| {
                    format!("\"command\":{},\"version\":{},", quoted(command), quoted(version))
                });
                format!(
                    "        {}: {{\"status\":\"ok\",\"language\":\"{}\",\"kind\":\"{}\",{}{},{}}}",
                    quoted(name),
                    groups::language(name),
                    groups::kind(&entry.name, name).name(),
                    command.unwrap_or_default(),
                    against_json(&times.new, runs, unit),
                    runs_json(runs, unit)
                )
            });
            let missing = times.missing_rivals.iter();
            let missing = missing.map(|name| format!("        {}: {{\"status\":\"not installed\"}}", quoted(name)));
            let rivals: Vec<String> = rivals.chain(missing).collect();
            let rivals = if rivals.is_empty() { "{}".into() } else { format!("{{\n{}\n      }}", rivals.join(",\n")) };
            fields.push(("rivals", rivals));
        }
        Err(error) => {
            fields.extend([("status", "\"error\"".into()), ("error", quoted(&short(error)))]);
        }
    }

    let fields: Vec<String> = fields.iter().map(|(key, value)| format!("      \"{key}\": {value}")).collect();
    format!("    {{\n{}\n    }}", fields.join(",\n"))
}

/// The first line of an error. The rest is what a compiler printed, which can
/// name the folders of this computer.
fn short(error: &str) -> String {
    first_line(error).trim_end_matches(':').to_string()
}

pub fn render_markdown(report: &Report) -> String {
    let Report { hardware, tuned_flags, tuned_available, entries, .. } = report;
    let tuned_available = *tuned_available;
    let mut md = String::new();
    md.push_str("# How Fast Nozomi Is\n\n");
    md.push_str(
        "All programs in a row get the same input and print exactly the same. They take turns, so that a busy moment \
         of the computer hits all of them. A difference that is smaller than the noise isn't called one. Losses are \
         here too, and each one above 10% needs an issue.\n\n",
    );

    let problems = publish::problems(report);

    if !problems.is_empty() {
        let _ = writeln!(md, "**This run isn't good enough to publish:**\n\n{}\n", publish::list(&problems));
    }

    // Hardware & toolchain table.
    md.push_str("## The Computer\n\n");
    md.push_str("| | |\n| --- | --- |\n");
    let _ = writeln!(md, "| CPU | {} |", hardware.cpu);
    let _ = writeln!(md, "| Cores | {} |", hardware.cores);

    if hardware.memory_bytes > 0 {
        let _ = writeln!(md, "| Memory | {:.1} GiB |", hardware.memory_gib());
    }

    let _ = writeln!(md, "| System | {} {} ({}) |", hardware.os, hardware.os_version, hardware.arch);
    let _ = writeln!(
        md,
        "| Tuned flags | `{}` ({}) |",
        tuned_flags.join(" "),
        if tuned_available { "available" } else { "not available" }
    );

    for (name, version) in &hardware.tools {
        let _ = writeln!(md, "| {name} | {version} |");
    }

    md.push('\n');

    let (timed, sizes): (Vec<&Entry>, Vec<&Entry>) = entries.iter().partition(|e| e.unit == Unit::Time);
    let (flagship, other): (Vec<&Entry>, Vec<&Entry>) = timed.iter().partition(|e| e.flagship);

    if !flagship.is_empty() {
        md.push_str("## Programs That Do a Real Job\n\n");
        write_table(&mut md, &flagship, tuned_available);
        md.push_str("\n### All the Rivals\n\n");

        for entry in &flagship {
            let _ = writeln!(md, "#### `{}` — {}\n", entry.name, entry.title);
            let _ = writeln!(md, "{}\n", entry.caveats.as_deref().unwrap_or_default());

            match &entry.times {
                Ok(times) => {
                    let _ = writeln!(
                        md,
                        "{} runs of each. The SHA-256 of what they print: `{}`.\n",
                        times.rounds, times.output_sha256
                    );
                    md.push_str("| Program | Median | p95 | Most memory | Nozomi's time / its time |\n");
                    md.push_str("| --- | ---: | ---: | ---: | ---: |\n");
                    let _ = writeln!(
                        md,
                        "| Nozomi (default) | {:.1} ms | {:.1} ms | {:.1} MB | 1.00x |",
                        times.new.median() * 1000.0,
                        times.new.p95() * 1000.0,
                        times.new.memory as f64 / 1e6,
                    );

                    if let Some(itself) = &times.itself {
                        let _ = writeln!(
                            md,
                            "| Nozomi (the same again) | {:.1} ms | {:.1} ms | {:.1} MB | {:.2}x ({}) |",
                            itself.median() * 1000.0,
                            itself.p95() * 1000.0,
                            itself.memory as f64 / 1e6,
                            times.new.median() / itself.median(),
                            times.verdict(itself),
                        );
                    }

                    match &times.tuned {
                        Some(tuned) => {
                            let ratio = times.new.median() / tuned.median();
                            let _ = writeln!(
                                md,
                                "| Nozomi (tuned) | {:.1} ms | {:.1} ms | {:.1} MB | {:.2}x |",
                                tuned.median() * 1000.0,
                                tuned.p95() * 1000.0,
                                tuned.memory as f64 / 1e6,
                                ratio,
                            );
                        }
                        None => {
                            md.push_str("| Nozomi (tuned) | not available | - | - | - |\n");
                        }
                    }

                    if let Some(wrap) = &times.wrapping {
                        let tax = times.check_tax_text().unwrap_or_default();
                        let _ = writeln!(
                            md,
                            "| Nozomi (with `+%`) | {:.1} ms | {:.1} ms | {:.1} MB | overflow checks: {tax} |",
                            wrap.median() * 1000.0,
                            wrap.p95() * 1000.0,
                            wrap.memory as f64 / 1e6,
                        );
                    }

                    for (lib, runs) in &times.rivals {
                        let ratio = times.new.median() / runs.median();
                        let (low, high) = times.new.ratio_range(runs);
                        let note = format!("{ratio:.2}x, 95% sure: {low:.2} to {high:.2} ({})", times.verdict(runs));
                        let _ = writeln!(
                            md,
                            "| {lib} | {:.1} ms | {:.1} ms | {:.1} MB | {note} |",
                            runs.median() * 1000.0,
                            runs.p95() * 1000.0,
                            runs.memory as f64 / 1e6,
                        );
                    }

                    for missing in &times.missing_rivals {
                        let _ = writeln!(md, "| {missing} | not installed | - | - | - |");
                    }

                    md.push('\n');
                }
                Err(err) => {
                    let _ = writeln!(md, "Error: `{}`\n", short(err));
                }
            }
        }
    }

    if !other.is_empty() {
        let heading = if flagship.is_empty() { "## The Programs\n\n" } else { "## The Other Programs\n\n" };
        md.push_str(heading);
        write_table(&mut md, &other, tuned_available);
        md.push('\n');
    }

    if !sizes.is_empty() {
        md.push_str("## Size\n\n");
    }

    for entry in sizes {
        let _ = writeln!(md, "### {}\n\n{}\n", entry.title, entry.caveats.as_deref().unwrap_or_default());

        match &entry.times {
            Ok(times) => md.push_str(&page::numbers(entry, times)),
            Err(err) => _ = writeln!(md, "Error: `{}`", short(err)),
        }

        md.push('\n');
    }

    // Gaps > 10% summary.
    let gaps: Vec<(&str, &str, f64)> = timed
        .iter()
        .filter_map(|e| {
            let times = e.times.as_ref().ok()?;
            let (rival, ratio) = times.gap_above_goal()?;
            Some((e.name.as_str(), rival, ratio))
        })
        .collect();

    md.push_str("## More Than 10% Slower\n\n");

    if gaps.is_empty() {
        md.push_str("None in this run.\n");
    } else {
        md.push_str("| Program | Best rival | Nozomi's time / its time |\n| --- | --- | ---: |\n");

        for (name, rival, ratio) in gaps {
            let _ = writeln!(md, "| `{name}` | {rival} | {ratio:.2}x |");
        }
    }

    md
}

fn write_table(md: &mut String, entries: &[&Entry], tuned_available: bool) {
    md.push_str(
        "| Program | Median / p95 | Tuned | Best rival | Nozomi's time / its time | Overflow checks | Most memory | SHA-256 | Nozomi is |\n",
    );
    md.push_str("| --- | ---: | ---: | --- | ---: | ---: | ---: | --- | --- |\n");

    for entry in entries {
        match &entry.times {
            Ok(times) => {
                let def = format!("{:.1} / {:.1} ms", times.new.median() * 1000.0, times.new.p95() * 1000.0);
                let tuned = match &times.tuned {
                    Some(t) => format!("{:.1} ms", t.median() * 1000.0),
                    None if tuned_available => "-".into(),
                    None => "not available".into(),
                };
                let (best_name, vs_best, result) = match times.best_rival() {
                    Some((lib, r)) => {
                        let ratio = times.new.median() / r.median();
                        (lib.as_str(), format!("{ratio:.2}x"), times.verdict(r))
                    }
                    None => ("-", "-".into(), "no rival"),
                };
                let tax = times.check_tax_text().unwrap_or("-".into());
                let rss = format!("{:.1} MB", times.new.memory as f64 / 1e6);
                let sha = &times.output_sha256[..12.min(times.output_sha256.len())];
                let _ = writeln!(
                    md,
                    "| `{}` | {def} | {tuned} | {best_name} | {vs_best} | {tax} | {rss} | `{sha}` | {result} |",
                    entry.name
                );
            }
            Err(err) => {
                let _ = writeln!(md, "| `{}` | error: {} | - | - | - | - | - | - | failed |", entry.name, short(err));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_hardware() -> Hardware {
        Hardware {
            os: "macos".into(),
            os_version: "15.0".into(),
            arch: "aarch64".into(),
            cpu: "Test CPU".into(),
            cores: 8,
            memory_bytes: 16 * 1024 * 1024 * 1024,
            tools: vec![
                ("nozomi".into(), "nozomi 0.1.0".into()),
                ("rustc".into(), "rustc 1.95.0".into()),
                ("jq".into(), "not installed".into()),
            ],
            libraries: vec![],
        }
    }

    fn sample(tuned_flags: &[&str], entries: Vec<Entry>) -> Report {
        Report {
            nozomi_version: "0.1.0".into(),
            measured: "2026-01-02T03:04:05Z".into(),
            commit: Some("0123456".into()),
            uncommitted_changes: false,
            built_with: vec![],
            tuned_flags: tuned_flags.iter().map(|f| f.to_string()).collect(),
            tuned_available: false,
            hardware: sample_hardware(),
            entries,
            builds: Vec::new(),
        }
    }

    #[test]
    fn a_size_has_a_table_of_its_own() {
        let text = include_str!("../../tests/fixtures/bench/result.json");
        let report = publish::read(&nozomi_compiler::json::parse(text).unwrap()).unwrap();
        let md = render_markdown(&report);
        let (times, sizes) = md.split_once("## Size\n").unwrap();
        let (sizes, slower) = sizes.split_once("## More Than 10% Slower").unwrap();
        assert!(!times.contains("`size_hello`") && !slower.contains("`size_hello`"), "{md}");
        assert!(sizes.contains("| Rust | same steps | 471 KB | 343 KB | 153 KB | 1.24x |"), "{sizes}");
    }

    #[test]
    fn report_marks_losses_above_ten_percent_and_missing_tools() {
        let runs = |ms: f64, mem: u64| Runs { seconds: vec![ms / 1000.0; 6], memory: mem, ..Runs::default() };
        let entries = vec![Entry::timed(
            "json_filter",
            Ok(Times {
                itself: None,
                busy: None,
                new: runs(25.0, 20_000_000),
                tuned: None,
                wrapping: Some(runs(22.0, 20_000_000)),
                before: None,
                unchanged: false,
                rivals: vec![("serde_json".into(), runs(10.0, 12_000_000))],
                missing_rivals: vec!["jq".into()],
                output_sha256: "abcdef0123456789".repeat(4),
                rounds: 6,
            }),
        )];

        let report = sample(&["--target-cpu=native", "--lto=fat"], entries);
        let json = render_json(&report);
        let md = render_markdown(&report);

        assert!(json.contains("\"needs_tracking_issue\": true"), "{json}");
        assert!(json.contains("\"tuned\": \"not available\""), "{json}");
        assert!(json.contains("\"jq\": {\"status\":\"not installed\"}"), "{json}");
        assert!(md.contains("| slower |") && md.contains("## More Than 10% Slower\n\n| Program"), "{md}");
        assert!(md.contains("| jq | not installed |"), "{md}");
        assert!(md.contains("not available"), "{md}");
        assert!(!md.contains("/Users/") && !md.contains("/home/"), "{md}");
        assert!(!json.contains("/Users/") && !json.contains("/home/"), "{json}");
    }

    #[test]
    fn an_error_in_a_report_names_no_folder() {
        for name in ["x", "json_filter"] {
            let times = Err("the Rust doesn't build:\nerror in /home/someone/benches/x.rs".to_string());
            let report = sample(&[], vec![Entry::timed(name, times)]);
            let json = render_json(&report);
            let md = render_markdown(&report);

            for text in [&json, &md] {
                assert!(text.contains("the Rust doesn't build") && !text.contains("/home/"), "{text}");
            }
        }
    }
}
