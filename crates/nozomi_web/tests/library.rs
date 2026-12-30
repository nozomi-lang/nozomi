//! The library as data has everything that the library has.

use nozomi_compiler::ast::{FnDef, Receiver, Stmt};
use nozomi_compiler::builtins::PRELUDE;
use nozomi_compiler::check::{builtin_members, builtin_signature, changes_builtin, is_ordering, STD_TRAITS};
use nozomi_compiler::json::{parse, Json};
use nozomi_compiler::link::{library, library_methods, LibraryModule};
use nozomi_syntax::parser::parse_file;
use std::collections::BTreeSet;

fn data() -> Json {
    parse(&nozomi_web::library()).unwrap()
}

fn string<'a>(of: &'a Json, field: &str) -> &'a str {
    of.get(field).and_then(Json::str).unwrap_or_else(|| panic!("no `{field}` in {of:?}"))
}

fn items(of: &Json) -> &[Json] {
    of.get("items").unwrap().items()
}

fn named<'a>(all: &'a [Json], name: &str) -> &'a Json {
    let names = || all.iter().map(|i| string(i, "name")).collect::<Vec<_>>();
    all.iter().find(|i| string(i, "name") == name).unwrap_or_else(|| panic!("no `{name}` in {:?}", names()))
}

fn module<'a>(data: &'a Json, name: &str) -> &'a Json {
    named(data.get("modules").unwrap().items(), name)
}

/// A type of a module of the same name.
fn type_<'a>(data: &'a Json, name: &str) -> &'a Json {
    named(items(module(data, name)), name)
}

fn changes_self(item: &Json) -> bool {
    item.get("changes_self") == Some(&Json::Bool(true))
}

/// A signature without what the checker's own doesn't say: borrows, bounds, and which
/// type `Self` is.
fn plain(signature: &str, written: &str) -> String {
    let signature = signature.split_once(" : ").map_or(signature, |s| s.1);
    let signature = signature.strip_prefix("() -> ").unwrap_or(signature);
    let signature = signature.replace("&mut ", "").replace('&', "");
    let signature = signature.replace("*mut T", "MutPtr<T>").replace("*const T", "ConstPtr<T>");
    let signature = signature.replace("self", "Self").replace("Option<T>", "T?");
    signature.replace(written, "Self").replace(' ', "")
}

/// The types that have an arm in the checker: `("Vector", "pop" | "first")`.
fn built_in_types() -> BTreeSet<&'static str> {
    let source = include_str!("../../nozomi_compiler/src/check/members.rs");
    let arms = source.split_once("fn builtin_method(").unwrap().1.lines();
    let names = arms.filter_map(|line| Some(line.trim().strip_prefix("(\"")?.split_once("\", \"")?.0));
    let types = names.flat_map(|types| types.split('"').step_by(2)).chain(["u32", "f64"]);
    types.filter(|t| !["int", "uint", "float", "Intrinsics"].contains(t)).collect()
}

/// Fails when a method that the checker knows isn't in `std/types`.
#[test]
fn every_built_in_method_is_there() {
    let data = data();
    let types = built_in_types();
    assert!(types.len() > 12, "{types:?}");

    for of in types {
        let (place, written) = match of {
            "u32" => (type_(&data, "Integer"), "N"),
            "f64" => (type_(&data, "Float"), "N"),
            "Vector" => (type_(&data, of), "Vector<T>"),
            "Map" => (type_(&data, of), "Map<K, V>"),
            "Option" => (type_(&data, of), "T?"),
            "Result" => (type_(&data, of), "Result<T, E>"),
            "Atomic" => (type_(&data, of), "Atomic<T>"),
            "Io" | "Task" => (module(&data, of), "-"),
            "Tasks" => (named(items(module(&data, "Task")), of), "Tasks<E>"),
            "MutPtr" => (named(items(module(&data, "Ptr")), of), "MutPtr<T>"),
            "ConstPtr" => (named(items(module(&data, "Ptr")), of), "ConstPtr<T>"),
            _ => (type_(&data, of), of),
        };

        // The formatter writes `clone` for `share`.
        let known = builtin_members(of, true).chain(builtin_members(of, false)).filter(|m| m.0 != "share");

        for (name, signature) in known {
            let item = named(items(place), name);
            assert!(!string(item, "doc").is_empty(), "{of}.{name} has no doc");
            assert_eq!(changes_self(item), of == "Tasks" || changes_builtin(of, name), "{of}.{name}");

            // The checker writes `N` for a whole number.
            let signature = if of == "Atomic" { signature.replace('N', "T") } else { signature.to_string() };
            // It writes out what these are in a Vector of.
            let signature = signature.replace("Vector<Vector<U>> -> Vector<U>", "self -> Vector<T>");
            let signature = signature.replace("Vector<(A, B)> ->", "self ->");
            assert_eq!(plain(string(item, "signature"), written), plain(&signature, written), "{of}.{name}");
        }
    }

    // The library alone uses the other ones.
    for item in items(named(items(module(&data, "Ptr")), "Intrinsics")) {
        let signature = builtin_signature("Intrinsics", string(item, "name"), true).unwrap();
        assert_eq!(plain(string(item, "signature"), "-"), plain(signature, "-"));
    }
}

fn functions(source: &str) -> Vec<FnDef> {
    let of = |item: Stmt| match item {
        Stmt::Impl(d) => d.items,
        item => vec![item],
    };
    let fns = |item: Stmt| if let Stmt::Fns { fns, .. } = item { fns } else { vec![] };
    parse_file(source).0.items.into_iter().flat_map(of).flat_map(fns).collect()
}

