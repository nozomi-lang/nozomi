//! Every method that takes a function, with each way to write one, and with items that are
//! copied, borrowed and given away. `check` refuses a case with an error of its own, where
//! `refusal` says so, or `nozomi run` and `nozomi build` print the same.
//!
//! The usual run takes some cases of each method and each way, in one program. These change that:
//!
//! - `NOZOMI_GIVEN=all`: all cases, a few minutes
//! - `NOZOMI_GIVEN=map,sort_by`: all cases of these methods

use nozomi_compiler::build::{build, check, check_to_run, BuildError};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::disk::{for_test, run_new, side_by_side};
use nozomi_compiler::eval::{run_checked, Output};
use nozomi_compiler::link::Sources;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

const START: &str = r#"struct Order
  item: String
  amount: u32
  is_big: bool
  tags: Vector<String>
  note: String?

impl Order
  let is_large &self = self.amount > 2
  let size &self = self.amount
  let label &self = "<#{self.item}>"
  let name &self : &String = &self.item
  let parts &self = self.tags.clone
  let hint &self = self.note.clone
  let by_amount &self (other: &Order) = self.amount.cmp other.amount
  let is_like &self (other: &Order) = self.is_big == other.is_big

let order (item: &String) (amount: u32) =
  let note = if amount == 5 then Some "five" else None
  Order { item: item.clone, amount, is_big: amount > 1, tags: ["a", item.clone], note }

let new_orders () = [order "tea" 2, order "milk" 5, order "jam" 1, order "fig" 5]
let new_numbers () = [3u32, 1, 4, 1, 5]
let new_texts () = ["the", "cat ", "saw", "a", "dog"]

let own<T, K> (x: &T) (f: &T -> K) : K = f x
let own_two<T, K> (x: &T) (y: &T) (f: &T -> &T -> K) : K = f x y
"#;

