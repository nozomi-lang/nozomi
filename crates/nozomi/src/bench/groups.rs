//! What each benchmark is about, and what each rival is.

use super::languages::is_plain;
#[cfg(test)]
use super::tuned;

/// The headings of a report, in this order. One without a benchmark isn't shown.
const GROUPS: &[&str] = &[
    "Search", "Tools", "JSON", "Words", "Server", "Zip", "Images", "Numbers", "Text", "Lists", "Maps", "Trees",
    "Tasks", "Crates", "Size", OTHER,
];
const OTHER: &str = "Other";

/// A new benchmark joins a group with one line here: its name, its group, and
/// what it does in plain words.
const BENCHMARKS: &[(&str, &str, &str)] = &[
    ("log_search", "Search", "Find the errors in the log of a server"),
    ("find_long", "Search", "Find a text near the end of 4 MB"),
    ("find_short", "Search", "Find a text in many short lines"),
    ("search", "Search", "Search, split and replace in a text of 4 MB"),
    ("json", "JSON", "Read a large JSON text"),
    ("json_write", "JSON", "Write a large JSON text"),
    ("json_canada", "JSON", "Read and write a map with 111,000 decimals (`canada.json`)"),
    ("json_citm", "JSON", "Read and write a list of concerts with many small objects (`citm_catalog.json`)"),
    ("json_gsoc", "JSON", "Read and write long texts (`gsoc-2018.json`)"),
    ("json_twitter", "JSON", "Read and write 100 tweets, many in Japanese (`twitter.json`)"),
    ("json_filter", "JSON", "Find the slow requests in a file with JSON on each line"),
    ("word_freq", "Words", "Find the 20 most common words of a file"),
    ("wordcount", "Words", "Count the words of a text"),
    ("http_echo", "Server", "Answer HTTP requests on all processors"),
    ("echo", "Server", "Send back what 50 connections send"),
    ("echo_cores", "Server", "Send back what many connections send, on all processors"),
    ("binary_hash", "Numbers", "Work out checksums of a file, and make it smaller"),
    ("csv_stats", "Numbers", "Add up the sales in a CSV file"),
    ("dot", "Numbers", "Multiply two lists of decimals, sixteen at a time"),
    ("fannkuch", "Numbers", "Flip cards in every order of ten"),
    ("format", "Numbers", "Turn numbers into text and back"),
    ("formula", "Numbers", "Work out a formula for many points"),
    ("life", "Numbers", "Play the Game of Life"),
    ("mandelbrot", "Numbers", "Draw the Mandelbrot set, on all processors"),
    ("matrix", "Numbers", "Multiply two matrices"),
    ("nbody", "Numbers", "Move the planets around the sun"),
    ("parts", "Numbers", "Find the part of a list with the largest sum"),
    ("read_floats", "Numbers", "Read a million decimals"),
    ("sieve", "Numbers", "Find the primes below 5 million"),
    ("spectral_norm", "Numbers", "Work with a matrix without an end"),
    ("table_totals", "Numbers", "Add up and count the orders in a table"),
    ("write_floats", "Numbers", "Write a million decimals, each as short as it can be"),
    ("characters", "Text", "Walk over the characters of a text and build a new one"),
    ("fasta", "Text", "Make up a DNA, and write its 10 million letters"),
    ("many_texts", "Text", "Make 2 million short texts"),
    ("reverse_complement", "Text", "Turn a DNA of 25 million letters round"),
    ("short_texts", "Text", "Make, compare, copy and grow texts of a few bytes"),
    ("texts", "Text", "Keep 2 million short texts in one piece of memory"),
    ("chains", "Lists", "Filter and change lists in several steps"),
    ("heap", "Lists", "Always take the largest of many numbers"),
    ("heap_text", "Lists", "Always take the last of many texts, by the alphabet"),
    ("list", "Lists", "Add and remove in the middle of a linked list"),
    ("sort", "Lists", "Sort a million numbers, then 200,000 texts"),
    ("sort_numbers", "Lists", "Sort a million numbers, ten times"),
    ("sort_texts", "Lists", "Sort 300,000 texts"),
    ("vector_push", "Lists", "Grow a list to a million numbers, 100 times"),
    ("vectors", "Lists", "Grow many small lists and a few large ones"),
    ("k_nucleotide", "Maps", "Count the short parts of a DNA"),
    ("map_big", "Maps", "Use a map with 3 million keys"),
    ("map_get", "Maps", "Look up keys that are in a map"),
    ("map_insert", "Maps", "Fill a map with 100,000 keys"),
    ("map_loop", "Maps", "Walk over all of a map"),
    ("map_missing", "Maps", "Look up keys that aren't in a map"),
    ("map_remove", "Maps", "Add a key and remove the oldest, again and again"),
    ("map_small", "Maps", "Make many maps with eight keys"),
    ("map_text", "Maps", "Use a map whose keys are texts"),
    ("sorted_get", "Maps", "Look up keys in a sorted map, and the ones after them"),
    ("sorted_insert", "Maps", "Fill a sorted map with 100,000 keys"),
    ("sorted_loop", "Maps", "Walk over a sorted map, and over parts of it"),
    ("sorted_remove", "Maps", "Take the first out of a sorted map, and add a later one"),
    ("sorted_text", "Maps", "Use a sorted map whose keys are texts"),
    ("verify", "Maps", "Find all million states of a model"),
    ("graph_arena", "Trees", "Walk through 300,000 things that depend on each other"),
    ("pool", "Trees", "Build and drop many trees, in a pool of memory"),
    ("tree_in_vector", "Trees", "Build one large tree inside a list"),
    ("trees", "Trees", "Build and drop many trees"),
    ("channels", "Tasks", "Send numbers from task to task"),
    ("tasks", "Tasks", "Start many tasks that wait for each other"),
    ("sales", "Crates", "Read the sales in a CSV file with `csv` and `serde`"),
    ("talk", "Crates", "Ask and answer over the channels of `tokio`"),
    ("tiny_pi", "Crates", "Take many random numbers of `fastrand`"),
];

