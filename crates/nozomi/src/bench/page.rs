//! `RESULTS.md` and its charts, from one result file and nothing else.

use super::again::Reason;
use super::chart::{self, escape, Bar, Section};
use super::groups::{self, Kind};
use super::measure::{Runs, Times, Verdict, SMALL};
use super::real_tools;
use super::report::{Commands, Entry, Report, Unit};
use std::fmt::Write as _;

pub struct Page {
    pub markdown: String,
    /// The name of each file in `charts`, and the file.
    pub charts: Vec<(String, String)>,
}

/// One rival, as a reader sees it.
struct Shown<'a> {
    kind: Kind,
    name: &'a str,
    column: usize,
    runs: &'a Runs,
}

const COLUMNS: [&str; 4] = ["Rust", "C++", "Go", "Python"];

fn column(rival: &str) -> usize {
    match rival {
        "C++" => 1,
        "Go" => 2,
        "Python" => 3,
        _ => 0,
    }
}

/// The rivals, the fastest of each kind first. `benches/x.rs` is built in two
/// ways, and only the faster one counts.
fn shown<'a>(name: &str, times: &'a Times) -> Vec<Shown<'a>> {
    let mut all: Vec<Shown> = Vec::new();
    let mut rivals: Vec<&(String, Runs)> = times.rivals.iter().collect();
    rivals.sort_by(|a, b| a.1.median().total_cmp(&b.1.median()));

    for (rival, runs) in rivals {
        let plain = if rival == "Rust (LTO)" { "Rust" } else { rival };

        if !all.iter().any(|s| s.name == plain) {
            all.push(Shown { kind: groups::kind(name, rival), name: plain, column: column(rival), runs });
        }
    }

    all.sort_by_key(|s| s.kind);
    all
}

/// `file` is the result file as a link from the page.
pub fn write(report: &Report, file: &str) -> Page {
    let mut entries: Vec<(&Entry, &Times)> =
        report.entries.iter().filter_map(|e| Some((e, e.times.as_ref().ok()?))).collect();
    entries.sort_by_key(|(e, _)| (groups::place(&e.group), &e.group, &e.name));

    let mut races = String::new();
    let mut charts = Vec::new();
    let (mut speeds, mut sizes) = (Vec::new(), Vec::new());

    for group in entries.chunk_by(|a, b| a.0.group == b.0.group) {
        let _ = writeln!(races, "## {}\n", group[0].0.group);

        if group[0].0.commands.is_some() {
            races.push_str(&against_tools(group));
            group.iter().for_each(|(entry, times)| races.push_str(&details(entry, times, &mut charts)));
            continue;
        }

        let _ =
            writeln!(races, "| Program | Race | Nozomi | {} | Nozomi / best rival | Nozomi is |", COLUMNS.join(" | "));
        let _ = writeln!(races, "| --- | --- | ---: |{} ---: | --- |", " ---: |".repeat(COLUMNS.len()));

        for (entry, times) in group {
            for (row, verdict) in rows(entry, times) {
                races.push_str(&row);

                let about = if entry.unit == Unit::Size { &mut sizes } else { &mut speeds };
                about.extend(verdict);
            }
        }

        races.push('\n');

        for (entry, times) in group {
            races.push_str(&details(entry, times, &mut charts));
        }
    }

    let mut md = String::from("# How Fast Nozomi Is\n\n");
    let hardware = &report.hardware;
    let (won, lost, open) = count(&speeds);
    let runs = entries.iter().filter(|e| e.0.unit == Unit::Time).map(|e| e.1.new.seconds.len()).min().unwrap_or(0);
    let _ = writeln!(
        md,
        "Nozomi {} against Rust, C++, Go and Python, each with only what it comes with. The computer: {} with {}.\n",
        report.nozomi_version,
        hardware.cpu,
        system(report)
    );
    let _ = writeln!(
        md,
        "**Of {} races, Nozomi wins {won} and loses {lost}. In {open} there is no clear difference.**\n",
        speeds.len()
    );

    if !sizes.is_empty() {
        let (smaller, larger, same) = count(&sizes);
        let _ = writeln!(
            md,
            "Those are about time. In {} more, about the size of the finished program, Nozomi's is smaller in \
             {smaller} and larger in {larger}. In {same} there is no clear difference.\n",
            sizes.len()
        );
    }

    let _ = writeln!(
        md,
        "All programs of a race get the same input and print exactly the same. Each one ran at least {runs} times, or 4 \
         times if it needs more than two seconds, in turns with the others, and its time is the one in the middle. `2.00x (1.95 to 2.04)` means: Nozomi takes \
         twice as long as the best rival, and we are 95% sure that the real number is between 1.95 and 2.04. If that \
         could as well be 1, or is less than {:.0}% away from it, there is no clear difference.\n",
        SMALL * 100.0
    );
    md.push_str(
        "There are three kinds of race, and each has a row of its own:\n\n\
         - **same steps**: the rival does the same work in the same order.\n\
         - **own style**: each program is written the way its own people write it.\n\
         - **unsafe**: the rival is C++, where nothing checks for wrong memory or for numbers that got too large. \
         Nozomi always checks.\n\n",
    );
    let _ = writeln!(
        md,
        "[How we measure](METHOD.md) says more, and [the result file]({file}) has every single time. This page is \
         written from that file by `nozomi bench --page`.\n"
    );
    md.push_str(&races);
    md.push_str(&computer(report, &entries));
    Page { markdown: md, charts }
}

