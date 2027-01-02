//! Tuned Rust: what a good Rust developer would write if the speed of a program matters, with
//! crates. It stands beside plain Rust, and each race says which default makes the difference,
//! or why it has no tuned Rust.

/// What a reader has to know about a race and its tuned Rust.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum About {
    /// The package `benches/rivals` has one. Which default of plain Rust differs from Nozomi's?
    Differs(&'static str),
    /// There is none, and this is why.
    None(&'static str),
}

const HASH: &str = "The hash: plain Rust has SipHash, which is slow for short keys. `hashbrown` and Nozomi have a \
                    faster one that protects less against an attack.";
const ROOM: &str = "The hash: plain Rust has SipHash, which is slow for short keys. `hashbrown` and Nozomi have a \
                    faster one that protects less against an attack. The tuned one also makes room for all keys first.";
const FULL: &str =
    "The hash, as in the other maps, and room: the tuned one makes it for all keys first. Without that, \
                    `hashbrown` takes longer than Nozomi.";
const ROW: &str =
    "The hash, as in the other maps, and how a map is kept: Nozomi has the entries in one row, which makes a \
                   loop fast. A look-up then reads two places, the table and the row, and `hashbrown` reads one.";
const SEARCH: &str = "How a text is found: `memchr` and Nozomi compare many bytes at once, and plain Rust fewer.";
const JSON: &str = "Rust and C++ come without JSON, so only their libraries are here.";
const TREES: &str =
    "Rust and C++ come without JSON, so only their libraries are here. The fastest keep the whole tree in \
                     one or two pieces of memory. In Nozomi each text, list and map has its own, so a program can \
                     change it or keep a part.";
const TASKS: &str =
    "Light tasks: Nozomi has them. Rust comes without, so plain Rust has a thread for each connection, \
                     and tuned Rust has `tokio`.";
const DIGITS: &str = "Numbers in a text: `itoa` and Nozomi write the digits directly, and plain Rust has `format!`, \
                      which can do more and is slower.";
const MEMORY: &str = "The memory: plain Rust asks the system for every small piece. Nozomi uses them again, and so \
                      does `mimalloc`.";
const SHORT: &str = "The memory: plain Rust asks the system for every text. Nozomi uses small pieces again, and \
                     `compact_str` needs none for a short text.";
const LOOP: &str = "it is a plain loop, and nothing that Rust comes with plays a part.";
const SORTED: &str = "we know no usual crate with a sorted map that would be faster than Rust's own.";
const SAME: &str = "nothing that Rust comes with slows it down, so one would write nearly the same.";

const ALL: &[(&[&str], About)] = &[
    (
        &["csv_stats"],
        About::Differs(
            "The hash, as in the maps. Nozomi also looks for the commas in 16 bytes at once, and hashes and compares \
             short keys without a branch for their length. Rust that does these too is as quick.",
        ),
    ),
    (
        &["wordcount"],
        About::Differs(
            "The hash, as in the maps. The tuned one also knows that only ASCII spaces are between the words, and \
             Nozomi and plain Rust don't. Nozomi hashes and compares short words without a branch for their length. \
             Rust that does that too is as quick.",
        ),
    ),
    (&["verify"], About::Differs(HASH)),
    (&["map_big", "map_missing", "map_remove", "map_text"], About::Differs(ROOM)),
    (&["map_get"], About::Differs(ROW)),
    (&["map_insert"], About::Differs(FULL)),
    (
        &["word_freq"],
        About::Differs(
            "The hash, as in the maps. The file has only ASCII, and a tuned program may know that. Nozomi and plain \
             Rust don't.",
        ),
    ),
    (
        &["map_small"],
        About::Differs(
            "The hash, as in the others, and the memory: each of the many maps needs small pieces. Nozomi uses them \
             again, and so does `mimalloc`. The tuned one also makes room for the eight keys first.",
        ),
    ),
    (
        &["map_loop"],
        About::Differs(
            "How a map is kept: Nozomi and `indexmap` have the entries in one row. Those of plain Rust and \
             `hashbrown` have gaps between them.",
        ),
    ),
    (&["find_long", "find_short", "log_search", "search"], About::Differs(SEARCH)),
    (&["json", "json_filter", "json_write"], About::Differs(JSON)),
    (&["json_canada", "json_citm", "json_gsoc", "json_twitter"], About::Differs(TREES)),
    (&["channels", "echo", "echo_cores", "http_echo", "tasks"], About::Differs(TASKS)),
    (&["format", "graph_arena", "texts"], About::Differs(DIGITS)),
    (&["heap_text", "many_texts", "short_texts"], About::Differs(SHORT)),
    (&["sort", "sort_texts"], About::Differs(MEMORY)),
    (
        &["trees"],
        About::Differs(
            "The memory: plain Rust asks the system for every node. Nozomi uses small pieces again, and `bumpalo` \
             has all nodes of a tree in a few large ones.",
        ),
    ),
    (
        &["vector_push", "vectors"],
        About::Differs(
            "Room for a list: Nozomi makes it before the loop, and keeps the memory for the next list. In Rust you \
             write that yourself, as the tuned one does.",
        ),
    ),
    (
        &["fannkuch"],
        About::Differs(
            "A copy of a short list in each round: plain Rust asks the system for its memory, Nozomi uses a small \
             piece again, and the tuned one copies into the same list.",
        ),
    ),
    (
        &["characters"],
        About::Differs("Room for the new text: the tuned one makes it once. We don't know yet what else differs."),
    ),
    (
        &["write_floats"],
        About::Differs("The digits of a decimal: `zmij` and Nozomi find the shortest text faster than plain Rust."),
    ),
    (
        &["read_floats"],
        About::Differs("Plain Rust first makes sure that the file is UTF-8, and the tuned one only reads numbers."),
    ),
    (
        &[
            "dot",
            "fasta",
            "formula",
            "life",
            "mandelbrot",
            "matrix",
            "nbody",
            "parts",
            "sieve",
            "spectral_norm",
            "table_totals",
        ],
        About::None(LOOP),
    ),
    (&["sorted_get", "sorted_insert", "sorted_loop", "sorted_remove", "sorted_text"], About::None(SORTED)),
    (&["chains", "heap", "pool", "reverse_complement", "tree_in_vector"], About::None(SAME)),
    (
        &["k_nucleotide"],
        About::None("plain Rust has a fast hash of its own in the program, so a crate would change nothing."),
    ),
    (
        &["binary_hash"],
        About::None(
            "all work out the checksums by hand. A crate such as `sha2` uses instructions that the processor has for \
             it, and would be another race.",
        ),
    ),
    (&["sort_numbers"], About::None("plain Rust has `sort_unstable`, and a tuned program would too.")),
    (&["list", "sales", "talk", "tiny_pi"], About::None("there is no plain Rust to tune.")),
];

pub fn about(benchmark: &str) -> Option<About> {
    ALL.iter().find(|(names, _)| names.contains(&benchmark)).map(|(_, about)| *about)
}

/// Does `benches/rivals` have a tuned Rust for it?
pub fn has_tuned(benchmark: &str) -> bool {
    matches!(about(benchmark), Some(About::Differs(_)))
}

/// The races that say they have a tuned Rust, and the package has none, or the other way
/// round. `has` are those of the package, each with the name of its rival.
pub fn mismatches<'a>(benchmarks: &[&'a str], has: impl Fn(&str) -> bool) -> Vec<&'a str> {
    benchmarks.iter().copied().filter(|name| has_tuned(name) != has(name)).collect()
}
