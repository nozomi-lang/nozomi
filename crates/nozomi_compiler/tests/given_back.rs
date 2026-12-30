//! `counts = counts.updated word f` changes `counts` where it is, see `in_place.rs`. The programs
//! `changed_in_place` have what these do.

use nozomi_compiler::build::{to_rust, BuildError};

const SHARED: &str = "
use Nozomi.{Set, SortedMap}

let one_more (n: u32?) : u32 = n.unwrap_or 0 + 1
let counted (counts: Map<u32, u32>) (n: u32) : Map<u32, u32> = counts.updated n one_more
let until_two (all: Vector<u32>) (n: u32) : Vector<u32> =
  if all.len == 2 then return all
  all.pushed n
";

/// What `main` does, and the functions that it calls with a `&mut`.
const STAYS: &[(&str, &[&str])] = &[
    ("let mut all: Map<u32, u32> = Map.new\nfor n in 0..9u32\n  all = all.updated n one_more\nprint all.len", &["updated"]),
    ("let mut all: Map<u32, u32> = Map.new\nfor n in 0..9u32\n  all = counted all n\nprint all.len", &["counted", "updated"]),
    (
        "let mut all: Map<u32, u32> = Map.new\nall = all.inserted 1 2 |> .removed 3\nprint all.len",
        &["inserted", "removed"],
    ),
    (
        "let mut all: SortedMap<u32, u32> = SortedMap.new\nfor n in 0..9u32\n  all = if n > 3 then all.updated n one_more else all\nprint all.len",
        &["updated"],
    ),
    ("let all = (0..9u32).fold Set.new fun all n -> all.inserted (n / 2)\nprint all.len", &["inserted", "items_fold"]),
    (
        "let texts = [\"a\".clone, \"b\".clone]\nlet all: Map<&String, u32> = texts.fold Map.new fun all text -> all.updated text one_more\nprint all.len",
        &["updated", "items_fold"],
    ),
    ("let all = (0..9u32).fold [] fun all n -> if n > 3 then all.pushed n else all\nprint all.len", &["pushed", "items_fold"]),
];

/// These still move the value: a function that leaves in the middle, a copy with a name of its own,
/// a number, and a new Vector for each item.
const MOVES: &[&str] = &[
    "let mut all = [0u32]\nfor n in 0..9u32\n  all = until_two all n\nprint all.len",
    "let all = [0u32]\nlet more = all.clone.pushed 1\nprint \"#{all.len} #{more.len}\"",
    "print ((0..9u32).fold 0u32 fun a b -> a.max b)",
    "let all = (0..9u32).fold [] fun all n -> [n, u32.truncate_from all.len]\nprint all.len",
];

/// The names of the functions with a `&mut` that something calls.
fn in_place(code: &str) -> Vec<String> {
    let source = format!("{SHARED}\nlet main () =\n  {}\n", code.replace('\n', "\n  "));

    let rust = match to_rust("main.nz", &source) {
        Ok(output) => output.source,
        Err(BuildError::Program(errors, _)) => panic!("{}\n{code}", errors[0].message),
        Err(BuildError::Tool(m) | BuildError::Elsewhere(m)) => panic!("{m}"),
    };
    let main = rust.split_once("mod nz").map_or(&*rust, |(before, _)| before);
    let names = main.split("_in_place(").map(|before| before.rsplit(|c: char| !c.is_alphanumeric() && c != '_').next());
    let mut names: Vec<String> = names
        .flatten()
        .map(|n| n.trim_end_matches(|c: char| c.is_numeric()).trim_end_matches('_').to_string())
        .collect();
    names.pop();
    names.retain(|n| !n.contains("drop"));
    names.sort();
    names.dedup();
    names
}

#[test]
fn a_value_that_comes_back_stays_where_it_is() {
    for (code, wanted) in STAYS {
        let mut wanted = wanted.to_vec();
        wanted.sort();
        assert_eq!(in_place(code), wanted, "{code}");
    }

    for code in MOVES {
        assert_eq!(in_place(code), Vec::<String>::new(), "{code}");
    }
}
