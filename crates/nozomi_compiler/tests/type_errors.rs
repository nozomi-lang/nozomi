//! The type-error corpus in `tests/type-errors/`: every `x.nz` must fail
//! to type-check with exactly the errors in `x.expect`, one
//! `error[code]: message` per line, in source order.

use nozomi_compiler::check::{check_file, check_to_lower};
use nozomi_compiler::link::{link, link_with_open};

#[test]
fn bad_programs_get_the_right_errors() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors");
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "nz"))
        .collect();
    // A program in several files is a folder with a `main.nz`.
    let modules = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/module-errors");
    paths.extend(std::fs::read_dir(modules).unwrap().map(|e| e.unwrap().path().join("main.nz")));
    let only = nozomi_compiler::disk::filter_only(&mut paths);
    paths.sort();
    assert!(!paths.is_empty(), "NOZOMI_ONLY={:?} matched no program in tests/type-errors", only.unwrap_or_default());
    let mut failures = Vec::new();

    for p in &paths {
        let source = std::fs::read_to_string(p).unwrap();
        // All of the library, since a constant can need any of it.
        let linked = link_with_open(&p.to_string_lossy(), &source, &[]);
        let name = p.display();
        // Names that aren't found while joining the files stop it there.
        let errors = if linked.errors.is_empty() { check_to_lower(&linked.file).0 } else { linked.errors };
        let got: Vec<String> = errors.iter().map(|e| format!("error[{}]: {}", e.code, e.message)).collect();
        let expected: Vec<String> = std::fs::read_to_string(p.with_extension("expect"))
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(String::from)
            .collect();
        if got != expected {
            failures.push(format!("== {name}\n--- expected\n{}\n--- got\n{}", expected.join("\n"), got.join("\n")));
        }
    }

    assert!(failures.is_empty(), "{} of {} files failed:\n{}", failures.len(), paths.len(), failures.join("\n"));
}

#[test]
fn non_reserved_words_work_everywhere() {
    let words = [
        "switch",
        "class",
        "var",
        "func",
        "def",
        "interface",
        "import",
        "lambda",
        "package",
        "public",
        "private",
        "static",
        "fn",
        "new",
        "throw",
        "int",
        "pass",
        "include",
        "using",
        "catch",
        "namespace",
        "object",
        "data",
        "void",
        "float",
        "double",
        "long",
        "short",
        "except",
        "finally",
        "default",
        "case",
        "elif",
        "elsif",
        "elseif",
        "is",
        "null",
        "from",
        "loop",
        "select",
        "nil",
        "extern",
        "distinct",
        "this",
        "ignorable",
        "override",
        "final",
        "abstract",
        "virtual",
        "sealed",
        "export",
        "yield",
    ];
    let mut failures = Vec::new();

    for w in words {
        let programs = [
            // 1. Function called with a number
            ("fn_num", format!("let {w} (n: i32) = print n\nlet main () =\n  {w} 5\n")),
            // 2. Function called with brackets
            ("fn_list", format!("let {w} (xs: &Vector<i32>) = print xs.len\nlet main () =\n  {w} [1, 2, 3]\n")),
            // 3. Function called with a struct literal
            (
                "fn_struct",
                format!("struct Q\n  n: i32\nlet {w} (q: Q) = print q.n\nlet main () =\n  {w} Q {{ n: 5 }}\n"),
            ),
            // 4. As a value
            ("value", format!("let main () =\n  let {w} = 5i32\n  print {w}\n")),
            // 5. Mutable value with += and =
            ("mut_assign", format!("let main () =\n  let mut {w} = 1i32\n  {w} += 2\n  {w} = 5\n  print {w}\n")),
            // 6. As a struct field
            (
                "field",
                format!("struct Boxed\n  {w}: i32\nlet main () =\n  let b = Boxed {{ {w}: 5 }}\n  print b.{w}\n"),
            ),
            // 7. As an argument in a list
            ("in_list", format!("let main () =\n  let {w} = 5i32\n  let xs = [{w}, 1]\n  print xs.len\n")),
            // 8. In a match
            (
                "in_match",
                format!(
                    "let main () =\n  let {w} = 5i32\n  match {w} with\n    | 5 -> print \"ok\"\n    | _ -> print \"no\"\n"
                ),
            ),
        ];

        for (form, src) in programs {
            let name = format!("{w}_{form}.nz");
            let linked = link(&name, &src);
            let errors = if linked.errors.is_empty() { check_file(&linked.file) } else { linked.errors };
            if !errors.is_empty() {
                let msgs: Vec<String> = errors.iter().map(|e| format!("error[{}]: {}", e.code, e.message)).collect();
                failures.push(format!("{w} ({form}): {}", msgs.join("; ")));
            }
        }
    }

    assert!(failures.is_empty(), "{} of {} checks failed:\n{}", failures.len(), words.len() * 8, failures.join("\n"));
}

/// Each word of another language gets its own help: the line it tells people
/// to write, and the edit that makes the program right.
#[test]
fn typed_value_help_for_each_word() {
    let cases = [
        ("int", "write `let x: i64 = 5`", "let x: i64 = 5", "5"),
        ("long", "write `let x: i64 = 5`", "let x: i64 = 5", "5"),
        ("float", "write `let x: f64 = 5.0`", "let x: f64 = 5.0", "5.0"),
        ("double", "write `let x: f64 = 5.0`", "let x: f64 = 5.0", "5.0"),
        ("bool", "write `let x: bool = true`", "let x: bool = true", "true"),
        ("string", "write `let x: String = \"a\"`", "let x: String = \"a\"", "\"a\""),
        ("char", "write `let x: char = 'a'`", "let x: char = 'a'", "'a'"),
        ("auto", "write `let x = 5i64`", "let x = 5i64", "5i64"),
    ];
    let mut failures = Vec::new();

    for (word, help, fixed, value) in cases {
        let source = format!("let main () =\n  {word} x = {value}\n  print x\n");
        let (_, errors) = nozomi_syntax::parser::parse_file(&source);
        let got: Vec<_> = errors.iter().map(|e| (e.message.as_str(), e.help.as_deref())).collect();
        if got != [("a value starts with `let`, not with its type", Some(help))] {
            failures.push(format!("{word}: got {got:?}"));
            continue;
        }

        // Apply the edits from the end, so that earlier spans stay right.
        let mut edits = errors[0].edits.clone();
        edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        let mut text = source.clone();
        for (range, new) in edits {
            text.replace_range(range, &new);
        }
        let (_, after) = nozomi_syntax::parser::parse_file(&text);
        if !after.is_empty() || !text.contains(fixed) {
            failures.push(format!("{word}: the edits give {text:?}, with {} errors", after.len()));
        }
    }

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
