//! The races of tools written in Nozomi, from `comparisons`, against the real ones: the
//! one that everybody knows, and the fastest for the same job. They are a group of their
//! own in the results, because the two aren't equal: a real tool can do much more.

use super::groups::TOOL;
use super::measure::{Program, Programs, Rival, Times};
use super::report::{Commands, Entry, Unit};
use super::sha256::sha256;
use super::{in_parallel, run};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// It writes what the tools read.
const INPUTS: &str = "comparisons/inputs.py";
/// Each program and its file.
const PROGRAMS: [(&str, &str); 7] = [
    ("count", "comparisons/tools/count.nz"),
    ("sort_lines", "comparisons/tools/sort_lines.nz"),
    ("sum", "comparisons/tools/sum.nz"),
    ("pick", "comparisons/tools/pick.nz"),
    ("columns", "comparisons/tools/columns.nz"),
    ("search", "comparisons/search/main.nz"),
    ("find_files", "comparisons/find_files/main.nz"),
];

/// What the page says above the table.
pub const ABOUT: &str = "**This is a check, and no race between equals.** Is a small tool that you write yourself quick \
    enough? The real tools do far more, and those in Nozomi have only some of their options. Each stands next to the \
    one that everybody knows, and the fastest that we know for the same job.\n\n\
    So these numbers say nothing about the languages. `sha256sum` uses instructions that the processor has for SHA-256, and in \
    Nozomi it is written by hand. The search tool uses the crates `regex` and `memchr`, as `ripgrep` does. \
    `find_files` only knows a part of a name and an ending, and `fd` knows patterns.\n\n\
    All run with `LC_ALL=C`, so letters are bytes, and with one thread. A name with `_threads` at its end is the same \
    race again for a tool that can use more, with as many threads as it takes by itself. Each tool has a row of its own.";

/// What to change before the outputs are compared, where the tools don't agree on it.
type Same = fn(Vec<u8>) -> Vec<u8>;

struct Race {
    name: String,
    title: String,
    caveats: &'static str,
    /// The program in Nozomi with its arguments, as one would type it.
    nozomi: String,
    /// The same for each tool. It has the usual name: `sort` is also GNU's `gsort`.
    tools: Vec<String>,
    same: Same,
}

/// A race that is ready to run, and what a report says about it.
pub struct Ready {
    pub name: String,
    title: String,
    caveats: &'static str,
    commands: Commands,
    pub programs: Result<Programs, String>,
}

impl Ready {
    pub fn entry(&self, times: Result<Times, String>) -> Entry {
        Entry {
            name: self.name.clone(),
            group: "Tools".into(),
            title: self.title.clone(),
            caveats: Some(self.caveats.into()).filter(|c: &String| !c.is_empty()),
            flagship: false,
            unit: Unit::Time,
            times,
            measured_again: Vec::new(),
            commands: Some(self.commands.clone()),
        }
    }
}

const BY_HAND: &str = "`sum` is SHA-256 written by hand. The tools use instructions that the processor has just for \
                       this. Without them, GNU's needs about four times as long. With the Rust crate `sha2`, a \
                       Nozomi program uses them too, and is about as fast as the tools.";
const SPACES: &str = "GNU's `wc` puts other spaces between the numbers, so they don't count.";
const CSV: &str = "`xan` knows quotes in CSV. `cut` and `columns` don't.";
const TOTALS: &str = "`xan` gives the names in another order and calls the column something else, so that doesn't \
                      count. `awk` and `columns` don't know quotes in CSV.";
const ORDER: &str = "Each tool finds the files in another order, so the lines are sorted before they are compared.";
const BY_ITSELF: &str =
    "Each tool finds the files in another order, so the lines are sorted before they are compared. \
                         Each uses as many threads as it takes by itself: `search` up to 8, and `ripgrep` up to 12.";
const LEFT_OUT: &str = "Each tool finds the files in another order, so the lines are sorted before they are compared. \
                        `grep` doesn't know `.gitignore`, and is told what to leave out.";

const AWK: &str = "'!($2 in total) { names[++n] = $2 } { total[$2] += $5 } \
                   END { for (i = 1; i <= n; i++) printf \"%s,%.2f\\n\", names[i], total[names[i]] }'";
/// Only the `.gitignore` files in the folder count for `search`, so also for `rg`.
const RG: &str = "--no-config -nH --no-require-git --no-ignore-global --no-ignore-parent --no-ignore-dot \
                  --no-ignore-exclude";