/// The methods that are written in Nozomi, such as those in `std/vector.nz`.
#[test]
fn every_method_in_nozomi_is_there() {
    let data = data();

    for of in ["Vector", "String", "Map", "Option", "Result"] {
        for f in functions(library_methods(of).unwrap()) {
            let item = named(items(type_(&data, of)), &f.name);
            assert!(!string(item, "doc").is_empty(), "{of}.{} has no doc", f.name);
            assert_eq!(changes_self(item), f.receiver == Some(Receiver::RefMut), "{of}.{}", f.name);
            let outside = outside_brackets(string(item, "signature"));
            assert_eq!(outside.matches("->").count(), f.params.len() + 1, "{of}.{}: {outside}", f.name);
        }
    }
}

fn outside_brackets(signature: &str) -> String {
    let mut depth = 0;
    let is_outside = |c: &char| {
        depth += (*c == '(') as i32 - (*c == ')') as i32;
        depth == 0
    };
    signature.chars().filter(is_outside).collect()
}

/// Those that the checker has in no list of names, only in its code.
#[test]
fn every_function_trait_and_order_is_there() {
    let data = data();
    let names = |all: &Json| items(all).iter().map(|i| string(i, "name").to_string()).collect::<Vec<_>>();
    let functions = module(&data, "Functions");
    assert_eq!(items(functions).len(), PRELUDE.len());

    for (name, signature) in PRELUDE {
        let signature = signature.replace("Time.", "");
        assert_eq!(plain(string(named(items(functions), name), "signature"), "-"), plain(&signature, "-"));
    }

    let traits = names(module(&data, "Traits"));
    assert!(STD_TRAITS.iter().all(|name| traits.iter().any(|t| t == name)) && traits.len() == STD_TRAITS.len());
    let orders = named(items(module(&data, "Atomic")), "Ordering");
    assert!(names(orders).iter().all(|name| is_ordering(name)) && items(orders).len() == 5);

    // Each arm of `lanes.rs` that gives a signature.
    let source = include_str!("../../nozomi_compiler/src/lanes.rs");
    let lanes = module(&data, "Lanes");
    let all: Vec<String> = items(lanes).iter().flat_map(names).collect();
    let arms = source.lines().filter(|line| line.contains("=> format!(\""));
    let known: Vec<&str> = arms
        .flat_map(|line| line.split("=>").next().unwrap().split('"').skip(1).step_by(2).filter(|n| n.len() > 1))
        .collect();
    assert!(known.len() > 15);
    known.iter().for_each(|name| assert!(all.iter().any(|n| n == name), "no `{name}`"));
}

/// The lines of the interfaces are read one by one, so count what a parser finds.
#[test]
fn every_item_of_an_interface_is_there() {
    let data = data();

    fn count(items: &[Json], kinds: &[&str]) -> usize {
        let own = |i: &Json| kinds.contains(&string(i, "kind")) as usize;
        items.iter().map(|i| own(i) + count(i.get("items").unwrap().items(), kinds)).sum()
    }

    for LibraryModule { name, interface, .. } in library() {
        let (file, errors) = parse_file(interface);
        assert!(errors.is_empty(), "{name}: {errors:?}");
        let (mut vals, mut types, mut parts) = (0, 0, 0);

        for item in &file.items {
            match item {
                Stmt::Val(_) => vals += 1,
                Stmt::Struct(s) => (types, parts) = (types + 1, parts + s.fields.len()),
                Stmt::Enum(e) => (types, parts) = (types + 1, parts + e.variants.len()),
                // A program can't call what is only for the library.
                Stmt::Impl(d) => {
                    vals += d.items.iter().filter(|i| matches!(i, Stmt::Val(v) if !v.in_package)).count();
                }
                Stmt::Trait(t) => {
                    let methods = t.items.iter().filter(|i| matches!(i, Stmt::Val(_))).count();
                    (types, vals) = (types + 1 + t.items.len() - methods, vals + methods);
                }
                other => panic!("{name}: {other:?}"),
            }
        }

        let found = items(module(&data, name));
        assert_eq!(count(found, &["function", "method", "constant"]), vals, "{name}");
        assert_eq!(count(found, &["type", "trait"]), types, "{name}");
        assert_eq!(count(found, &["field", "variant"]), parts, "{name}");
    }

    let block = named(items(module(&data, "Block")), "Block");
    assert!(items(block).iter().all(|i| !["slots", "package"].contains(&string(i, "name"))));
}

#[test]
fn an_item_says_where_it_is_and_what_it_does() {
    let data = data();
    let fs = module(&data, "Fs");
    assert_eq!((string(fs, "path"), fs.get("needs_use")), ("std/fs.nzi", Some(&Json::Bool(false))));
    assert!(string(fs, "doc").starts_with("Files and folders."));
    let read = named(items(fs), "read");
    assert_eq!(string(read, "kind"), "function");
    assert_eq!(string(read, "signature"), "val read : &String -> Result<String, Io.Error>");
    assert_eq!(string(read, "doc"), "The whole text of a file. It is an error if that isn't UTF-8.");
    assert_eq!(read.get("line"), Some(&Json::Int(8)));
    let entry = named(items(fs), "Entry");
    assert_eq!((string(entry, "kind"), string(&items(entry)[1], "kind")), ("type", "field"));

    assert_eq!(module(&data, "Heap").get("needs_use"), Some(&Json::Bool(true)));
    assert_eq!(string(named(items(type_(&data, "Integer")), "MAX"), "kind"), "constant");
    assert_eq!(string(type_(&data, "Vector"), "signature"), "Vector<T>");
    let none = named(items(type_(&data, "Option")), "None");
    assert_eq!((string(none, "kind"), string(none, "signature")), ("variant", "None"));
}
