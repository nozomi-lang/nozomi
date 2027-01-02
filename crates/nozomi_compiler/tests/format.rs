//! `nozomi fmt` on real programs: it must accept everything the compiler
//! does, settle after one run, and never change what a program does.

use std::path::{Path, PathBuf};

use nozomi_compiler::ast::{FnDef, Stmt};
use nozomi_compiler::check::builtin_members;
use nozomi_compiler::lanes;
use nozomi_syntax::format::{format, GIVES_ANY, WITHOUT_ARGUMENT, WITH_ARGUMENT};
use nozomi_syntax::parser::parse_file;
use std::collections::BTreeSet;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files_in(dir: &str, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(root().join(dir)).unwrap() {
        let path = entry.unwrap().path();

        if path.extension().is_some_and(|e| e == "nz" || e == "nzi") {
            out.push(path);
        }
    }
}

fn sources() -> Vec<(String, String)> {
    let mut paths = Vec::new();

    for dir in [
        "std",
        "std/core",
        "tests/programs",
        "tests/native",
        "examples",
        "tests/type-errors",
        "tests/ownership-errors",
        "tests/build-errors",
        "tests/modules/shop",
        "tests/modules/shop/order",
        "tests/modules/bank",
    ] {
        files_in(dir, &mut paths);
    }

    let only = nozomi_compiler::disk::filter_only(&mut paths);
    paths.sort();
    assert!(!paths.is_empty(), "NOZOMI_ONLY={:?} matched no program", only.unwrap_or_default());
    paths
        .into_iter()
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
        .collect()
}

/// `(= (* n) 1)` as `(= n 1)`.
fn without_deref(tree: &str) -> String {
    let mut out = String::new();
    let mut rest = tree;

    while let Some(at) = rest.find("= (* ") {
        let (before, after) = rest.split_at(at + 2);
        out.push_str(before);
        let end = after.find(')').unwrap();
        let target = &after[3..end];

        if target.contains(' ') {
            out.push_str(&after[..3]); // `(* d d)`: a product
            rest = &after[3..];
        } else {
            out.push_str(target);
            rest = &after[end + 1..];
        }
    }

    out + rest
}