const FD: &str = "fd --no-ignore --case-sensitive --fixed-strings --type file";
/// `find` goes into hidden folders, unless it is told not to.
const FIND: &str = "find tree -name '.?*' -prune -o -type f -name";

/// What it is, the pattern, and an option of `search` and of the others.
const IN_THE_LOG: [(&str, &str, &str, &str, &str); 5] = [
    ("rare", "a rare word", "deadlock", "", ""),
    ("common", "a common word", "INFO", "", ""),
    ("ignore_case", "two words in small or capital letters", "connection lost", "--ignore-case", "-i"),
    ("pattern", "a pattern with a fixed part", "ERROR .* timeout", "", ""),
    ("any", "a pattern without a fixed part", "[a-z]+[3-9]/[a-z]+", "", ""),
];
const IN_THE_CODE: [(&str, &str, &str, &str, &str); 5] = [
    ("rare", "a rare word", "fix_rounding", "", ""),
    ("common", "the files with a common word", "import", "--files-with-matches", "-l"),
    ("ignore_case", "a word in small or capital letters", "todo", "--ignore-case", "-i"),
    ("pattern", "a pattern with a fixed part", "let [a-z_]+ = parse_[a-z]+", "", ""),
    ("any", "a pattern without a fixed part", "[a-z]+_[a-z]+[(][0-9]+[)]", "", ""),
];

fn races() -> Vec<Race> {
    let mut all = Vec::new();
    let mut add = |name: &str, title: &str, caveats, same: Same, nozomi: &str, tools: &[&str]| {
        all.push(Race {
            name: format!("{TOOL}{name}"),
            title: title.into(),
            caveats,
            nozomi: nozomi.into(),
            tools: tools.iter().map(|tool| tool.to_string()).collect(),
            same,
        });
    };

    let what = "Count the lines, words and bytes of a text of 41 MB";
    add("count_all", what, SPACES, words, "count text.txt", &["wc text.txt"]);
    let what = "Count the lines of a log of 42 MB";
    add("count_lines", what, SPACES, words, "count --lines server.log", &["wc -l server.log"]);

    for (name, what, args, sort) in [
        ("sort_text", "Sort the 700,000 lines of a text", "text.txt", "text.txt"),
        ("sort_in_order", "Sort a log of 42 MB that is in order already", "server.log", "server.log"),
        ("sort_numbers", "Sort two million numbers", "--numeric numbers.txt", "-n numbers.txt"),
    ] {
        let nozomi = format!("sort_lines {args}");
        add(name, what, "", as_it_is, &format!("{nozomi} --one-core"), &[&format!("sort --parallel=1 {sort}")]);
        add(&threads(name), what, "", as_it_is, &nozomi, &[&format!("sort {sort}")]);
    }

    let what = "Work out the SHA-256 of a file of 41 MB";
    add("checksum", what, BY_HAND, as_it_is, "sum text.txt", &["sha256sum text.txt"]);

    let what = "Print the name of each of 250,000 things in a JSON file";
    let args = "'.items[].name' orders.json";
    let tools = [&*format!("jq -r {args}"), &format!("jaq -r {args}")];
    add("json_names", what, "", as_it_is, &format!("pick --raw {args}"), &tools);
    let what = "Print an object from each of 250,000 things in a JSON file";
    let args = "'.items[].stock' orders.json";
    let tools = [&*format!("jq {args}"), &format!("jaq {args}")];
    add("json_objects", what, "", as_it_is, &format!("pick {args}"), &tools);

    let what = "Print two columns of a CSV file with 1.1 million lines";
    let tools = ["cut -d, -f2,5 orders.csv", "xan select region,price orders.csv"];
    add("csv_columns", what, CSV, as_it_is, "columns 2,5 orders.csv", &tools);
    let what = "Add up a column of a CSV file with 1.1 million lines, for each of 200 names";
    let nozomi = "columns --total 5 2 orders.csv";
    let tools = [&*format!("awk -F, {AWK} orders.csv"), "xan groupby region 'sum(price)' orders.csv"];
    add("csv_totals", what, TOTALS, totals, &format!("{nozomi} --threads 1"), &tools);
    let tools = ["xan groupby --parallel region 'sum(price)' orders.csv"];
    add(&threads("csv_totals"), what, TOTALS, totals, nozomi, &tools);

    for (name, what, pattern, long, short) in IN_THE_LOG {
        let title = format!("Find {what} in a log of 59 MB: `{pattern}`");
        let grep = format!("grep -nH {} {short} -e '{pattern}' log", fixed(pattern));
        let rg = format!("rg --no-config -nH -j1 {short} -e '{pattern}' log");
        let nozomi = format!("search '{pattern}' log {long} --threads 1");
        add(&format!("search_log_{name}"), &title, "", as_it_is, &nozomi, &[&grep, &rg]);
    }

    for (name, what, pattern, long, short) in IN_THE_CODE {
        let name = format!("search_code_{name}");
        let title = format!("Find {what} in 3,000 files of code: `{pattern}`");
        let nozomi = format!("search '{pattern}' source {long}");
        let leave_out = "--exclude='*.min.js' --exclude=.gitignore";
        let grep = format!("grep -rInH {} {leave_out} {short} -e '{pattern}' source", fixed(pattern));
        let rg = format!("{RG} {short} -e '{pattern}' source");
        let tools = [&*grep, &format!("rg -j1 {rg}")];
        add(&name, &title, LEFT_OUT, in_order, &format!("{nozomi} --threads 1"), &tools);
        add(&threads(&name), &title, BY_ITSELF, in_order, &nozomi, &[&format!("rg {rg}")]);
    }

    for (name, what, args, find, fd) in [
        ("find_name", "by a part of the name", "invoice tree", "'*invoice*'", "invoice tree"),
        ("find_ending", "by the ending", "'' tree --extension rs", "'*.rs'", "--extension rs '' tree"),
    ] {
        let title = format!("Find some of 50,000 files {what}");
        let nozomi = format!("find_files {args}");
        let tools = [&*format!("{FIND} {find} -print"), &format!("{FD} --threads 1 {fd}")];
        add(name, &title, ORDER, in_order, &format!("{nozomi} --threads 1"), &tools);
        add(&threads(name), &title, ORDER, in_order, &nozomi, &[&format!("{FD} {fd}")]);
    }

    all
}

