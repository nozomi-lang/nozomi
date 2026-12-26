//! The results as `report.json` and `report.md`, to be published. They say what
//! computer it was, but never its name, its user or a folder.

use super::inputs::Flagship;
use super::measure::{Runs, Times, GOAL};
use nozomi_compiler::json::quoted;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Hardware {
    pub os: String,
    pub os_version: String,
    pub arch: String,
    pub cpu: String,
    pub cores: usize,
    pub memory_bytes: u64,
    pub tools: Vec<(String, String)>,
}

pub struct Entry {
    pub name: String,
    pub flagship: Option<&'static Flagship>,
    pub times: Result<Times, String>,
}

impl Hardware {
    pub fn collect(nozomi_version: &str, rustc_version: &str) -> Hardware {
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
            ("ripgrep", "rg", &["--version"][..]),
            ("jq", "jq", &["--version"][..]),
            ("hyperfine", "hyperfine", &["--version"][..]),
        ] {
            tools.push((label.to_string(), tool_version(bin, args)));
        }

        Hardware { os, os_version, arch, cpu, cores, memory_bytes, tools }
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

fn tool_version(program: &str, args: &[&str]) -> String {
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

pub fn write_reports(
    dir: &Path,
    hardware: &Hardware,
    tuned_flags: &[&str],
    tuned_available: bool,
    entries: &[Entry],
) -> Result<(PathBuf, PathBuf), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let json_path = dir.join("report.json");
    let md_path = dir.join("report.md");
    std::fs::write(&json_path, render_json(hardware, tuned_flags, tuned_available, entries))
        .map_err(|e| e.to_string())?;
    std::fs::write(&md_path, render_markdown(hardware, tuned_flags, tuned_available, entries))
        .map_err(|e| e.to_string())?;
    Ok((json_path, md_path))
}

fn ms(seconds: f64) -> f64 {
    (seconds * 1000.0 * 100.0).round() / 100.0
}

fn runs_json(runs: &Runs) -> String {
    format!(
        "{{\"median_ms\":{:.2},\"p95_ms\":{:.2},\"best_ms\":{:.2},\"noise_pct\":{:.2},\"peak_rss_bytes\":{}}}",
        ms(runs.median()),
        ms(runs.p95()),
        ms(runs.best()),
        runs.noise() * 100.0,
        runs.memory,
    )
}

pub fn render_json(hardware: &Hardware, tuned_flags: &[&str], tuned_available: bool, entries: &[Entry]) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"schema_version\": 1,\n");
    let _ = writeln!(out, "  \"goal_ratio\": {GOAL:.2},");
    let flags_json = tuned_flags.iter().map(|f| quoted(f)).collect::<Vec<_>>().join(", ");
    let _ = writeln!(out, "  \"tuned_flags\": [{flags_json}],");
    let _ = writeln!(out, "  \"tuned_available\": {tuned_available},");

    out.push_str("  \"hardware\": {\n");
    let _ = writeln!(out, "    \"os\": {},", quoted(&hardware.os));
    let _ = writeln!(out, "    \"os_version\": {},", quoted(&hardware.os_version));
    let _ = writeln!(out, "    \"arch\": {},", quoted(&hardware.arch));
    let _ = writeln!(out, "    \"cpu\": {},", quoted(&hardware.cpu));
    let _ = writeln!(out, "    \"cores\": {},", hardware.cores);
    let _ = writeln!(out, "    \"memory_bytes\": {},", hardware.memory_bytes);
    out.push_str("    \"tools\": {\n");

    for (i, (name, version)) in hardware.tools.iter().enumerate() {
        let comma = if i + 1 < hardware.tools.len() { "," } else { "" };
        let _ = writeln!(out, "      {}: {}{comma}", quoted(name), quoted(version));
    }

    out.push_str("    }\n  },\n");

    // Benchmarks.
    out.push_str("  \"benchmarks\": [\n");

    for (i, entry) in entries.iter().enumerate() {
        let comma = if i + 1 < entries.len() { "," } else { "" };
        out.push_str("    {\n");
        let _ = writeln!(out, "      \"name\": {},", quoted(&entry.name));
        let _ = writeln!(out, "      \"flagship\": {},", entry.flagship.is_some());

        if let Some(meta) = entry.flagship {
            let _ = writeln!(out, "      \"title\": {},", quoted(meta.title));
            let _ = writeln!(out, "      \"category\": {},", quoted(meta.category));
            let _ = writeln!(out, "      \"caveats\": {},", quoted(meta.caveats));
        }

        match &entry.times {
            Ok(times) => {
                let _ = writeln!(out, "      \"status\": \"ok\",");
                let _ = writeln!(out, "      \"rounds\": {},", times.rounds);
                let _ = writeln!(out, "      \"sha256\": {},", quoted(&times.output_sha256));
                let _ = writeln!(out, "      \"default\": {},", runs_json(&times.new));

                match &times.tuned {
                    Some(tuned) => {
                        let _ = writeln!(out, "      \"tuned\": {},", runs_json(tuned));
                    }
                    None => {
                        let _ = writeln!(out, "      \"tuned\": \"not available\",");
                    }
                }

                match &times.wrapping {
                    Some(wrap) => {
                        let _ = writeln!(out, "      \"wrapping\": {},", runs_json(wrap));
                        let tax = times.check_tax().unwrap_or(0.0) * 100.0;
                        let _ = writeln!(out, "      \"check_tax_pct\": {tax:.2},");
                        let _ = writeln!(out, "      \"check_tax_is_clear\": {},", times.is_clear(wrap));
                    }
                    None => {
                        out.push_str("      \"wrapping\": null,\n");
                        out.push_str("      \"check_tax_pct\": null,\n");
                    }
                }

                if let Some((best_name, best_runs)) = times.best_rival() {
                    let ratio = times.new.median() / best_runs.median();
                    let _ = writeln!(out, "      \"best_rival\": {},", quoted(best_name));
                    let _ = writeln!(out, "      \"ratio_vs_best\": {ratio:.4},");
                    let _ = writeln!(out, "      \"result\": {},", quoted(times.verdict(best_runs)));
                    let _ = writeln!(out, "      \"needs_tracking_issue\": {},", times.gap_above_goal().is_some());
                } else {
                    out.push_str("      \"best_rival\": null,\n");
                    out.push_str("      \"ratio_vs_best\": null,\n");
                    out.push_str("      \"needs_tracking_issue\": false,\n");
                }

                out.push_str("      \"rivals\": {\n");
                let total_rivals = times.rivals.len() + times.missing_rivals.len();
                let mut idx = 0;

                for (lib, runs) in &times.rivals {
                    idx += 1;
                    let c = if idx < total_rivals { "," } else { "" };
                    let ratio = times.new.median() / runs.median();
                    let _ = writeln!(
                        out,
                        "        {}: {{\"status\":\"ok\",\"median_ms\":{:.2},\"p95_ms\":{:.2},\"best_ms\":{:.2},\"noise_pct\":{:.2},\"peak_rss_bytes\":{},\"nozomi_ratio\":{ratio:.4}}}{c}",
                        quoted(lib),
                        ms(runs.median()),
                        ms(runs.p95()),
                        ms(runs.best()),
                        runs.noise() * 100.0,
                        runs.memory,
                    );
                }

                for missing in &times.missing_rivals {
                    idx += 1;
                    let c = if idx < total_rivals { "," } else { "" };
                    let _ = writeln!(out, "        {}: {{\"status\":\"not installed\"}}{c}", quoted(missing));
                }

                out.push_str("      }\n");
            }
            Err(err) => {
                let _ = writeln!(out, "      \"status\": \"error\",");
                let _ = writeln!(out, "      \"error\": {}", quoted(&short(err)));
            }
        }

        let _ = writeln!(out, "    }}{comma}");
    }

    out.push_str("  ]\n}\n");
    out
}