/// How many were better, worse and the same.
fn count(all: &[Verdict]) -> (usize, usize, usize) {
    let [better, worse, same] =
        [Verdict::Better, Verdict::Worse, Verdict::Same].map(|verdict| all.iter().filter(|v| **v == verdict).count());
    (better, worse, same)
}

fn system(report: &Report) -> String {
    let os = match report.hardware.os.as_str() {
        "macos" => "macOS ",
        // Its version starts with the name.
        "linux" => "",
        other => other,
    };
    format!("{os}{}", report.hardware.os_version)
}

fn verdict(unit: Unit, ratio: f64, verdict: Verdict) -> String {
    match verdict {
        Verdict::Same => unit.word(verdict).into(),
        Verdict::Better => format!("{:.2}x {}", 1.0 / ratio, unit.word(verdict)),
        Verdict::Worse => format!("{ratio:.2}x {}", unit.word(verdict)),
    }
}

fn ratio(nozomi: &Runs, rival: &Runs) -> String {
    let ratio = nozomi.median() / rival.median();

    // A size is one exact number.
    if nozomi.seconds.len() == 1 {
        return format!("{ratio:.2}x");
    }

    let (low, high) = nozomi.ratio_range(rival);
    format!("{ratio:.2}x ({low:.2} to {high:.2})")
}

/// One row for each kind of race that a benchmark has.
fn rows(entry: &Entry, times: &Times) -> Vec<(String, Option<Verdict>)> {
    let shown = shown(&entry.name, times);
    let unit = entry.unit;
    let start = |kind: &str| {
        let name = &entry.name;
        format!("| [`{name}`](#{name}) | {kind} | {} |", unit.show(times.new.median()))
    };
    let mut rows = Vec::new();

    for kind in Kind::ALL {
        let mut cells: [Vec<String>; COLUMNS.len()] = Default::default();

        for rival in shown.iter().filter(|s| s.kind == kind) {
            cells[rival.column].push(unit.show(rival.runs.median()));
        }

        for missing in times.missing_rivals.iter().filter(|m| groups::kind(&entry.name, m) == kind) {
            cells[column(missing)].push(format!("{missing}: not installed"));
        }

        if cells.iter().all(Vec::is_empty) {
            continue;
        }

        let best = shown.iter().find(|s| s.kind == kind).map(|s| s.runs);
        let won = best.map(|best| times.new.verdict(best));
        let end = best.zip(won).map_or("- | no rival".into(), |(best, won)| {
            let how_much = times.new.median() / best.median();
            format!("{} | {}", ratio(&times.new, best), verdict(unit, how_much, won))
        });
        let cells = cells.map(|c| if c.is_empty() { "-".into() } else { c.join("<br>") });
        rows.push((format!("{} {} | {end} |\n", start(kind.name()), cells.join(" | ")), won));
    }

    if rows.is_empty() {
        rows.push((format!("{}{} - | no rival |\n", start("-"), " - |".repeat(COLUMNS.len())), None));
    }

    rows
}

