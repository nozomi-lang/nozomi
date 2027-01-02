//! `RESULTS.md` and its charts, from one result file and nothing else.

use super::again::Reason;
use super::chart::{self, escape, Bar, Section};
use super::compile;
use super::groups::{self, Kind};
use super::languages::is_plain;
use super::measure::{Runs, Times, SMALL};
use super::real_tools;
use super::report::{Commands, Entry, Report, Unit};
use super::tuned::{self, About};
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
    runs: &'a Runs,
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
            all.push(Shown { kind: groups::kind(name, rival), name: plain, runs });
        }
    }

    all.sort_by_key(|s| s.kind);
    all
}

const ABOUT: &str = "`nozomi build` compiles through `rustc`, so plain loops run about as fast as in Rust, with \
    overflow checks always on. `nozomi run` starts small programs without a build. Where Nozomi and Rust are far \
    apart, the reason is mostly in what each comes with, and the last column says what that is.\n\n\
    - **Plain Rust** uses only what Rust comes with.\n\
    - **Tuned Rust** is what you would write if speed matters, with crates such as `hashbrown`. Compare Nozomi with \
    this one to learn something about the language. Where a race has none, the last column says why. \
    The numbers below each table have the ratio to every rival, also to plain Rust.\n\
    - **C++**, **Go** and **Python** use only what they come with. A library in C or C++ has its name next to its \
    time.\n\n";
const NOT_YET: &str =
    "This run is older than the column for tuned Rust. The column stays empty until the next one.\n\n";

const TIMES: &str = "| Program | Nozomi | Plain Rust | Tuned Rust | C++ | Go | Python | \
                     Nozomi / tuned Rust | What makes the difference |\n\
                     | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |\n";
const LARGER: &str =
    "A program in Nozomi is larger than the same one in Rust. It brings along more, such as what shows a \
                      crash with its lines, and it is built without `lto`. \
                      [The method](METHOD.md#how-big-a-program-is) has the sizes of these pieces.\n\n";
const SIZES: &str = "| Program | Nozomi | Rust | C++ | Go | Nozomi / Rust | Nozomi / C++ |\n\
                     | --- | ---: | ---: | ---: | ---: | ---: | ---: |\n";

/// `file` is the result file as a link from the page.
pub fn write(report: &Report, file: &str) -> Page {
    let mut entries: Vec<(&Entry, &Times)> =
        report.entries.iter().filter_map(|e| Some((e, e.times.as_ref().ok()?))).collect();
    entries.sort_by_key(|(e, _)| (groups::place(&e.group), &e.group, &e.name));

    let mut races = String::new();
    let mut charts = Vec::new();

    for group in entries.chunk_by(|a, b| a.0.group == b.0.group) {
        let _ = writeln!(races, "## {}\n", group[0].0.group);

        if group[0].0.commands.is_some() {
            races.push_str(&against_tools(group));
            group.iter().for_each(|(entry, times)| races.push_str(&details(entry, times, &mut charts)));
            continue;
        }

        let sizes = group[0].0.unit == Unit::Size;
        races.push_str(if sizes { LARGER } else { "" });
        races.push_str(if sizes { SIZES } else { TIMES });

        for (entry, times) in group {
            races.push_str(&if sizes { size_row(entry, times) } else { row(entry, times) });
        }

        races.push('\n');

        for (entry, times) in group {
            races.push_str(&details(entry, times, &mut charts));
        }
    }

    let mut md = String::from("# How Fast Nozomi Is\n\n");
    let hardware = &report.hardware;
    let runs = entries.iter().filter(|e| e.0.unit == Unit::Time).map(|e| e.1.new.seconds.len()).min().unwrap_or(0);
    let _ = writeln!(
        md,
        "Nozomi {} next to Rust, C++, Go and Python. The computer: {} with {}.\n",
        report.nozomi_version,
        hardware.cpu,
        system(report)
    );
    md.push_str(ABOUT);

    if !entries.iter().any(|(entry, times)| shown(&entry.name, times).iter().any(|s| s.kind == Kind::Tuned)) {
        md.push_str(NOT_YET);
    }

    let _ = writeln!(
        md,
        "All programs of a race get the same input and print exactly the same. Each one ran at least {runs} times, or 4 \
         times if it needs more than two seconds, in turns with the others, and its time is the one in the middle. \
         `1.20x (1.15 to 1.24)` means: Nozomi takes 1.20 times as long, and we are 95% sure that the real number is \
         between 1.15 and 1.24. Below 1, Nozomi takes less time. A difference of less than {:.0}% says nothing.\n",
        SMALL * 100.0
    );
    let _ = writeln!(
        md,
        "[How we measure](METHOD.md) says more, and [the result file]({file}) has every single time. This page is \
         written from that file by `nozomi bench --page`.\n"
    );
    md.push_str(&building(report));
    md.push_str(&races);
    md.push_str(&computer(report, &entries));
    Page { markdown: md, charts }
}