/// The group and the title of a benchmark. Somebody's own benchmarks have
/// neither.
pub fn find(name: &str) -> (&'static str, &str) {
    BENCHMARKS.iter().find(|b| b.0 == name).map_or((OTHER, name), |b| (b.1, b.2))
}

/// Where a group stands in a report.
pub fn place(group: &str) -> usize {
    GROUPS.iter().position(|g| *g == group).unwrap_or(GROUPS.len())
}

/// The kinds of race. `Tool` has a table of its own (`real_tools`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    SameSteps,
    OwnStyle,
    /// With crates, in `benches/rivals`.
    Tuned,
    Unsafe,
    /// A library in C or C++.
    Library,
    Tool,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::SameSteps => "same steps",
            Kind::OwnStyle => "own style",
            Kind::Tuned => "tuned Rust",
            Kind::Unsafe => "without checks",
            Kind::Library => "library in C or C++",
            Kind::Tool => "real tool",
        }
    }
}

/// `size_csv_stats` is how big the program `csv_stats` is.
pub const SIZE: &str = "size_";
/// `tool_sort_text` is a race against the real `sort`.
pub const TOOL: &str = "tool_";

/// The rivals of these do the job in another way than the Nozomi. For example, they keep
/// parts of the text where Nozomi makes new ones, or have a thread for each connection.
const OWN_STYLE: &[&str] = &["csv_stats", "http_echo", "json_filter", "word_freq"];

pub fn kind(benchmark: &str, rival: &str) -> Kind {
    let benchmark = benchmark.strip_prefix(SIZE).unwrap_or(benchmark);

    match rival {
        _ if !is_plain(rival) && (benchmark.starts_with(TOOL) || WHOLE_TOOLS.contains(&rival)) => Kind::Tool,
        _ if !is_plain(rival) && language(rival) == "Rust" => Kind::Tuned,
        _ if !is_plain(rival) => Kind::Library,
        "C++" => Kind::Unsafe,
        // It has nothing that works on several numbers at once.
        "Python" if benchmark == "mandelbrot" => Kind::OwnStyle,
        _ if OWN_STYLE.contains(&benchmark) => Kind::OwnStyle,
        _ => Kind::SameSteps,
    }
}

/// Finished tools, which can do far more than a program in `benches`. They race only in our own
/// runs there.
const WHOLE_TOOLS: [&str; 2] = ["ripgrep", "jq"];

/// What a rival is written in.
pub fn language(rival: &str) -> &'static str {
    match rival {
        "C++" | "simdjson" | "unordered_dense" | "vqsort" => "C++",
        "yyjson" | "jq" | "sort" | "cut" | "awk" | "mawk" | "wc" | "grep" | "find" | "sha256sum" => "C",
        _ if rival.starts_with("GNU ") || rival.ends_with(" of macOS") => "C",
        "Go" => "Go",
        "Python" => "Python",
        _ => "Rust",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_benchmark_is_in_one_group_that_exists() {
        let folders = ["/../../benches", "/../../benches/crates"].map(|f| format!("{}{f}", env!("CARGO_MANIFEST_DIR")));
        let files = folders.iter().flat_map(|folder| std::fs::read_dir(folder).unwrap());
        let files = files.map(|e| e.unwrap().file_name().into_string().unwrap());
        let programs = files.filter(|f| !f.ends_with(".wrapping.nz"));
        let names = programs.filter_map(|f| Some(f.strip_suffix(".nz")?.to_string()));
        let mut names: Vec<String> = names.flat_map(super::super::inputs::benchmarks).collect();
        let mut listed: Vec<&str> = BENCHMARKS.iter().map(|b| b.0).collect();
        names.sort();
        listed.sort();
        assert_eq!(names, listed, "each `benches/x.nz` needs one line in `BENCHMARKS`");
        assert!(BENCHMARKS.iter().all(|b| GROUPS.contains(&b.1)));
    }

    #[test]
    fn a_rival_without_checks_and_a_library_are_apart() {
        assert_eq!(kind("matrix", "Rust (LTO)"), Kind::SameSteps);
        assert_eq!(kind("word_freq", "Rust"), Kind::OwnStyle);
        assert_eq!(kind("mandelbrot", "Go"), Kind::SameSteps);
        assert_eq!(kind("mandelbrot", "Python"), Kind::OwnStyle);
        assert_eq!(kind("word_freq", "C++"), Kind::Unsafe);
        assert_eq!(kind("json_filter", "serde_json"), Kind::Tuned);
        assert_eq!(kind("json_filter", "simdjson"), Kind::Library);
        assert_eq!(kind("json_filter", "jq"), Kind::Tool);
        assert_eq!(kind("log_search", "ripgrep"), Kind::Tool);
        assert_eq!(kind("tool_json_names", "jaq"), Kind::Tool);
    }

    /// A race without a tuned Rust doesn't leave it out silently.
    #[test]
    fn every_benchmark_says_something_about_its_tuned_rust() {
        for (name, _, _) in BENCHMARKS {
            assert!(tuned::about(name).is_some(), "`{name}` needs a line in `tuned.rs`");
        }
    }
}
