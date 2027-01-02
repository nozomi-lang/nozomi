//! `nozomi bench`, in a folder of its own with one small benchmark.

use nozomi_compiler::disk::for_test;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn project(tag: &str, nozomi: &str, rust: &str) -> PathBuf {
    let folder = for_test(&format!("bench-{tag}"));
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

/// So a difference that comes from the place of a loop doesn't look like one of the program.
#[test]
#[cfg(target_os = "macos")]
fn bench_races_a_program_at_several_places() {
    let folder = project("places", "let main () = print \"42\"\n", "fn main() { println!(\"42\") }\n");
    let out = bench(&folder, &["small", "--places"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(text.contains(" ms in the middle of 8 places, from "), "{text}");
}

/// The functions of a program built at a place, in their order, and where each one is.
#[cfg(target_os = "macos")]
fn at_place(source: &Path, program: &Path, place: &str) -> Vec<(String, usize)> {
    let mut build = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    build.arg("build").arg(source).arg("-o").arg(program).env("NOZOMI_PLACE", place);
    assert!(build.status().unwrap().success());
    let names = String::from_utf8(Command::new("nm").arg("-n").arg(program).output().unwrap().stdout).unwrap();
    let functions = names.lines().filter_map(|line| line.split_once(" T ").or(line.split_once(" t ")));
    let all: Vec<_> = functions.map(|(at, name)| (name.to_string(), usize::from_str_radix(at, 16).unwrap())).collect();
    assert!(all.len() > 100);
    all
}

/// The instructions before the program do nothing but move it.
#[test]
#[cfg(target_os = "macos")]
fn a_program_can_be_built_at_another_place() {
    let folder = project("moved", "let main () = print \"42\"\n", "");
    let build = |place: &str| {
        let program = folder.join(format!("at-{place}"));
        let all = at_place(&folder.join("benches/small.nz"), &program, place);
        assert_eq!(Command::new(&program).output().unwrap().stdout, b"42\n");
        let of = |name: &str| all.iter().find(|f| f.0 == name).map(|f| f.1);
        (of("_nozomi_space"), of("_main").unwrap())
    };
    let (none, main) = build("0");
    let (space, moved) = build("3");
    assert_eq!((none, moved), (None, main + 3 * 4));
    assert!(space.is_some_and(|space| space < moved));
}

/// With another order, the time of a program says nothing about its place.
#[test]
#[cfg(target_os = "macos")]
fn another_place_keeps_the_order_of_all_functions() {
    let folder = project("order", "let main () = print \"42\"\n", "");
    let large = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benches/json_filter.nz");

    for (name, source) in [("small", folder.join("benches/small.nz")), ("large", large)] {
        let names = |place: &str| -> Vec<String> {
            let all = at_place(&source, &folder.join(format!("{name}-{place}")), place);
            all.into_iter().map(|f| f.0).filter(|name| name != "_nozomi_space").collect()
        };
        let first = names("0");

        for place in ["3", "7"] {
            let moved = names(place);
            let other = first.iter().zip(&moved).find(|(a, b)| a != b);
            assert!(first.len() == moved.len() && other.is_none(), "{name} at {place}: {other:?}");
        }
    }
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
    std::fs::create_dir_all(folder.join("benches/size")).unwrap();
    std::fs::write(folder.join("benches/size/hello.nz"), "let main () = print \"hello\"\n").unwrap();
    std::fs::write(folder.join("benches/size/hello.rs"), "fn main() { println!(\"hello\") }\n").unwrap();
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
    assert!(json.contains("\"median\"") && json.contains("\"p95\"") && json.contains("\"unit\":\"ms\""), "{json}");
    assert!(json.contains("\"itself\": {\"ratio\"") && json.contains("\"ratio_low\""), "{json}");
    assert!(json.contains("\"publishable\": false") && stdout.contains("has no commit in git"), "{json}{stdout}");
    assert!(json.contains("\"peak_rss_bytes\"") && json.contains("\"check_tax_pct\""), "{json}");
    assert!(json.contains("\"hardware\"") && json.contains("\"tuned\""), "{json}");
    let size = json.split_once("\"size_hello\"").unwrap_or_else(|| panic!("no size in {json}")).1;
    assert!(size.contains("\"unit\":\"bytes\"") && size.contains("\"stripped_bytes\":"), "{size}");
    assert!(stdout.contains("size_hello") && md.contains("## Size"), "{stdout}{md}");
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
        "benches/table_totals.nz",
        "benches/http_echo.nz",
        "benches/graph_arena.nz",
        "benches/graph_arena.wrapping.nz",
        "benches/read_floats.nz",
        "benches/write_floats.nz",
        "benches/fasta.nz",
        "benches/k_nucleotide.nz",
        "benches/mandelbrot.nz",
        "benches/reverse_complement.nz",
        "benches/spectral_norm.nz",
        "benches/size/hello.nz",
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

/// Otherwise the race would be between two versions of a crate.
#[test]
fn both_sides_have_the_same_versions_of_the_crates() {
    let benches = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benches");
    let crates = |file: &str| -> Vec<String> {
        let lock = std::fs::read_to_string(benches.join(file)).unwrap().replace("\r\n", "\n");
        let packages = lock.split("[[package]]\n").skip(1).filter(|p| p.contains("\nsource = "));
        packages.map(|p| p.lines().take(2).collect::<Vec<_>>().join(" ")).collect()
    };
    let (ours, theirs) = (crates("crates/package.lock"), crates("rivals/Cargo.lock"));
    let missing: Vec<&String> = ours.iter().filter(|c| !theirs.contains(c)).collect();
    assert!(ours.len() > 4 && missing.is_empty(), "`benches/rivals` has other versions of {missing:?}");
}

/// A folder with the program that `--compile` makes long.
fn long_program(tag: &str) -> PathBuf {
    let folder = project(tag, "", "");
    let from = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benches/compile");
    std::fs::create_dir_all(folder.join("benches/compile")).unwrap();

    for file in std::fs::read_dir(from).unwrap() {
        let file = file.unwrap();
        std::fs::copy(file.path(), folder.join("benches/compile").join(file.file_name())).unwrap();
    }

    folder
}

#[test]
fn bench_times_the_compiler() {
    let folder = long_program("compile");
    let out = bench(&folder, &["--compile", "200"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}{}", String::from_utf8_lossy(&out.stderr));
    assert!(!text.contains("failed") && !text.contains("over "), "{text}");

    for row in
        ["nozomi check", "cargo check", "nozomi build --debug", "cargo build --release", "nozomi run", "cargo run"]
    {
        let line = text.lines().find(|l| l.trim_start().starts_with(&format!("{row}  ")));
        assert!(line.is_some_and(|l| l.contains(" ms ") || l.contains(" s ")), "{row} in {text}");
    }

    let head = text.lines().find(|l| l.starts_with("seconds in each step")).expect("the steps");
    assert!(["parse", "check", "lower", "ownership", "rustc"].iter().all(|step| head.contains(step)), "{head}");
    assert!(!folder.join("target/bench/compile").exists(), "the programs are still there");
}

/// No step may look through the whole program for each of its lines.
#[test]
fn a_long_program_is_checked_as_fast_as_a_short_one() {
    let folder = long_program("compile-grows");
    let read = |name: &str| std::fs::read_to_string(folder.join("benches/compile").join(name)).unwrap();
    let (part, shared) = (read("part.nz"), read("shared.nz"));

    let program = |parts: usize| {
        let program = folder.join(format!("of{parts}"));
        std::fs::create_dir_all(&program).unwrap();
        std::fs::write(program.join("shared.nz"), &shared).unwrap();
        let (mut mods, mut calls) = (String::new(), String::new());

        for n in 0..parts {
            let text = part.replace("NNNN", &format!("{n:04}")).replace("EDIT", "3");
            std::fs::write(program.join(format!("part{n:04}.nz")), text).unwrap();
            mods.push_str(&format!("mod Part{n:04}\n"));
            calls.push_str(&format!("  sum = Part{n:04}.run{n:04} sum\n"));
        }

        let main = format!("mod Shared\n{mods}\nlet main () =\n  let mut sum: u64 = 1\n{calls}  print sum\n");
        std::fs::write(program.join("main.nz"), main).unwrap();
        program
    };
    let (short, long) = (program(40), program(320));
    let (mut least_short, mut least_long) = (f64::MAX, f64::MAX);

    // Other programs can make a run slower, also by the time of the processors, but never faster: so
    // take the least of several, in turns. Eight checks of the short program take as long as one of
    // the long one, so that both are as likely to find the computer less busy.
    for turn in 0..20 {
        least_short = least_short.min((0..8).map(|_| seconds_of_check(&short)).sum());
        least_long = least_long.min(seconds_of_check(&long));

        if turn >= 2 && least_long < least_short * 1.5 {
            break;
        }
    }

    let times = least_long / least_short;
    assert!(times < 1.5, "a line of a long program took {times:.1} times as long: {least_long} seconds in all");
}

/// How long processors worked on `nozomi check`, without the time that it waited for one.
fn seconds_of_check(program: &Path) -> f64 {
    let mut shell = Command::new("sh");
    shell.args(["-c", "\"$0\" check main.nz && times", env!("CARGO_BIN_EXE_nozomi")]).current_dir(program);
    let out = shell.output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    // A line for the shell and one for what it ran, as `0m1.250s 0m0.031s`.
    let lines: Vec<&str> = text.lines().collect();
    assert!(out.status.success() && lines.len() == 2, "{text}{}", String::from_utf8_lossy(&out.stderr));
    let line = lines[1];
    let seconds = |time: &str| {
        let (minutes, seconds) = time.trim_end_matches('s').split_once('m')?;
        Some(minutes.parse::<f64>().ok()? * 60.0 + seconds.replace(',', ".").parse::<f64>().ok()?)
    };
    line.split_whitespace().map(|time| seconds(time).unwrap_or_else(|| panic!("no time: {line}"))).sum()
}

#[test]
fn bench_says_when_the_languages_compute_something_else() {
    let folder = long_program("compile-differs");
    let part = folder.join("benches/compile/part.rs");
    let text = std::fs::read_to_string(&part).unwrap();
    std::fs::write(&part, text.replace("EDIT", "EDIT + 1")).unwrap();
    let out = bench(&folder, &["--compile", "100"]);
    assert!(!out.status.success());
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(errors.contains("`cargo run` prints something else than `nozomi run`"), "{errors}");
    assert!(!folder.join("target/bench/compile").exists(), "the programs are still there");
}

#[test]
fn bench_wants_numbers_of_lines() {
    let folder = project("compile-words", "", "");

    for wrong in ["many", "0", "-5"] {
        let out = bench(&folder, &["--compile", wrong]);
        assert!(!out.status.success());
        let errors = String::from_utf8_lossy(&out.stderr);
        assert!(
            errors.contains(&format!("`--compile` takes numbers of lines, as in `--compile 10000`, and not `{wrong}`")),
            "{errors}"
        );
    }
}

#[test]
fn the_long_program_lints_and_is_canonical() {
    let folder = long_program("compile-lint");
    let read = |name: &str| std::fs::read_to_string(folder.join("benches/compile").join(name)).unwrap();
    std::fs::write(folder.join("shared.nz"), read("shared.nz")).unwrap();
    std::fs::write(folder.join("part0000.nz"), read("part.nz").replace("NNNN", "0000").replace("EDIT", "3")).unwrap();
    let main = "mod Shared\nmod Part0000\n\nlet main () = print (Part0000.run0000 1)\n";
    std::fs::write(folder.join("main.nz"), main).unwrap();

    for args in
        [&["lint", "main.nz"][..], &["check", "--canonical", "part0000.nz"], &["check", "--canonical", "shared.nz"]]
    {
        let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).current_dir(&folder).output().unwrap();
        let text = [out.stdout, out.stderr].concat();
        assert!(out.status.success() && text.is_empty(), "{args:?}:\n{}", String::from_utf8_lossy(&text));
    }
}

/// A folder with a result file, whose numbers are made up, and nothing to time.
fn results(tag: &str, change: impl Fn(String) -> String) -> PathBuf {
    let folder = for_test(&format!("bench-{tag}"));
    let kept = folder.join("benches/results/0.0.1");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("2026-01-02-0304.json"), change(include_str!("fixtures/bench/result.json").into()))
        .unwrap();
    folder
}

/// `RESULTS.md` and the charts, by name.
fn page(benches: &Path) -> Vec<(String, String)> {
    let charts = std::fs::read_dir(benches.join("charts")).into_iter().flatten().map(|e| e.unwrap().path());
    let files = charts.chain([benches.join("RESULTS.md")]).filter(|p| p.exists());
    let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
    let mut all: Vec<_> = files.map(|p| (name(&p), std::fs::read_to_string(&p).unwrap())).collect();
    all.sort();
    all
}

#[test]
fn the_page_is_written_from_the_result_file_alone() {
    let folder = results("page", |text| text);
    std::fs::create_dir_all(folder.join("benches/charts")).unwrap();
    std::fs::write(folder.join("benches/charts/removed.svg"), "<svg/>").unwrap();
    let out = bench(&folder, &["--page"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let files = page(&folder.join("benches"));
    let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
    let charts = ["count_b", "json_filter", "size_hello", "tool_find_name", "word_freq"]
        .map(|n| [format!("{n}-dark.svg"), format!("{n}.svg")]);
    assert_eq!(names, [&["RESULTS.md".to_string()], &charts.concat()[..]].concat());

    let text = &files[0].1;
    let at = |row: &str| text.find(row).unwrap_or_else(|| panic!("no {row} in {text}"));
    // Groups have an order of their own, and programs that of the alphabet.
    let order = [
        "## JSON",
        "| [`json_filter`]",
        "## Words",
        "| [`count_b`]",
        "| [`word_freq`]",
        "## Size",
        "| [`size_hello`]",
        "## Tools",
        "| [`tool_find_name`]",
    ];
    assert!(order.windows(2).all(|two| at(two[0]) < at(two[1])), "{text}");
    assert!(!text.contains("## Search"), "a group without a benchmark: {text}");
    assert!(text.contains("results/0.0.1/2026-01-02-0304.json"), "{text}");
    // The faster of the two ways to build the Rust, the fastest tuned one, and a library in C++.
    at("| [`word_freq`](#word_freq) | 35.0 ms | 45.0 ms | 36.0 ms (`hashbrown`) | 28.0 ms<br>30.0 ms (`unordered_dense`) \
        | 70.0 ms | 200.0 ms | 0.97x (0.97 to 0.97) | The hash, as in the maps.");
    // It has a tuned Rust that this run didn't time, so the cell is empty.
    at("| [`json_filter`](#json_filter) | 40.0 ms | - |  | - | not installed | 30.0 ms |  | Rust and C++ come without");
    at("## Size\n\nA program in Nozomi is larger than the same one in Rust.");
    at("| [`size_hello`](#size_hello) | 583 KB | 471 KB | - | 1.6 MB | 1.24x | - |");
    at("| slow crate | tuned Rust | 41.0 ms |");
    at("| Rust | same steps | 471 KB | 343 KB | 153 KB | 1.24x |");
    at("| Go | same steps | 1.6 MB | - | - | 0.36x |");
}

/// A page about speed has to say what a build costs. A command without a number has an empty cell.
#[test]
fn the_page_says_how_long_building_takes() {
    let folder = results("builds", |text| text);
    assert!(bench(&folder, &["--page"]).status.success());
    let text = &page(&folder.join("benches"))[0].1;
    let (_, building) = text.split_once("## Building\n").unwrap();
    let (building, _) = building.split_once("## JSON\n").unwrap();

    for part in [
        "| Command | 1,000 lines, from nothing | 1,000 lines, after a change | 10,000 lines, from nothing |",
        "| `nozomi build` | 900 ms | 600 ms | 4.10 s | 4.00 s |",
        "| `cargo build --release` | 800 ms | 500 ms | | |",
        "| `nozomi run`, until its first line | 20 ms | 18 ms | 90 ms | 91 ms |",
        "never compiles faster than `rustc`",
    ] {
        assert!(building.contains(part), "no {part} in {building}");
    }
}

/// An older run didn't measure it, so there is nothing to show.
#[test]
fn a_run_without_build_times_has_no_table_of_them() {
    let folder = results("no-builds", |text| {
        let (before, rest) = text.split_once(" \"builds\": [").unwrap();
        let (_, after) = rest.split_once(" \"benchmarks\": [").unwrap();
        format!("{before} \"benchmarks\": [{after}")
    });
    assert!(bench(&folder, &["--page"]).status.success());
    assert!(!page(&folder.join("benches"))[0].1.contains("## Building"));
}

/// The races are our own choice, so their number says nothing.
#[test]
fn the_page_counts_no_wins() {
    let folder = results("no-wins", |text| text);
    assert!(bench(&folder, &["--page"]).status.success());
    let text = page(&folder.join("benches"))[0].1.to_lowercase();
    let (languages, _) = text.split_once("## the computer").unwrap();
    assert!(!languages.contains("older than the column for tuned rust"), "{text}");

    for word in [" wins ", " loses ", "best rival", "unsafe"] {
        assert!(!languages.contains(word), "{word} in {text}");
    }
}

/// An old run has no number for it, and nobody invents one.
#[test]
fn a_run_without_tuned_rust_leaves_its_column_empty() {
    let folder = results("no-tuned", |text| {
        let (before, rest) = text.split_once("    \"hashbrown\": {\n").unwrap();
        let (_, after) = rest.split_once("    \"C++\": {\n").unwrap();
        format!("{before}    \"C++\": {{\n{after}")
    });
    let out = bench(&folder, &["--page"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = &page(&folder.join("benches"))[0].1;
    assert!(text.contains("This run is older than the column for tuned Rust."), "{text}");
    let row = "| [`word_freq`](#word_freq) | 35.0 ms | 45.0 ms |  | 28.0 ms | 70.0 ms | 200.0 ms |  |";
    assert!(text.contains(row), "{text}");
}

/// They have a table of their own after all the languages, with a row for each tool.
#[test]
fn real_tools_are_apart_from_the_languages() {
    let folder = results("tools", |text| text);
    assert!(bench(&folder, &["--page"]).status.success());
    let text = &page(&folder.join("benches"))[0].1;
    let (_, tools) = text.split_once("## Tools\n").unwrap();
    let (tools, _) = tools.split_once("## The Computer").unwrap();
    assert!(tools.starts_with("\n**This is a check, and no race between equals.**"), "{tools}");
    assert!(!tools.contains("x faster") && !tools.contains("x slower"), "{tools}");

    for part in [
        "| [`tool_find_name`](#tool_find_name) | GNU find | 35.0 ms | 28.0 ms | 1.25x (1.25 to 1.25) |",
        "| [`tool_find_name`](#tool_find_name) | find of macOS | 35.0 ms | 70.0 ms | 0.50x (0.50 to 0.50) |",
        "| [`tool_find_name`](#tool_find_name) | fd | 35.0 ms | not installed | - |",
        "The program in Nozomi is [find_files](../comparisons/find_files/main.nz), with 29 lines.",
        "| GNU find | `gfind tree -name '*a\\|b*'` | find (GNU findutils) 4.10.0 |",
        "| GNU find | real tool | 28.0 ms |",
    ] {
        assert!(tools.contains(part), "no {part} in {tools}");
    }
}

/// With an input of one small file, instead of the large ones.
#[test]
fn bench_races_a_tool_against_the_real_one() {
    let folder = project("tool", "let main () = print \"42\"\n", "fn main() { println!(\"42\") }\n");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparisons/tools/count.nz");
    std::fs::create_dir_all(folder.join("comparisons/tools")).unwrap();
    std::fs::copy(source, folder.join("comparisons/tools/count.nz")).unwrap();
    let script = "import pathlib, sys\nfolder = pathlib.Path(sys.argv[1])\nfolder.mkdir(parents=True)\n\
                  (folder / 'server.log').write_text('a\\nb\\n')\n";
    std::fs::write(folder.join("comparisons/inputs.py"), script).unwrap();
    let report = format!("--report={}", folder.join("report").display());
    let out = bench(&folder, &["tool_count_lines", &report]);
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{stdout}{stderr}");
    assert!(stdout.contains("tool_count_lines") && !stdout.contains("small"), "{stdout}");

    let json = std::fs::read_to_string(folder.join("report/report.json")).unwrap();
    assert!(json.contains("\"group\": \"Tools\"") && json.contains("\"lines\": 25"), "{json}");
    assert!(json.contains("\"command\":\"count --lines server.log\""), "{json}");
    assert!(json.contains("wc -l server.log\",\"version\":") && json.contains("\"kind\":\"real tool\""), "{json}");
    assert!(!json.contains("only plain languages") && !json.contains(&*folder.to_string_lossy()), "{json}");
}

#[test]
fn the_page_takes_the_newest_run() {
    let folder = results("newest", |text| text);
    let newer = include_str!("fixtures/bench/result.json").replace("2026-01-02T", "2026-01-10T");
    std::fs::create_dir_all(folder.join("benches/results/0.0.0")).unwrap();
    std::fs::write(folder.join("benches/results/0.0.0/other.json"), newer).unwrap();
    assert!(bench(&folder, &["--page"]).status.success());
    assert!(page(&folder.join("benches"))[0].1.contains("results/0.0.0/other.json"));
}

fn twice_as_slow_as_itself(text: String) -> String {
    let (before, itself) = text.split_once("\"itself\"").unwrap();
    let (numbers, after) = itself.split_once("\"samples\": [").unwrap();
    let (_, after) = after.split_once(']').unwrap();
    format!("{before}\"itself\"{numbers}\"samples\": [17.4,17.5,17.5,17.6]{after}")
}

/// Also when the file says something else about itself.
#[test]
fn a_bad_run_never_becomes_a_page() {
    type Change = fn(String) -> String;
    let bad: [(&str, Change, &str); 7] = [
        ("busy", |t| t.replace("\"others_busy_pct\": 1.5", "\"others_busy_pct\": 41.5"), "used 42% of the processors"),
        (
            "unknown",
            |t| t.replace("\"others_busy_pct\": 1.5", "\"others_busy_pct\": null"),
            "how busy the computer was",
        ),
        ("dirty", |t| t.replace("changes\": false", "changes\": true"), "aren't committed"),
        ("itself", twice_as_slow_as_itself, "against itself"),
        ("tool", |t| t.replace("\"version\": \"says no version\",", ""), "doesn't say how"),
        ("whole-tool", |t| t.replace("\"slow crate\": {", "\"ripgrep\": {"), "a whole tool that does far more"),
        ("library", |t| t.replace("\"hashbrown\": \"0.17.2\"", ""), "nothing says which version"),
    ];

    for (tag, change, reason) in bad {
        let folder = results(tag, |text| {
            let changed = change(text.clone());
            assert_ne!(changed, text, "{tag} changes nothing");
            changed.replace("\"note\"", "\"publishable\": true, \"note\"")
        });
        let out = bench(&folder, &["--page"]);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && error.contains(reason), "{tag}: {error}");
        assert!(page(&folder.join("benches")).is_empty(), "{tag}");
    }
}

#[test]
fn a_run_that_nobody_can_repeat_is_not_published() {
    let folder = project("publish", "let main () = print \"42\"\n", "fn main() { println!(\"42\") }\n");
    let out = bench(&folder, &["--publish"]);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && error.contains("commit"), "{error}");
    assert!(!folder.join("benches/results").exists() && page(&folder.join("benches")).is_empty());

    let some = bench(&folder, &["--publish", "small"]);
    assert!(String::from_utf8_lossy(&some.stderr).contains("all the programs"), "{some:?}");
}

/// Nobody changes a number by hand: the page in this repository is what
/// `nozomi bench --page` makes of the newest result file.
#[test]
fn the_page_in_the_repository_is_what_its_result_file_says() {
    let benches = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benches");
    let committed = page(&benches);

    if !benches.join("results").exists() {
        assert!(committed.is_empty(), "there is a page, but no result file that it came from");
        return;
    }

    let folder = for_test("bench-repository");

    for version in std::fs::read_dir(benches.join("results")).unwrap().map(|e| e.unwrap()) {
        let to = folder.join("benches/results").join(version.file_name());
        std::fs::create_dir_all(&to).unwrap();

        for file in std::fs::read_dir(version.path()).unwrap().map(|e| e.unwrap()) {
            std::fs::copy(file.path(), to.join(file.file_name())).unwrap();
        }
    }

    let out = bench(&folder, &["--page"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(
        page(&folder.join("benches")) == committed,
        "`benches/RESULTS.md` or a chart isn't what the newest result file says: run `nozomi bench --page`"
    );
}