const BUILDING: &str = "## Building\n\n\
    What a program costs before it runs. `nozomi build` checks it, writes it as Rust, and `rustc` compiles that. So it \
    never compiles faster than `rustc`, and its own work comes on top. `nozomi run` starts a program without a build, \
    unless it needs one, for example for a Rust crate. Then it runs slower than after `nozomi build`.\n\n";

/// How long the same program takes to build in each language. Older runs didn't measure it.
fn building(report: &Report) -> String {
    let Some(first) = report.builds.first() else { return String::new() };
    let mut md = String::from(BUILDING);
    let heads = report.builds.iter().map(|b| {
        let lines = compile::thousands(b.lines);
        format!(" {lines} lines, from nothing | {lines} lines, after a change |")
    });
    let _ = writeln!(md, "| Command |{}", heads.collect::<String>());
    let _ = writeln!(md, "| --- |{}", " ---: | ---: |".repeat(report.builds.len()));

    for command in first.commands.iter().map(|b| &b.command) {
        let until = if command.ends_with(" run") { ", until its first line" } else { "" };
        let cells = report.builds.iter().map(|builds| match builds.commands.iter().find(|b| b.command == *command) {
            Some(b) => {
                let [first, again] = [&b.first, &b.again].map(|runs| compile::seconds(runs.median()));
                format!(" {first} | {again} |")
            }
            None => " | |".into(),
        });
        let _ = writeln!(md, "| `{command}`{until} |{}", cells.collect::<String>());
    }

    md.push_str(
        "\nThe program is the same in each language, and made for this. A change is another number in one function. \
         [How we measure](METHOD.md#how-long-the-compiler-takes) says what each command can keep for the next time, and \
         [a small program](../comparisons/README.md#from-a-change-to-the-result) has the way from a change to the \
         result.\n\n",
    );
    md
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

fn ratio(nozomi: &Runs, rival: &Runs) -> String {
    let ratio = nozomi.median() / rival.median();

    // A size is one exact number.
    if nozomi.seconds.len() == 1 {
        return format!("{ratio:.2}x");
    }

    let (low, high) = nozomi.ratio_range(rival);
    format!("{ratio:.2}x ({low:.2} to {high:.2})")
}

/// The numbers of one benchmark, as cells of its row.
struct Cells<'a> {
    unit: Unit,
    times: &'a Times,
    shown: Vec<Shown<'a>>,
}

