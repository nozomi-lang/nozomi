//! Each step of a chain after each other one, with each end, on items that are copied, borrowed
//! and given away. `check` refuses a chain with an error of its own, where `refusal` says so, or
//! `nozomi run` and `nozomi build` print the same: what comes out, and in which order the steps
//! ran. What a program of `nozomi build` makes, it drops once.
//!
//! The usual run takes each pair of steps twice, and changes where the items come from and how
//! the chain ends. These change that:
//!
//! - `NOZOMI_PAIRS=all`: each pair of steps with all items and with all ends, a few minutes
//! - `NOZOMI_PAIRS=scan,chain`: the same for the pairs with one of these
//! - `NOZOMI_PAIRS=scan,chain NOZOMI_PAIRS_SHOW=<file>`: writes down what is wrong, and goes on

use nozomi_compiler::build::{build, check, check_to_run, BuildError};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::disk::{for_test, run_new, side_by_side};
use nozomi_compiler::eval::run_checked;
use nozomi_compiler::link::Sources;
use nozomi_compiler::world::Output;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

const START: &str = r#"struct Loud deriving Debug, Eq, Ord, Hash
  size: usize

impl Clone for Loud
  let clone &self = loud self.size

let loud (size: usize) =
  print "new #{size}"
  Loud { size }

let said (n: usize) : usize =
  print "said #{n}"
  n

let ages () : Map<String, usize> = Map.new.inserted "tea" 3 |> .inserted "a" 1 |> .inserted "milk" 4
"#;
/// `nozomi run` has no destructors, so only the other program has this.
const DROP: &str = "
impl Drop for Loud
  let drop &mut self = print \"drop #{self.size}\"
";

/// The type of an item, for what a function can do with it.
#[derive(Clone, PartialEq, Debug)]
enum Item {
    Number,
    Char,
    /// A `String`, or a borrow of one.
    Text(Is),
    /// It has an `impl Drop` in the program of `nozomi build`.
    Loud(Is),
    Pair(Box<Item>, Box<Item>),
    List(Box<Item>),
    Maybe(Box<Item>),
}
use Item::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Is {
    Given,
    Lent,
}
use Is::*;

impl Item {
    /// A `usize` for the item `x`, or for a borrow of it.
    fn size(&self, x: &str) -> String {
        match self {
            Number => x.to_string(),
            Char => format!("(usize.truncate_from (u32.from {x}))"),
            Text(_) | List(_) => format!("{x}.len"),
            Loud(_) => format!("{x}.size"),
            Pair(a, b) => format!("({} + {})", a.size(&format!("{x}.0")), b.size(&format!("{x}.1"))),
            Maybe(_) => format!("(if {x}.is_some then 1usize else 0)"),
        }
    }

    fn all(&self, test: &impl Fn(&Item) -> bool) -> bool {
        test(self)
            && match self {
                Pair(a, b) => a.all(test) && b.all(test),
                List(a) | Maybe(a) => a.all(test),
                _ => true,
            }
    }

    fn is_copied(&self) -> bool {
        self.all(&|x| !matches!(x, Text(Given) | Loud(Given) | List(_)))
    }
}

fn pair(a: Item, b: Item) -> Item {
    Pair(Box::new(a), Box::new(b))
}

/// Where the items come from.
struct Source {
    name: &'static str,
    /// What comes before the chain, and its start.
    before: &'static str,
    code: &'static str,
    item: Item,
}

fn sources() -> Vec<Source> {
    let source = |name, before, code, item| Source { name, before, code, item };
    let numbers = "let xs = [3usize, 1, 4, 1, 5]";
    let texts = "let xs = [\"tea\".clone, \"a\".clone, \"milk\".clone, \"jam\".clone]";
    let louds = "let xs = [loud 3, loud 1, loud 4]";
    vec![
        source("kept numbers", numbers, "xs", Number),
        source("given numbers", numbers, "(move xs)", Number),
        source("a range", "", "(2usize..7)", Number),
        source("a range with its end", "", "(2usize..=5)", Number),
        source("kept texts", texts, "xs", Text(Lent)),
        source("given texts", texts, "(move xs)", Text(Given)),
        source("a borrowed Vector", &"let all = [\"tea\".clone, \"a\".clone]\nlet xs = &all", "xs", Text(Lent)),
        source("a part", &"let all = [3usize, 1, 4, 1, 5]\nlet xs = &all[1..]", "xs", Number),
        source("kept values with a drop", louds, "xs", Loud(Lent)),
        source("given values with a drop", louds, "(move xs)", Loud(Given)),
        source("a kept Map", "let xs = ages", "xs.to_vector", pair(Text(Lent), Number)),
        source("the keys of a Map", "let xs = ages", "xs.keys", Text(Lent)),
        source("the values of a Map", "let xs = ages", "xs.values", Number),
        source("chars", "let xs = \"a cat\".clone", "xs.chars", Char),
        source("lines", "let xs = \"tea\\na\\nmilk\".clone", "xs.lines", Text(Lent)),
        source("words", "let xs = \"the cat saw\".clone", "xs.words", Text(Lent)),
        source("one item", "let xs = [loud 7]", "(move xs)", Loud(Given)),
        source("no items", "let xs: Vector<String> = []", "xs", Text(Lent)),
    ]
}