/// The first line of an error. The rest is what a compiler printed, which can
/// name the folders of this computer.
fn short(error: &str) -> String {
    first_line(error).trim_end_matches(':').to_string()
}

pub fn render_markdown(hardware: &Hardware, tuned_flags: &[&str], tuned_available: bool, entries: &[Entry]) -> String {
    let mut md = String::new();
    md.push_str("# How Fast Nozomi Is\n\n");
    md.push_str(
        "All programs in a row get the same input and print exactly the same. They take turns, so that a busy moment \
         of the computer hits all of them. A difference that is smaller than the noise isn't called one. Losses are \
         here too, and each one above 10% needs an issue.\n\n",
    );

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

    let flagship: Vec<&Entry> = entries.iter().filter(|e| e.flagship.is_some()).collect();
    let other: Vec<&Entry> = entries.iter().filter(|e| e.flagship.is_none()).collect();

    if !flagship.is_empty() {
        md.push_str("## Programs That Do a Real Job\n\n");
        write_table(&mut md, &flagship, tuned_available);
        md.push_str("\n### All the Rivals\n\n");

        for entry in &flagship {
            let meta = entry.flagship.unwrap();
            let _ = writeln!(md, "#### `{}` — {}\n", entry.name, meta.title);
            let _ = writeln!(md, "{}\n", meta.caveats);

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
                        let note = format!("{ratio:.2}x ({})", times.verdict(runs));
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

    // Gaps > 10% summary.
    let gaps: Vec<(&str, &str, f64)> = entries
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
    use crate::bench::inputs;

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
        }
    }

    #[test]
    fn report_marks_losses_above_ten_percent_and_missing_tools() {
        let runs = |ms: f64, mem: u64| Runs { seconds: vec![ms / 1000.0; 6], memory: mem };
        let entries = vec![Entry {
            name: "json_filter".into(),
            flagship: inputs::find("json_filter"),
            times: Ok(Times {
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
        }];

        let hw = sample_hardware();
        let flags = ["--target-cpu=native", "--lto=fat"];
        let json = render_json(&hw, &flags, false, &entries);
        let md = render_markdown(&hw, &flags, false, &entries);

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
        for flagship in [None, inputs::find("json_filter")] {
            let times = Err("the Rust doesn't build:\nerror in /home/someone/benches/x.rs".to_string());
            let entries = [Entry { name: "x".into(), flagship, times }];
            let json = render_json(&sample_hardware(), &[], false, &entries);
            let md = render_markdown(&sample_hardware(), &[], false, &entries);

            for text in [&json, &md] {
                assert!(text.contains("the Rust doesn't build") && !text.contains("/home/"), "{text}");
            }
        }
    }
}