/// The races against real tools. Each tool has a row, because even one that is far
/// behind the fastest can be the one that everybody uses. Only the fastest of each race
/// counts above the table.
fn against_tools(group: &[(&Entry, &Times)]) -> String {
    let mut table = String::from(
        "| Race | Against | Nozomi | The tool | Nozomi / the tool | Nozomi is |\n| --- | --- | ---: | ---: | ---: | --- |\n",
    );
    let mut against_fastest = Vec::new();

    for (entry, times) in group {
        let (name, unit) = (&entry.name, entry.unit);
        let start = |tool: &str| format!("| [`{name}`](#{name}) | {tool} | {} |", unit.show(times.new.median()));

        for (place, tool) in shown(name, times).iter().enumerate() {
            let won = times.new.verdict(tool.runs);
            let how_much = times.new.median() / tool.runs.median();
            let (time, word) = (unit.show(tool.runs.median()), verdict(unit, how_much, won));
            let _ = writeln!(table, "{} {time} | {} | {word} |", start(tool.name), ratio(&times.new, tool.runs));

            if place == 0 {
                against_fastest.push(won);
            }
        }

        for tool in &times.missing_rivals {
            let _ = writeln!(table, "{} not installed | - | - |", start(tool));
        }
    }

    let (won, lost, open) = count(&against_fastest);
    format!(
        "{}\n\n**Against the fastest tool of each race, Nozomi wins {won} and loses {lost}. In {open} there is no clear \
         difference.**\n\n{table}\n",
        real_tools::ABOUT
    )
}

/// What was run, and which version of each tool.
fn commands(commands: &Commands) -> String {
    let file = commands.source.rsplit('/').find(|part| *part != "main.nz").unwrap_or_default();
    let name = file.trim_end_matches(".nz");
    let code = |command: &str| format!("`{}`", command.replace('|', "\\|"));
    let mut md = format!(
        "The program in Nozomi is [{name}](../{}), with {} lines.\n\n| Program | Command | Version |\n| --- | --- | --- |\n\
         | Nozomi | {} | - |\n",
        commands.source,
        commands.lines,
        code(&commands.nozomi)
    );

    for (tool, command, version) in &commands.rivals {
        let _ = writeln!(md, "| {tool} | {} | {version} |", code(command));
    }

    md.push('\n');
    md
}

/// The chart of a benchmark, and all its numbers.
fn details(entry: &Entry, times: &Times, charts: &mut Vec<(String, String)>) -> String {
    let (name, unit) = (&entry.name, entry.unit);
    let shown = shown(name, times);
    let bar = |name: &str, runs: &Runs| Bar { name: name.into(), value: runs.median(), text: unit.show(runs.median()) };
    let nozomi = bar("Nozomi", &times.new);
    let sections: Vec<Section> = shown
        .chunk_by(|a, b| a.kind == b.kind)
        .map(|rivals| Section {
            name: rivals[0].kind.name(),
            bars: rivals.iter().map(|r| bar(r.name, r.runs)).collect(),
        })
        .collect();
    let bars = std::iter::once(&nozomi).chain(sections.iter().flat_map(|s| &s.bars));
    let words: Vec<String> = bars.map(|b| format!("{} {}", b.name, b.text)).collect();
    let alt = format!("{}: {}", entry.title, words.join(", "));
    charts.push((format!("{name}.svg"), chart::light(&alt, &nozomi, &sections)));
    charts.push((format!("{name}-dark.svg"), chart::dark(&alt, &nozomi, &sections)));

    let mut md = format!("### {name}\n\n{}.", entry.title);

    if let Some(caveats) = &entry.caveats {
        let _ = write!(md, " {caveats}");
    }

    let alt = escape(&alt);
    let _ = write!(
        md,
        "\n\n<picture>\n  <source media=\"(prefers-color-scheme: dark)\" srcset=\"charts/{name}-dark.svg\">\n  \
         <img src=\"charts/{name}.svg\" width=\"640\" alt=\"{alt}\">\n</picture>\n\n\
         <details><summary>All the numbers</summary>\n\n"
    );
    md.push_str(&entry.commands.as_ref().map(commands).unwrap_or_default());
    md.push_str(&numbers(entry, times));
    md.push_str("\n</details>\n\n");
    md
}