const STEPS: &[&str] = &[
    "map",
    "map_same",
    "map_text",
    "map_loud",
    "map_pair",
    "map_maybe",
    "filter",
    "filter_map",
    "flat_map",
    "flat_map_same",
    "flatten",
    "chain",
    "chain_same",
    "inspect",
    "scan",
    "scan_last",
    "enumerate",
    "reversed",
    "take",
    "skip",
    "step_by",
    "take_while",
    "skip_while",
    "zip",
    "chunks",
    "windows",
    "chunk_by",
    "sorted",
    "collect",
];

/// The step after `code`, whose items are an `item`, and the items that it gives.
fn step(name: &str, item: &Item, source: &Source) -> Option<(String, Item)> {
    let same = item.clone();
    let size = item.size("x");
    let list = List(Box::new(same.clone()));

    Some(match name {
        "map" => (format!("map (fun x -> said {size})"), Number),
        "map_same" => ("map (fun x -> x)".into(), same),
        "map_text" => ("map (fun x -> \"<#{x:?}>\")".into(), Text(Given)),
        "map_loud" => (format!("map (fun x -> loud {size})"), Loud(Given)),
        "map_pair" => (format!("map (fun x -> ({size}, x))"), pair(Number, same)),
        "map_maybe" => (format!("map (fun x -> if {size} % 2 == 1 then Some x else None)"), Maybe(Box::new(same))),
        "filter" => (format!("filter (fun x -> said {size} != 1)"), same),
        "filter_map" => (format!("filter_map (fun x -> if {size} > 1 then Some x else None)"), same),
        "flat_map" => (format!("flat_map (fun x -> [said {size}, 2])"), Number),
        "flat_map_same" => ("flat_map (fun x -> [x])".into(), same),
        "flatten" => match item {
            List(x) | Maybe(x) => ("flatten".into(), (**x).clone()),
            _ => return None,
        },
        "chain" => match item {
            Number => ("chain (1usize..3)".into(), same),
            Text(Given) => ("chain [\"z\".clone]".into(), same),
            Loud(Given) => ("chain [loud 8, loud 9]".into(), same),
            _ => return None,
        },
        "chain_same" if *item == source.item && !source.code.contains("move") => {
            (format!("chain {}", source.code), same)
        }
        "inspect" => ("inspect (fun x -> print \"at #{x:?}\")".into(), same),
        "scan" => (format!("scan 0usize (fun n x -> (n + {size}, said (n + {size})))"), Number),
        "scan_last" if item.is_copied() => ("scan None (fun last x -> (Some x, last))".into(), Maybe(Box::new(same))),
        "enumerate" => ("enumerate".into(), pair(Number, same)),
        "reversed" => ("reversed".into(), same),
        "take" => ("take 2".into(), same),
        "skip" => ("skip 1".into(), same),
        "step_by" => ("step_by 2".into(), same),
        "take_while" => (format!("take_while (fun x -> said {size} != 4)"), same),
        "skip_while" => (format!("skip_while (fun x -> said {size} > 2)"), same),
        "zip" => ("zip (1usize..9)".into(), pair(same, Number)),
        "chunks" => ("chunks 2".into(), list),
        "windows" => ("windows 2".into(), list),
        "chunk_by" => (format!("chunk_by (fun x y -> {size} > {})", item.size("y")), list),
        "sorted" => ("sorted".into(), same),
        "collect" => ("collect".into(), same),
        _ => return None,
    })
}

const ENDS: &[&str] = &[
    "show",
    "for",
    "for_part",
    "break",
    "return",
    "let",
    "count",
    "sum",
    "product",
    "min",
    "max",
    "min_by",
    "max_by",
    "max_with",
    "first",
    "last",
    "get",
    "find",
    "position",
    "any",
    "all",
    "contains",
    "fold",
    "fold_add",
    "reduce",
    "partition",
    "unzip",
    "group_by",
    "top",
    "top_by",
    "all_some",
    "join",
    "extend",
    "len",
];

