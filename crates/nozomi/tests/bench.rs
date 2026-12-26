//! `nozomi bench`, in a folder of its own with one small benchmark.

use std::path::PathBuf;
use std::process::{Command, Output};

fn project(tag: &str, nozomi: &str, rust: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("nozomi-bench-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(folder.join("benches")).expect("make the folder");
    std::fs::write(folder.join("benches/small.nz"), nozomi).expect("write the Nozomi");
    std::fs::write(folder.join("benches/small.rs"), rust).expect("write the Rust");
    folder
}

fn bench(folder: &PathBuf, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    command.arg("bench").args(args).current_dir(folder).output().expect("failed to run nozomi")
}

fn row(out: &Output) -> String {
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    text.lines().find(|l| l.starts_with("small")).unwrap_or_else(|| panic!("no row in {text}")).to_string()
}

#[test]
fn bench_compares_with_the_last_run() {
    let folder = project("last", "let main () = print \"42\"\n", "fn main() { println!(\"42\") }\n");
    let first = bench(&folder, &[]);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    assert!(row(&first).contains(" - "), "nothing to compare with: {}", row(&first));
    assert!(row(&bench(&folder, &["small"])).contains("same program"));

    std::fs::write(folder.join("benches/small.nz"), "let main () = print (\"42\".repeat 1)\n").unwrap();
    let changed = bench(&folder, &[]);
    assert!(changed.status.success());
    assert!(!row(&changed).contains("same program"), "{}", row(&changed));
}

#[test]
fn bench_fails_when_the_programs_disagree() {
    let folder = project("disagree", "let main () = print \"42\"\n", "fn main() { println!(\"41\") }\n");
    let out = bench(&folder, &[]);
    assert!(!out.status.success());
    assert!(row(&out).contains("prints something else"), "{}", row(&out));
}

#[test]
fn bench_names_the_benchmarks_there_are() {
    let folder = project("names", "let main () = print \"42\"\n", "fn main() { println!(\"42\") }\n");
    let out = bench(&folder, &["big"]);
    assert!(!out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stderr), "error: there is no `benches/big.nz`; there are: small\n");
}

#[test]
fn bench_checks_sha256_measures_check_tax_and_writes_report() {
    let folder = project("report", "let main () = print \"42\"\n", "fn main() { println!(\"42\") }\n");
    std::fs::write(folder.join("benches/small.wrapping.nz"), "let main () = print \"42\"\n").unwrap();
    let report_dir = folder.join("custom-report");
    let flag = format!("--report={}", report_dir.display());
    let out = bench(&folder, &[&flag]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(stdout.contains("median") && stdout.contains("p95") && stdout.contains("check tax"), "{stdout}");
    assert!(!stdout.contains("small.wrapping"), "wrapping companion listed as its own benchmark:\n{stdout}");

    let json = std::fs::read_to_string(report_dir.join("report.json")).expect("report.json missing");
    let md = std::fs::read_to_string(report_dir.join("report.md")).expect("report.md missing");
    let sha = "084c799cd551dd1d8d5c5f9a5d593b2e931f5e36122ee5c793c1d08a19839cc0";
    assert!(json.contains(sha), "missing output sha256 in json:\n{json}");
    assert!(json.contains("\"median_ms\"") && json.contains("\"p95_ms\""), "{json}");
    assert!(json.contains("\"peak_rss_bytes\"") && json.contains("\"check_tax_pct\""), "{json}");
    assert!(json.contains("\"hardware\"") && json.contains("\"tuned\""), "{json}");
    assert!(md.contains(&sha[..12]), "missing output sha256 prefix in md:\n{md}");
    assert!(md.contains("small") && md.contains("Rust"), "{md}");
    assert!(!md.contains(&folder.to_string_lossy().to_string()), "local path leaked into report.md:\n{md}");
    assert!(!json.contains(&folder.to_string_lossy().to_string()), "local path leaked into report.json:\n{json}");
}

#[test]
fn bench_fails_when_wrapping_variant_disagrees() {
    let folder = project("wrap-disagree", "let main () = print \"42\"\n", "fn main() { println!(\"42\") }\n");
    std::fs::write(folder.join("benches/small.wrapping.nz"), "let main () = print \"43\"\n").unwrap();
    let out = bench(&folder, &[]);
    assert!(!out.status.success());
    assert!(row(&out).contains("prints something else"), "{}", row(&out));
    assert!(row(&out).contains("sha256"), "{}", row(&out));
}

#[test]
fn bench_flagship_requires_flagship_benchmarks() {
    let folder = project("no-flagship", "let main () = print \"42\"\n", "fn main() { println!(\"42\") }\n");
    let out = bench(&folder, &["--flagship"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("flagship"), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn flagship_benchmarks_lint_and_are_canonical() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let nozomi = env!("CARGO_BIN_EXE_nozomi");
    let files = [
        "benches/log_search.nz",
        "benches/json_filter.nz",
        "benches/word_freq.nz",
        "benches/csv_stats.nz",
        "benches/binary_hash.nz",
        "benches/binary_hash.wrapping.nz",
        "benches/http_echo.nz",
        "benches/graph_arena.nz",
        "benches/graph_arena.wrapping.nz",
    ];
    for file in files {
        let path = root.join(file);
        assert!(path.exists(), "missing flagship benchmark: {file}");
        let lint = Command::new(nozomi).args(["lint", path.to_str().unwrap()]).output().unwrap();
        assert!(
            lint.status.success() && lint.stdout.is_empty() && lint.stderr.is_empty(),
            "{file} lint failed:\n{}{}",
            String::from_utf8_lossy(&lint.stdout),
            String::from_utf8_lossy(&lint.stderr)
        );
        let canon = Command::new(nozomi).args(["check", "--canonical", path.to_str().unwrap()]).output().unwrap();
        assert!(
            canon.status.success() && canon.stdout.is_empty() && canon.stderr.is_empty(),
            "{file} is not canonical:\n{}{}",
            String::from_utf8_lossy(&canon.stdout),
            String::from_utf8_lossy(&canon.stderr)
        );
    }
}