fn report(failures: Vec<String>) {
    assert!(failures.is_empty(), "{} failed:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn the_formatter_parses_what_the_compiler_does() {
    let mut failures = Vec::new();

    for (name, source) in sources() {
        if !nozomi_syntax::parser::parse_file(&source).1.is_empty() {
            continue;
        }

        for e in nozomi_syntax::parse(&source).errors {
            let line = source[..e.range.start].matches('\n').count();
            failures.push(format!("{name}:{}: {}: {}", line + 1, e.message, source.lines().nth(line).unwrap_or("")));
        }
    }

    report(failures);
}

#[test]
fn formatting_twice_changes_nothing_more() {
    let mut failures = Vec::new();

    for (name, source) in sources() {
        let once = format(&source);
        let twice = format(&once);

        if once != twice {
            let (a, b) = once.lines().zip(twice.lines()).find(|(a, b)| a != b).unwrap_or(("", ""));
            failures.push(format!("{name}:\n  once:  {a}\n  twice: {b}"));
        }
    }

    report(failures);
}

/// They have closures that `nozomi fmt` writes in another way. That those do the
/// same is checked by running them, in `programs.rs`.
const OTHER: [&str; 2] = ["odd_spellings.nz", "operators-as-values.nz"];

/// Formatted programs are checked and compared as the compiler reads them.
/// Only `*n = 1`, which becomes `n = 1`, may differ, and not in `OTHER`.
#[test]
fn formatting_keeps_the_meaning() {
    let mut failures = Vec::new();

    for (name, source) in sources() {
        let (before, errors) = nozomi_syntax::parser::parse_file(&source);

        if !errors.is_empty() || OTHER.contains(&name.as_str()) {
            continue;
        }

        let formatted = format(&source);
        let (after, errors) = nozomi_syntax::parser::parse_file(&formatted);

        if let Some(e) = errors.first() {
            let line = formatted[..e.range.start].lines().count();
            failures.push(format!(
                "{name}: doesn't parse any more: {}: {}",
                e.message,
                formatted.lines().nth(line.saturating_sub(1)).unwrap_or("")
            ));
            continue;
        }

        let (before, after) = (
            without_deref(&nozomi_compiler::print::file(&before)),
            without_deref(&nozomi_compiler::print::file(&after)),
        );

        if before != after {
            let (a, b) = before.lines().zip(after.lines()).find(|(a, b)| a != b).unwrap_or(("", ""));
            failures.push(format!("{name}: means something else:\n  before: {a}\n  after:  {b}"));
        }
    }

    report(failures);
}

/// The library is an example of how Nozomi looks.
#[test]
fn the_library_is_formatted() {
    let mut paths = Vec::new();
    files_in("std", &mut paths);
    files_in("std/core", &mut paths);
    let failures = paths
        .iter()
        .filter(|p| {
            let source = std::fs::read_to_string(p).unwrap();
            format(&source) != source
        })
        .map(|p| format!("{} (run `nozomi fmt`)", p.display()))
        .collect();
    report(failures);
}

#[test]
fn next_distinct_and_continue_are_formatted() {
    let source = "type Id=distinct u32\nlet next (distinct:u32)=distinct\nlet main () =\n  for next in 0..3\n    continue if next==1\n    if next == 2 then continue\n    let Some distinct = Some next else continue\n";
    let formatted = "type Id = distinct u32\nlet next (distinct: u32) = distinct\nlet main () =\n  for next in 0..3\n    continue if next == 1\n    if next == 2 then continue\n    let Some distinct = Some next else continue\n";
    assert_eq!(format(source), formatted);
    // The old spelling is left for `nozomi fix`.
    let old = "let main () =\n  for n in 0..3\n    next if n == 1\n    next\n";
    assert_eq!(format(old), old);
}

/// The parameters of a function with this signature, and what it gives.
fn parts(sig: &str) -> (Vec<String>, String) {
    let mut depth = 0;
    let mut params = vec![String::new()];

    for c in sig.replace("->", "→").chars() {
        depth += ['(', '<'].contains(&c) as i32 - [')', '>'].contains(&c) as i32;

        if c == '→' && depth == 0 {
            params.push(String::new());
        } else {
            params.last_mut().unwrap().push(c);
        }
    }

    let mut params: Vec<_> = params.iter().map(|p| p.trim().to_string()).collect();
    let result = params.pop().unwrap();
    (params, result)
}

/// What the library has, by whether it takes an argument.
#[derive(Default)]
struct Library {
    /// The methods with one, and those without one.
    with: BTreeSet<String>,
    without: BTreeSet<String>,
    /// Those whose result can be anything, also a function.
    gives_any: BTreeSet<String>,
    /// `Map.new`, which takes none.
    of_types: BTreeSet<String>,
}

impl Library {
    /// `of` is the type or the module; `params` are without the `self` of a method.
    fn add(&mut self, of: &str, name: &str, is_method: bool, params: &[String], result: &str) {
        let needs_one = params.iter().any(|p| p != "()" && !p.contains(" = "));

        if !is_method {
            let is_named = of.starts_with(char::is_uppercase) && !name.starts_with(char::is_uppercase);
            self.of_types.extend((is_named && !needs_one).then(|| format!("{of}.{name}")));
            return;
        }

        if needs_one { &mut self.with } else { &mut self.without }.insert(name.to_string());

        if !needs_one && ["T", "&T", "&mut T", "V", "A"].contains(&result) {
            self.gives_any.insert(name.to_string());
        }
    }

    fn read_interface(&mut self, module: &str, text: &str) {
        let mut of = module.to_string();

        for line in text.lines() {
            let Some(val) = line.trim_start().strip_prefix("val ") else {
                if let Some(head) = line.strip_prefix("impl").or(line.strip_prefix("trait")) {
                    let head = head.rsplit(" for ").next().unwrap();
                    let words = head.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1);
                    of = words.last().unwrap_or_default().to_string();
                }

                continue;
            };
            let (name, sig) = val.split_once(" : ").unwrap();
            let (params, result) = parts(sig);
            let is_method = params.first().is_some_and(|p| p.ends_with("self"));
            let of = if line.starts_with(' ') { &of } else { module };
            self.add(of, name.split('<').next().unwrap(), is_method, &params[is_method as usize..], &result);
        }
    }

    fn new() -> Library {
        let mut all = Library::default();
        let types = ["String", "Vector", "Map", "Option", "Result", "u32", "i32", "f64", "char", "f32x4"];

        for of in types.into_iter().chain(["Atomic", "Tasks", "Task", "Io", "Ptr", "MutPtr", "ConstPtr"]) {
            for (name, sig) in builtin_members(of, true) {
                let (params, result) = parts(sig);
                all.add(of, name, false, &params, &result);
            }

            for (name, sig) in builtin_members(of, false) {
                let (params, result) = parts(sig);
                all.add(of, name, true, &params[1..], &result);
            }
        }

        for name in ["store", "equal", "less", "greater", "mul_add"] {
            let (params, result) = parts(&lanes::method("f32x4", name).unwrap());
            all.add("f32x4", name, true, &params[1..], &result);
        }

        let mut files = Vec::new();
        files_in("std", &mut files);
        files_in("std/types", &mut files);

        for path in files {
            let text = std::fs::read_to_string(&path).unwrap();
            let stem = path.file_stem().unwrap().to_string_lossy();
            let camel = stem.split('_').map(|w| w[..1].to_uppercase() + &w[1..]).collect::<String>();

            if path.extension().is_some_and(|e| e == "nzi") {
                all.read_interface(&camel, &text);
            } else if !path.with_extension("nzi").exists() {
                each_function(&parse_file(&text).0.items, &mut |f| {
                    let params = f.params.iter().filter(|p| p.default.is_none()).map(|_| "one".to_string());
                    all.add(
                        &camel,
                        f.name.rsplit('.').next().unwrap(),
                        f.receiver.is_some(),
                        &params.collect::<Vec<_>>(),
                        "",
                    );
                });
            }
        }

        all
    }
}