/// The same race with more than one thread.
fn threads(name: &str) -> String {
    format!("{name}_threads")
}

/// How `grep` should read a pattern.
fn fixed(pattern: &str) -> &'static str {
    if pattern.contains(['[', '*']) {
        "-E"
    } else {
        "-F"
    }
}

/// The parts of a command, as a shell takes it apart. Only `'` puts spaces into one.
fn parts(command: &str) -> Vec<String> {
    let mut all = Vec::new();
    let mut part: Option<String> = None;
    let mut is_quoted = false;

    for c in command.chars() {
        match c {
            '\'' => {
                is_quoted = !is_quoted;
                part.get_or_insert_default();
            }
            ' ' if !is_quoted => all.extend(part.take()),
            _ => part.get_or_insert_default().push(c),
        }
    }

    all.extend(part);
    all
}

// ---- what to change before the outputs are compared

fn as_it_is(printed: Vec<u8>) -> Vec<u8> {
    printed
}

fn words(printed: Vec<u8>) -> Vec<u8> {
    printed.split(u8::is_ascii_whitespace).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(&b' ')
}

fn in_order(printed: Vec<u8>) -> Vec<u8> {
    let mut lines: Vec<&[u8]> = printed.split(|b| *b == b'\n').collect();
    lines.sort_unstable();
    lines.join(&b'\n')
}

/// Lines of a name and a number, without the one that names the columns.
fn totals(printed: Vec<u8>) -> Vec<u8> {
    let text = String::from_utf8_lossy(&printed);
    let total = |line: &str| match line.split_once(',') {
        Some((name, total)) => format!("{name},{:.2}", total.parse::<f64>().unwrap_or(f64::NAN)),
        None => line.into(),
    };
    in_order(text.lines().skip(1).map(total).collect::<Vec<_>>().join("\n").into_bytes())
}

// ---- the tools of this computer

struct Tool {
    /// Such as `sort of macOS`.
    name: String,
    path: PathBuf,
    version: String,
}

/// All that a tool can be: the one that runs by this name, the one of the system, and
/// GNU's, which Homebrew installs as `gsort`.
fn installed(tool: &str) -> Vec<Tool> {
    let system = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(|folder| Path::new(folder).join(tool));
    let system = system.into_iter().find(|path| path.is_file());
    let mut all: Vec<Tool> = Vec::new();

    for path in [super::which(tool), system, super::which(&format!("g{tool}"))].into_iter().flatten() {
        let version = version(&path);
        let name = name(tool, version.as_deref().unwrap_or(""), &path);
        let version = version.unwrap_or_else(|| "it doesn't say".into());

        if !all.iter().any(|other| other.name == name) {
            all.push(Tool { name, path, version });
        }
    }

    all
}