pub fn numbers(entry: &Entry, times: &Times) -> String {
    let (unit, new) = (entry.unit, &times.new);
    let mut all: Vec<(String, &str, &Runs)> = vec![("Nozomi".into(), "", new)];
    all.extend(times.itself.as_ref().map(|r| ("Nozomi, the same program again".into(), "", r)));
    all.extend(times.tuned.as_ref().map(|r| ("Nozomi, tuned for this processor".into(), "", r)));
    all.extend(times.wrapping.as_ref().map(|r| ("Nozomi, without overflow checks".into(), "", r)));
    let mut rivals: Vec<_> = times.rivals.iter().map(|(n, r)| (groups::kind(&entry.name, n), n, r)).collect();
    rivals.sort_by(|a, b| (a.0, a.2.median()).partial_cmp(&(b.0, b.2.median())).unwrap());
    all.extend(rivals.into_iter().map(|(kind, name, runs)| (name.clone(), kind.name(), runs)));

    // A size is one number, and has no memory.
    let timed = unit == Unit::Time;
    let bytes = |size: Option<u64>| size.map_or("-".into(), |size| Unit::Size.show(size as f64));
    let columns: [(&str, bool, &dyn Fn(&Runs) -> String); 8] = [
        (if timed { "Time" } else { "Size" }, true, &|r| unit.show(r.median())),
        ("Without symbols", all.iter().any(|a| a.2.stripped.is_some()), &|r| bytes(r.stripped)),
        ("Then packed with `gzip`", all.iter().any(|a| a.2.packed.is_some()), &|r| bytes(r.packed)),
        ("95 of 100 runs took at most", timed, &|r| unit.show(r.p95())),
        ("Nozomi / this", true, &|r| ratio(new, r)),
        ("Most memory", timed && new.memory > 0, &|r| Unit::Size.show(r.memory as f64)),
        ("Size of the program", timed && all.iter().any(|a| a.2.size.is_some()), &|r| bytes(r.size)),
        ("Instructions", all.iter().any(|a| a.2.instructions.is_some()), &|r| {
            r.instructions.map_or("-".into(), |n| format!("{:.1} million", n as f64 / 1e6))
        }),
    ];
    let columns: Vec<_> = columns.iter().filter(|c| c.1).collect();
    let mut md = format!("| Program | Race |{}\n", columns.iter().map(|c| format!(" {} |", c.0)).collect::<String>());
    let _ = writeln!(md, "| --- | --- |{}", " ---: |".repeat(columns.len()));

    for (name, kind, runs) in &all {
        let kind = if kind.is_empty() { "-" } else { kind };
        let cells: String = columns
            .iter()
            .map(|c| {
                if std::ptr::eq(*runs, new) && c.0 == "Nozomi / this" {
                    " - |".into()
                } else {
                    format!(" {} |", c.2(runs))
                }
            })
            .collect();
        let _ = writeln!(md, "| {name} | {kind} |{cells}");
    }

    md
}

/// How often in the whole run, and why.
fn measured_again(report: &Report) -> String {
    let all: Vec<Reason> = report.entries.iter().flat_map(|e| e.measured_again.clone()).collect();
    let count = |reason| all.iter().filter(|r| **r == reason).count();

    match all.as_slice() {
        [] => "never".into(),
        [reason] => format!("once, because {}", reason.text()),
        _ => {
            let reasons = Reason::ALL.into_iter().filter(|r| count(*r) > 0);
            let why: Vec<String> = reasons.map(|r| format!("{} because {}", count(r), r.text())).collect();
            format!("{} times: {}", all.len(), why.join(", "))
        }
    }
}

/// What it ran on, and how good the run was.
fn computer(report: &Report, entries: &[(&Entry, &Times)]) -> String {
    let hardware = &report.hardware;
    let mut md = String::from("## The Computer and the Run\n\n| | |\n| --- | --- |\n");
    let mut row = |name: &str, value: &str| _ = writeln!(md, "| {name} | {value} |");
    row("Processor", &format!("{}, {} cores ({})", hardware.cpu, hardware.cores, hardware.arch));
    row("Memory", &format!("{:.0} GiB", hardware.memory_gib()));
    row("System", &system(report));
    row("Day", &report.measured[..10.min(report.measured.len())]);
    row("Commit", &format!("`{}`", report.commit.as_deref().unwrap_or("unknown")));

    let busy = entries.iter().filter_map(|e| e.1.busy).fold(0.0, f64::max);
    row("Used by other programs", &format!("at most {:.0}% of the processors", busy * 100.0));
    row("Measured again", &measured_again(report));
    let itself = entries.iter().filter_map(|e| Some(e.1.new.median() / e.1.itself.as_ref()?.median()));
    let furthest = itself.map(|r| r.max(1.0 / r)).fold(1.0, f64::max);
    row("Nozomi against itself", &format!("no clear difference, at most {:.1}% apart", (furthest - 1.0) * 100.0));

    for (name, version) in hardware.tools.iter().chain(&hardware.libraries) {
        row(name, version);
    }

    md.push_str("\nHow each program was built:\n\n| Program | Command |\n| --- | --- |\n");
    report.built_with.iter().for_each(|(name, how)| _ = writeln!(md, "| {name} | `{how}` |"));
    md
}