/// What a function takes and gives.
struct Shape {
    name: &'static str,
    gives: &'static str,
    /// With `x`, or `x` and `y`, and `limit` for what comes from outside.
    body: &'static str,
    /// Ways to write it that only this one has.
    others: &'static [&'static str],
}
const fn shape(name: &'static str, gives: &'static str, body: &'static str, others: &'static [&'static str]) -> Shape {
    Shape { name, gives, body, others }
}

/// Some items, and the functions for them.
struct Items {
    name: &'static str,
    /// What a function gets.
    ty: &'static str,
    /// The items in a name, and a new list of them.
    kept: &'static str,
    new: &'static str,
    shapes: &'static [Shape],
}

const OF_TEXTS: &[Shape] = &[
    shape("test", "bool", "x.len > usize.truncate_from limit", &[".is_empty"]),
    shape("key", "usize", "x.len % (usize.truncate_from limit)", &[".len", "String.len", "(_.len + 1)"]),
    shape("text", "String", "\"#{x}#{limit}\"", &[".upper", ".clone", "String.upper"]),
    shape("lent", "&String", "x.trim", &[".trim", "String.trim"]),
    shape("list", "Vector<String>", "[x.clone, \"#{limit}\"]", &[]),
    shape("option", "&String?", "x.strip_prefix \"t\"", &[]),
    shape(
        "order",
        "i32",
        "(x.len % (usize.truncate_from limit)).cmp (y.len % (usize.truncate_from limit))",
        &["String.cmp"],
    ),
    shape("same", "bool", "x.len % (usize.truncate_from limit) == y.len % (usize.truncate_from limit)", &[]),
];

const ITEMS: &[Items] = &[
    Items {
        name: "numbers",
        ty: "&u32",
        kept: "let xs = new_numbers",
        new: "new_numbers",
        shapes: &[
            shape("test", "bool", "x > limit", &[".is_power_of_two", "(_ > 2)"]),
            shape("key", "u32", "x % limit", &[".count_ones", "(_ + 1)"]),
            shape("text", "String", "\"<#{x + limit}>\"", &[]),
            shape("list", "Vector<u32>", "[x, x + limit]", &[]),
            shape("option", "u32?", "if x > limit then Some (x * 2) else None", &["Some"]),
            shape("order", "i32", "(x % limit).cmp (y % limit)", &["u32.cmp"]),
            shape("same", "bool", "x % limit == y % limit", &[]),
        ],
    },
    Items {
        name: "orders",
        ty: "&Order",
        kept: "let xs = new_orders",
        new: "new_orders",
        shapes: &[
            shape("test", "bool", "x.amount > limit", &[".is_big", ".is_large", "Order.is_large"]),
            shape("key", "u32", "x.amount % limit", &[".amount", ".size", "Order.size"]),
            shape("text", "String", "\"#{x.item}#{limit}\"", &[".label", "Order.label"]),
            shape("lent", "&String", "&x.item", &[".item", ".name", "Order.name"]),
            shape("list", "Vector<String>", "[x.item.clone, \"#{limit}\"]", &[".tags", ".parts"]),
            shape("option", "String?", "if x.amount > limit then Some x.item.clone else None", &[".note", ".hint"]),
            shape("order", "i32", "(x.amount % limit).cmp (y.amount % limit)", &["Order.by_amount"]),
            shape("same", "bool", "x.amount % limit == y.amount % limit", &["Order.is_like"]),
        ],
    },
    Items {
        name: "words",
        ty: "&String",
        kept: "let xs = \"the cat saw a dog\".words",
        new: "\"the cat saw a dog\".words",
        shapes: OF_TEXTS,
    },
    Items { name: "texts", ty: "&String", kept: "let xs = new_texts", new: "new_texts", shapes: OF_TEXTS },
];

/// A method, the functions that it takes, and what the program does with it.
const METHODS: &[(&str, &[&str], &str)] = &[
    ("filter", &["test"], "print \"#{XS.filter F:?}\""),
    ("find", &["test"], "print \"#{XS.find F:?}\""),
    ("position", &["test"], "print \"#{XS.position F:?}\""),
    ("any", &["test"], "print \"#{XS.any F}\""),
    ("all", &["test"], "print \"#{XS.all F}\""),
    ("take_while", &["test"], "print \"#{XS.take_while F:?}\""),
    ("skip_while", &["test"], "print \"#{XS.skip_while F:?}\""),
    ("partition", &["test"], "print \"#{XS.partition F:?}\""),
    ("retain", &["test"], "let mut left = XS\nleft.retain F\nprint \"#{left:?}\""),
    ("map", &["test", "key", "text", "lent", "list", "option"], "print \"#{XS.map F:?}\""),
    ("filter_map", &["option"], "print \"#{XS.filter_map F:?}\""),
    ("flat_map", &["list"], "print \"#{XS.flat_map F:?}\""),
    ("sort_by", &["key", "text", "lent"], "let mut left = XS\nleft.sort_by F\nprint \"#{left:?}\""),
    ("par_sort_by", &["key", "text", "lent"], "let mut left = XS\nleft.par_sort_by F\nprint \"#{left:?}\""),
    ("max_by", &["key", "text", "lent"], "print \"#{XS.max_by F:?}\""),
    ("min_by", &["key", "text", "lent"], "print \"#{XS.min_by F:?}\""),
    ("top_by", &["key", "text", "lent"], "print \"#{XS.top_by 2 F:?}\""),
    ("group_by", &["key", "text", "lent"], "print \"#{XS.group_by F:?}\""),
    ("sort_with", &["order"], "let mut left = XS\nleft.sort_with F\nprint \"#{left:?}\""),
    ("par_sort_with", &["order"], "let mut left = XS\nleft.par_sort_with F\nprint \"#{left:?}\""),
    ("max_with", &["order"], "print \"#{XS.max_with F:?}\""),
    ("min_with", &["order"], "print \"#{XS.min_with F:?}\""),
    ("chunk_by", &["same"], "print \"#{XS.chunk_by F:?}\""),
    ("first.map", &["test", "key", "text", "lent"], "let items = XS\nprint \"#{items.first |> .map F:?}\""),
    ("first.and_then", &["option"], "let items = XS\nprint \"#{items.first |> .and_then F:?}\""),
    ("first.filter", &["test"], "let items = XS\nprint \"#{items.first |> .filter F:?}\""),
    ("own", &["test", "key", "text", "lent", "list", "option"], "let items = XS\nprint \"#{own items[0] F:?}\""),
    ("own_two", &["order", "same"], "let items = XS\nprint \"#{own_two items[0] items[1] F:?}\""),
    ("lazy.filter", &["test"], "print \"#{XS.lazy.filter F |> .collect:?}\""),
    ("lazy.map", &["key", "text", "lent"], "let steps = XS.lazy.map F\nprint \"#{steps.collect:?}\""),
];

/// A way to write a function, with what it needs outside of the case and at its start.
/// `_N` stands for the number of the case.
struct Given {
    way: String,
    outside: String,
    before: String,
    written: String,
}

struct Case {
    name: String,
    method: &'static str,
    way: String,
    outside: String,
    body: String,
    /// The error that it should have.
    refusal: Option<&'static str>,
}

/// Why it can't be right to give this function to this method. `of` is about the items.
fn refusal(of: &str, items: &str, method: &str, shape: &str, way: &str) -> Option<&'static str> {
    let is_text = matches!(items, "words" | "texts");
    let lends = shape == "lent" || shape == "option" && is_text;

    // An item of a new list is gone when the function is done, or moves into its group.
    let is_given = of == "new" && items != "words";
    let gives_items = is_given && matches!(method, "map" | "lazy.map" | "filter_map" | "flat_map");
    let keeps = gives_items || is_given && method == "group_by";

    match way {
        "changing" if method.starts_with("par_sort") => Some("data-race"),
        ".item" | ".note" | ".tags" => (!gives_items).then_some("move-out-of-borrow"),
        // Its result type has to say that it lends.
        "open call" if lends => Some("move-out-of-borrow"),
        _ if lends && keeps => Some("borrow-outlives-value"),
        _ => None,
    }
}

