//! Mistakes that once made the compiler crash give ordinary errors, and only
//! those that don't follow from another one.

use nozomi_compiler::build::{check, BuildError};

/// Each error of a program as `line:column code: message`.
fn errors(source: &str) -> Vec<String> {
    match check("broken.nz", source) {
        Err(BuildError::Program(errors, sources)) => errors
            .iter()
            .map(|e| {
                let (_, text, at) = sources.locate(&e.span);
                let (line, column) = nozomi_compiler::line_col(text, at.start);
                format!("{line}:{column} {}: {}", e.code, e.message)
            })
            .collect(),
        Err(_) => panic!("the tools failed"),
        Ok(_) => Vec::new(),
    }
}

#[test]
fn a_dot_after_a_word() {
    let source = r##"let main () =
  let a: u32? = None
  print "#{a.and_then (fun n -> if n > 3 then. Some "b" else None):?}"
"##;
    assert_eq!(errors(source), ["3:46 syntax: this `.` can't touch `then`"]);
}

#[test]
fn a_text_that_is_not_closed() {
    for start in ["\"#{\"é", "\"#{\"🙂", "r\"é", "b\"é", "\"é"] {
        let source = format!("let main () =\n  print {start}");
        assert_eq!(errors(&source), ["2:9 syntax: this text never ends: write a `\"` where it ends"], "{source}");
    }
}

#[test]
fn a_name_behind_a_variant_that_holds_nothing() {
    let source = r##"enum Shape
  | Box u32
  | Dot

let f (s: Shape) : u32 =
  match s with
    | .Dot b -> b
    | .Box n -> n
    | _ -> 1

let main () = ()
"##;
    assert_eq!(errors(source), ["7:7 type-mismatch: `.Dot` holds nothing, but the pattern names 1"]);
    let in_let = source.replace("match s with", "let .Dot b = s\n  match s with");
    assert_eq!(errors(&in_let).len(), 2);
}

#[test]
fn a_field_that_a_variant_does_not_have() {
    let source = r##"enum Shape
  | Box { side: u32 }

let f (s: Shape) : u32 =
  match s with
    | .Box { size } -> size

let main () = ()
"##;
    assert_eq!(errors(source), ["6:14 type-mismatch: `.Box` has no field `size`"]);
}

#[test]
fn a_function_with_labels_as_a_value() {
    let source = r##"let f ~(x: String) ~(y: String) = print "#{x} #{y}"

let use_it g = g ~x:"a" ~y:"b"

let main () = use_it f
"##;
    let expected = "5:22 type-mismatch: `f` has labelled parameters, so it can't be passed as a value";
    assert_eq!(errors(source), [expected]);
    // A default doesn't help: a label given to the value would be lost.
    let source = "let f a ~(b: u32 = 2) = a + b\n\nlet main () =\n  let g = f\n  print \"#{g 1_u32}\"\n";
    let expected = "4:11 type-mismatch: `f` has labelled parameters, so it can't be passed as a value";
    assert_eq!(errors(source), [expected]);
}

#[test]
fn arms_that_start_with_two_bars() {
    let source = r##"let f (n: u32?) =
  let g = function
  || Some n -> n
  | None -> 0
  g n

let main () = ()
"##;
    assert!(!errors(source).is_empty());
}

#[test]
fn a_vector_without_the_type_of_its_items() {
    let source = "struct Shelf\n  books: Vector\n\nlet first (s: Shelf) = s.books[0]\n\nlet main () = ()\n";
    assert_eq!(errors(source), ["2:10 type-mismatch: `Vector` needs the type of what it holds"]);
}