/// `text.split()` is an error, and without its `()` it would be a function that nothing calls. So
/// the formatter takes a `()` away only after a name that it knows.
#[test]
fn what_takes_no_argument_is_known() {
    let all = Library::new();
    let set = |text: &str| text.split_whitespace().map(String::from).collect::<BTreeSet<_>>();
    assert_eq!(set(WITH_ARGUMENT), all.with);

    // The language knows `into`, and `Vector.sort` is a function that takes its Vector.
    let mut without: BTreeSet<_> = all.without.difference(&all.with).chain(&all.of_types).cloned().collect();
    without.insert("into".into());
    without.remove("sort");
    assert_eq!(set(WITHOUT_ARGUMENT), without);

    let mut gives_any: BTreeSet<_> = all.gives_any.intersection(&without).cloned().collect();
    gives_any.extend(["clone", "into", "share"].map(String::from));
    // They give a number.
    gives_any.retain(|name| !["sum", "product"].contains(&name.as_str()));
    assert_eq!(set(GIVES_ANY), gives_any);

    for (old, new) in [
        ("names.get()", "names.get ()"),
        ("Json.parse()", "Json.parse ()"),
        ("names.max()", "names.max ()"),
        ("names.len()", "names.len"),
        ("text.parse()", "text.parse"),
        ("Map<String, u32>.new()", "Map<String, u32>.new"),
        ("Mutex.new()", "Mutex.new ()"),
        ("Other.new()", "Other.new ()"),
    ] {
        assert_eq!(format(&format!("let n = {old}\n")), format!("let n = {new}\n"));
    }
}

fn each_function(items: &[Stmt], f: &mut impl FnMut(&FnDef)) {
    for item in items {
        match item {
            Stmt::Fns { fns, .. } => fns.iter().for_each(&mut *f),
            Stmt::Impl(imp) => each_function(&imp.items, f),
            _ => {}
        }
    }
}