/// What a program does with a chain. It can be a value in a text, or need lines of its own.
fn end(name: &str, item: &Item, chain: &str) -> Option<String> {
    let size = item.size("x");
    let has_number = *item == Number;
    let shown = |code: &str| Some(format!("print \"#{{{chain} |> .{code}:?}}\""));

    match name {
        "show" => Some(format!("print \"#{{{chain}:?}}\"")),
        "for" => Some(format!("for x in {chain}\n  print \"got #{{x:?}}\"")),
        "for_part" => match item {
            Pair(..) => Some(format!("for (a, b) in {chain}\n  print \"got #{{a:?}} and #{{b:?}}\"")),
            _ => None,
        },
        "break" => Some(format!("for x in {chain}\n  print \"got #{{x:?}}\"\n  break if {size} > 2")),
        "return" => {
            Some(format!("for x in {chain}\n  if {size} > 1 then return print \"left at #{{x:?}}\"\nprint \"end\""))
        }
        "let" => Some(format!("let all = {chain}\nprint \"made\"\nprint \"#{{all:?}}\"")),
        "count" => shown("count"),
        "sum" if has_number => shown("sum"),
        "product" if has_number => shown("product"),
        "min" => shown("min"),
        "max" => shown("max"),
        "min_by" => shown(&format!("min_by (fun x -> said {size})")),
        "max_by" => shown(&format!("max_by (fun x -> {size} % 3)")),
        "max_with" => shown(&format!("max_with (fun x y -> {size}.cmp {})", item.size("y"))),
        "first" => shown("first"),
        "last" => shown("last"),
        "get" => shown("get 1"),
        "find" => shown(&format!("find (fun x -> said {size} == 4)")),
        "position" => shown(&format!("position (fun x -> said {size} == 4)")),
        "any" => shown(&format!("any (fun x -> said {size} > 2)")),
        "all" => shown(&format!("all (fun x -> said {size} > 2)")),
        "contains" if has_number => shown("contains 4"),
        "fold" => shown(&format!("fold 1usize (fun n x -> n * 2 + {size})")),
        "fold_add" => shown(&format!("fold 0usize (fun n x -> n + {size})")),
        "reduce" => shown(&format!("reduce (fun x y -> if {size} < {} then y else x)", item.size("y"))),
        "partition" => shown(&format!("partition (fun x -> said {size} > 2)")),
        "unzip" if matches!(item, Pair(..)) => shown("unzip"),
        "group_by" => shown(&format!("group_by (fun x -> {size} % 2)")),
        "top" => shown("top 2"),
        "top_by" => shown(&format!("top_by 2 (fun x -> {size})")),
        "all_some" if matches!(item, Maybe(_)) => shown("all_some"),
        "join" if matches!(item, Text(_)) => shown("join \"+\""),
        "extend" if item.is_copied() => {
            Some(format!("let mut all = {chain} |> .collect\nall.extend ({chain})\nprint \"#{{all:?}}\""))
        }
        "len" => shown("len"),
        _ => None,
    }
}

struct Case {
    name: String,
    body: String,
    /// The error that it should have.
    refusal: Option<&'static str>,
}

/// Why it can't be right to write this chain.
fn refusal(end: &str, is_lazy: bool) -> Option<&'static str> {
    // The items of a lazy chain have no places.
    (is_lazy && end == "get").then_some("type-mismatch")
}

fn case(source: &Source, steps: [&str; 2], last: &str, is_lazy: bool) -> Option<Case> {
    let (first, item) = step(steps[0], &source.item, source)?;
    let (second, item) = step(steps[1], &item, source)?;

    // This end needs the chain twice.
    if last == "extend" && source.code.contains("move") {
        return None;
    }

    let lazy = if is_lazy { ".lazy" } else { "" };

    // A lazy chain gives its items once, to one end.
    if is_lazy
        && (matches!(last, "show" | "let" | "extend" | "len")
            || steps.iter().any(|s| matches!(*s, "sorted" | "collect")))
    {
        return None;
    }

    let body = if is_lazy {
        let kept = format!("let steps = {}.lazy.{first}\nlet more = steps.{second}\nprint \"kept\"\n", source.code);
        format!("{}\n{kept}{}\n", source.before, end(last, &item, "more")?)
    } else {
        let chain = format!("{}.{first} |> .{second}", source.code);
        format!("{}\n{}\n", source.before, end(last, &item, &chain)?)
    };
    let name = format!("{}{lazy} {} {} {last}", source.name, steps[0], steps[1]);
    Some(Case { name, body, refusal: refusal(last, is_lazy) })
}