/// Each way to write a function of this shape.
fn ways(items: &Items, s: &Shape) -> Vec<Given> {
    let names = if matches!(s.name, "order" | "same") { "x y" } else { "x" };
    let typed: Vec<_> = names.split(' ').map(|x| format!("({x}: {})", items.ty)).collect();
    let typed = typed.join(" ");
    let takes: String = names.split(' ').map(|_| format!("{} -> ", items.ty)).collect();
    let (ty, body) = (format!("{takes}{}", s.gives), s.body);
    let here = body.replace("limit", "2u32");
    let kept = format!("struct Kept_N\n  f: {ty}\n");
    let gives = s.gives;
    let named = format!("let named_N {typed} : {gives} = {here}\n");
    let made = format!("let made_N (limit: u32) : {ty} = move fun {names} -> {body}\n");
    let open = format!("let open_N (limit: u32) = move fun {typed} -> {body}\n");
    let limit = "let limit = 2u32\n";
    let mut all = Vec::new();
    let mut add = |way: &str, outside: &str, before: String, written: String| {
        all.push(Given { way: way.into(), outside: outside.into(), before, written });
    };
    add("fun", "", String::new(), format!("(fun {names} -> {here})"));
    add("fun with a type", "", limit.into(), format!("(fun {typed} -> {body})"));
    add("move fun", "", limit.into(), format!("(move fun {names} -> {body})"));
    add("let with a type", "", format!("let f: {ty} = fun {names} -> {here}\n"), "f".into());
    add("let without a type", "", format!("{limit}let f = fun {names} -> {body}\n"), "f".into());
    add("let", "", format!("{limit}let f = fun {typed} -> {body}\n"), "f".into());
    add("let move", "", format!("{limit}let f = move fun {typed} -> {body}\n"), "f".into());
    add("name", &named, String::new(), "named_N".into());
    add("inner", "", format!("{limit}let inner {typed} : {gives} = {body}\n"), "inner".into());
    add("field", &kept, format!("let kept = Kept_N {{ f: fun {names} -> {here} }}\n"), "kept.f".into());
    add("call", &made, String::new(), "(made_N 2)".into());
    add("open call", &open, String::new(), "(open_N 2)".into());
    add("let call", &made, "let f = made_N 2\n".into(), "f".into());
    add("in a list", &made, "let all = [made_N 2, made_N 3]\n".into(), "all[1]".into());
    let either = "(if limit > 1 then f else named_N)";
    add("if", &format!("{made}{named}"), format!("{limit}let f = made_N 2\n"), either.into());
    let lines = format!("fun {names} ->\n  seen += 1\n  {here}");
    add("changing", "", format!("let mut seen = 0u32\nlet mut f = {}\n", lines), "f".into());

    for other in s.others {
        add(other, "", String::new(), other.to_string());

        // `Order.name`, but not `.name` or `Some`.
        if other.contains('.') && other.starts_with(char::is_alphabetic) {
            add(&format!("let {other}"), "", format!("let f = {other}\n"), "f".into());
        }
    }

    all
}