#[test]
fn a_record_variant_that_two_enums_have() {
    let source = r##"enum Flat
  | Box { side: u32 }

enum Solid
  | Box { side: u32, height: u32 }

let size (s: Solid) =
  match s with
    | .Box { side: 0, .. } -> 0
    | .Box { side, .. } -> side

let main () = ()
"##;
    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn a_function_with_a_unit_parameter_as_main() {
    // Nothing would call it, so it is refused before the build.
    let source = "let f (_: ()) a = a\n\nlet main () = f\n";
    assert_eq!(errors(source), ["3:15 unused-result: this is a function, and nothing calls it"]);
}

#[test]
fn a_function_without_a_known_type_as_a_value() {
    // `nozomi run` interprets it; only the build can't.
    let program = |f: &str| format!("{f}\n\nlet main () =\n  let g = f\n  print \"x\"\n");
    let expected = ["4:11 unsupported: Nozomi can't compile a function whose type isn't known yet"];
    assert_eq!(errors(&program("let f a = a")), expected);
    assert_eq!(errors(&program("let f (_: ()) a = a")), Vec::<String>::new());
}

#[test]
fn a_line_that_ends_too_early_has_the_error() {
    for (line, expected) in [
        ("let a =", "2:10 syntax: expected an expression, found the end of the line"),
        ("let a =   // later", "2:10 syntax: expected an expression, found the end of the line"),
        ("print 1u8 +", "2:14 syntax: expected an expression, found the end of the line"),
        ("if n > 3", "2:11 syntax: expected `then`, found the end of the line"),
        ("let", "2:6 syntax: expected a pattern, found the end of the line"),
        ("for i in 0..n", "2:16 syntax: expected an indented block, found the end of the line"),
    ] {
        let source = format!("let show (n: u32) =\n  {line}\n  print n\n\nlet main () = show 1\n");
        assert_eq!(errors(&source), [expected], "{line}");
    }
}

#[test]
fn a_bracket_that_nothing_closes_has_the_error() {
    for (line, expected) in [
        ("print (n + 1", "2:9 syntax: nothing closes this `(`"),
        ("print (n +", "2:13 syntax: expected an expression, found the end of the line"),
        ("let pair = (n, 1", "2:14 syntax: nothing closes this `(`"),
    ] {
        let source = format!("let show (n: u32) =\n  {line}\n\nlet main () = show 1\n");
        assert_eq!(errors(&source), [expected], "{line}");
    }
}

/// Nothing is left out of a program without an error.
#[test]
fn what_cannot_be_read_has_an_error() {
    for (source, expected) in [
        (
            "trait Animal ({\n  val name : &Self -> String\n}\n\nprint 1\n",
            "1:14 syntax: expected the end of the line, found `(`",
        ),
        ("trait Animal (\n\nprint 1\n", "1:14 syntax: expected the end of the line, found `(`"),
        (
            "trait Animal where\n  val name : &Self -> String\n",
            "1:14 syntax: expected the end of the line, found `where`",
        ),
        ("let book = make(map[(string]string)\n", "1:28 syntax: expected `)`, found `]`"),
        ("let book = make(map[string]string\n", "1:16 syntax: nothing closes this `(`"),
    ] {
        assert_eq!(errors(source), [expected], "{source}");
    }
}

#[test]
fn a_block_without_a_value_has_the_error_where_it_ends() {
    let source = "\
let total (xs: &Vector<u32>) : u32 =
  let mut sum = 0
  for x in xs
    sum += x

let main () = print (total &[1])
";
    assert_eq!(errors(source), ["4:13 type-mismatch: expected `u32`, found `()`"]);
}

/// It did nothing, and everything that its bracket opened was left out with it.
#[test]
fn a_val_line_in_a_function_is_an_error() {
    let message = "syntax: a `val` line goes at the top level of the file";

    for source in [
        "let main () =\n  val n : u32\n  print 1\n",
        "let main () =\n  val twice : u32 -> u32\n  let twice n = n * 2\n  print (twice 1)\n",
        "let main () =\n  val n : u32 (( -> \n  print 1\n",
    ] {
        assert_eq!(errors(source), [format!("2:3 {message}")], "{source}");
    }
}

/// It said nothing about `double`.
#[test]
fn a_val_line_needs_its_function() {
    let source = "val doubel : u32 -> u32\nlet double (n: u32) = n * 2\nlet main () = print (double 1)\n";
    let error = "1:1 unknown-name: there is no function `doubel` for this `val` line";
    assert_eq!(errors(source), [error]);
    let help = |source: &str| match check("broken.nz", source) {
        Err(BuildError::Program(errors, _)) => errors[0].help.clone().unwrap(),
        _ => panic!("no error: {source}"),
    };
    assert_eq!(help(source), "there is `double`: both need the same name");
    let alone = "val twice : u32 -> u32\nlet main () = print \"1\"\n";
    assert_eq!(help(alone), "write the function below it, `let twice … = …`, or remove the line");

    let script = "val twice : u32 -> u32\nlet twice n = n * 2\nval LIMIT : u32\nconst LIMIT = 3\nprint (twice LIMIT)\n";
    assert!(errors(script).is_empty());
}

/// Nothing compared the two.
#[test]
fn a_val_line_and_its_let_or_const_agree() {
    let differs = "val LIMIT : String\nconst LIMIT: u32 = 3\nprint LIMIT\n";
    assert_eq!(errors(differs), ["2:1 type-mismatch: `LIMIT` doesn't match its `val` line"]);
    let alone = "val LIMIT : String\nconst LIMIT = 3u32\nprint LIMIT\n";
    assert_eq!(errors(alone), ["2:15 type-mismatch: expected `String`, found `u32`"]);
    let twice = "val f : u32 -> u32\nval f : u8 -> u8\nlet f n = n\nprint (f 1)\n";
    assert_eq!(errors(twice), ["2:1 duplicate-name: `f` is declared twice in this file"]);
    let one_is_unsafe = "unsafe val f : u32 -> u32\nlet f n = n\nprint (f 1)\n";
    assert_eq!(errors(one_is_unsafe), ["2:1 type-mismatch: `f` doesn't match its `val` line"]);
    let ignored = "ignorable val f : u32 -> u32\nlet f n = n\nprint (f 1)\n";
    assert_eq!(errors(ignored), ["1:1 syntax: `ignorable val` stands only in an interface"]);
    let function = "val LIMIT : u32 -> u32\nconst LIMIT = 3u32\nprint LIMIT\n";
    assert_eq!(errors(function), ["1:1 unknown-name: there is no function `LIMIT` for this `val` line"]);
    assert!(errors("val LIMIT : u8\nconst LIMIT = 3\nprint LIMIT\n").is_empty());
}

/// What is wrong inside the braces is found too, and nothing follows from them.
#[test]
fn a_block_in_braces_is_one_mistake() {
    let of_loop = "syntax: a loop has no `{ … }` around its lines";
    let of_if = "syntax: `if` uses `then` and indentation, not `{ ... }`";
    let of_function = "syntax: the lines of a function stand below a `=`, not in `{ … }`";
    let of_variant = "syntax: a variant starts with `|`";

    for (source, expected) in [
        ("let main () =\n  for x in [1, 2] {\n    print x\n  }\n", vec![format!("2:19 {of_loop}")]),
        (
            "let main () =\n  while true {\n    if (1 > 2) {\n      print 1\n    }\n  }\n",
            vec![format!("2:14 {of_loop}"), format!("3:16 {of_if}")],
        ),
        (
            "const MAX: u32 = 3\n\nlet main () =\n  for i in 0..MAX {\n    print i\n  }\n",
            vec![format!("4:19 {of_loop}")],
        ),
        ("let main () {\n  print 1\n}\n", vec![format!("1:13 {of_function}")]),
        ("let f (n: u32) : u32 { n }\n\nlet main () = print (f 1)\n", vec![format!("1:22 {of_function}")]),
        ("let main () =\n  if 1 > 2 {\n  }\n  print 1\n", vec![format!("2:12 {of_if}")]),
        ("let main () =\n  if 1 > 2 { print 1", vec![format!("2:12 {of_if}")]),
        ("enum Way\n  North\n\nlet main () = ()\n", vec![format!("2:3 {of_variant}")]),
    ] {
        assert_eq!(errors(source), expected, "{source}");
    }
}

#[test]
fn a_semicolon_on_each_line_is_one_mistake() {
    let source = "let f x = x + 1i64;\n\nlet main () {\n  let a = f 1;\n  while a > 9 {\n    print a;\n  }\n}\n";
    let found = errors(source);
    assert_eq!(found.iter().filter(|e| e.contains("`;`")).count(), 1, "{found:?}");
    assert_eq!(found.len(), 3, "{found:?}");
}

/// Two names for one result, as in Go.
#[test]
fn a_second_name_for_an_error_is_one_mistake() {
    let of = |name: &str| format!("syntax: there is one result, so `{name}` has nothing to hold");

    for (line, column, name) in [
        ("n, err := read 1", 3, "err"),
        ("let n, ok = read 1", 7, "ok"),
        ("if n, ok := read 1; ok then print 1", 6, "ok"),
    ] {
        let source = format!("let read (n: u32) : u32 = n\n\nlet main () =\n  {line}\n  print 1\n");
        assert_eq!(errors(&source), [format!("4:{column} {}", of(name))], "{source}");
    }
}

#[test]
fn a_name_without_a_value_before_a_condition_is_an_error() {
    for line in ["if x := {", "if x := ; x > 2 {", "if x :="] {
        assert!(!errors(&format!("let main () =\n  {line}\n    print 1\n")).is_empty(), "{line}");
    }
}

#[test]
fn an_open_bracket_in_the_braces_of_a_type_is_an_error() {
    for source in ["enum A {\n  ((\n}", "struct A {\n  ((\n}", "let f x = match x {\n  ((\n}"] {
        assert!(!errors(source).is_empty(), "{source}");
    }
}

/// The lines in braces are read twice.
#[test]
fn a_wrong_token_in_braces_is_found_once() {
    let source = "let main () {\n  while true {\n    print 0x\n  }\n}\n";
    let found = errors(source);
    assert_eq!(found.iter().filter(|e| e.starts_with("3:")).count(), 1, "{found:?}");
}

#[test]
fn a_use_of_rust_is_one_mistake() {
    let dots = "1:1 syntax: a path has a `.` between its parts";

    for (line, expected) in [
        ("use std::fs", "1:1 syntax: `fs` needs no `use`"),
        ("use std::collections::HashMap", "1:1 syntax: `HashMap` needs no `use`"),
        ("use std::{fs, env}", "1:1 syntax: these need no `use`"),
        ("use std::collections::{HashMap, BTreeMap}", dots),
        ("use serde::{Serialize, de::{self, Visitor}}", dots),
        ("use crate::shapes::area", dots),
        ("use std::", dots),
        ("import { readFile } from \"fs\"", "1:1 syntax: imports use `use`, not `import`"),
        ("import os.path as p", "1:1 syntax: imports use `use`, not `import`"),
    ] {
        assert_eq!(errors(&format!("{line}\n\nlet main () = ()\n")), [expected], "{line}");
    }
}

/// A line that can't be read isn't also a statement outside of `main`.
#[test]
fn a_line_that_is_not_read_is_one_mistake() {
    let of = |line: &str| errors(&format!("{line}\n\nlet main () = ()\n"));
    assert_eq!(of("static struct Order").len(), 1);
    assert!(of("1i64 + 1")[0].contains("nothing runs outside its functions"));
}

/// The body of a function from elsewhere is read as one of Nozomi.
#[test]
fn a_function_of_another_language_is_one_mistake() {
    for head in
        ["fn f(n: i64) -> i64 {", "function f(n: i64): i64 {", "func f(n i64) i64 {", "pub fn f(n: i64) -> i64 {"]
    {
        let source = format!("{head}\n  if n > 2 {{ return 1 }}\n  n\n}}\n\nlet main () = ()\n");
        let found = errors(&source);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].contains("functions are written with `let`"), "{found:?}");
        assert!(found[1].starts_with("2:12 "), "{found:?}");
    }

    let found = errors("trait Named\n  fn name(&self) -> String\n\nlet main () = ()\n");
    assert_eq!(found, ["2:3 syntax: a function without a body is a `val`"]);
}

/// The search for a single edit once read the program again for each of its signs.
#[test]
fn a_line_with_thousands_of_signs_takes_no_minute() {
    for (open, close) in [("-(", ")"), ("!", "")] {
        let source = format!("let main () = print {}1i64{}\n", open.repeat(20_000), close.repeat(20_000));
        assert_eq!(errors(&source).len(), 1, "{open}");
    }
}