fn cases() -> Vec<Case> {
    let asked = std::env::var("NOZOMI_PAIRS").unwrap_or_default();
    let is_asked = |step: &str| ["", "all"].contains(&&*asked) || asked.split(',').any(|name| name == step);
    let sources = sources();
    let (mut all, mut seen, mut turn) = (Vec::new(), BTreeSet::new(), 0);

    for first in STEPS {
        for second in STEPS {
            if !is_asked(first) && !is_asked(second) {
                continue;
            }

            // Some steps only fit some items, so it takes the next ones until the chain has a type.
            let mut add = |source: usize, end: usize, is_lazy: bool| {
                (0..sources.len() * ENDS.len()).any(|i| {
                    let (s, e) = (&sources[(source + i / ENDS.len()) % sources.len()], ENDS[(end + i) % ENDS.len()]);
                    let Some(case) = case(s, [first, second], e, is_lazy) else { return false };
                    let is_new = seen.insert(case.name.clone());
                    if is_new {
                        all.push(case)
                    }
                    true
                })
            };
            turn += 1;

            if asked.is_empty() {
                add(turn * 7, turn * 5, turn % 3 == 0);
                add(turn * 11 + 5, turn * 3 + 1, turn % 3 != 0);
                continue;
            }

            for i in 0..sources.len() {
                add(i, turn * 5 + i * 3, false);
                add(i, turn * 7 + i * 5, true);
            }

            for i in 0..ENDS.len() {
                add(turn + i * 5, i, false);
                add(turn + i * 7, i, true);
            }
        }
    }

    all
}

/// The program, and the case that each line belongs to.
fn program(cases: &[Case], left: &[usize], has_drop: bool) -> (String, Vec<Option<usize>>) {
    let mut source = START.to_string() + if has_drop { DROP } else { "" };
    let mut main = "\nlet main () =\n".to_string();
    let mut lines = vec![None; source.lines().count()];

    for n in left {
        writeln!(source, "let case_{n} () =").unwrap();

        for line in cases[*n].body.lines().filter(|l| !l.is_empty()) {
            writeln!(source, "  {line}").unwrap();
        }

        lines.resize(source.lines().count(), Some(*n));
        writeln!(main, "  print \"= {n}\"\n  case_{n}").unwrap();
    }

    (source + &main, lines)
}

/// As many cases as one program has.
const PART: usize = 400;

/// The case for each error, with its line.
fn by_case(
    source: &str,
    errors: &[CheckError],
    sources: &Sources,
    lines: &[Option<usize>],
) -> BTreeMap<usize, (&'static str, String)> {
    let mut found = BTreeMap::new();

    for e in errors {
        let (file, text, at) = sources.locate(&e.span);

        if file != "main.nz" {
            continue;
        }

        let line = nozomi_compiler::line_col(text, at.start).0;
        let what = source.lines().nth(line - 1).unwrap_or_default();
        let Some(Some(n)) = lines.get(line - 1) else { panic!("line {line}: {}: {}\n{what}", e.code, e.message) };
        found.entry(*n).or_insert((e.code, format!("{} | {}", e.message, what.trim())));
    }

    found
}

/// Leaves only the cases without an error, and gives the errors of the others.
fn refused(cases: &[Case], left: &mut Vec<usize>) -> BTreeMap<usize, (&'static str, String)> {
    let mut all = BTreeMap::new();

    // Some errors only come after the others are gone.
    loop {
        let (source, lines) = program(cases, left, true);

        match check("main.nz", &source) {
            Ok(_) => return all,
            Err(BuildError::Program(errors, sources)) => {
                let found = by_case(&source, &errors, &sources, &lines);
                assert!(!found.is_empty(), "{}: {}", errors[0].code, errors[0].message);
                left.retain(|n| !found.contains_key(n));
                all.extend(found);
            }
            Err(BuildError::Tool(m) | BuildError::Elsewhere(m)) => panic!("{m}"),
        }
    }
}

fn parts(printed: &str) -> BTreeMap<usize, String> {
    let parts = printed.split("= ").filter_map(|part| part.split_once('\n'));
    parts.filter_map(|(n, said)| Some((n.parse().ok()?, said.to_string()))).collect()
}