fn cases() -> Vec<Case> {
    let mut all = Vec::new();

    let asked = std::env::var("NOZOMI_GIVEN").unwrap_or_default();
    let is_asked = |method: &str| ["", "all"].contains(&&*asked) || asked.split(',').any(|name| name == method);

    for (method, shapes, code) in METHODS.iter().filter(|m| is_asked(m.0)) {
        for items in ITEMS {
            for s in items.shapes.iter().filter(|s| shapes.contains(&s.name)) {
                for (of, before, xs) in [("kept", items.kept, "xs"), ("new", "", items.new)] {
                    // To change a list, the program has to own it.
                    if of == "kept" && code.contains("let mut") {
                        continue;
                    }

                    for given in ways(items, s) {
                        let number = format!("_{}", all.len());
                        let code = code.replace("XS", xs).replace('F', &given.written);
                        // How often two items are compared is for the sort to decide.
                        let is_counted = given.before.contains("seen") && *method != "sort_with";
                        let after = if is_counted { "print seen\n" } else { "" };
                        let body = format!("{before}\n{}{code}\n{after}", given.before);
                        all.push(Case {
                            name: format!("{of} {}.{method} {}: {}", items.name, s.name, given.way),
                            method,
                            refusal: refusal(of, items.name, method, s.name, &given.way),
                            way: given.way,
                            outside: given.outside.replace("_N", &number),
                            body: body.replace("_N", &number),
                        });
                    }
                }
            }
        }
    }

    if asked.is_empty() {
        all = some(all);
    }

    all
}

/// One case for each method and each way, each time with other items and another result.
fn some(all: Vec<Case>) -> Vec<Case> {
    let mut groups: BTreeMap<(&str, String), Vec<Case>> = BTreeMap::new();

    for case in all {
        groups.entry((case.method, case.way.clone())).or_default().push(case);
    }

    let one = |(i, mut group): (usize, Vec<Case>)| {
        let place = i * 7 % group.len();
        group.swap_remove(place)
    };
    groups.into_values().enumerate().map(one).collect()
}

/// The program, and the case that each line belongs to.
fn program(cases: &[Case], left: &[usize]) -> (String, Vec<Option<usize>>) {
    let mut source = START.to_string();
    let mut main = "\nlet main () =\n".to_string();
    let mut lines = vec![None; source.lines().count()];

    for (n, case) in cases.iter().enumerate() {
        if !left.contains(&n) {
            continue;
        }

        writeln!(source, "{}let case_{n} () =", case.outside).unwrap();

        for line in case.body.lines().filter(|l| !l.is_empty()) {
            writeln!(source, "  {line}").unwrap();
        }

        lines.resize(source.lines().count(), Some(n));
        writeln!(main, "  print \"= {n}\"\n  case_{n}").unwrap();
    }

    (source + &main, lines)
}

/// As many cases as one program has.
const PART: usize = 500;

type Refused = BTreeMap<usize, String>;

fn by_case(source: &str, errors: &[CheckError], sources: &Sources, lines: &[Option<usize>]) -> Refused {
    let mut found = Refused::new();

    for e in errors {
        let (file, text, at) = sources.locate(&e.span);

        if file != "main.nz" {
            continue;
        }

        let line = nozomi_compiler::line_col(text, at.start).0;
        let what = source.lines().nth(line - 1).unwrap_or_default();
        let Some(Some(n)) = lines.get(line - 1) else { panic!("line {line}: {}: {}\n{what}", e.code, e.message) };
        found.entry(*n).or_insert(format!("{}: {} | {}", e.code, e.message, what.trim()));
    }

    found
}