fn version(path: &Path) -> Option<String> {
    let out = Command::new(path).arg("--version").env("LC_ALL", "C").stdin(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().next()?.trim();
    (out.status.success() && !line.is_empty()).then(|| line.to_string())
}

/// Tools with the same command can be very different, so the name says which one it is.
fn name(tool: &str, version: &str, path: &Path) -> String {
    let is_of_system =
        ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].iter().any(|folder| path.parent() == Some(Path::new(folder)));

    if version.starts_with("GNU ") || version.contains("(GNU ") {
        format!("GNU {tool}")
    } else if version.contains("(uutils ") {
        format!("uutils {tool}")
    } else if version.starts_with("mawk") {
        "mawk".into()
    } else if is_of_system && cfg!(target_os = "macos") {
        format!("{tool} of macOS")
    } else {
        usual_name(tool).into()
    }
}

fn usual_name(tool: &str) -> &str {
    if tool == "rg" {
        "ripgrep"
    } else {
        tool
    }
}

// ---- getting ready

/// The races there are, in a folder that has the tools.
pub fn names() -> Vec<String> {
    if Path::new(INPUTS).exists() {
        races().into_iter().map(|race| race.name).collect()
    } else {
        Vec::new()
    }
}

/// Makes the files to read and builds the programs. `build` gets a source and the
/// place for the program.
pub fn ready(
    wanted: &[String],
    work: &Path,
    build: impl Fn(&Path, &Path) -> Result<PathBuf, String> + Sync,
) -> Vec<Ready> {
    let races: Vec<Race> = races().into_iter().filter(|race| wanted.contains(&race.name)).collect();

    if races.is_empty() {
        return Vec::new();
    }

    let inputs = inputs(&work.join("inputs"));
    let needed: Vec<_> = PROGRAMS.iter().filter(|p| races.iter().any(|race| parts(&race.nozomi)[0] == p.0)).collect();
    let built =
        in_parallel(&needed, |(name, source)| copy_and_build(name, Path::new(source), &work.join("tools"), &build));
    let built: BTreeMap<&str, Result<PathBuf, String>> = needed.iter().map(|p| p.0).zip(built).collect();
    let tools: BTreeMap<String, Vec<Tool>> = races
        .iter()
        .flat_map(|race| &race.tools)
        .map(|command| parts(command).swap_remove(0))
        .map(|tool| (tool.clone(), installed(&tool)))
        .collect();
    races.into_iter().map(|race| get_ready(race, &inputs, &built, &tools)).collect()
}

fn get_ready(
    race: Race,
    inputs: &Result<PathBuf, String>,
    built: &BTreeMap<&str, Result<PathBuf, String>>,
    tools: &BTreeMap<String, Vec<Tool>>,
) -> Ready {
    let mut args = parts(&race.nozomi);
    let name = args.remove(0);
    let (_, source) = PROGRAMS.iter().find(|p| p.0 == name).unwrap();
    let mut commands = Commands {
        source: source.to_string(),
        lines: lines(&std::fs::read_to_string(source).unwrap_or_default()),
        nozomi: tidy(&race.nozomi),
        rivals: Vec::new(),
    };
    let programs = || {
        let folder = inputs.clone()?;
        let mut new = Program::built(built[&*name].clone()?, args);
        new.place = Some((folder.clone(), race.same));
        let (mut rivals, mut missing_rivals) = (Vec::new(), Vec::new());

        for command in &race.tools {
            let mut args = parts(command);
            let tool = args.remove(0);

            if tools[&tool].is_empty() {
                missing_rivals.push(usual_name(&tool).to_string());
            }

            for found in &tools[&tool] {
                let mut program = Program::shared(found.path.clone(), args.clone());
                program.place = Some((folder.clone(), race.same));
                let file = found.path.file_name().unwrap_or_default().to_string_lossy();
                let shown = tidy(&command.replacen(&tool, &file, 1));
                commands.rivals.push((found.name.clone(), shown, found.version.clone()));
                rivals.push(Rival { library: found.name.clone(), program });
            }
        }

        Ok(Programs { new, tuned: None, wrapping: None, before: None, rivals, missing_rivals, bytes: None })
    };
    let programs = programs();
    Ready { name: race.name, title: race.title, caveats: race.caveats, commands, programs }
}

/// Without the space where an option is left out.
fn tidy(command: &str) -> String {
    command.trim_end().replace("  ", " ")
}

/// As many as `comparisons` counts: without empty ones and comments.
fn lines(source: &str) -> usize {
    source.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with("//")).count()
}