#[test]
fn each_step_after_each_other_one_is_the_same_in_both() {
    let cases = cases();
    let all: Vec<usize> = (0..cases.len()).collect();
    let work = for_test("pairs-of-steps");
    let programs: Vec<(usize, &[usize])> = all.chunks(PART).enumerate().collect();
    let found = side_by_side(&programs, |(i, part)| both(&cases, part, &work.join(i.to_string())));
    let said = found.concat();

    if let Ok(file) = std::env::var("NOZOMI_PAIRS_SHOW") {
        std::fs::write(file, format!("{} cases\n{said}", cases.len())).unwrap();
    }

    assert!(said.is_empty(), "{said}");
}

/// What is wrong with these cases, in one program with all of them.
fn both(cases: &[Case], part: &[usize], work: &Path) -> String {
    std::fs::create_dir_all(work).unwrap();
    let (mut left, mut said) = (part.to_vec(), String::new());
    let refused = refused(cases, &mut left);

    for n in part {
        let (name, wanted) = (&cases[*n].name, cases[*n].refusal);

        match (refused.get(n), wanted) {
            (None, Some(code)) => writeln!(said, "allowed {name}: this should be a `{code}`").unwrap(),
            (Some((code, why)), _) if wanted != Some(code) => writeln!(said, "refused {name}: {code}: {why}").unwrap(),
            _ => {}
        }
    }

    let run = |left: &[usize]| {
        let run = check_to_run("main.nz", &program(cases, left, false).0, false)
            .unwrap_or_else(|_| panic!("`run` refuses it"));
        let (result, said) = run_checked(&run.file, vec![], Output::Capture(String::new()), run.facts);
        let Output::Capture(said) = said else { unreachable!() };
        result.map(|_| said).map_err(|e| e.msg)
    };
    let ran = match run(&left) {
        Ok(ran) => parts(&ran),
        Err(_) => {
            let one = |n: &usize| match run(&[*n]) {
                Ok(ran) => parts(&ran).remove(n).unwrap_or_default(),
                Err(e) => format!("stopped: {e}"),
            };
            left.iter().map(|n| (*n, one(n))).collect()
        }
    };
    left.retain(|n| {
        let has_stopped = ran.get(n).is_some_and(|ran| ran.starts_with("stopped: "));
        if has_stopped {
            writeln!(said, "{} {}", cases[*n].name, ran[n]).unwrap()
        }
        !has_stopped
    });
    let binary = work.join("program");

    loop {
        let (source, lines) = program(cases, &left, true);

        match build("main.nz", &source, work, &binary, false) {
            Ok(_) => break,
            Err(BuildError::Program(errors, sources)) => {
                let mut found = by_case(&source, &errors, &sources, &lines);

                // It is in the library, so the errors don't say which case it is.
                if found.is_empty() {
                    let is_wrong =
                        |n: &&usize| build("main.nz", &program(cases, &[**n], true).0, work, &binary, false).is_err();
                    let what = || (errors[0].code, errors[0].message.clone());
                    found = left.iter().filter(is_wrong).map(|n| (*n, what())).collect();
                    assert!(!found.is_empty(), "only together: {:?}", what());
                }

                left.retain(|n| !found.contains_key(n));
                found.iter().for_each(|(n, (code, why))| {
                    writeln!(said, "broken {}: {code}: {why}", cases[*n].name).unwrap();
                });
            }
            Err(BuildError::Tool(m) | BuildError::Elsewhere(m)) => panic!("{m}"),
        }
    }

    let built = run_new(&mut Command::new(&binary)).unwrap();
    let built = parts(&String::from_utf8_lossy(&built.stdout));

    for n in &left {
        let (ran, built) = (ran.get(n).map_or("", |s| s), built.get(n).map_or("", |s| s));
        let (dropped, shown): (Vec<&str>, Vec<&str>) = built.lines().partition(|line| line.starts_with("drop "));
        let what = || format!("{}\n--- run\n{ran}\n--- build\n{built}", cases[*n].body);

        if !shown.iter().copied().eq(ran.lines()) {
            writeln!(said, "differs {}:\n{}", cases[*n].name, what()).unwrap();
        }

        if sizes("drop ", &dropped) != sizes("new ", &shown) {
            writeln!(said, "drops {}:\n{}", cases[*n].name, what()).unwrap();
        }
    }

    said
}

/// The numbers in the lines that start like this, in order.
fn sizes<'a>(start: &str, lines: &[&'a str]) -> Vec<&'a str> {
    let mut all: Vec<_> = lines.iter().filter_map(|line| line.strip_prefix(start)).collect();
    all.sort();
    all
}