fn parts(printed: &str) -> BTreeMap<usize, String> {
    let parts = printed.split("= ").filter_map(|part| part.split_once('\n'));
    parts.filter_map(|(n, said)| Some((n.parse().ok()?, said.to_string()))).collect()
}

/// The first error of the case, with the line that it is about.
fn refused(cases: &[Case], n: usize) -> Option<(&'static str, String)> {
    match check("main.nz", &program(cases, &[n]).0) {
        Ok(_) => None,
        Err(BuildError::Program(errors, sources)) => {
            let (_, text, at) = sources.locate(&errors[0].span);
            let line = text.lines().nth(nozomi_compiler::line_col(text, at.start).0 - 1).unwrap_or_default();
            Some((errors[0].code, format!("{} | {}", errors[0].message, line.trim())))
        }
        Err(BuildError::Tool(m) | BuildError::Elsewhere(m)) => panic!("{m}"),
    }
}

#[test]
fn functions_are_the_same_in_every_way_to_write_them() {
    let cases = cases();
    let all: Vec<usize> = (0..cases.len()).collect();
    let mut said = String::new();
    let mut left = Vec::new();

    for (n, found) in side_by_side(&all, |n| refused(&cases, *n)).into_iter().enumerate() {
        let (name, wanted) = (&cases[n].name, cases[n].refusal);

        match found {
            None if wanted.is_none() => left.push(n),
            Some((code, _)) if wanted == Some(code) => {}
            None => writeln!(said, "allowed {name}: this should be a `{}`", wanted.unwrap()).unwrap(),
            Some((code, why)) => writeln!(said, "refused {name}: {code}: {why}").unwrap(),
        }
    }

    let work = for_test("functions-given");
    let parts: Vec<(usize, &[usize])> = left.chunks(PART).enumerate().collect();

    for found in side_by_side(&parts, |(i, part)| run_and_build(&cases, part, &work.join(i.to_string()))) {
        said += &found;
    }

    if let Ok(file) = std::env::var("NOZOMI_GIVEN_SHOW") {
        std::fs::write(file, format!("{} {}\n{said}", cases.len(), left.len())).unwrap();
    }

    assert!(said.is_empty(), "{said}");
}

/// What `run` and `build` don't do in the same way, in one program with all of these cases.
fn run_and_build(cases: &[Case], part: &[usize], work: &Path) -> String {
    std::fs::create_dir_all(work).unwrap();
    let mut said = String::new();
    let (source, _) = program(cases, part);
    let run = check_to_run("main.nz", &source, false).unwrap_or_else(|_| panic!("`run` refuses it"));
    let (result, Output::Capture(run)) = run_checked(&run.file, vec![], Output::Capture(String::new()), run.facts)
    else {
        unreachable!()
    };
    result.unwrap_or_else(|e| panic!("{}", e.msg));
    let (mut left, binary) = (part.to_vec(), work.join("program"));

    loop {
        let (source, lines) = program(cases, &left);

        match build("main.nz", &source, work, &binary, false) {
            Ok(_) => break,
            Err(BuildError::Program(errors, sources)) => {
                let mut found = by_case(&source, &errors, &sources, &lines);

                // It is in the library, so the errors don't say which case it is.
                if found.is_empty() {
                    let is_wrong =
                        |n: &&usize| build("main.nz", &program(cases, &[**n]).0, work, &binary, false).is_err();
                    let what = || format!("{}: {}", errors[0].code, errors[0].message);
                    found = left.iter().filter(is_wrong).map(|n| (*n, what())).collect();
                    assert!(!found.is_empty(), "only together: {}", what());
                }

                left.retain(|n| !found.contains_key(n));
                found.iter().for_each(|(n, why)| writeln!(said, "broken {}: {why}", cases[*n].name).unwrap());
            }
            Err(BuildError::Tool(m) | BuildError::Elsewhere(m)) => panic!("{m}"),
        }
    }

    let built = run_new(&mut Command::new(&binary)).unwrap();
    let (run, built) = (parts(&run), parts(&String::from_utf8_lossy(&built.stdout)));

    for n in left.iter().filter(|n| run.get(n) != built.get(n)) {
        writeln!(said, "differs {}: {:?} {:?}", cases[*n].name, run.get(n), built.get(n)).unwrap();
    }

    said
}