impl<'a> Cells<'a> {
    fn of(entry: &'a Entry, times: &'a Times) -> Cells<'a> {
        Cells { unit: entry.unit, times, shown: shown(&entry.name, times) }
    }

    fn plain(&self, language: &str) -> Option<&Shown<'a>> {
        self.shown.iter().find(|s| s.name == language)
    }

    /// The fastest of a kind.
    fn best(&self, kind: Kind) -> Option<&Shown<'a>> {
        self.shown.iter().find(|s| s.kind == kind)
    }

    /// A library has its name next to the number.
    fn number(&self, rival: &Shown) -> String {
        let number = self.unit.show(rival.runs.median());
        if is_plain(rival.name) {
            number
        } else {
            format!("{number} (`{}`)", rival.name)
        }
    }

    fn language(&self, language: &str) -> String {
        let missing = || self.times.missing_rivals.iter().any(|m| m == language);
        match self.plain(language) {
            Some(rival) => self.number(rival),
            None if missing() => "not installed".into(),
            None => "-".into(),
        }
    }

    fn against(&self, rival: Option<&Shown>) -> String {
        rival.map_or("-".into(), |rival| ratio(&self.times.new, rival.runs))
    }
}

/// The row of a benchmark. A tuned Rust that wasn't timed leaves an empty cell, and one that
/// doesn't exist a `-`.
fn row(entry: &Entry, times: &Times) -> String {
    let (name, cells) = (&entry.name, Cells::of(entry, times));
    let (tuned, library) = (cells.best(Kind::Tuned), cells.best(Kind::Library));
    let (why, none) = match tuned::about(name) {
        Some(About::Differs(why)) => (why.to_string(), ""),
        Some(About::None(why)) => (format!("No tuned Rust: {why}"), "-"),
        None => (String::new(), "-"),
    };
    let tuned_time = tuned.map_or(none.into(), |tuned| cells.number(tuned));
    let tuned_ratio = tuned.map_or(none.into(), |tuned| cells.against(Some(tuned)));
    let cpp = match (cells.language("C++"), library.map(|library| cells.number(library))) {
        (plain, None) => plain,
        (plain, Some(library)) if plain == "-" => library,
        (plain, Some(library)) => format!("{plain}<br>{library}"),
    };
    format!(
        "| [`{name}`](#{name}) | {} | {} | {tuned_time} | {cpp} | {} | {} | {tuned_ratio} | {why} |\n",
        entry.unit.show(times.new.median()),
        cells.language("Rust"),
        cells.language("Go"),
        cells.language("Python"),
    )
}

fn size_row(entry: &Entry, times: &Times) -> String {
    let (name, cells) = (&entry.name, Cells::of(entry, times));
    format!(
        "| [`{name}`](#{name}) | {} | {} | {} | {} | {} | {} |\n",
        entry.unit.show(times.new.median()),
        cells.language("Rust"),
        cells.language("C++"),
        cells.language("Go"),
        cells.against(cells.plain("Rust")),
        cells.against(cells.plain("C++")),
    )
}

/// The races against real tools. Each tool has a row, because even one that is far
/// behind the fastest can be the one that everybody uses.
fn against_tools(group: &[(&Entry, &Times)]) -> String {
    let mut table = String::from(
        "| Race | Against | Nozomi | The tool | Nozomi / the tool |\n| --- | --- | ---: | ---: | ---: |\n",
    );

    for (entry, times) in group {
        let (name, unit) = (&entry.name, entry.unit);
        let start = |tool: &str| format!("| [`{name}`](#{name}) | {tool} | {} |", unit.show(times.new.median()));

        for tool in shown(name, times) {
            let time = unit.show(tool.runs.median());
            let _ = writeln!(table, "{} {time} | {} |", start(tool.name), ratio(&times.new, tool.runs));
        }

        for tool in &times.missing_rivals {
            let _ = writeln!(table, "{} not installed | - |", start(tool));
        }
    }

    format!("{}\n\n{table}\n", real_tools::ABOUT)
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
    let all = report.entries.iter().flat_map(|e| &e.measured_again);
    let all: Vec<Reason> = all.chain(report.builds.iter().flat_map(|b| &b.measured_again)).copied().collect();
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

    let busy = entries.iter().filter_map(|e| e.1.busy).chain(report.builds.iter().filter_map(|b| b.busy));
    let busy = busy.fold(0.0, f64::max);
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