/// Works on a copy, so that crates aren't built next to the source.
fn copy_and_build(
    name: &str,
    source: &Path,
    work: &Path,
    build: impl Fn(&Path, &Path) -> Result<PathBuf, String>,
) -> Result<PathBuf, String> {
    let folder = work.join(name);
    std::fs::create_dir_all(&folder).map_err(super::text)?;
    let copy = folder.join("main.nz");
    std::fs::copy(source, &copy).map_err(|e| format!("cannot copy {}: {e}", source.display()))?;

    for file in ["package.toml", "package.lock"] {
        let from = source.with_file_name(file);

        if from.exists() {
            std::fs::copy(from, folder.join(file)).map_err(super::text)?;
        }
    }

    build(&copy, &folder.join(name))
}

/// The folder with the files to read. If what writes them changes, there is a new one.
fn inputs(folder: &Path) -> Result<PathBuf, String> {
    let script = std::fs::read(INPUTS).map_err(super::text)?;
    let folder = folder.join(format!("tools-{}", &sha256(&script)[..12]));

    if !folder.exists() {
        eprintln!("making the files for the tools…");
        // Under another name, so that a stopped run isn't taken for a finished one.
        let partial = folder.with_extension("partial");
        _ = std::fs::remove_dir_all(&partial);
        run(Command::new("python3").arg(INPUTS).arg(&partial))
            .map_err(|e| format!("cannot make the files to read, which needs Python 3.12:\n{e}"))?;
        std::fs::rename(&partial, &folder).map_err(super::text)?;
    }

    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_taken_apart_as_in_a_shell() {
        assert_eq!(parts("rg  -e 'a b' ''"), ["rg", "-e", "a b", ""]);
        assert_eq!(parts("grep --exclude='*.js' x"), ["grep", "--exclude=*.js", "x"]);
    }

    #[test]
    fn the_name_says_which_tool_it_is() {
        let homebrew = Path::new("/opt/homebrew/bin/x");
        let names = [
            ("sort", "sort (GNU coreutils) 9.13", "GNU sort"),
            ("awk", "GNU Awk 5.4.2, API 4.1", "GNU awk"),
            ("sort", "sort (uutils coreutils) 0.2.2", "uutils sort"),
            ("awk", "mawk 1.3.4 20240123", "mawk"),
            ("rg", "ripgrep 16.0.0", "ripgrep"),
            // It only does what GNU's does.
            ("grep", "grep (BSD grep, GNU compatible) 2.6.0-FreeBSD", "grep"),
            ("cut", "", "cut"),
        ];

        for (tool, version, expected) in names {
            assert_eq!(name(tool, version, homebrew), expected);
        }

        let of_system = name("cut", "", Path::new("/usr/bin/cut"));
        assert_eq!(of_system, if cfg!(target_os = "macos") { "cut of macOS" } else { "cut" });
    }

    #[test]
    fn only_what_the_tools_do_not_agree_on_is_left_out() {
        assert_eq!(words(b"  3  12 a.txt\n".to_vec()), b"3 12 a.txt");
        assert_eq!(in_order(b"b\na\n".to_vec()), in_order(b"a\nb\n".to_vec()));
        assert_ne!(in_order(b"a\na\n".to_vec()), in_order(b"a\n".to_vec()));
        let (awk, xan) = (b"region,0.00\nb,2.50\na,1.00\n", b"region,sum(price)\na,1\nb,2.5\n");
        assert_eq!(totals(awk.to_vec()), totals(xan.to_vec()));
        assert_ne!(totals(b"x\na,1.01".to_vec()), totals(b"x\na,1".to_vec()));
    }

    /// Every race has a program that exists and a name of its own, and what it reads is
    /// a file that `inputs.py` writes.
    #[test]
    fn the_races_fit_what_is_in_comparisons() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let script = std::fs::read_to_string(root.join(INPUTS)).unwrap();
        let races = races();
        let names: std::collections::BTreeSet<&str> = races.iter().map(|race| &*race.name).collect();
        assert_eq!(names.len(), races.len());

        for race in &races {
            let nozomi = parts(&race.nozomi);
            let (_, source) = PROGRAMS.iter().find(|p| p.0 == nozomi[0]).unwrap();
            assert!(root.join(source).exists(), "{source}");
            let input = nozomi.iter().find(|part| script.contains(&format!("    \"{part}\": ")));
            let input = input.unwrap_or_else(|| panic!("no input for {nozomi:?}"));
            assert!(race.tools.iter().all(|tool| parts(tool).contains(input)), "{}", race.name);
        }
    }
}
