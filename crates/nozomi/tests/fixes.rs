//! `nozomi check --json`, `nozomi fix` and `nozomi explain`.

use nozomi_compiler::build::{check, check_to_run, BuildError};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::disk::{for_test, side_by_side};
use nozomi_compiler::eval::run_checked;
use nozomi_compiler::fix::Applies;
use nozomi_compiler::link::Sources;
use nozomi_compiler::world::Output;
use std::path::{Path, PathBuf};
use std::process::Command;

fn nozomi(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().expect("run nozomi");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (out.status.success(), text(&out.stdout), text(&out.stderr))
}

/// A file with this text, outside the repository.
fn file(name: &str, text: &str) -> PathBuf {
    let folder = for_test(&format!("fixes-{name}"));
    let path = folder.join("main.nz");
    std::fs::write(&path, text).unwrap();
    path
}

const BROKEN: &str = "\
let grow (names: &mut Vector<String>) = names.push \"z\"

let last (names: &Vector<String>) =
  return names.len

let main () =
  let names = [\"ann\"]
  grow names
  let other = names
  print \"#{names.len}   #{last other}\"
";

#[test]
fn json_has_a_line_for_each_error() {
    let path = file("json", "let main () =\n  let a = \"é\"\n  let b = a\n  print \"#{a} #{b}\"\n");
    let (is_good, out, _) = nozomi(&["check", "--json", path.to_str().unwrap()]);
    assert!(!is_good);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 1, "{out}");

    for part in [
        r#"{"code":"use-after-move","message":"`a` was moved, so it can't be used here","#,
        r#""line":4,"column":12,"end_line":4,"end_column":13,"#,
        r#""notes":[{"message":"it was moved here","#,
        r#""fix":{"applies":"maybe","edits":[{"#,
        r#""new":"&"}]}}"#,
    ] {
        assert!(lines[0].contains(part), "no {part}:\n{out}");
    }
}

/// `{ a.clone }` isn't a field.
#[test]
fn a_copy_in_a_short_field_names_the_field() {
    let program = |body: &str| format!("struct Both\n  a: String\n  b: String\n\nlet main () =\n{body}\n");

    for (body, new) in [
        ("  let xs = [\"x\"]\n  for a in xs\n    let both = Both { a, b: \"y\" }\n    print both.b\n  print xs.len", ": a.clone"),
        ("  let b = \"x\"\n  let c = b\n  print \"#{Both { a: c, b }.a}\"", "b.clone"),
        ("  let (a, b) = (\"x\", \"y\")\n  let both = Both { a, b }\n  print \"#{b} #{both.a}\"", "b: b.clone"),
        ("  let xs = [\"x\"]\n  for a in xs\n    let both = Both { a: a, b: \"y\" }\n    print both.b\n  print xs.len", ".clone"),
        (
            "  let old = Both { a: \"p\", b: \"q\" }\n  let b = \"x\"\n  let new = { old with b }\n  print \"#{b} #{new.b}\"",
            "b: b.clone",
        ),
    ] {
        let path = file("short", &program(body));
        let (_, out, _) = nozomi(&["check", "--json", path.to_str().unwrap()]);
        assert!(out.contains(&format!("\"new\":\"{new}\"")), "no {new}:\n{out}");
    }
}

/// What is named or written out can change places. What runs can't, since
/// then it would run in another order.
#[test]
fn fix_puts_labels_in_order_if_that_changes_nothing() {
    let text = "\
let f a ~x ~y = print \"#{a} #{x} #{y}\"

let main () =
  let x = \"x\"
  let mut v = [\"a\", \"b\"]
  f ~y:\"why\" ~x \"a\"
  f \"a\" ~y:v.pop.unwrap ~x:v.pop.unwrap
";
    let path = file("labels", text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert_eq!(out.lines().count(), 1, "{out}");
    let expected = text.replace("f ~y:\"why\" ~x \"a\"", "f \"a\" ~x ~y:\"why\"");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
    assert!(!is_good && err.contains("+   f \"a\" ~x:v.pop.unwrap ~y:v.pop.unwrap"), "{err}");
}

#[test]
fn fix_makes_the_edits_that_need_no_decision() {
    let path = file("fix", BROKEN);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert_eq!(out.lines().count(), 3, "{out}");
    let expected = BROKEN
        .replace("return names.len", "names.len")
        .replace("let names = [", "let mut names = [")
        .replace("grow names\n", "grow &mut names\n");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
    // Whether to copy `names` is for a person.
    assert!(!is_good && err.contains("error[use-after-move]") && err.contains("1 error"), "{err}");
}

/// `if` without `then`, commas between the values of a variant, `while let`.
#[test]
fn fix_translates_habits_from_other_languages() {
    let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/");
    let source = std::fs::read_to_string(format!("{tests}other_languages.nz")).unwrap();
    let path = file("habits", &source);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    assert_eq!(out.lines().count(), 21, "{out}");
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "1\n2\n3\n2 0.0\n31.0\n1.0 1\n", "{err}");
}

/// The key of an order is needed again and again, so a copy each time would be slow.
#[test]
fn fix_lends_the_key_of_an_order() {
    let program = "\
struct Tea
  name: String

let main () =
  let mut teas = [Tea { name: \"oolong\" }, Tea { name: \"mate\" }]
  teas.sort_by (fun t -> t.name)
  let last = teas.max_by (fun t -> t.name)
  print \"#{teas[0].name} #{last.is_some}\"
";
    let path = file("keys", program);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert!(fixed.contains("  teas.sort_by (fun t -> &t.name)\n"), "{fixed}");
    assert!(fixed.contains(" teas.max_by (fun t -> &t.name)\n"), "{fixed}");
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "mate true\n", "{err}");
}

/// Two enums have a `Sweet`, but that isn't what is wrong with `.Sweet -n`.
#[test]
fn fix_puts_a_negative_value_of_a_variant_in_parentheses() {
    let program = "\
enum Taste deriving Debug
  | Sweet f64

enum Smell
  | Sweet f64

let taste (n: f64) : Taste? = Some (.Sweet -n)

let main () = print \"#{taste 1.5:?}\"
";
    let path = file("negative", program);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "Some (Sweet (-1.5))\n", "{err}");
}

/// `set ()`, where the name `set` has already called it.
#[test]
fn fix_leaves_out_a_second_call() {
    let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/");
    let source = std::fs::read_to_string(format!("{tests}already_called.nz")).unwrap();
    let path = file("called", &source);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    assert_eq!(out.lines().count(), 4, "{out}");
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "x\n1\n2\n1\n", "{err}");
}

/// `for x in xs do` as in Ruby, `if done:` as in Python.
#[test]
fn fix_takes_out_what_comes_before_a_block() {
    let text = "\
let xs: Vector<u32> = [1, 2]
for x in xs do
  print x
for x in xs:
  print x
while xs.is_empty do
  print xs.len
while xs.is_empty :
  print xs.len
if xs.is_empty:
  print \"none\"
else if xs.len == 1:
  print \"one\"
else:
  print \"many\"
match xs.len:
  | 2 -> print \"two\"
  | _ -> ()
";
    let path = file("before_blocks", text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    assert!(out.contains("error[syntax]: a loop has no `do` before its block"), "{out}");
    let expected = text
        .replace(" do\n", "\n")
        .replace("in xs:", "in xs")
        .replace("empty :", "empty")
        .replace("else:", "else")
        .replace(":\n", " then\n")
        .replace("match xs.len then", "match xs.len with");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
}

#[test]
fn fix_indents_arms_and_adds_ok() {
    let text = "\
let sign (n: i32) : Result<String, String> =
  if n < 0 then
    fail \"negative\"
  else if n == 0 then
    \"zero\"
  else
    match n with
    | 1 -> \"one\"
    | _ ->
      let text = \"many\"
      text.upper

let half (n: u32) =
  fail \"#{n} is odd\" if n % 2 == 1
  n / 2

print \"#{sign 0:?} #{sign 1:?} #{sign 2:?} #{half 4:?}\"
";
    let path = file("ok", text);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    let expected = "\
let sign (n: i32) : Result<String, String> =
  if n < 0 then
    fail \"negative\"
  else if n == 0 then
    Ok \"zero\"
  else
    match n with
      | 1 -> Ok \"one\"
      | _ ->
        let text = \"many\"
        Ok text.upper

let half (n: u32) =
  fail \"#{n} is odd\" if n % 2 == 1
  Ok (n / 2)

print \"#{sign 0:?} #{sign 1:?} #{sign 2:?} #{half 4:?}\"
";
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
}

/// `load("a").await`
#[test]
fn fix_puts_await_first() {
    let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/");
    let path = file("await", &std::fs::read_to_string(format!("{tests}async_habits.nz")).unwrap());
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    let expected = "\
let async load name =
  _ = await Time.sleep (millis 1)
  \"#{name}!\"

let text = await load \"x\"
print (await load \"y\")
print (await load \"z\").upper
let later = load text
print (await later)
";
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
}

/// A guard isn't what it holds.
#[test]
fn the_guard_of_a_mutex_gives_a_hint() {
    let text = "\
use Nozomi.Mutex

let counts: Mutex<Map<String, u32>> = Mutex.new Map.new
counts.lock[\"a\"] += 1
print counts.lock.len
";
    let (_, _, err) = nozomi(&["run", file("guard", text).to_str().unwrap()]);
    assert!(err.contains("help: write `.value[…]`: `value` is what it holds"), "{err}");
    assert!(err.contains("help: write `.value.len`: `value` is what it holds"), "{err}");
}

#[test]
fn an_unknown_method_gives_a_hint() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/unknown_methods.nz");
    let (_, _, err) = nozomi(&["check", path]);
    let hints: Vec<&str> = err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).collect();
    let expected = [
        "it is called `len`",
        "it is called `upper`",
        "write `\"#{x}\"`, which makes text of any value",
        "did you mean `greeting`?",
        "did you mean `name`?",
        "it has `name` and `greeting`",
        "write `m.get k`, which returns an Option, because the key may be missing",
        "it is called `contains_key`",
        "`nozomi guide SortedMap` shows what it has",
        "`Io.read_all.lines` has every line, and `Io.read_line` reads the next one",
    ];
    assert_eq!(hints, expected, "{err}");
}

/// The hints that `check` gives for a program of the corpus of errors.
fn hints_for(program: &str) -> Vec<String> {
    let path = format!("{}/../../tests/{program}", env!("CARGO_MANIFEST_DIR"));
    let (_, _, err) = nozomi(&["check", &path]);
    err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).map(String::from).collect()
}

#[test]
fn a_function_of_a_module_named_as_a_type_is_found() {
    let help = "the type `Money` has none, but its module has: add `use Crate.Money.sum`, and write `sum` here";
    assert_eq!(hints_for("module-errors/same_name/main.nz"), [help]);
}

#[test]
fn the_error_of_files_is_found() {
    assert_eq!(hints_for("type-errors/error_of_files.nz"), ["the error of files and folders is `Io.Error`"]);
}

#[test]
fn a_function_of_another_language_gives_a_hint() {
    let expected = [
        "`String.from_utf8 bytes` gives an Option, which is `None` if the bytes aren't text",
        "start with `.new`, and write `for (k, v) in pairs`, and in it `m[k] = v`",
    ];
    assert_eq!(hints_for("type-errors/other_languages_functions.nz"), expected);
}

/// What people write before they know the language.
#[test]
fn a_first_try_gives_a_hint() {
    let expected = [
        "`print text` writes a line, and `Io.write_bytes text.bytes` writes text without a line break",
        "a function is needed here: write `(fun () -> 4)`",
        "a function is needed here: write `(fun a b -> …)`",
        "write `.bytes.all (fun b -> b < 128)`",
        "write `u32.from c < 128`",
        "`T.from x` makes a `T` of `x`: write the type that is needed for the `T`",
        "write its type after the digits, as in `48i64`",
    ];
    assert_eq!(hints_for("type-errors/written_before_reading.nz"), expected);
}

#[test]
fn a_borrow_of_what_is_gone_or_needed_gives_a_hint() {
    let expected = [
        "give a copy of what this finds: put `.clone` after it, or `|> .map .clone` if it is an Option",
        "give `p` itself, without the `&`",
    ];
    assert_eq!(hints_for("ownership-errors/found_in_what_is_gone.nz"), expected);

    let expected = [
        "it can't be copied, and only what owns it can give it away",
        "it can't be copied: leave out the `&`, which gives the value itself away",
    ];
    assert_eq!(hints_for("ownership-errors/given_with_an_and.nz"), expected);
}

#[test]
fn a_type_with_its_own_from_str_is_named() {
    let help = "`parse` makes numbers and types of Rust: call `Money.from_str` with the text";
    assert_eq!(hints_for("type-errors/parsed_by_an_own_function.nz"), [help]);
}

#[test]
fn to_string_becomes_a_text_with_the_value() {
    let program = |[one, sum, inside]: [&str; 3]| {
        format!(
            "let main () =\n  let n = 5u32\n  let all = [n]\n  print {one}\n  print {sum}\n  print \"#{{{inside}}}\"\n"
        )
    };
    let path = file("to-string", &program(["all.len.to_string", "(n + 1).to_string", "n.to_string"]));
    let (_, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    let fixed = program(["\"#{all.len}\"", "\"#{n + 1}\"", "n"]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), fixed, "{out}{err}");
    assert_eq!(nozomi(&["run", path.to_str().unwrap()]).1, "1\n6\n5\n");
}

#[test]
fn a_whole_path_needs_a_use() {
    let expected = [
        "add `use Nozomi.Deque`, and write `Deque` here",
        "add `use Nozomi.Deque`, and write `Deque` here",
        "add `use Nozomi.Fs`, and write `Fs` here",
    ];
    assert_eq!(hints_for("type-errors/whole_paths.nz"), expected);
}

/// The line goes to the top once, also if the file says the type in several places.
#[test]
fn a_type_that_needs_a_use_gets_it_once() {
    let program = "let all (names: &SortedMap<String, u32>) : SortedMap<String, u32> = names.clone\n\n\
                   let main () = print (all SortedMap.new).len\n";
    let path = file("needs_a_use.nz", program);
    let (_, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    let fixed = format!("use Nozomi.SortedMap\n\n{program}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), fixed, "{out}{err}");
}

#[test]
fn a_float_inside_another_value_has_no_equality_either() {
    let help = "a float in it can be a NaN, which isn't equal to itself: take the numbers out, and compare those";
    assert_eq!(hints_for("type-errors/floats_inside.nz"), [help; 3]);
}

#[test]
fn not_of_python_gives_a_hint() {
    let hint = "write `!` before the value, as in `!ready` or `!(a && b)`";
    assert_eq!(hints_for("type-errors/not_of_python.nz"), [hint, hint]);
}

#[test]
fn nothing_is_derived_for_a_type_of_the_library() {
    assert!(hints_for("type-errors/library-order.nz").is_empty());
}

#[test]
fn a_kept_closure_that_lends_needs_a_type() {
    let hint = "copy it with `.clone`. A `fun` that is kept can only lend if its type says so, as in `u32 -> &String`";
    assert_eq!(hints_for("ownership-errors/funs_kept_that_lend.nz"), [hint; 3]);
}

#[test]
fn an_attribute_behind_the_bar_moves_above_it() {
    let program = |late: &str| {
        format!(
            "enum Problem deriving Debug, Rust.serde.Serialize\n{late} {{ id: u32 }}\n  | Lost\n\nlet main () =\n  \
             let all = [Problem.Late {{ id: 1 }}, Problem.Lost]\n  print \"#{{all:?}}\"\n"
        )
    };
    let wrong = program("  | #[serde(rename = \"a | b\")] #[serde(alias = \"c\")] Late");
    let path = file("attribute-behind", &wrong);
    nozomi(&["fix", path.to_str().unwrap()]);
    let right = program("  #[serde(rename = \"a | b\")]\n  #[serde(alias = \"c\")]\n  | Late");
    assert_eq!(std::fs::read_to_string(path).unwrap(), right);
}

#[test]
fn a_closure_that_is_kept_cant_lend_its_captures() {
    let copy = "a `fun` can't lend this after it is gone: give a copy, made with `.clone`";
    let expected = ["store or give a copy, made with `.clone`", copy, copy, copy];
    assert_eq!(hints_for("ownership-errors/lending_closures.nz"), expected);
}

#[test]
fn a_part_of_a_text_and_a_character_have_their_own_hints() {
    let expected = [
        "`.get (a..b)` gives a part of it as an Option, counted in bytes",
        "use `s.chars.get 0` for a character, or `s.bytes.get 0` for a byte",
    ];
    assert_eq!(hints_for("type-errors/parts_of_a_text.nz"), expected);
}

/// Methods of other languages, on each kind of built-in type.
#[test]
fn a_method_of_another_language_gives_a_hint() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/other_languages_methods.nz");
    let (_, _, err) = nozomi(&["check", path]);
    let hints: Vec<&str> = err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).collect();
    let expected = [
        "`.chars` gives its characters, as in `.chars.all`",
        "a path from Rust is a `String` too: leave out `.display`",
        "`.get (a..b)` gives a part of it as an Option, counted in bytes",
        "`.chars.get i` gives the character at `i`, as an Option",
        "it is called `upper`",
        "it is called `starts_with`",
        "`.parse` reads a number from text, and gives a Result",
        "write `\"#{x}\"` or `String.from x`",
        "`u32.from x` gives its number",
        "it is called `is_digit`",
        "`.position (_ == x)` says where `x` is",
        "write `xs[i] = x`",
        "`.reversed` gives the items from the last one to the first",
        "`.reversed` gives the items from the last one to the first",
        "`.reversed` gives the items from the last one to the first",
        "it is called `any`",
        "write `.unwrap_or other`",
        "write `.get key |> .unwrap_or other`",
        "it is called `insert`",
        "write `u64.from x`",
        "write `x % 2 == 0`",
        "`i64.truncate_from x` drops what is after the point",
        "it is called `strip_prefix`",
        "it is called `last_mut`",
        "change an item in its place: `xs[i] += 1`, or `let x = &mut xs[i]`",
        "leave out `.to_vector`",
        "write `x.map f |> .unwrap_or false`",
        "`checked_add`, `checked_sub` and `checked_mul` give an Option, which is `None` if the number doesn't fit",
        "did you mean `partition`?",
        "it is called `flatten`",
        "it is called `inspect`",
        "it is called `chain`",
        "it is called `scan`",
        "`reduce` starts with the first item. With a start of your own, it is `xs.fold start f`",
    ];
    assert_eq!(hints, expected, "{err}");
}

/// One hint for each, and nothing about the character that the function takes.
#[test]
fn split_with_a_function_names_split_where() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/split_where.nz");
    let (_, _, err) = nozomi(&["check", path]);
    let hint = "= help: `split_where` cuts at the characters that pass a test";
    assert_eq!(err.matches(hint).count(), 3, "{err}");
}

/// What the hints say to write instead is accepted.
#[test]
fn what_the_method_hints_suggest_is_right() {
    let text = "\
let main () =
  let mut xs: Vector<u32> = [2, 1]
  let c = 'a'
  let s = \"ab\"
  let mut m: Map<u32, u32> = Map.new
  _ = m.insert 1 2
  let mut sorted = xs.reversed
  sorted.sort
  xs[0] = 3
  for d in s.chars
    print d
  print (s.chars.all (fun d -> d.is_alphabetic))
  print (s.chars.get 0 |> .unwrap)
  print (s.split_where (fun c -> !c.is_alphanumeric)).len
  print (s.get (0..1) |> .unwrap)
  print ([\"a\", \"b\"].join \", \")
  print (xs.position (_ == 3) |> .unwrap)
  print \"#{c} #{String.from c} #{u32.from c} #{f64.from xs[0]} #{u64.from xs[0]}\"
  print (i64.truncate_from 2.5)
  print (f64.from xs[0] |> .sqrt |> .floor)
  print (s.bytes.all (fun b -> b < 128))
  print (u32.from c < 128)
  Io.write_bytes s.bytes
  print (xs.skip 1 |> .fold 1 (*))
  print (m.values.contains 2)
  print (m.get 1 |> .unwrap_or 0)
  print sorted.len
  let first = &mut xs[0]
  first += 1
  print (xs.first |> .map (_ > 3) |> .unwrap_or false)
  print (i64.try_from (i128.from xs[0] * 2)).is_ok
";
    let path = file("instead", text);
    let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
}

/// The module itself, as `{self, File}` of Rust names it, gets a line of its own.
#[test]
fn fix_gives_a_module_its_own_use() {
    let uses = "\
use Rust.std.fs.{self}
use Rust.std.collections.{
  HashSet,
  self,
  VecDeque,
}
use Rust.std.time.{self, Duration} // both
";
    let rest = "
let count (all: &collections.BTreeSet<u32>) (few: &HashSet<u32>) (last: &VecDeque<u32>) = all.len + few.len + last.len
let late (long: Duration) (now: time.Instant) = now.elapsed > long

let main () =
  print \"#{fs.exists \"/\" |> .unwrap}\"
";
    let path = file("own-use", &format!("{uses}{rest}"));
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    let wanted = "\
use Rust.std.fs
use Rust.std.collections
use Rust.std.collections.{HashSet, VecDeque}
use Rust.std.time
use Rust.std.time.Duration // both
";
    assert_eq!(fixed, format!("{wanted}{rest}"));
}

/// One name needs no braces, but a comment between them does.
#[test]
fn a_use_with_one_name_left_has_no_braces() {
    for (i, (names, wanted)) in [
        ("{close, open}", "open"),
        ("{open, wait}", "open"),
        ("{close, open, wait}", "open"),
        ("{\n  close,\n  open,\n}", "open"),
        ("{\n  // First.\n  close,\n  open,\n}", "{\n  // First.\n  open,\n}"),
    ]
    .into_iter()
    .enumerate()
    {
        let program = |names: &str| format!("mod Shop\n\nuse Crate.Shop.{names}\n\nlet main () = print open\n");
        let path = file(&format!("one-name-left{i}"), &program(names));
        let shop = "let open () = 1u32\nlet close () = 2u32\nlet wait () = 3u32\n";
        std::fs::write(path.with_file_name("shop.nz"), shop).unwrap();
        let (_, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), program(wanted), "{names}: {err}");
    }
}

/// Three types have moved from `domain.nz` to `people.nz`, and one `nozomi fix` finds them again.
#[test]
fn fix_finds_what_moved_to_another_module() {
    let main = file("moved", "mod Domain\nmod People\nmod View\n\nlet main () = print View.show\n");
    let folder = main.parent().unwrap();
    let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
    write("domain.nz", "const SEATS: u32 = 4\n\nstruct State\n  guest: Guest\n\nlet describe (s: &State) = \"#{s.guest.name} #{SEATS}\"\n");
    write(
        "people.nz",
        "struct Guest\n  name: String\n\nstruct Waiter\n  name: String\n\nstruct Cook\n  name: String\n",
    );
    write(
        "view.nz",
        "\
use Crate.Domain
use Crate.Domain.{Guest, State}
use Crate.Domain.Waiter

let of_waiter (waiter: &Waiter) (cook: &Domain.Cook) = \"#{waiter.name} #{cook.name}\"

let show () =
  let state = State { guest: Guest { name: \"Ana\" } }
  let cook = Domain.Cook { name: \"Cem\" }
  let both = of_waiter (Waiter { name: \"Ben\" }) cook
  \"#{describe state} #{both} #{SEATS}\"
",
    );
    let (is_good, out, err) = nozomi(&["fix", main.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let (is_good, out, err) = nozomi(&["run", main.to_str().unwrap()]);
    assert!(is_good && err.is_empty(), "{err}");
    assert_eq!(out, "Ana 4 Ben Cem 4\n");
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
    assert!(read("domain.nz").starts_with("use Crate.People.Guest\n\nconst SEATS"), "{}", read("domain.nz"));
    assert_eq!(read("view.nz").matches("use Crate.").count(), 6, "{}", read("view.nz"));
}

/// `loop`, `elif`, `=>`, `;`, `[0; n]` and the types in a `let`.
#[test]
fn fix_translates_the_syntax_of_other_languages() {
    let text = "\
struct Point
  x: u32;
  y: u32;

let size (n: u32) : String =
  if n > 100 then \"large\"
  elif n > 10 then \"middle\"
  elsif n > 1
    \"small\"
  elif n == 1:
    \"one\"
  else \"none\"

let show<T: Show> (x: T) : String = \"<#{x}>\"

let main () =
  let (word: String, count: u32) = (size 11, 2);
  let mut round = count
  loop
    round += 1
    break if round > 4
  loop:
    break;
  let number = match (word.len, round) with
    | (6, n: u32) => n
    | _ => 0;
  let table = [[count; 2]; word.len - 3]
  let add = fun x => x + number;
  print \"#{table:?} #{[true; 2].len} #{add count} #{size 5} #{size 1} #{show 'a'}\"
";
    let path = file("syntax", text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert!(fixed.contains("  let (word, count): (String, u32) = (size 11, 2)\n"), "{fixed}");
    assert!(fixed.contains("  let table = Vector.filled (word.len - 3) (Vector.filled 2 count)\n"), "{fixed}");
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "[[2, 2], [2, 2], [2, 2]] 2 7 small one <a>\n", "{err}");
}

#[test]
fn fix_writes_the_rest_of_a_vector() {
    let text = "\
let sum (xs: &Vector<u32>) : u32 =
  match xs with
    | [] -> 0
    | x :: rest -> x + sum rest

let main () =
  let xs = [1, 2, 3]
  if let [first, others @ ..] = xs then print \"#{first} #{others:?}\"
  if let [.. start, last] = xs then print \"#{start:?} #{last}\"
  if let [_, ..mut more] = xs then print \"#{more:?}\"
  if let _ :: _ :: tail = xs then print \"#{sum xs}\"
";
    let path = file("rest", text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();

    for pattern in ["[x, ..rest]", "[first, ..others]", "[..start, last]", "[_, ..more]", "[_, _, ..]"] {
        assert!(fixed.contains(&format!("{pattern} ")), "no `{pattern}` in\n{fixed}");
    }

    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "1 [2, 3]\n[1, 2] 3\n[2, 3]\n6\n", "{err}");
}

/// The sides of a `|` have the same names, so an edit for an unused one changes all of them.
#[test]
fn an_unused_name_goes_from_every_side() {
    let text = "\
let kind (xs: &Vector<u32>) : u32 =
  match xs with
    | [1, ..rest] | [..rest, 1] -> 1
    | [2, n] | ([n, 2] | [_, n, 2]) -> 2
    | _ -> 0

let main () = print (kind [1])
";
    let path = file("unused-sides", text);
    let (_, out, err) = nozomi(&["lint", "--json", path.to_str().unwrap()]);
    let name = out.lines().find(|l| l.contains("nothing uses `n`")).unwrap_or_else(|| panic!("{out}{err}"));
    assert_eq!(name.matches(r#""new":"_""#).count(), 3, "{name}");
    let fixed = fixed("unused-sides", text);
    assert_eq!(fixed, text.replace("..rest", ".."));
}

/// The value of a `fun` with several lines is its last line.
#[test]
fn a_fun_of_another_type_shows_its_last_line() {
    let text = "\
let main (n: u32) =
  let check = fun (x: u32) ->
    fail \"too large\" if x > n
    x
  print \"#{check 3:?}\"
";
    let path = file("last-line-of-a-fun", text);
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(err.contains("4 |     x\n  |     ^ this is a `u32`\n"), "{err}");
    assert!(err.contains("4 +     Ok x\n"), "{err}");
}

/// The test that the help offers asks for both ends, also for one that is a name.
#[test]
fn a_name_at_the_end_of_a_range_in_a_pattern_is_in_the_test() {
    let cases = [
        ("LOW..=9", "n >= LOW && n <= 9"),
        ("u8.MIN..5", "n >= u8.MIN && n < 5"),
        ("3..=u8.MAX", "n >= 3 && n <= u8.MAX"),
        ("LOW..=u8.MAX", "n >= LOW && n <= u8.MAX"),
    ];

    for (range, test) in cases {
        let source = |arm: &str| {
            format!(
                "const LOW = 3u8\n\nlet size (n: u8) : u8 =\n  match n with\n    | {arm} -> 1\n    | _ -> 0\n\n\
                 let main () = print \"#{{size 2}} #{{size LOW}}\"\n"
            )
        };
        let path = file("named-range", &source(range));
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(err.contains(&format!("= help: put a name there and test it: `when {test}`\n")), "{range}: {err}");
        assert_eq!(err.matches("error[").count(), 1, "{range}: {err}");

        std::fs::write(&path, source(&format!("n when {test}"))).unwrap();
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(!err.contains("error["), "{test}: {err}");
    }
}

/// `LIMIT` is the constant itself in `const LIMIT = …`, so it needs its module in front.
#[test]
fn a_name_that_the_file_has_too_gets_its_module_in_front() {
    let path = file("same-name-in-module", "mod Same\nmod Used\n\nlet main () = print Same.LIMIT\n");
    let same = path.with_file_name("same.nz");
    let used = path.with_file_name("used.nz");
    std::fs::write(&used, "const LIMIT = 10u32\n").unwrap();
    std::fs::write(&same, "const LIMIT = Crate.Used.LIMIT * 2\n").unwrap();
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(err.contains("= help: add `use Crate.Used`, and write `Used.LIMIT` here\n"), "{err}");

    std::fs::write(&same, "use Crate.Used\n\nconst LIMIT = Used.LIMIT * 2\n").unwrap();
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!((out.as_str(), err.as_str()), ("20\n", ""));
}

/// The line that a default method needs has its own types, and none that is only a guess.
#[test]
fn a_default_method_without_a_line_shows_it() {
    let shape = |line: &str, head: &str, body: &str| {
        format!(
            "trait Shape\n  val area : &self -> f64\n{line}  let {head} = {body}\n\n\
             struct Square\n  side: f64\n\nimpl Shape for Square\n  let area &self = self.side\n\n\
             let main () = print Square {{ side: 1.0 }}.area\n"
        )
    };
    let cases = [
        ("twice &self : f64", "self.area * 2.0", "", "twice : &self -> f64"),
        ("grow &mut self (by: f64) : ()", "print by", "", "grow : &mut self -> f64 -> ()"),
        ("by &self (f: f64 -> f64) : f64", "f self.area", "", "by : &self -> (f64 -> f64) -> f64"),
        ("zero () : f64", "0.0", "", "zero : () -> f64"),
        ("twice &self", "self.area * 2.0", ", with a type for each `…`", "twice : &self -> …"),
        ("times &self n : f64", "self.area * n", ", with a type for each `…`", "times : &self -> … -> f64"),
    ];

    for (head, body, what, line) in cases {
        let path = file("default-line", &shape("", head, body));
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(err.contains(&format!("= help: write its type above it{what}: `default val {line}`\n")), "{err}");

        if what.is_empty() {
            std::fs::write(&path, shape(&format!("  default val {line}\n"), head, body)).unwrap();
            let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
            assert_eq!(err, "", "{line}");
        }
    }
}

/// A list of characters is no text, but it makes one.
#[test]
fn the_help_joins_characters() {
    for given in ["letters.clone", "letters.map (fun c -> c) |> .collect", "['a', 'b']"] {
        let text = format!("let all (letters: &Vector<char>) : String = {given}\n\nlet main () = print (all &['a'])\n");
        let path = file("joined", &text);
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(err.contains("= help: `.join \"\"` makes a text of its characters\n"), "{err}");
        let step = if given.contains("|>") { " |> .join" } else { ".join" };
        std::fs::write(&path, text.replace(given, &format!("{given}{step} \"\""))).unwrap();
        let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(is_good, "{err}");
    }
}

/// Without its argument, a function isn't what `try` and `await` are for. Neither is too much.
#[test]
fn the_help_is_for_the_argument_that_is_missing() {
    let path = format!("{}/../../tests/type-errors/functions_without_arguments.nz", env!("CARGO_MANIFEST_DIR"));
    let (_, _, err) = nozomi(&["check", &path]);
    let helps: Vec<&str> = err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).collect();
    let missing = "nothing calls this function: it needs a `u32`";
    let held = "it may be an `Err`: `try` takes the value out, or returns the `Err`";
    assert_eq!(helps, [missing, missing, missing, "its items have `name`, and not the list", held], "{err}");
    assert!(!err.contains("\n11 - "), "{err}");
}

/// A program of more than one file tries its edits too: a borrow isn't enough here.
#[test]
fn an_edit_is_tried_in_a_module() {
    let path = file("module", "mod Store\nuse Crate.Store\n\nlet main () = print (Store.make \"a\").path\n");
    let store = "\
struct File
  path: String
  size: u32

let make (path: &String) : File =
  let file = fun (path: &String) (size: u32) -> File { path, size }
  file path 1
";
    std::fs::write(path.with_file_name("store.nz"), store).unwrap();
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    let fixed = std::fs::read_to_string(path.with_file_name("store.nz")).unwrap();
    assert_eq!(fixed, store.replace("{ path, size }", "{ path: path.clone, size }"));
}

/// Only where the value is used or taken apart does it show that it is one in a Result or a future.
/// The edit is where the value comes from.
#[test]
fn a_word_goes_where_the_value_comes_from() {
    let text = "\
let parts (n: u32) : Result<(u32, String), Error> = Ok (n, \"a\")

let async names (n: u32) : Result<Vector<String>, Error> = Ok [(try parts n).1]

let async size (n: u32) : usize = (await names n).map .len |> .unwrap_or 0

enum State
  | Empty
  | Full u32

let state (n: u32) : Result<State, Error> = Ok (if n == 0 then .Empty else .Full n)

let async all () : Result<usize, Error> =
  let (count, name) = try parts 1
  let size = await size 1
  let long = try await names count
  print \"#{name} #{size + 1} #{long.len}\"
  for name in long
    print name.len
  match try state 1 with
    | .Empty -> Ok 1
    | .Full n -> Ok (size + usize.from n)

let async main () = print \"#{await all:?}\"
";
    let words = [
        ("= try parts 1", "= parts 1"),
        ("= await size 1", "= size 1"),
        ("= try await names count", "= await names count"),
        ("match try state", "match state"),
    ];
    assert!(nozomi(&["check", file("words-right", text).to_str().unwrap()]).0);

    for (right, wrong) in words {
        let path = file("words", &text.replace(right, wrong));
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        let line = text.lines().find(|line| line.contains(right)).unwrap();
        assert!(err.ends_with("1 error\n"), "{wrong}:\n{err}");
        assert!(err.contains(&format!("+ {line}\n")), "{wrong}:\n{err}");
    }
}

/// These have more than one fix, so the help shows the code to choose from.
#[test]
fn the_syntax_of_other_languages_gives_a_hint() {
    let hints = |name: &str| {
        let path = format!("{}/../../tests/type-errors/{name}.nz", env!("CARGO_MANIFEST_DIR"));
        let (_, _, err) = nozomi(&["check", &path]);
        let hints = err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).map(str::to_string);
        hints.collect::<Vec<_>>()
    };

    let name = "write both, or put a name there and test it: ";
    let tests = ["`when n >= 90`", "`when n <= -5`"];
    let syntax = hints("other_languages_syntax");
    let found: Vec<&str> = syntax.iter().filter_map(|h| h.strip_prefix(name)).collect();
    assert_eq!(found, tests);

    let conversion = |of: &str, to: &str| {
        format!(
            "write `{to}.from {of}` if every value fits, `{to}.try_from {of}` for a Result, or \
             `{to}.truncate_from {of}` to cut off a float or a larger number"
        )
    };
    let conversions = [
        conversion("round", "usize"),
        conversion("round", "u64"),
        conversion("n", "u8"),
        "write `f64.from round`".to_string(),
        conversion("[1; 2].len", "u32"),
    ];
    let found: Vec<&String> = syntax.iter().filter(|h| h.contains(".from ")).collect();
    assert_eq!(found, conversions.iter().collect::<Vec<_>>());
    assert!(syntax.iter().any(|h| h == "write `Vector.filled (limit + 1) [0; 2]`"), "{syntax:?}");
    let types = "leave it out, or write the type of the whole value: `let (a, b): (u32, String) = …`";
    assert!(syntax.iter().any(|h| h == types), "{syntax:?}");

    let types = hints("other_languages_types");
    let expected = [
        "the trait for `#{…}` is `Display`",
        "the trait for `==` is `Eq`",
        "the trait for `#{…}` is `Display`",
        "the trait for `<` and sorting is `Ord`",
        "did you mean `Shape`?",
    ];
    assert_eq!(types[..5], expected);
    let to_byte =
        "`char.from b` makes a character of a byte `b`, and `u8.try_from c` a byte of a character `c`, as a Result";
    assert_eq!(types.iter().filter(|h| *h == to_byte).count(), 1, "{types:?}");
    assert_eq!(types.iter().filter(|h| *h == "`char.from b` makes a character of a byte `b`").count(), 1, "{types:?}");
}

/// There are two ways to write `(a: u32, b: u32)`, and both hints are accepted.
#[test]
fn types_inside_a_tuple_of_parameters_show_both_ways() {
    let path = format!("{}/../../tests/type-errors/parameters_with_commas.nz", env!("CARGO_MANIFEST_DIR"));
    let (_, _, err) = nozomi(&["check", &path]);
    let help: Vec<&str> = err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).collect();
    let both = |one: &str, tuple: &str, n: usize| format!("write `{one}` for {n} parameters, or `{tuple}` for a tuple");

    let expected = [
        both("(a: u32) (b: u32)", "((a, b): (u32, u32))", 2),
        both("a (b: String)", "((a, b): (_, String))", 2),
        both("(a: Map<String, u32>) (mut b: u32) c", "((a, mut b, c): (Map<String, u32>, u32, _))", 3),
        both("(a, b) (c: u32)", "(((a, b), c): (_, u32))", 2),
        both("(a: Map<String, u32>) (b: u32)", "((a, b): (Map<String, u32>, u32))", 2),
        "write `(a: u32)`".to_string(),
        both("(a: u32) (_: &u32)", "((a, _): (u32, &u32))", 2),
        both("(a: u32) b", "((a, b): (u32, _))", 2),
    ];
    assert_eq!(help, expected, "{err}");

    let text = "\
let add (a: u32) (b: u32) = a + b

let both ((a, b): (u32, u32)) = a + b

let three (a: u32) (mut b: u32) c =
  b += c
  a + b

let all ((a, mut b, c): (u32, u32, u32)) =
  b += c
  a + b

let nested (a, b) (c: u32) = a + b + c

let tuple (((a, b), c): (_, u32)) = a + b + c

let main () =
  let first = fun (a: u32) b -> a + b
  let second = fun ((a, b): (u32, _)) -> a + b
  print \"#{add 1 2} #{both (1, 2)} #{three 1 2 3} #{all (1, 2, 3)} #{nested (1, 2) 3} #{tuple ((1, 2), 3)}\"
  print \"#{first 1 2} #{second (1, 2)}\"
";
    let (_, out, err) = nozomi(&["run", file("tuple_parameters", text).to_str().unwrap()]);
    assert_eq!(out, "3 3 6 6 6 6\n3 3\n", "{err}");
}

/// What these hints say to write is accepted.
#[test]
fn what_the_syntax_hints_suggest_is_right() {
    let text = "\
let kind (c: char) : u32 =
  match c with
    | c when c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c == '_' -> 1
    | _ -> 2

let grade (n: i32?) : u32 =
  match n with
    | Some n when n >= 1 && n < 10 -> 1
    | Some n when n >= -5 && n <= 0 -> 2
    | Some n when n >= 90 -> 3
    | _ -> 4

let main () =
  let (n, byte): (i64, u8) = (300, 42)
  print \"#{kind 'Q'} #{kind '9'} #{grade (Some (-5))} #{grade (Some 90)}\"
  print \"#{u64.from byte} #{(u8.try_from n).is_ok} #{u8.truncate_from n} #{f64.from n} #{char.from byte == '*'}\"
  print \"#{(char.try_from n).is_ok} #{u8.try_from '*' |> .unwrap}\"
";
    let (_, out, err) = nozomi(&["run", file("syntax_hints", text).to_str().unwrap()]);
    assert_eq!(out, "1 2 2 3\n42 false 44 300.0 true\ntrue 42\n", "{err}");
}

/// `.clone` is only offered for what can be copied.
#[test]
fn a_value_that_cant_be_moved_out_has_a_copy_only_if_there_is_one() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/ownership-errors/cant-move.nz");
    let (_, out, _) = nozomi(&["check", "--json", path]);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 4, "{out}");
    assert!(
        lines[0].contains("borrow it with `&` where a borrow is enough") && lines[0].contains("\"new\":\".clone\""),
        "{out}"
    );
    assert!(lines[1].contains("`name` is borrowed from here") && lines[1].contains("\"new\":\".clone\""), "{out}");
    assert!(lines[2].contains("`word` is borrowed from here"), "{out}");
    assert!(lines[3].contains("it can't be copied: borrow it with `&`") && !lines[3].contains("\"fix\":{"), "{out}");
}

/// A loop over what can't be copied can take it instead.
#[test]
fn a_loop_can_take_what_cant_be_copied() {
    let text = "let run (steps: Vector<u32 -> u32>) = print steps.len\n\nlet main () =\n  let all: Vector<Vector<u32 -> u32>> = []\n  for steps in all\n    run steps\n";
    let (_, _, err) = nozomi(&["check", file("loop_of_functions", text).to_str().unwrap()]);
    let help = "it can't be copied: borrow it with `&`, or take it with `move` in the `match` or `for` that borrows it";
    assert!(err.contains(help), "{err}");
    let (_, out, err) =
        nozomi(&["check", file("loop_that_takes", &text.replace("in all", "in move all")).to_str().unwrap()]);
    assert!(out.is_empty() && !err.contains("error"), "{out}{err}");
}

/// A `&mut` has to be written inside a value too, and `Held { count }` becomes
/// `Held { count: &mut count }`.
#[test]
fn a_mut_that_a_value_keeps_is_written() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/ownership-errors/unwritten-mut.nz");
    let path = file("unwritten_mut", &std::fs::read_to_string(path).unwrap());
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert!(fixed.contains("= Held { count: &mut count }"), "{fixed}");
    assert!(fixed.contains("if is_first then &mut a else &mut b"), "{fixed}");
    assert!(fixed.contains("let pair = (&mut text, 1.5)"), "{fixed}");
    let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
}

/// `text.bytes` is only lent, so each error about it has to say how to get a copy.
#[test]
fn bytes_that_a_program_keeps_need_a_copy() {
    for (name, count) in [("text_bytes_gone", 7), ("text_bytes_kept", 9)] {
        let path = format!("{}/../../tests/ownership-errors/{name}.nz", env!("CARGO_MANIFEST_DIR"));
        let (_, out, _) = nozomi(&["check", "--json", &path]);
        assert_eq!(out.lines().count(), count, "{out}");
        let without: Vec<&str> = out.lines().filter(|l| !l.contains(".clone")).collect();
        assert!(without.is_empty(), "{}", without.join("\n"));
    }

    let path = file("bytes", "let main () =\n  let text = \"a\"\n  let mut all = [text.bytes.clone]\n  all.push text.bytes\n  print all.len\n");
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    let (_, out, _) = nozomi(&["check", "--json", path.to_str().unwrap()]);
    assert!(!is_good && out.contains("\"new\":\".clone\""), "{err}{out}");
}

/// Nothing is copied without a `.clone`, and `nozomi fix` writes it where a part is kept.
#[test]
fn a_part_of_a_vector_that_is_kept_gets_a_clone() {
    let text = "\
struct Row
  cells: Vector<u32>

let half (xs: &Vector<u32>) : Vector<u32> = xs[..xs.len / 2]

let main () =
  let xs: Vector<u32> = [1, 2, 3, 4]
  let mut part = xs[1..]
  part.push 5
  let row = Row { cells: xs[2..] }
  print \"#{part:?} #{row.cells:?} #{half xs:?}\"
";
    let path = file("parts", text);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    let copied = text.replace("/ 2]", "/ 2].clone").replace("[1..]", "[1..].clone").replace("[2..]", "[2..].clone");
    assert_eq!(fixed, copied);
}

/// Each of these needs a text of its own, or a part that outlives its text.
#[test]
fn a_part_of_a_text_that_is_kept_gets_a_clone() {
    let text = "\
struct User
  name: String

let short (name: &String) (is_short: bool) =
  if is_short then name.trim<clone> else \"#{name}...\"

let first_of (line: &String) : String = line.trim<clone>

let cut (line: &String) : Vector<String> =
  line.split \", \"<map>

let main () =
  let mut text = \" ann,bob \"
  text = text.trim<clone>
  let user = User { name: text.trim<clone> }
  let all: Vector<String> = [text.trim<clone>, user.name]
  let first = text.trim<clone>
  text.push 'c'
  let words = text.words<map>
  text.push 'd'
  let mut kept = []
  for word in text<clone>.words
    text.push_str word
    let line = \"#{word}!\"
    kept.push line.trim<clone>
  let last = \"A b\".lower.trim<clone>
  print \"#{first} #{words:?} #{kept:?} #{all:?} #{last}\"
  print \"#{short text true} #{first_of text} #{cut text:?}\"
";
    let wrong = text.replace("<clone>", "").replace("<map>", "");
    let right = text.replace("<clone>", ".clone").replace("<map>", " |> .map .clone");
    let path = file("parts_of_texts", &wrong);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), right, "{err}");
    assert!(is_good, "{err}");
}

#[test]
fn an_async_block_becomes_a_function() {
    let program = "let main () =\n  let task = f (async move { 1 })\n  print \"a\"\n";
    let help = "put the code into a function with `let async`, and write its call here, as in `tasks.spawn (load url)`";
    assert_shown("async-block", program, &[(help, "")]);
}

/// Both parts give the same message, one after the other.
#[test]
fn two_parts_in_one_line_are_both_copied() {
    let text = "\
let main () =
  let mut text = \"one two\"
  let part = text.get (0..3) |> .unwrap<clone>
  text.push_str (text.get (3..5) |> .unwrap<clone>)
  print \"#{text} #{part}\"
";
    let path = file("two_parts", &text.replace("<clone>", ""));
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text.replace("<clone>", " |> .clone"), "{err}");
    assert!(is_good, "{err}");
}

/// Lists, pairs and Maps of parts. All of these were right when each part was a copy.
#[test]
fn what_has_parts_of_a_text_in_it_is_copied_as_a_whole() {
    let copied = |head: &str, body: &str, expected: &str| {
        let main = "\nlet main () = print \"#{made \"a=b c\":?}\"\n";
        let path = file("in_a_value", &format!("let made (text: &String) : {head} = {body}\n{main}"));
        let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good, "{body}: {err}");
        let fixed = std::fs::read_to_string(&path).unwrap();
        assert!(fixed.contains(&format!(" = {expected}\n")), "{fixed}");
    };

    copied("Set<String>", "text.words |> .to_set", "text.words |> .map .clone |> .to_set");
    copied("Set<String>", "Set.from text.words", "Set.from (text.words |> .map .clone)");
    copied(
        "usize",
        "text.words.len + size text.words\n\nlet size (all: &Vector<String>) = all.len",
        "text.words.len + size (text.words |> .map .clone)\n\nlet size (all: &Vector<String>) = all.len",
    );
    copied(
        "(String, String)?",
        "text.split_once \"=\"",
        "text.split_once \"=\" |> .map fun (a, b) -> (a.clone, b.clone)",
    );
    copied(
        "Vector<(usize, String)>",
        "text.words.enumerate",
        "text.words.enumerate |> .map fun (a, b) -> (a, b.clone)",
    );
    copied(
        "Vector<String>",
        "text.split_where (fun c -> c == ' ')",
        "text.split_where (fun c -> c == ' ') |> .map .clone",
    );
    copied("Vector<Vector<String>>", "text.lines.map .words", "text.lines.map .words |> .map fun a -> a.map .clone");
    copied("Map<usize, Vector<String>>", "text.words.group_by .len", "(text.words |> .map .clone).group_by .len");
    copied(
        "Vector<String>",
        "[\"a \", text.clone].map .trim",
        "[\"a \", text.clone].map (fun text -> text.trim.clone)",
    );
    copied(
        "Vector<String>",
        "[\"a b\", text.clone].flat_map .words",
        "[\"a b\", text.clone].flat_map (fun text -> text.words |> .map .clone)",
    );
    copied(
        "Vector<String>",
        "[\"a b\", text.clone].flat_map (.split \"=\")",
        "[\"a b\", text.clone].flat_map (fun text -> text.split \"=\" |> .map .clone)",
    );
    // Here the copy is what has to go.
    copied(
        "usize",
        "text.split_once \"=\" |> .unwrap_or (text.clone, \"\") |> fun (a, _) -> a.len",
        "text.split_once \"=\" |> .unwrap_or (text, \"\") |> fun (a, _) -> a.len",
    );
}

/// What keeps lent items gets copies, and what is replaced gives its own away.
#[test]
fn lent_items_that_are_kept_are_copied() {
    let text = "\
struct Task deriving Eq, Ord, Hash
  name: String
  hours: u32

struct Plan
  tasks: Vector<Task>
  grid: Vector<Vector<u32>>

let read (tasks: &Vector<Task>) = tasks.len

let longest (tasks: &Vector<Task>) = tasks.top_by 2 .hours

let main () =
  let tasks = [Task { name: \"a\", hours: 1 }, Task { name: \"b\", hours: 2 }]
  let cells: Vector<u32> = [1, 2, 3, 4]
  let plan = Plan { tasks: tasks.filter (fun t -> t.hours > 1), grid: cells.windows 2 }
  let best: Task? = tasks.max_by .hours
  let groups: Map<u32, Vector<Task>> = tasks.group_by .hours
  let others: Set<Task> = tasks.skip 1 |> .to_set
  let numbered: Vector<(usize, Task)> = tasks.enumerate
  let names = tasks.sorted |> .map .name
  let mut rows = cells.chunks 2
  rows[0][1] = 5
  let mut all = [\"b\", \"a\"]
  all = all.sorted
  print \"#{read tasks.sorted} #{(longest &tasks).len} #{plan.tasks.len} #{plan.grid.len}\"
  print \"#{best.is_some} #{groups.len} #{others.len} #{numbered.len} #{names:?} #{rows:?} #{all:?}\"
";
    let path = file("lent_items", text);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    let mut fixed = text.to_string();

    for (old, new) in [
        ("tasks: &Vector<Task>) = tasks.top_by", "tasks: &Vector<Task>) : Vector<&Task> = tasks.top_by"),
        ("t.hours > 1), grid", "t.hours > 1) |> .map .clone, grid"),
        ("cells.windows 2", "cells.windows 2 |> .map .clone"),
        ("max_by .hours", "max_by .hours |> .map .clone"),
        ("tasks.group_by", "tasks.clone.group_by"),
        ("tasks.skip 1", "tasks.skip 1 |> .map .clone"),
        ("tasks.enumerate", "tasks.enumerate |> .map fun (a, b) -> (a, b.clone)"),
        (".map .name\n", ".map .name.clone\n"),
        ("cells.chunks 2", "cells.chunks 2 |> .map .clone"),
        ("all.sorted", "(move all).sorted"),
        ("read tasks.sorted", "read (tasks.sorted |> .map .clone)"),
        ("longest &tasks", "longest tasks"),
    ] {
        fixed = fixed.replace(old, new);
    }

    assert_eq!(std::fs::read_to_string(&path).unwrap(), fixed);
    let (is_good, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    assert_eq!(out, "2 2 1 3\ntrue 2 1 2 [\"a\", \"b\"] [[1, 5], [3, 4]] [\"a\", \"b\"]\n");
}

/// The type makes no copies. They stay the edit if the program would be wrong without them.
#[test]
fn a_function_that_can_lend_gets_the_type_for_it() {
    let program = |header: &str, main: &str| {
        format!("struct Task deriving Debug\n  hours: u32\n\n{header}\n\nlet main () =\n{main}")
    };
    let long = "let long (all: &Vector<Task>) = all.filter fun t -> t.hours > 1";
    let copied = "let long (all: &Vector<Task>) = all.filter (fun t -> t.hours > 1) |> .map .clone";
    let lent = "let long (all: &Vector<Task>) : Vector<&Task> = all.filter fun t -> t.hours > 1";
    let tasks = "  let mut tasks = [Task { hours: 1 }, Task { hours: 2 }]\n";
    let generic =
        ["let two<T> (all: &Vector<T>) = all.take 2", "let two<T> (all: &Vector<T>) = all.take 2 |> .map .clone"];
    let names = "let long (all: &Vector<String>)";

    for (old, new, main) in [
        (long, lent, format!("{tasks}  print (long tasks).len\n  tasks.clear\n")),
        // Here, the list changes while a part of it is still used, and there, a list needs its own.
        (long, copied, format!("{tasks}  let some = long tasks\n  tasks.clear\n  print some.len\n")),
        (long, copied, format!("{tasks}  tasks = long tasks\n  print tasks.len\n")),
        (generic[0], generic[1], format!("{tasks}  tasks.clear\n  print (two tasks).len\n")),
        (
            &format!("{names} = all.filter fun n -> n.len > 1"),
            &format!("{names} : Vector<&String> = all.filter fun n -> n.len > 1"),
            "  print \"#{long [\"a\", \"bb\"]:?}\"\n".to_string(),
        ),
    ] {
        let path = file("lending_result", &program(old, &main));
        let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good, "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), program(new, &main));
        let (is_good, _, err) = nozomi(&["run", path.to_str().unwrap()]);
        assert!(is_good, "{err}");
    }
}

/// As with other lists, for a Map, a SortedMap and a Set. Two Sets that nothing uses later give their
/// items away.
#[test]
fn lent_entries_that_are_kept_are_copied() {
    let text = "\
use Nozomi.SortedMap

struct Shop deriving Debug
  names: Vector<String>
  best: Vector<(String, u32)>

let main () =
  let mut counts: Map<String, u32> = Map.new
  let mut ages: SortedMap<String, u32> = SortedMap.new

  for word in \"b a b\".words
    counts[word] += 1
    ages[word] += 1

  let shop = Shop { names: counts.keys, best: counts.top 1 }

  for name in ages.keys
    _ = ages.remove name

  let mut a = Set.from [\"a\"]
  let b = Set.from [\"b\"]
  let c = Set.from [\"c\", \"a\"]
  let all: Set<String> = a.union c
  a = a.union b
  let left: Set<String> = a.difference c
  let list: Vector<String> = c.to_vector
  print \"#{shop:?} #{ages.len} #{all.len} #{left.to_vector:?} #{list:?}\"
";
    let path = file("lent_entries", text);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    let mut fixed = text.to_string();

    for (old, new) in [
        ("counts.keys", "counts.keys |> .map .clone"),
        ("counts.top 1", "counts.top 1 |> .map fun (a, b) -> (a.clone, b)"),
        ("ages.keys", "ages.keys |> .map .clone"),
        ("a.union c", "a.union c |> .map .clone |> .to_set"),
        ("a.union b", "(move a).union (move b)"),
        ("a.difference c", "(move a).difference c"),
        ("c.to_vector", "c.to_vector |> .map .clone"),
    ] {
        fixed = fixed.replace(old, new);
    }

    assert_eq!(std::fs::read_to_string(&path).unwrap(), fixed);
    let (is_good, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    let shop = "Shop { names: [\"b\", \"a\"], best: [(\"b\", 2)] }";
    assert_eq!(out, format!("{shop} 0 2 [\"b\"] [\"c\", \"a\"]\n"));
}

/// `lines` has parts, so it can't get a list of texts later.
#[test]
fn a_variable_with_parts_gets_copies_from_the_start() {
    let text = "\
let longer (all: &Vector<String>) : Vector<String> = all.map fun one -> \"#{one}!\"

let main () =
  let text = \"a b\"
  let mut words = text.words
  if words.len > 1 then words = longer [\"c\"]
  print \"#{words:?}\"
";
    let path = file("copies_from_the_start", text);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    let fixed = text.replace("text.words", "text.words |> .map .clone");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), fixed);
}

/// The error is at the one place, and the reason is at another one.
#[test]
fn an_error_about_a_part_of_a_text_shows_why() {
    let err = |body: &str| {
        let main = "let main () =\n  shown \"a\"\n";
        let path = file("why_of_a_part", &format!("let shown (name: &String) =\n{body}\n{main}"));
        nozomi(&["check", path.to_str().unwrap()]).2
    };

    let side = err("  let long = if name.len < 9 then name.trim else \"#{name}...\"\n  print long\n");
    assert!(side.contains("only a part of `name`"), "{side}");
    assert!(side.contains("this is a text of its own, so the other side must be one too"), "{side}");

    let changed = err("  let mut text = name.clone\n  let first = text.trim\n  text.push 'c'\n  print first\n");
    assert!(changed.contains("--------- this is a part of it"), "{changed}");
    assert!(changed.contains("----- `first` is still used here"), "{changed}");

    // A name of its own wouldn't help in the loop.
    let gone = err("  let mut all = []\n  for c in name.chars\n    all.push \"#{c}!\".trim\n  print all.len\n");
    assert!(gone.contains("= help: copy the part with `.clone`\n"), "{gone}");
}

/// Where a place can get another value, the help says how to take the old one.
#[test]
fn a_value_behind_a_mut_borrow_can_be_replaced() {
    let help = |parameter: &str, body: &str| {
        let queue = "struct Queue\n  waiting: Vector<String>\n  next: String?\n  steps: Vector<u32 -> u32>\n";
        let text = format!("{queue}\nlet out ({parameter}) = {body}\n\nlet main () = print 1.5\n");
        let (_, _, err) = nozomi(&["check", file("out", &text).to_str().unwrap()]);
        err.lines().find_map(|l| l.trim().strip_prefix("= help: ")).unwrap_or_default().to_string()
    };
    let replace = "or take it out with `replace`, which leaves another value there";
    let take = "or take it out with `.take`, which leaves `None`";

    assert_eq!(help("q: &mut Queue", "move q.waiting"), format!("copy it with `.clone`, {replace}"));
    assert_eq!(help("q: &mut Queue", "move q.next"), format!("copy it with `.clone`, {take}"));
    assert_eq!(help("q: &mut Queue", "move q.steps"), format!("it can't be copied: borrow it with `&`, {replace}"));
    assert!(help("q: &mut Queue", "move q.waiting[0]").ends_with(replace));
    assert_eq!(help("q: &Queue", "move q.waiting"), "copy it with `.clone`");
    assert_eq!(help("q: &Queue", "move q.next"), "copy it with `.clone`");
}

/// A read of a map suggests `get`, and a change of a part of an entry `get_mut`.
#[test]
fn a_change_inside_a_map_suggests_get_mut() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/map-entry-change.nz");
    let (_, _, err) = nozomi(&["check", path]);
    let hints: Vec<&str> = err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).collect();
    let read = "write `m.get k`, which returns an Option, because the key may be missing";
    let change = "write `if let Some x = m.get_mut k then …`, and change `x`: the key may be missing";
    assert_eq!(hints, [change, change, change, change, change, change, change, read, read], "{err}");
}

/// What takes something out starts no entry, and the help has its name.
#[test]
fn a_pop_from_a_missing_entry_says_what_to_write() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/map-entry-taken.nz");
    let (_, _, err) = nozomi(&["check", path]);
    let start = "only what adds something starts a new entry: write `if let Some x = m.get_mut k then …`, and `x.";
    let named = err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")?.strip_prefix(start));
    let named: Vec<&str> = named.collect();
    assert_eq!(
        named,
        ["pop` there", "remove` there", "clear` there", "pop_front` there", "remove` there", "clear` there"]
    );
}

/// A `mut` or a `&mut` doesn't help where the value is behind a plain `&`.
#[test]
fn fix_adds_no_mut_for_a_value_behind_a_shared_borrow() {
    let add = "let add (s: &mut String) = s.push '!'\n\n";

    for body in ["xs[0].push '!'", "add xs[0]", "for x in xs\n    x.push '!'"] {
        let text = format!("{add}let main () =\n  let s = \"a\"\n  let xs = [&s]\n  {body}\n  print s\n");
        let path = file("shared", &text);
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(!is_good && out.is_empty(), "{out}");
        assert!(err.contains("store a `&mut` borrow of it instead") && err.contains("1 error"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
}

/// It says how the value gets there, since a borrow has nothing to end.
#[test]
fn a_drop_of_a_borrow_says_how_to_have_the_value() {
    let program = |bell: &str, line: &str| {
        format!(
            "struct Bell\n  n: u32\n\nlet end (bell: {bell}) = drop bell\n\n\
             let main () =\n  let bells = [Bell {{ n: 1 }}]\n{line}\n  print bells.len\n"
        )
    };
    let param = "to take the value, give the parameter its type without a `&`, as in `(bell: Bell)`, \
                 also in the `val` line if there is one";
    assert_shown("drop-borrow", &program("&Bell", "  for b in &bells\n    end b"), &[(param, "")]);

    let from_loop = "take the value with `move` in the `match` or `for` that borrows it, or leave out this `drop`";
    assert_shown("drop-borrow", &program("Bell", "  for b in bells\n    drop b"), &[(from_loop, "")]);

    let sign = "leave out the `&`, if nothing needs the value after this";
    let other = program("Bell", "  let other = Bell { n: 2 }\n  drop &other");
    assert_shown("drop-borrow", &other, &[(sign, "  drop other")]);
    let item = [("leave out this `drop`: a value ends with what owns it", "")];
    assert_shown("drop-borrow", &program("Bell", "  drop bells[0]"), &item);
}

/// Only where the variable owns the value and nothing uses it later.
#[test]
fn fix_writes_drop_for_a_value_of_its_own() {
    let bell = "\
struct Bell
  n: u32

impl Drop for Bell
  let drop &mut self = print self.n

impl Bell
  let new (n: u32) : Bell = Bell { n }

let make (n: u32) : Bell = Bell { n }

let same<T> (x: T) : T = x

let pick (bell: &mut Bell) : &mut Bell = bell

";
    let run = |program: &str| {
        let path = file("drop", &format!("{bell}{program}"));
        let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        let text = std::fs::read_to_string(&path).unwrap();
        (is_good, text[bell.len()..].to_string(), err)
    };

    for (made, call) in [
        ("Bell { n: 1 }", "b.drop"),
        ("Bell.new 1", "b.drop"),
        ("make 1", "b.drop"),
        ("Bell.new 1", "Bell.drop &mut b"),
    ] {
        let (is_good, text, err) = run(&format!("let main () =\n  let mut b = {made}\n  {call}\n  print \"end\"\n"));
        assert!(is_good, "{err}");
        assert_eq!(text, format!("let main () =\n  let b = {made}\n  drop b\n  print \"end\"\n"));
    }

    let (is_good, text, err) =
        run("let end (mut b: Bell) =\n  b.drop\n  print \"end\"\n\nlet main () = end (make 2)\n");
    assert!(is_good && text.contains("  drop b\n"), "{text}{err}");
    let (is_good, _, err) = run("let main () =\n  let mut m: Mutex<u32> = Mutex.new 1\n  m.drop\n\nuse Nozomi.Mutex\n");
    assert!(is_good, "{err}");

    for body in [
        // Used later.
        "  let mut b = make 1\n  b.drop\n  print b.n",
        // A borrow, which `drop` wouldn't end the value of.
        "  let mut a = make 1\n  let b = &mut a\n  b.drop",
        "  let mut a = make 1\n  let b = pick &mut a\n  b.drop",
        "  let mut a = make 1\n  let b = same &mut a\n  b.drop",
        "  let mut bells = [make 1]\n  for b in &mut bells\n    b.drop",
        // Dropped once for each item, or by a function that may run twice.
        "  let mut b = make 1\n  for _ in 0..2\n    b.drop",
        "  let mut b = make 1\n  let end = fun () ->\n    b.drop\n    ()\n  end ()",
        // Part of another value.
        "  let mut bells = [make 1]\n  bells[0].drop",
        // Another value of that name.
        "  let b = make 1\n  let mut a = make 2\n  let (b, _) = (&mut a, b.n)\n  b.drop",
    ] {
        let (is_good, text, err) = run(&format!("let main () =\n{body}\n"));
        assert!(!is_good && err.contains("error[drop-by-hand]") && err.contains("write `drop x`"), "{body}:\n{err}");
        assert!(text.contains(".drop") && !text.contains("drop b"), "{text}");
    }

    let (is_good, text, _) = run("let drop (x: u32) = print x\n\nlet main () =\n  let mut b = make 1\n  b.drop\n");
    assert!(!is_good && text.contains("b.drop"), "{text}");
}

/// Borrowing instead of copying, and taking the items with `move`.
#[test]
fn what_the_borrow_errors_suggest_is_right() {
    let text = "\
struct Holder
  at: &mut u32

let main () =
  let names = [\"a\"]
  let first = &names[0]
  print first
  let mut kept: Vector<String> = []
  for name in move names
    kept.push name
  let mut n: u32 = 1
  let holders = [Holder { at: &mut n }]
  let holder = &holders[0]
  print \"#{holder.at} #{kept.len}\"
";
    let path = file("borrowed", text);
    let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
}

/// `break done` may mean `break if done`, so nothing is changed.
#[test]
fn a_jump_with_a_value_is_left_as_it_is() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/jump-value.nz");
    let source = std::fs::read_to_string(path).unwrap();
    let copy = file("jump-value", &source);
    let (is_good, _, err) = nozomi(&["fix", copy.to_str().unwrap()]);
    assert!(!is_good && err.contains("`break if done`"), "{err}");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), source);
}

/// What may follow `continue` and `break`.
#[test]
fn a_jump_can_have_a_condition_and_no_value() {
    let text = "\
let main () =
  let done = false
  let limit: u32 = 9
  for i in 0..limit
    continue if i == 1
    break if done
    let Some _ = Some i else break
    match i with
      | 2 -> continue // the next one
      | 3 -> break if done
      | _ -> ()
  while done
    break
";
    let path = file("jumps", text);
    let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
}

/// `assert` has no message, and leaving one out is for a person: the text may
/// say something worth keeping.
#[test]
fn an_assert_with_a_message_says_so() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/assert_message.nz");
    let source = std::fs::read_to_string(path).unwrap();
    let copy = file("assert-message", &source);
    let (is_good, out, err) = nozomi(&["check", "--json", copy.to_str().unwrap()]);
    assert!(!is_good, "{err}");
    let left = out.lines().filter(|l| l.contains("\"applies\":\"maybe\"")).count();
    assert_eq!(left, 7, "{out}");
    let (is_good, _, _) = nozomi(&["fix", copy.to_str().unwrap()]);
    assert!(!is_good);
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), source);
}

/// Text that is a part of what is asserted isn't a message.
#[test]
fn an_assert_can_end_with_a_text() {
    let text = "\
let shout (s: &String) = s.upper

let same (a: &String) (b: &String) = a == b

struct Door

impl Door
  let assert &self = true

let main () =
  let name = \"a\"
  assert name == \"a\"
  assert shout name == \"A\"
  assert same name \"a\"
  assert name.contains \"a\"
  assert !name.starts_with \"b\"
  assert (same name \"a\") && name == shout \"a\" || true
  assert Door {}.assert
";
    let path = file("assert-text", text);
    let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
}

/// A number gets its type where it is bound, so that is what the error shows. Without a name, it is
/// the number that the edit changes.
#[test]
fn a_number_without_a_type_is_shown_at_its_binding() {
    for (body, place) in [
        ("  let mut n = 0\n  n += 1\n  print n", ":2:7"),
        ("  let n = 0\n  let m = n\n  print m", ":2:7"),
        ("  let xs = [1, 2]\n  print xs.len", ":2:13"),
        ("  print (1 + 2)", ":2:10"),
        ("  for i in 0..3\n    print i", ":2:12"),
    ] {
        let path = file("binding", &format!("let main () =\n{body}\n"));
        let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(!is_good && err.contains(&format!("main.nz{place}")), "{body}:\n{err}");
    }
}

#[test]
fn fix_keeps_both_parentheses() {
    let source = "let main () =\n  let c: u32 = [1, 2].fold 0 (move (+))\n  print c\n";
    let path = file("parentheses", source);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source.replace("move ", ""));

    let compared = "let main () =\n  let is_new = \"a\" < \"b\"\n  print (is_new == true)\n";
    assert_eq!(fixed("compared", compared), compared.replace("(is_new == true)", "is_new"));
}

/// Runs `git` in a folder, as a person without settings.
fn git(folder: &Path, args: &[&str]) {
    let name = ["-c", "user.name=a", "-c", "user.email=a@example.org"];
    assert!(Command::new("git").args(name).args(args).current_dir(folder).status().unwrap().success());
}

/// As the skill and the guide say it: write, `nozomi fix`, and then read what is left.
#[test]
fn fix_changes_a_new_file_that_is_named() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

    for guide in ["skills/nozomi/SKILL.md", "docs/language.md"] {
        let text = std::fs::read_to_string(root.join(guide)).unwrap();
        let [fix, check] = ["`nozomi fix file.nz`", "`nozomi check file.nz`"].map(|step| text.find(step).unwrap());
        assert!(fix < check, "{guide}");
    }

    let simple = "let main () =\n  return print 1i64\n";
    let path = file("new", simple);
    let folder = path.parent().unwrap();
    git(folder, &["init", "-q"]);

    for _ in 0..2 {
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good && out.starts_with("fixed "), "{out}{err}");
        assert!(nozomi(&["check", path.to_str().unwrap()]).0);

        // Then a file that has a commit, and changes after it.
        git(folder, &["add", "-A"]);
        git(folder, &["commit", "-q", "--allow-empty", "-m", "start"]);
        std::fs::write(&path, simple).unwrap();
    }

    // What needs a decision is shown.
    std::fs::write(&path, BROKEN).unwrap();
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(!is_good && out.starts_with("fixed ") && err.starts_with("error[use-after-move]"), "{out}{err}");
}

/// Nobody named the other files.
#[test]
fn fix_leaves_other_files_with_uncommitted_changes() {
    let path = file("dirty", "mod Way\n\nlet main () = print (Way.pick 2)\n");
    let folder = path.parent().unwrap();
    let module = folder.join("way.nz");
    let way = "let pick (n: i32) : i32 =\n  return n\n";
    std::fs::write(&module, way).unwrap();
    git(folder, &["init", "-q"]);
    let [main, other] = [&path, &module].map(|path| path.to_str().unwrap());
    let all = format!("commit it, or name each file that may change: `nozomi fix {main} {other}`\n");
    let (is_good, _, err) = nozomi(&["fix", main]);
    assert!(!is_good && err.contains("way.nz` isn't committed yet") && err.ends_with(&all), "{err}");
    assert_eq!(std::fs::read_to_string(&module).unwrap(), way);

    git(folder, &["commit", "-q", "--allow-empty", "-m", "start"]);
    let (is_good, _, err) = nozomi(&["fix", main]);
    assert!(!is_good && err.contains("way.nz` has changes that aren't committed") && err.ends_with(&all), "{err}");
    assert_eq!(std::fs::read_to_string(&module).unwrap(), way);

    // What it says to type does it, once for each file.
    for named in [[main, other], [other, main]] {
        std::fs::write(&module, way).unwrap();
        let (is_good, out, err) = nozomi(&["fix", named[0], named[1]]);
        assert!(is_good && out.matches("fixed ").count() == 1 && err.is_empty(), "{out}{err}");
        assert_eq!(std::fs::read_to_string(&module).unwrap(), way.replace("return ", ""));
    }

    std::fs::write(&module, way).unwrap();

    git(folder, &["add", "-A"]);
    git(folder, &["commit", "-q", "-m", "all"]);
    assert!(nozomi(&["fix", path.to_str().unwrap()]).0);
    assert_eq!(std::fs::read_to_string(&module).unwrap(), way.replace("return ", ""));
}

/// The repository of somebody else names programs in all the ways that Git knows for a question
/// about a file. Each one would leave a mark.
#[cfg(unix)]
#[test]
fn nothing_runs_that_a_repository_names() {
    use std::os::unix::fs::PermissionsExt;

    // It asks about the files that nobody named: here a module.
    let source = "let go () =\n  let mut a = 1i64\n  print a\n";
    let main = file("named", "mod Way\n\nlet main () = Way.go\n");
    let folder = main.parent().unwrap();
    let path = folder.join("way.nz");
    std::fs::write(&path, source).unwrap();
    let marks = for_test("fixes-named-marks");
    let program = |name: &str, rest: &str| {
        let place = marks.join(format!("{name}.sh"));
        std::fs::write(&place, format!("#!/bin/sh\ntouch '{}/{name}'\n{rest}\n", marks.display())).unwrap();
        std::fs::set_permissions(&place, std::fs::Permissions::from_mode(0o755)).unwrap();
        place.display().to_string()
    };
    let git = |args: &[&str]| {
        let name = ["-c", "user.name=a", "-c", "user.email=a@example.org"];
        let out = Command::new("git").args(name).args(args).current_dir(folder).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let marked = || -> Vec<String> {
        let files = std::fs::read_dir(&marks).unwrap().map(|f| f.unwrap().path());
        let mut found: Vec<PathBuf> = files.filter(|f| f.extension().is_none()).collect();
        found.iter().for_each(|f| std::fs::remove_file(f).unwrap());
        found.sort();
        found.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect()
    };

    git(&["init", "-q"]);
    std::fs::write(folder.join(".gitignore"), "ignored.nz\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "start"]);
    git(&["config", "core.fsmonitor", &program("monitor", "")]);
    git(&["config", "filter.own.clean", &program("filter", "cat")]);
    std::fs::write(folder.join(".git/info/attributes"), "*.nz filter=own\n").unwrap();
    std::fs::create_dir_all(folder.join(".git/hooks")).unwrap();
    std::fs::copy(program("hook", ""), folder.join(".git/hooks/post-index-change")).unwrap();

    // `git status` itself runs them, so the marks would be there.
    std::fs::write(&path, source).unwrap();
    git(&["status", "--porcelain"]);
    assert_eq!(marked(), ["filter", "hook", "monitor"]);

    std::fs::write(&path, source).unwrap();
    let (is_good, _, err) = nozomi(&["fix", main.to_str().unwrap()]);
    assert!(is_good, "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source.replace("mut ", ""));
    let (is_good, _, err) = nozomi(&["fix", main.to_str().unwrap()]);
    assert!(!is_good && err.contains("has changes that aren't committed"), "{err}");

    // An ignored file has no commit to go back to, and isn't meant to have one.
    let other = folder.join("other.nz");
    std::fs::write(&other, "mod Ignored\n\nlet main () = Ignored.go\n").unwrap();
    std::fs::write(folder.join("ignored.nz"), source).unwrap();
    let (is_good, _, err) = nozomi(&["fix", other.to_str().unwrap()]);
    assert!(is_good, "{err}");

    let new = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(["new", "shop"]).current_dir(folder).output().unwrap();
    assert!(new.status.success(), "{}", String::from_utf8_lossy(&new.stderr));
    assert_eq!(marked(), [""; 0]);

    // A file that only another repository has is fetched with a program of that one's choice.
    let text = git(&["rev-parse", "HEAD:way.nz"]);
    std::fs::remove_file(folder.join(".git/objects").join(&text[..2]).join(&text[2..])).unwrap();
    git(&["config", "remote.origin.url", folder.to_str().unwrap()]);
    git(&["config", "remote.origin.uploadpack", &program("fetch", "")]);
    git(&["config", "remote.origin.promisor", "true"]);
    git(&["config", "core.repositoryFormatVersion", "1"]);
    git(&["config", "extensions.partialClone", "origin"]);
    let asked = Command::new("git").args(["cat-file", "blob", &text]).current_dir(folder).output().unwrap();
    assert!(!asked.status.success());
    assert!(marked().contains(&"fetch".to_string()));
    let (is_good, _, err) = nozomi(&["fix", main.to_str().unwrap()]);
    assert!(!is_good, "{err}");
    assert_eq!(marked(), [""; 0]);
}

/// The codes that need several files, a Rust crate, Miri or a mistake in the
/// compiler, so their pages have no program that `check` can try.
const WITHOUT_EXAMPLE: [&str; 18] = [
    "backend",
    "blocking-wait",
    "interface-mismatch",
    "memory-leak",
    "missing-module",
    "no-main",
    "non-canonical",
    "not-for-c",
    "not-for-rust",
    "package",
    "private",
    "rust-crate",
    "statement-in-module",
    "stopped-without-error",
    "undefined-behaviour",
    "unsupported",
    "unused-use",
    "wait-in-handler",
];

/// The first program on a page has its error, and the second has none.
#[test]
fn the_examples_on_the_pages_are_true() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("explain");

    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let code = path.file_stem().unwrap().to_str().unwrap();
        let (is_good, page, _) = nozomi(&["explain", code]);
        assert!(is_good, "`nozomi explain {code}` doesn't know its page");

        if WITHOUT_EXAMPLE.contains(&code) {
            continue;
        }

        let examples: Vec<&str> =
            page.split("```nozomi\n").skip(1).map(|e| e.split_once("```").expect("the end").0).collect();
        assert!(!examples.is_empty(), "{code} has no example");

        for (i, example) in examples.iter().enumerate() {
            let program = file(code, example);
            let (_, _, err) = nozomi(&["lint", "--pedantic", "--canonical", program.to_str().unwrap()]);
            let errors: Vec<&str> =
                err.lines().filter(|l| l.starts_with("error[") || l.starts_with("warning[")).collect();
            let is_right =
                if i == 0 { errors.iter().all(|e| e.contains(code)) && !errors.is_empty() } else { err.is_empty() };
            assert!(is_right, "example {i} of {code}:\n{err}");
        }
    }
}

/// Every error that a test expects has a page.
#[test]
fn every_error_has_a_page() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let (_, pages, _) = nozomi(&["explain"]);

    for folder in ["type-errors", "ownership-errors", "module-errors", "rust-crates", "unsafe-errors"] {
        let mut left = vec![tests.join(folder)];

        while let Some(path) = left.pop() {
            if path.is_dir() {
                left.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            } else if path.extension().is_some_and(|e| e == "expect") {
                for part in std::fs::read_to_string(&path).unwrap().split("error[").skip(1) {
                    let code = part.split(']').next().unwrap();
                    assert!(pages.lines().any(|l| l.trim() == code), "`{code}` has no page");
                }
            }
        }
    }
}

#[test]
fn explain_last_shows_the_users_own_code() {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("explain-last");
    std::fs::create_dir_all(&home).unwrap();
    let run = |args: &[&str]| {
        let mut nozomi = Command::new(env!("CARGO_BIN_EXE_nozomi"));

        for var in ["HOME", "XDG_CACHE_HOME", "LOCALAPPDATA"] {
            nozomi.env(var, &home);
        }

        String::from_utf8(nozomi.args(args).output().unwrap().stdout).unwrap()
    };
    run(&["check", concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/nonex.nz")]);
    let page = run(&["explain", "--last"]);
    assert!(page.starts_with("error[non-exhaustive]"), "{page}");
    assert!(page.contains("7 |   match s with") && page.contains("\n# non-exhaustive\n"), "{page}");
}

/// The fix adds a `use` for each specialized collection, below the
/// comment that heads the file and before the `use` lines it has.
#[test]
fn fix_adds_each_missing_use() {
    let body = "\
let main () =
  let mut heap: Heap<u32> = Heap.new
  heap.push 1
  let queue: Deque<u32> = Deque.new
  let list: List<u32> = List.new
  let block: Block<u32> = Block.new 1
  let map: SortedMap<u32, u32> = SortedMap.new
  print \"#{heap.len} #{queue.len} #{list.len} #{block.len} #{map.len}\"
";
    for had in ["//! Counts.\n\n", "//! Counts.\n\nuse Nozomi.Heap\n\n"] {
        let path = file("missing-use", &format!("{had}{body}"));
        let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good, "{err}");
        let fixed = std::fs::read_to_string(&path).unwrap();
        assert!(fixed.starts_with("//! Counts.\n\nuse Nozomi."), "{fixed}");

        for name in ["Heap", "Deque", "List", "Block", "SortedMap"] {
            assert_eq!(fixed.matches(&format!("use Nozomi.{name}\n")).count(), 1, "{fixed}");
        }

        let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(is_good, "{err}");
    }
}

/// A module is checked as part of its program, and each is fixed on its own,
/// though the other still lacks its `use`.
#[test]
fn fix_adds_a_use_to_a_module() {
    let main = "mod UseOne\nmod UseTwo\n\nlet main () = print \"#{UseOne.count} #{UseTwo.count}\"\n";
    let main_path = file("use-modules", main);
    let folder = main_path.parent().unwrap();
    let module = |name: &str, ty: &str| {
        let path = folder.join(name);
        let text = format!("/// Counts.\nlet count () : usize =\n  let q: {ty}<u32> = {ty}.new\n  q.len\n");
        std::fs::write(&path, text).unwrap();
        path
    };
    let modules = [(module("use_one.nz", "Deque"), "Deque"), (module("use_two.nz", "List"), "List")];

    for (path, ty) in &modules {
        let (_, out, err) = nozomi(&["fix", path.to_str().unwrap(), "--allow-dirty"]);
        assert_eq!(out.lines().count(), 1, "{out}{err}");
        let fixed = std::fs::read_to_string(path).unwrap();
        assert!(fixed.starts_with(&format!("use Nozomi.{ty}\n\n/// Counts.\n")), "{fixed}");
    }

    let (is_good, _, err) = nozomi(&["check", main_path.to_str().unwrap()]);
    assert!(is_good, "{err}");
}

#[test]
fn a_spec_with_a_hash_is_one_of_rust() {
    let program = |spec: &str| format!("let main () =\n  let xs = [1u32, 2]\n  print \"#{{xs{spec}}}\"\n");
    assert_eq!(fixed("spec-of-rust", &program(":#?")), program(":?"));
    assert!(shown("spec-of-rust", &program(":#")).contains("= help: leave it out. For an `Error` of `anyhow`, "));
}

/// With the main file, all modules are fixed. One that is called `List` comes
/// before the `List` of the library.
#[test]
fn fix_goes_through_the_whole_program() {
    let main = "mod Count\nmod List\n\nlet main () = print (Count.count + List.size)\n";
    let main_path = file("fix-program", main);
    let folder = main_path.parent().unwrap();
    let list = "let size () : usize = 2\n";
    std::fs::write(folder.join("list.nz"), list).unwrap();
    let count = "let count () : usize =\n  let d: Deque<u32> = Deque.new\n  let size = List.size\n  d.len + size\n";
    std::fs::write(folder.join("count.nz"), count).unwrap();
    let (is_good, out, err) = nozomi(&["fix", main_path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    assert_eq!(out.lines().count(), 2, "{out}");
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
    assert!(read("count.nz").contains("use Nozomi.Deque\n") && read("count.nz").contains("use Crate.List\n"));
    assert_eq!(read("list.nz"), list);
    assert_eq!(std::fs::read_to_string(&main_path).unwrap(), main);
}

/// `next` used to skip a round, as `continue` does now.
#[test]
fn fix_writes_continue_for_next_only_where_it_is_certain() {
    let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors/");
    let source = std::fs::read_to_string(format!("{tests}old-next.nz")).unwrap();
    let path = file("next", &source);
    let (_, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert_eq!(out.lines().count(), 6, "{out}{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert_eq!(fixed.matches("continue").count(), 7, "{fixed}");
    assert!(fixed.contains("for n in 0..next\n    next if n == 1\n"), "{fixed}");
    assert!(fixed.contains("  next if done\n"), "{fixed}");

    // Where `next` names something, or could be a value, nothing is changed.
    let kept = "let main () =\n  for n in 0..3\n    let x: u32 = next + n\n    print x\n";
    let path = file("operand", kept);
    let (is_good, _, _) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(!is_good);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), kept);
}

/// Integers have no `wrapping_add`, only `+%`. The fix keeps the meaning.
#[test]
fn a_wrapping_method_of_an_integer_becomes_the_operator() {
    let program = |lines: &str| format!("let main () =\n  let a: u8 = 200\n  let b: u8 = 100\n{lines}\n");

    for (old, new) in [
        ("  print (a.wrapping_add b)", "  print (a +% b)"),
        ("  print a.wrapping_sub(b)", "  print (a -% b)"),
        ("  let c = a.wrapping_mul 3\n  print c", "  let c = a *% 3\n  print c"),
        ("  let c = 2 * a.wrapping_add b\n  print c", "  let c = 2 * (a +% b)\n  print c"),
        ("  let c = a.wrapping_add(b + 1)\n  print c", "  let c = a +% (b + 1)\n  print c"),
        ("  let c = a.wrapping_add(b).wrapping_mul(b)\n  print c", "  let c = (a +% b) *% b\n  print c"),
        ("  if a.wrapping_add b == 0 then print a", "  if (a +% b) == 0 then print a"),
        (
            "  let c = [a.wrapping_add b, (a.wrapping_sub b)]\n  print c.len",
            "  let c = [a +% b, (a -% b)]\n  print c.len",
        ),
    ] {
        let path = file("wrapping", &program(old));
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good, "{old}: {out}{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), program(new), "{old}");
    }
}

/// The two sides must be integers of one type, and a program's own method stays.
#[test]
fn another_wrapping_method_has_no_fix() {
    for text in [
        "let main () =\n  let a: u8 = 200\n  let b: u16 = 100\n  print (a.wrapping_add b)\n",
        "let main () =\n  let a: f64 = 1.0\n  print (a.wrapping_add 2.0)\n",
        "let main () =\n  let a: u8 = 1\n  print (a.wrapping_add \"b\")\n",
    ] {
        let path = file("no-wrapping", text);
        nozomi(&["fix", path.to_str().unwrap()]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    let own = "struct X\n  n: u8\n\nimpl X\n  let wrapping_add &self x = self.n + x\n\nlet main () =\n  let a = X { n: 1 }\n  print (a.wrapping_add 2)\n";
    let path = file("own-wrapping", own);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), own);
}

#[test]
fn fix_removes_only_the_names_that_nothing_uses() {
    let main = "use Nozomi.{Block, Deque, Heap, List}\nuse Nozomi.Texts.*\n\nlet main () =\n  let d: Deque<u32> = Deque.new\n  let l: List<u32> = List.new\n  print (d.len + l.len)\n";
    let path = file("fix-several-names", main);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    assert_eq!(out.lines().count(), 3, "{out}");
    let fixed = std::fs::read_to_string(path).unwrap();
    assert!(fixed.starts_with("use Nozomi.{Deque, List}\n\nlet main"), "{fixed}");
}

#[test]
fn fix_makes_a_function_of_main() {
    let cases = [
        ("value", "let main =", "let main () ="),
        ("typed", "let main: () =", "let main () : () ="),
        ("mut", "let mut main =", "let main () ="),
    ];

    for (name, before, after) in cases {
        let path = file(&format!("fix-main-{name}"), &format!("{before}\n  print \"hi\"\n"));
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good, "{out}{err}");
        let fixed = std::fs::read_to_string(&path).unwrap();
        assert_eq!(fixed, format!("{after}\n  print \"hi\"\n"));
        let (is_good, out, err) = nozomi(&["run", path.to_str().unwrap()]);
        assert!(is_good && out == "hi\n" && err.is_empty(), "{out}{err}");
    }

    // Its value would be lost, so that is for a person.
    let text = "let main = \"hi\"\n";
    let path = file("fix-main-text", text);
    let (_, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(err.contains("+ let main () = \"hi\""), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
}

/// Where a text or a character can stand, a written one is a text.
#[test]
fn fix_writes_a_character_as_a_text() {
    let program = |of: [&str; 6]| {
        let calls: String = of.iter().map(|c| format!("  print (text.contains {c})\n")).collect();
        format!("let main () =\n  let text = \"a,b\"\n  print (['a'].contains 'a')\n{calls}")
    };

    let path = file("fix-char", &program(["','", "'\"'", "'\\''", "'\\n'", "'\\u{0}'", "'é'"]));
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert_eq!(fixed, program(["\",\"", "\"\\\"\"", "\"'\"", "\"\\n\"", "\"\\0\"", "\"é\""]));
    let (is_good, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert!(is_good && out == "true\ntrue\nfalse\nfalse\nfalse\nfalse\nfalse\n", "{out}{err}");
}

#[test]
fn fix_leaves_out_the_equals_after_a_type() {
    let text = "\
enum Block =
  | Empty
  | Full i32

struct Point =
  x: i32

trait Shape =
  val area : &self -> i32

impl Shape for Point =
  let area &self = self.x

let main () =
  let block: Block = .Full 2
  let area = Point { x: 3 } |> .area
  match block with
    | .Empty -> print area
    | .Full n -> print (n + area)
";
    let path = file("equals", text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    assert!(out.contains("a line with `enum` has no `=` at its end"), "{out}");
    let expected = ["Block", "Point", "Shape"]
        .iter()
        .fold(text.to_string(), |text, name| text.replace(&format!("{name} =\n"), &format!("{name}\n")));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);

    let path = file("equals_in_a_line", "enum Way = | Up | Down\n\nlet main () = ()\n");
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(err.contains("put what comes next on lines of its own below") && err.contains("1 error"), "{err}");
}

#[test]
fn fix_puts_an_if_that_is_returned_in_parentheses() {
    let text = "\
let pick (n: i32) : i32 =
  return 0 if n == 0
  return if n > 1 then 1 else if n > 0 then 2 else 3

let first (names: &Vector<String>) : usize =
  return if let Some name = names.first then name.len else 0

let main () = print \"#{pick 3} #{first []}\"
";
    let path = file("return_if", text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    assert!(out.contains("an `if` behind `return` is a condition, and not its value"), "{out}");
    // The last `return` of a function is left out too.
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert!(fixed.contains("  (if n > 1 then 1 else if n > 0 then 2 else 3)\n"), "{fixed}");
    assert!(fixed.contains("  (if let Some name = names.first then name.len else 0)\n"), "{fixed}");

    // Here the `then` belongs to the condition.
    let path =
        file("return_if_condition", "let main () =\n  return if (if 'a' < 'b' then true else false)\n  print 'c'\n");
    assert_eq!(nozomi(&["run", path.to_str().unwrap()]), (true, String::new(), String::new()));
}

#[test]
fn a_wrong_format_says_which_there_are() {
    for (spec, help) in [
        ("k", "there can be a width (`8`, `<8`, `>8`, `^8` or `08`)"),
        (".2f", "then places after the point (`.2`)"),
        ("02B", "then `x` or `X` for hexadecimal"),
    ] {
        let path = file("format", &format!("let main () =\n  let n: u8 = 200\n  print \"#{{n:{spec}}}\"\n"));
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(err.contains(&format!("`{spec}` is not a format spec")) && err.contains(help), "{err}");
    }
}

#[test]
fn a_borrow_where_a_value_is_needed_loses_its_sign() {
    let text = "let take (s: String) = print s

let main () =
  let words = [\"a\", \"b\"]
  let word = \"abc\"
  take &word
  take &word.clone
  take (&words[0])
  print \"#{word} #{words.len}\"
";
    let path = file("signs", text);
    let (_, _, said) = nozomi(&["fix", path.to_str().unwrap()]);
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert!(fixed.contains("  take word.clone\n  take word.clone\n  take words[0].clone\n"), "{fixed}{said}");
    assert!(nozomi(&["check", path.to_str().unwrap()]).0);
}

#[test]
fn a_step_that_takes_an_option_gets_a_copy_before_it() {
    let text = "struct Page
  title: String?

impl Page
  let name &self : String = self.title |> .unwrap_or \"none\"

let main () = print (Page { title: None }).name
";
    let path = file("steps", text);
    let (_, _, said) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(said.contains("+   let name &self : String = self.title |> .clone |> .unwrap_or \"none\""), "{said}");
}

/// Behind an open `fun`, a `|>` would belong to the `fun`.
#[test]
fn a_copy_after_a_closure_puts_it_in_parentheses() {
    let text = "struct Page
  title: String?
  words: Vector<String>

impl Page
  let name &self : String? = self.title.map fun t -> t
  let all &self : Vector<String> =
    self.words.filter fun w ->
      let long = w.len > 1
      long && w != \"no\"

let pick (words: &Vector<String>) (is_first: bool) : Vector<String> =
  if is_first then words.take 1 else words.skip 1

let main () =
  let names = [\"a\", \"bcd\", \"no\"]
  let all: Vector<String?> = names.map fun n -> Some &n
  let some: Vector<String>? = Some (names.filter fun n -> n.len > 1)
  let long: Vector<String> = names.filter fun n -> n.len > 1 && n != \"fun\"
  let page = Page { title: Some \"x\", words: names.clone }
  print \"#{all:?} #{some:?} #{long:?} #{page.name:?} #{page.all:?} #{pick names true:?}\"
";
    let path = file("open_fun", text);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{err}");
    let mut fixed = text.to_string();

    for (old, new) in [
        ("map fun t -> t", "map (fun t -> t) |> .map .clone"),
        ("filter fun w ->", "filter (fun w ->"),
        ("long && w != \"no\"", "long && w != \"no\") |> .map .clone"),
        ("words.take 1", "words.take 1 |> .map .clone"),
        ("words.skip 1", "words.skip 1 |> .map .clone"),
        ("fun n -> Some &n", "(fun n -> Some &n) |> .map fun a -> a.map .clone"),
        ("filter fun n -> n.len > 1)", "filter (fun n -> n.len > 1) |> .map .clone)"),
        ("fun n -> n.len > 1 && n != \"fun\"", "(fun n -> n.len > 1 && n != \"fun\") |> .map .clone"),
    ] {
        assert!(fixed.contains(old), "{old}");
        fixed = fixed.replace(old, new);
    }

    assert_eq!(std::fs::read_to_string(&path).unwrap(), fixed);
    let printed = "[Some \"a\", Some \"bcd\", Some \"no\"] Some [\"bcd\", \"no\"] [\"bcd\", \"no\"] Some \"x\" [\"bcd\"] [\"a\"]\n";
    assert_eq!(nozomi(&["run", path.to_str().unwrap()]).1, printed);
}

/// `len` borrows all of a SortedMap, and its `val` line can't be changed by the user.
#[test]
fn a_hint_never_changes_the_library() {
    let text = "\
use Nozomi.SortedMap

let main () =
  let mut counts: SortedMap<String, String> = SortedMap.new
  for mut (_, name) in counts
    name.push '!'
    print counts.len
    name.push '?'
";
    let (_, _, err) = nozomi(&["check", file("library_hint", text).to_str().unwrap()]);
    assert!(err.contains("`counts` is still borrowed"), "{err}");
    assert!(err.contains("= help: do this before the loop, or after it"), "{err}");
    assert!(!err.contains("val"), "{err}");
}

/// Each of these has one fix, and the program does what it says after that.
#[test]
fn fix_solves_what_an_order_book_ran_into() {
    let text = "\
struct Book
  queues: Vector<Vector<u32>>

impl Book
  let each &self (f: &mut (u32 -> ())) =
    for x in self.queues[0]
      f x

let same (b: &Book) : &Book = &b

let size (text: &String) : Result<u64, String> =
  let at = try text.parse |> .map_err fun _ -> \"no number\"
  Ok (bit at)

let bit (at: u32) : u64 = 1 << (at % 64)

let main () =
  let book = Book { queues: [[1, 2], [3]] }
  let (mut sum, mut last): (u32, u32) = (0, 0)
  book.each fun x -> sum += x
  if sum > 0 then book.each (fun x -> last = x)
  let i: usize = 1
  let three = same book |> .queues[i][0]
  print \"#{sum} #{last} #{three} #{size \"3\":?} #{size \"x\":?}\"
";
    let expected = "\
struct Book
  queues: Vector<Vector<u32>>

impl Book
  let each &self (f: &mut (u32 -> ())) =
    for x in self.queues[0]
      f x

let same (b: &Book) : &Book = &b

let size (text: &String) : Result<u64, String> =
  let at = try (text.parse |> .map_err fun _ -> \"no number\")
  Ok (bit at)

let bit (at: u32) : u64 = 1 << u64.from (at % 64)

let main () =
  let book = Book { queues: [[1, 2], [3]] }
  let (mut sum, mut last): (u32, u32) = (0, 0)
  book.each fun x ->
    sum += x
  if sum > 0 then book.each (fun x ->
    last = x)
  let i: usize = 1
  let three = (same book).queues[i][0]
  print \"#{sum} #{last} #{three} #{size \"3\":?} #{size \"x\":?}\"
";
    let path = file("order_book", text);
    let (_, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected, "{err}");
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "3 2 3 Ok 8 Err \"no number\"\n", "{err}");
}

/// `nozomi fix` asks nobody, so each edit that it makes solves its problem and brings no other,
/// and a program that ran before prints the same.
#[test]
fn every_safe_fix_solves_its_problem_and_changes_nothing_else() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let in_folder = |folder: &str| std::fs::read_dir(tests.join(folder)).unwrap().map(|f| f.unwrap().path());
    let mut files: Vec<_> = ["type-errors", "ownership-errors", "lints"].into_iter().flat_map(in_folder).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "nz"));
    files.sort();

    let results = side_by_side(&files, |file| try_safe_fixes(file.to_str().unwrap()));
    let tried: usize = results.iter().map(|(count, _)| count).sum();
    let wrong: Vec<String> = results.into_iter().flat_map(|(_, problems)| problems).collect();
    assert!(tried > 200, "only {tried} fixes were tried");
    assert!(wrong.is_empty(), "{} of {tried} safe fixes are wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// How many safe fixes a program has, and what is wrong with them.
fn try_safe_fixes(path: &str) -> (usize, Vec<String>) {
    let source = std::fs::read_to_string(path).unwrap();
    let (is_good, problems, sources) = problems_of(path, &source);
    let mut wrong = Vec::new();
    let mut tried = 0;
    let mut printed = None;

    for problem in &problems {
        let Some(fixed) = with_safe_fix(path, &source, problem, &sources) else { continue };
        tried += 1;
        let (mut is_good_now, mut left, sources) = problems_of(path, &fixed);

        // `&mut n` needs a `let mut n`, which is a safe fix of its own.
        if problem.code == "missing-mut-borrow" {
            let next = left.iter().filter(|e| e.code == "not-mutable");

            if let Some(both) = next.filter_map(|e| with_safe_fix(path, &fixed, e, &sources)).next() {
                (is_good_now, left, _) = problems_of(path, &both);
            }
        }

        let place = format!("{path}: {}: {}", problem.code, problem.message);

        if is_good && !is_good_now || is_good == is_good_now && left.len() >= problems.len() {
            let left: String = left.iter().map(|e| format!("\n    {}: {}", e.code, e.message)).collect();
            wrong.push(format!("{place}{left}"));
        } else if is_good && *printed.get_or_insert_with(|| output(path, &source)) != output(path, &fixed) {
            wrong.push(format!("{place}\n    it prints something else"));
        }
    }

    (tried, wrong)
}

/// Is it without errors? Then these are its warnings.
fn problems_of(path: &str, text: &str) -> (bool, Vec<CheckError>, Sources) {
    match check(path, text) {
        Ok((warnings, sources)) => (true, warnings, sources),
        Err(BuildError::Program(errors, sources)) => (false, errors, sources),
        Err(BuildError::Tool(e) | BuildError::Elsewhere(e)) => panic!("{path}: {e}"),
    }
}

fn with_safe_fix(path: &str, text: &str, problem: &CheckError, sources: &Sources) -> Option<String> {
    let fix = problem.fix.as_ref().filter(|f| f.applies == Applies::Machine && !f.edits.is_empty())?;
    let mut text = text.to_string();

    for edit in fix.edits.iter().rev() {
        let (file, _, at) = sources.locate(&edit.span);

        if file != path {
            return None;
        }

        text.replace_range(at, &edit.new);
    }

    Some(text)
}

fn output(path: &str, text: &str) -> String {
    let checked = check_to_run(path, text, false).unwrap_or_else(|_| panic!("{path} has errors"));
    let (result, out) = run_checked(&checked.file, Vec::new(), Output::Capture(String::new()), checked.facts);
    let Output::Capture(out) = out else { unreachable!() };
    format!("{out}{:?}", result.map_err(|e| e.msg))
}

/// Where a type with a borrow is written, a copy is no value for it. The edit can change the type
/// of a variable, and there is no edit for a field that is declared somewhere else.
#[test]
fn a_copy_that_needs_another_type_is_for_someone_to_decide() {
    let program = |line: &str| {
        format!(
            "struct Kept\n  all: Vector<&String>\n\nenum Shown\n  | Words (Vector<&String>)\n  | One {{ word: &String }}\n\n\
             struct Any<T>\n  all: T\n\nlet main () =\n  let mut text = \"a b\"\n  let mut one = \"c\".trim\n  {line}\n  \
             text.push_str \"c\"\n  print \"#{{one}} #{{(&kept, 1u32).1}}\"\n"
        )
    };

    for (line, applies) in [
        ("let kept = text.words", "machine"),
        ("let kept = Any { all: text.words }", "machine"),
        ("let kept: Vector<&String> = text.words", "maybe"),
        ("let kept: &String = text.trim", "maybe"),
        ("let kept = Kept { all: text.words }", ""),
        ("let kept = Shown.Words text.words", ""),
        ("let kept = Shown.One { word: text.trim }", ""),
        ("let kept = 1u32\n  one = text.trim", "maybe"),
    ] {
        let path = file("typed", &program(line));
        let (_, out, _) = nozomi(&["check", "--json", path.to_str().unwrap()]);
        let found = out.lines().find(|l| l.contains("\"code\":\"borrow-conflict\"")).expect(line);
        let edit = found.split_once("\"applies\":\"").map_or("", |(_, rest)| rest.split_once('"').unwrap().0);
        assert_eq!(edit, applies, "{line}: {out}");
        assert!(found.contains("\"help\":\"copy the part"), "{line}: {out}");
    }
}

/// `for mut n in numbers` would change the numbers, and `numbers` may not even be `mut`.
#[test]
fn a_copy_of_an_item_has_no_safe_fix() {
    let program = "let main () =\n  let numbers: Vector<u32> = [1, 2]\n  for n in numbers\n    n += 1\n    print n\n";
    let path = file("item-copy", program);
    let (_, out, _) = nozomi(&["check", "--json", path.to_str().unwrap()]);
    assert!(out.contains("`n` can't be changed") && !out.contains("\"fix\""), "{out}");
}

/// The whole program after `nozomi fix`, which solves all of its errors.
fn fixed(name: &str, program: &str) -> String {
    let path = file(name, program);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    let now = std::fs::read_to_string(&path).unwrap();
    assert!(is_good, "{err}\n{now}");
    now
}

#[test]
fn a_fix_keeps_the_brackets_that_a_call_needs() {
    const START: &str = "\
struct Point
  x: u32
  y: u32

impl Point
  let new (x: u32) (y: u32) = Self { x, y }
  let sum &self (more: u32) (n: u32) : u32 = self.x + self.y + more + n

let two (a: u32) (b: u32) = a + b

let main () =
  let p = Point.new 1 2
";
    let lines = [
        ("let n = \"a b\".split(' ').len\n  print n", "let n = (\"a b\".split \" \").len\n  print n"),
        ("print two(1, 2)", "print (two 1 2)"),
        ("print (two(1, 2))", "print (two 1 2)"),
        ("print (two (1, 2))", "print (two 1 2)"),
        ("print (two(1 + 2, two(3, 4)))", "print (two (1 + 2) (two 3 4))"),
        ("print p.sum(1, 2)", "print (p.sum 1 2)"),
        ("print (p.sum(1, 2) + 3)", "print (p.sum 1 2 + 3)"),
        ("let q = Point.new(3, 4)\n  print q.x", "let q = Point.new 3 4\n  print q.x"),
        ("for q in [Point.new(3, 4)]\n    print (p.x + q.x)", "for q in [Point.new 3 4]\n    print (p.x + q.x)"),
    ];
    let program = |line: &str| format!("{START}  print p.y\n  {line}\n");

    for (wrong, right) in lines {
        assert_eq!(fixed("brackets", &program(wrong)), program(right), "{wrong}");
    }
}

/// One of them leaves a warning with the same words behind, and another place has them too.
#[test]
fn copies_of_a_copy_are_gone_at_once() {
    let program = "\
let twice (n: u32) = n.clone.clone + 1

let main () =
  let small: u32 = 7
  let text = \"a\"
  print \"#{twice small.clone} #{small.clone.clone.clone:x} #{text.clone.clone}\"
  let last = text.clone.clone
  print last
";
    let right = "\
let twice (n: u32) = n + 1

let main () =
  let small: u32 = 7
  let text = \"a\"
  print \"#{twice small} #{small:x} #{text.clone.clone}\"
  let last = text
  print last
";
    assert_eq!(fixed("copies", program), right);
}

#[test]
fn words_with_no_use_are_left_out() {
    for (wrong, right) in [
        ("let mut mut n = 1u32\n  n += 1\n  print n", "let mut n = 1u32\n  n += 1\n  print n"),
        ("for mut mut n in [1u32]\n    n += 1\n    print n", "for mut n in [1u32]\n    n += 1\n    print n"),
        (
            "let At { mut x: n } = At { x: 1 }\n  n += 1\n  print n",
            "let At { x: mut n } = At { x: 1 }\n  n += 1\n  print n",
        ),
        ("let f = fun () () -> 1u32\n  print (f ())", "let f = fun () -> 1u32\n  print (f ())"),
        ("let n: u32<> = 1\n  print n", "let n: u32 = 1\n  print n"),
    ] {
        let program = |body: &str| format!("struct At\n  x: u32\n\nlet main () =\n  {body}\n");
        assert_eq!(fixed("no-use", &program(wrong)), program(right), "{wrong}");
    }
}

#[test]
fn the_borrow_goes_after_dyn() {
    let wrong = "\
trait Shape
  val area : &self -> u32
  val grow : &mut self -> ()

struct Square
  side: u32

impl Shape for Square
  let area &self = self.side * self.side

  let grow &mut self =
    self.side += 1

let run (shape: &mut dyn Shape) = shape.grow
let hear (shape: &dyn Shape) (times: u32) = print (shape.area * times)
let total (shapes: &[&dyn Shape]) = (shapes.map (fun shape -> shape.area)).sum

let main () =
  let mut c = Square { side: 2 }
  run (&mut dyn c)
  hear (&dyn c) 2
  hear (&dyn &c) 3
  print (total [&dyn c, &dyn (Square { side: 4 })])
";
    let right = wrong
        .replace("(&mut dyn c)", "(dyn &mut c)")
        .replace("&dyn c", "dyn &c")
        .replace("&dyn &c", "dyn &c")
        .replace("&dyn (Square", "dyn &(Square");
    assert_eq!(fixed("dyn", wrong), right);
}

#[test]
fn a_comment_below_a_change_leaves_its_edit() {
    let wrong = "\
struct Count
  n: u32

impl Count
  let up &mut self = self.n += 1

  // What it is now.
  let get &self = self.n

let main () =
  let mut count = Count { n: 1 }
  count.up
  print count.get
";
    let right = wrong.replace("&mut self = self.n", "&mut self =\n    self.n");
    assert_eq!(fixed("change-above-a-comment", wrong), right);
}

#[test]
fn the_interface_of_a_module_is_fixed_too() {
    let main = file("interfaces", "mod Shop\n\nlet main () = print (Shop.count [1])\n");
    let folder = main.parent().unwrap();
    let (module, interface) = (folder.join("shop.nz"), folder.join("shop.nzi"));
    std::fs::write(&module, "use Nozomi.Deque\n\nlet count (xs: &Vector<u32>) = xs.len\n").unwrap();
    std::fs::write(&interface, "use Nozomi.Deque\n\nval count : &Vector<u32> -> usize\n").unwrap();
    let (is_good, out, err) = nozomi(&["fix", main.to_str().unwrap()]);
    assert!(is_good, "{err}");
    assert_eq!(out.matches("fixed ").count(), 2, "{out}");
    assert_eq!(std::fs::read_to_string(module).unwrap(), "let count (xs: &Vector<u32>) = xs.len\n");
    assert_eq!(std::fs::read_to_string(interface).unwrap(), "val count : &Vector<u32> -> usize\n");
}

#[test]
fn spellings_that_do_nothing_are_left_out() {
    let wrong = "\
struct Pair
  left: u32

impl Pair
  let twice &self () = self.left * 2
  let set &mut self (n: u32) () =
    self.left = n

let take &name = [name]
let length (&mut name: &String) = name.len
let more () (x: u32) = x + 1
let is_none (p: *u8) = p.is_null

let main () =
  let &x = 5u32
  let mut pair = Pair { left: x }
  pair.set 4
  for (i, &n) in [x, pair.twice].enumerate
    print \"#{i} #{more n}\"
  let text = \"tea\"
  print (length text + (take text).len)
  let add = fun &a (& b: u32) () -> a + b
  match Some (add 1 2) with
    | Some &sum -> print sum
    | None -> ()
";
    let right = "\
struct Pair
  left: u32

impl Pair
  let twice &self = self.left * 2
  let set &mut self (n: u32) =
    self.left = n

let take name = [name]
let length (name: &String) = name.len
let more (x: u32) = x + 1
let is_none (p: *const u8) = p.is_null

let main () =
  let x = 5u32
  let mut pair = Pair { left: x }
  pair.set 4
  for (i, n) in [x, pair.twice].enumerate
    print \"#{i} #{more n}\"
  let text = \"tea\"
  print (length text + (take text).len)
  let add = fun a (b: u32) -> a + b
  match Some (add 1 2) with
    | Some sum -> print sum
    | None -> ()
";
    assert_eq!(fixed("idle", wrong), right);
}

/// What takes a borrow off in Rust needs a `.clone` or a `*` of its own here.
#[test]
fn a_pattern_of_rust_gets_what_it_did_there() {
    let wrong = "\
let largest (xs: &[u32]) : u32 =
  let mut best = 0u32
  for &x in xs
    if x > best then best = x
  best

let main () =
  let xs = [3u32, 8]
  let big = xs.filter (fun &&x -> x > 4)
  let mut names: Vector<String> = []
  for &name in &[\"tea\", \"oat\"]
    names.push name
  print \"#{largest xs} #{big.len} #{names.len}\"
";
    let right =
        wrong.replace("for &", "for ").replace("fun &&x", "fun x").replace("names.push name", "names.push name.clone");
    assert_eq!(fixed("patterns-of-rust", wrong), right);
}

/// Each marks the name of the type, and not the whole line of a function.
#[test]
fn an_error_about_a_type_marks_its_name() {
    let program = "\
struct Book
  title: Stringg
  pages: Vector<Pages>

enum Shape
  | Dot Pointt
  | Line { to: Endd }

trait Shown
  val show : &self -> Texxt

impl Shown for Book
  let show &self : Boook = self.title

let many (string: string) (n: Option<int>) : HashMap<String, Missing> =
  let twice = fun (x: Numbr) -> x
  let later: Lter = twice 2
  later

let main () = ()
";
    let path = file("marked", program);
    let (_, errors, sources) = problems_of(path.to_str().unwrap(), program);
    let marked: Vec<String> = errors.iter().map(|e| sources.whole()[e.span.clone()].to_string()).collect();
    let types = [
        "Stringg", "Pages", "Pointt", "Endd", "Texxt", "Boook", "Missing", "HashMap", "string", "int", "Numbr", "Lter",
    ];
    assert_eq!(marked, types, "{errors:?}");
}

/// What somebody who knows Rust writes out of habit.
#[test]
fn a_function_of_a_type_in_rust_has_its_own_way_here() {
    let program = "let main () =\n  print \"#{(u32.parse \"4\"):?}\"\n";
    let help = "`text.parse` reads a number, and the type goes where the value does: \
                `let n: Result<u32, _> = text.parse`";
    assert_shown("parse-of-a-number", program, &[(help, "")]);

    let program =
        "use Nozomi.Time.Duration\n\nlet main () =\n  let wait: Duration = Duration.from_millis 20\n  print wait\n";
    assert_shown("duration-of-rust", program, &[("`Time.millis 5` makes one, after `use Nozomi.Time`", "")]);

    let program = "let main () =\n  let x = Some 3u32\n  print (x.map_or 0 (fun n -> n + 1))\n";
    assert_shown("map-or", program, &[("write `x.map f |> .unwrap_or other`", "")]);
}

#[test]
fn the_error_of_files_is_written_by_fix() {
    let program = "let read (path: &String) : Result<String, Fs.Error> = Fs.read path\n\nlet main () = print (read \"x\" |> .is_ok)\n";
    assert_eq!(fixed("file-error", program), program.replace("Fs.Error", "Io.Error"));
}

#[test]
fn a_type_that_is_wrong_already_is_no_word_of_the_compiler() {
    let program = "let half (n: Numbr) = n\n\nlet main () =\n  let all: String = [half 1]\n  print all\n";
    let path = file("unknown-inside", program);
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(err.contains("found `Vector<_>`") && !err.contains("{error}"), "{err}");
}

/// `squares && bit != 0` as in C, where both are whole numbers.
#[test]
fn bits_before_a_comparison_get_parentheses() {
    let path = file(
        "bits",
        "let main (squares: u64) (bit: u64) (flag: bool) =\n  if squares && bit != 0 then print squares\n  \
         if 0 == squares || bit then print bit\n  if flag && squares && bit > 1 then print bit\n",
    );
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);

    for line in [
        "if (squares && bit) != 0 then print squares",
        "if 0 == (squares || bit) then print bit",
        "if flag && (squares && bit) > 1 then print bit",
    ] {
        assert!(err.contains(&format!("+   {line}\n")), "{line}\n{err}");
    }

    assert!(err.contains("`!=` is calculated before `&&`") && err.contains("3 errors"), "{err}");
}

/// A pattern that leaves fields out gets its `..`, however it is laid out.
#[test]
fn a_pattern_without_all_fields_gets_dots() {
    let program = r##"struct Item
  name: String
  count: u32
  price: u32

enum Shape
  | Box { width: u32, height: u32 }
  | Line u32 u32
  | Dot

let count_of ({ count }: &Item) = count

let width (shape: &Shape) =
  match shape with
    | .Box { width: 1 | 2 } -> 0
    | .Box { width } -> width
    | .Line {} -> 1
    | .Dot -> 0

let main () =
  let item = Item { name: "a", count: 1, price: 2 }
  let { name } = &item
  let Item { price, } = &item
  let Item { } = &item
  let {
    name: word, // the first
    price: (other) // in parentheses
  } = &item
  let {
    price: again,
  } = &item
  for { name: each } in &[item.clone]
    print each
  let counts = [item].map (fun { count } -> count)
  print "#{name} #{price} #{word} #{other} #{again} #{counts:?}"
  print "#{width .Dot} #{count_of &item}"
"##;
    let right = program
        .replace("let count_of ({ count }", "let count_of ({ count, .. }")
        .replace("{ width: 1 | 2 }", "{ width: 1 | 2, .. }")
        .replace("{ width }", "{ width, .. }")
        .replace(".Line {}", ".Line { .. }")
        .replace("{ name }", "{ name, .. }")
        .replace("{ price, }", "{ price, .. }")
        .replace("Item { }", "Item { .. }")
        .replace("(other) // in parentheses\n", "(other), // in parentheses\n    ..\n")
        .replace("price: again,\n", "price: again,\n    ..\n")
        .replace("{ name: each }", "{ name: each, .. }")
        .replace("fun { count }", "fun { count, .. }");

    let path = file("dots", program);
    let (_, _, err) = nozomi(&["fix", "--allow-dirty", path.to_str().unwrap()]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), right, "{err}");
}

/// `6 ^ 3 && 1` keeps its value: 1, and not the 7 of Rust and C.
#[test]
fn xor_beside_other_bits_gets_parentheses() {
    let path = file(
        "xor",
        "let mix a (b: u32) c = a ^ b && c\n\nlet main () =\n  let flag = true ^ false && true\n  \
         print \"#{6 ^ 3 && 1i64} #{1i64 || 6 ^ 3 ^ 2} #{mix 6 3 1} #{flag}\"\n",
    );
    nozomi(&["fix", "--allow-dirty", path.to_str().unwrap()]);

    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "let mix a (b: u32) c = (a ^ b) && c\n\nlet main () =\n  let flag = true ^ false && true\n  \
         print \"#{(6 ^ 3) && 1i64} #{1i64 || (6 ^ 3 ^ 2)} #{mix 6 3 1} #{flag}\"\n"
    );
    assert_eq!(nozomi(&["run", path.to_str().unwrap()]).1, "1 7 1 true\n");
}

/// `sqrt x` and `Math.sqrt x`: a number has them as methods here.
#[test]
fn a_function_of_other_languages_becomes_a_method() {
    let program = |line: &str| {
        format!(
            "let half (x: f64) = x / 2.0\n\nlet main () =\n  let x = 2.0\n  let y = 1.5\n  let n = 3i64\n  \
             print (half x + y + f64.from n)\n  {line}\n"
        )
    };

    for (wrong, right) in [
        ("print (sqrt 2.0)", "print 2.0.sqrt"),
        ("print (Math.sqrt x)", "print x.sqrt"),
        ("print sqrt(2.0)", "print 2.0.sqrt"),
        ("print (Math.pow x 3.0)", "print (x.pow 3.0)"),
        ("print pow(x, y)", "print (x.pow y)"),
        ("print (powf (x + y) 2.0)", "print ((x + y).pow 2.0)"),
        ("print (sqrt (half x) + 1.0)", "print ((half x).sqrt + 1.0)"),
        ("print (sin x * cos x)", "print (x.sin * x.cos)"),
        ("print (atan2 (-y) x)", "print ((-y).atan2 x)"),
        // It was in the module `Math` once.
        ("print (Math.isqrt n)", "print n.isqrt"),
        ("print (n |> Math.isqrt)", "print (n |> .isqrt)"),
        ("print Math.max(n, 2)", "print (n.max 2)"),
        ("print (abs &n)", "print n.abs"),
        ("print round(x).floor", "print x.round.floor"),
        ("print (x |> sqrt)", "print (x |> .sqrt)"),
        ("print (x |> Math.pow 2.0 |> floor)", "print (x |> .pow 2.0 |> .floor)"),
        ("let f = fun a -> sqrt a\n  print (f 2.0)", "let f = fun a -> a.sqrt\n  print (f 2.0)"),
        ("for i in 0..max(n, 4)\n    print i", "for i in 0..(n.max 4)\n    print i"),
    ] {
        assert_eq!(fixed("methods", &program(wrong)), program(right), "{wrong}");
    }

    // A whole number has no root, and a function of the program is left alone.
    let hints = hints_for("type-errors/functions_for_methods.nz");
    let expected = [
        "it is a method: write `x.sqrt`",
        "write `f64.from x |> .sqrt`, or `x.isqrt`, which is rounded down",
        "`.ln` is the natural logarithm, and there are `.log2` and `.log10`",
        "it is a method: write `x.isqrt`",
    ];
    assert_eq!(hints, expected);
}

#[test]
fn what_replaces_log_and_tally_is_named() {
    let log = "write `eprint`, which writes a line to the errors";
    let tally = "count in a loop: `counts[item] += 1`, after `let mut counts: Map<String, usize> = Map.new`";
    assert_eq!(hints_for("type-errors/log_and_tally.nz"), [log, log, tally, tally]);
}

/// `a ** b` is no product with what `b` leads to.
#[test]
fn a_power_becomes_a_method() {
    let program = |line: &str| {
        format!("let main () =\n  let a = 2.0\n  let b = 3.0\n  let n = 3u32\n  let list = [a, b]\n  print {line}\n")
    };

    for (wrong, right) in [
        ("(a ** 2.0)", "(a.pow 2.0)"),
        ("(a**b)", "(a.pow b)"),
        ("(2u32 ** n)", "(2u32.pow n)"),
        ("(a + b ** 2.0 * a)", "(a + b.pow 2.0 * a)"),
        ("((a + b) ** 2.0)", "((a + b).pow 2.0)"),
        ("(a ** b ** 2.0)", "(a.pow (b.pow 2.0))"),
        ("(a ** -1.0)", "(a.pow (-1.0))"),
        ("(list[0] ** list[1])", "(list[0].pow list[1])"),
        ("\"#{a ** 2.0}\"", "\"#{a.pow 2.0}\""),
        ("(a * *(&b))", "(a * *(&b))"),
    ] {
        assert_eq!(fixed("power", &program(wrong)), program(right), "{wrong}");
    }
}

/// `let hit &mut self = self.hits += 1` on one line.
#[test]
fn a_change_that_is_a_whole_body_gets_its_own_line() {
    let program = |hit: &str, main: &str| {
        format!("struct Hits\n  hits: u32\n\nimpl Hits\n  let hit &mut self ={hit}\n\nlet add (n: &mut u32) ={main}\n")
    };

    assert_eq!(fixed("bodies", &program(" self.hits += 1", " n *= 2")), program("\n    self.hits += 1", "\n  n *= 2"));
}

/// `"12".parse : u32`, as in OCaml and F#.
#[test]
fn a_type_after_a_value_goes_to_its_name() {
    let program = |line: &str| format!("let main () : Result<(), Error> =\n  {line}\n  print n\n  Ok ()\n");

    for (wrong, right) in [
        ("let n = try \"12\".parse : u32", "let n: u32 = try \"12\".parse"),
        ("let mut n = \"12\".parse.unwrap: Vector<u32>", "let mut n: Vector<u32> = \"12\".parse.unwrap"),
    ] {
        let path = file("typed", &program(wrong));
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(err.contains(&format!("+   {right}\n")) && err.contains("1 error"), "{wrong}\n{err}");
    }

    for line in [
        "let n = 1 + try \"12\".parse : u32",
        "let n = 1 + (try \"12\".parse : u32)",
        "let n = [1].map (fun x -> x : u32)",
        "print (try \"12\".parse : u32)",
    ] {
        let path = file("typed", &program(line));
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        let help = "give the value a name first, with its type: `let x: u32 = …`";
        assert!(err.contains(help) && err.contains("1 error"), "{line}\n{err}");
    }
}

/// As with the crate `bytes`, where the list itself gets shorter.
#[test]
fn a_number_is_made_of_bytes() {
    let expected = [
        "`u32.from_be_bytes bytes[0..4]` makes one of the first 4 bytes",
        "`u16.from_le_bytes bytes[0..2]` makes one of the first 2 bytes",
        "`nozomi guide Vector` shows what it has",
    ];
    assert_eq!(hints_for("type-errors/numbers_from_bytes.nz"), expected);
}

/// `f a -b` is a subtraction, so it's one error, also after `nozomi fmt` has put a space there.
#[test]
fn a_negative_argument_gets_parentheses() {
    let program = |line: &str| {
        format!(
            "let add (a: i32) (b: i32) (c: i32) : i32 = a + b + c\n\nlet main () =\n  let b = &2i32\n  let xs = [1i32]\n  \
             print {line}\n"
        )
    };

    for (wrong, right) in [
        ("(add 0 -200 100)", "(add 0 (-200) 100)"),
        ("(add 0 (-200) -100)", "(add 0 (-200) (-100))"),
        ("(add -200 -1 -3)", "(add (-200) (-1) (-3))"),
        ("(add 0 -b 1)", "(add 0 (-b) 1)"),
        ("(add 0 1 -b.abs)", "(add 0 1 (-b.abs))"),
        ("(5 |> add 1 -1)", "(5 |> add 1 (-1))"),
        ("(xs |> .contains -1)", "(xs |> .contains (-1))"),
        ("\"#{Some -b:?}\"", "\"#{Some (-b):?}\""),
        ("\"#{Some *b:?}\"", "\"#{Some (*b):?}\""),
        ("(add 0 1 *b)", "(add 0 1 (*b))"),
    ] {
        assert_eq!(fixed("negative", &program(wrong)), program(right), "{wrong}");
    }

    let path = file("negative-fmt", &program("(add 0 1 -b)"));
    nozomi(&["fmt", path.to_str().unwrap()]);
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(err.contains("+   print (add 0 1 (-b))"), "{err}");
    assert!(err.ends_with("1 error\n"), "{err}");
}

#[test]
fn the_fields_of_another_record_are_taken_with_with() {
    let program = |value: &str| {
        format!(
            "struct Entry deriving Default, Debug\n  bound: i32\n  name: String\n\nlet main () =\n  let old = \
             Entry.default\n  let bound = 2i32\n  print \"#{{{value}:?}} #{{bound}}\"\n"
        )
    };

    for (wrong, right) in [
        ("Entry { bound, ..old }", "{ old with bound }"),
        ("Entry { name: \"x\", bound: 1 + 2, ..Entry.default }", "{ Entry.default with name: \"x\", bound: 1 + 2 }"),
        ("Entry { ..old, bound }", "{ old with bound }"),
        ("Entry { ..old }", "old"),
    ] {
        assert_eq!(fixed("old-record", &program(wrong)), program(right), "{wrong}");
    }

    assert_eq!(hints_for("type-errors/old_records.nz")[4], "write all fields of the variant");
}

#[test]
fn what_stops_a_program_is_named() {
    let stop =
        "`fail \"why\"` returns an error, and `x.expect \"why\"` stops the program if an Option or a Result has \
                no value";
    let later = "write `...`, which stands for code that isn't written yet";
    assert_eq!(hints_for("type-errors/ways_to_stop.nz"), [stop, later, stop, "it is called `Process.exit`"]);

    let macros = file("macros", "let main () =\n  panic!(\"no {}\", 1)\n  todo!()\n  dbg!(1)\n");
    let (_, _, err) = nozomi(&["check", macros.to_str().unwrap()]);
    let hints: Vec<_> = err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).collect();
    assert_eq!(hints, [stop, later, "call an ordinary function without `!`"]);
}

#[test]
fn a_name_for_a_chain_is_a_vector() {
    let hint = "with a name, a chain and the iterator of a crate are a Vector of their items: loop over it, or take \
                the last one out with `.pop`. Only `.lazy`, as in `xs.lazy.map f`, keeps the iterator, for one loop";
    assert_eq!(hints_for("type-errors/chains_are_vectors.nz"), [hint, hint]);
}

/// The value itself, or a borrow that can change it, as the pattern needs.
#[test]
fn a_pattern_that_only_borrows_says_how_to_have_the_value() {
    let path = format!("{}/../../tests/ownership-errors/patterns_that_borrow.nz", env!("CARGO_MANIFEST_DIR"));
    let (_, _, err) = nozomi(&["check", &path]);
    let new: Vec<&str> = err.lines().filter_map(|l| l.split_once(" + ")).map(|(_, line)| line.trim()).collect();
    let expected = [
        "let Some mut x = move x else return ()",
        "match move t with",
        "if let .Leaf mut v = &mut item.tree then v.push 1",
        "let Some v = &mut item.all else return ()",
        "if let .Leaf v = &mut item.tree then v.push 1",
        "if let .Leaf mut v = move item.tree then v.push 1",
        "x.clone",
    ];
    assert_eq!(new, expected, "{err}");
    assert!(err.contains("or take the value with `move` in the `let` that borrows it"), "{err}");
}

/// `nozomi fix` repairs what someone writes who knows Python or TypeScript.
#[test]
fn habits_of_python_and_typescript_are_repaired() {
    let body = |line: &str| {
        format!(
            "let main () =\n  let x = 5i32\n  let xs = [1i32, 2]\n  let name = \"Ada\"\n  print \"#{{x}} #{{xs.len}} \
             #{{name}}\"\n{line}\n"
        )
    };

    for (wrong, right) in [
        ("  if x = 5\n    print \"five\"", "  if x == 5 then\n    print \"five\""),
        ("  if x > 2 and x < 9\n    print \"some\"", "  if x > 2 && x < 9 then\n    print \"some\""),
        ("  if x > 9 or x < 2 then\n    print \"some\"", "  if x > 9 || x < 2 then\n    print \"some\""),
        ("  if x in xs\n    print \"in it\"", "  if xs.contains x then\n    print \"in it\""),
        ("  while x !== 5 then\n    print \"no\"", "  while x != 5\n    print \"no\""),
        ("  y: i32 = 5\n  print y", "  let y: i32 = 5\n  print y"),
        ("  let ys = xs.map(x => x * 2)\n  print ys.len", "  let ys = xs.map (fun x -> x * 2)\n  print ys.len"),
        ("  print (xs.fold 0 ((a, b) => a * 2 + b))", "  print (xs.fold 0 (fun a b -> a * 2 + b))"),
        ("  print x + 1 + 2", "  print (x + 1 + 2)"),
        ("  print 'hello'", "  print \"hello\""),
        ("  print `hello ${name}`", "  print \"hello #{name}\""),
        ("  let is_done = True\n  print is_done", "  let is_done = true\n  print is_done"),
    ] {
        assert_eq!(fixed("habits", &body(wrong)), body(right), "{wrong}");
    }

    for (wrong, right) in [
        ("let f (x: i32) -> i32 =\n  x * 2", "let f (x: i32) : i32 =\n  x * 2"),
        ("let f (x: i32) -> i32:\n  x * 2", "let f (x: i32) : i32 =\n  x * 2"),
        ("let f (x: i32) : i32\n  x * 2", "let f (x: i32) : i32 =\n  x * 2"),
        ("let f (xs: &Vector[i32]) : i32 =\n  xs.sum", "let f (xs: &Vector<i32>) : i32 =\n  xs.sum"),
        ("let f (xs: &i32[]) : i32 =\n  xs.sum", "let f (xs: &Vector<i32>) : i32 =\n  xs.sum"),
        (
            "struct Dog:\n  name: String\n\nimpl Dog:\n  let bark &self = print name",
            "struct Dog\n  name: String\n\nimpl Dog\n  let bark &self = print self.name",
        ),
    ] {
        let program = |f: &str| format!("{f}\n\nlet main () = print \"x\"\n");
        assert_eq!(fixed("habits-functions", &program(wrong)), program(right), "{wrong}");
    }
}

/// What needs a decision is only shown.
#[test]
fn a_printed_list_of_values_is_offered_as_one_text() {
    for (wrong, right) in [
        ("print(\"n is\", n)", "print \"n is #{n}\""),
        ("print [n].map fun x -> x * 2", "print ([n].map fun x -> x * 2)"),
        ("print \"n is\" n", "print \"n is #{n}\""),
        ("print (\"n is \" + n)", "print \"n is #{n}\""),
        ("print (\"n \" + \"is \" + str(n))", "print \"n is #{n}\""),
    ] {
        let path = file("printed", &format!("let main () =\n  let n = 3i32\n  {wrong}\n"));
        let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(!is_good && err.contains(&format!("+   {right}")), "{wrong}: {err}");
    }
}

#[test]
fn the_first_day_has_help_for_each_mistake() {
    let without = |program: &str| {
        let path = format!("{}/../../tests/type-errors/{program}.nz", env!("CARGO_MANIFEST_DIR"));
        let (_, _, err) = nozomi(&["check", &path]);
        let errors =
            err.split("\nerror[").filter(|e| !e.contains("= help: ")).map(|e| e.lines().next().unwrap().to_string());
        errors.collect::<Vec<_>>()
    };

    for program in ["first_day", "first_day_syntax", "first_day_imports"] {
        assert_eq!(without(program), [""; 0], "{program}");
    }

    let imports = hints_for("type-errors/first_day_imports.nz");
    assert_eq!(imports[0], "`Random` is in the library and needs no such line");
    assert_eq!(imports[1], "write `use Nozomi.Deque` for the one in the library");
}

/// It needs no other type, or it would have one.
#[test]
fn a_number_without_a_type_becomes_an_i64() {
    let program = |n: &str| {
        format!(
            "let main () =\n  let x = {n}\n  print x\n  print \"#{{x}} #{{x - 10}}\"\n  if x > 3 then print (x * 2)\n"
        )
    };

    let path = file("number", &program("5"));
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(err.contains("+   let x = 5i64") && err.ends_with("1 error\n"), "{err}");
    assert_eq!(fixed("number", &program("5")), program("5i64"));
    assert_eq!(fixed("number", &program("10_000_000_000_000_000_000")), program("10_000_000_000_000_000_000u64"));
}

#[test]
fn a_name_in_braces_gets_a_hash() {
    let path = file("braces", "let main () =\n  let name = \"Ada\"\n  print \"hello {name}\"\n");
    let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(is_good && err.contains("+   print \"hello #{name}\"") && err.ends_with("1 warning\n"), "{err}");
}

#[test]
fn a_byte_of_rust_loses_its_b() {
    let program = include_str!("../../../tests/other-languages/bytes_of_rust.nz");
    let path = file("bytes_of_rust", program);
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert_eq!(err.matches("a byte has no `b` before it").count(), 6, "{err}");
    assert!(nozomi(&["fix", path.to_str().unwrap()]).0);
    let printed = "[97, 39, 10] true true\n";
    assert_eq!(nozomi(&["run", path.to_str().unwrap()]), (true, printed.into(), String::new()));
}

#[test]
fn a_quote_inside_a_text_gets_its_backslash() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/other-languages");

    for (name, count, printed) in [
        ("json_in_rust", 1, "{\"name\": \"tea\", \"path\": \"C:\\new\"}\n"),
        ("json_in_quotes", 3, "{\"name\": \"tea\", \"n\": 1, \"note\": \"\"}\n14\na \"quoted\" word\nplain\n"),
        (
            "page_on_lines",
            2,
            "<a href=\"index.html\">\n  <b class=\"wide\">Tea</b>\n</a>\n{\n  \"n\": 1,\n  \"name\": \"tea\"\n}\n",
        ),
    ] {
        let program = std::fs::read_to_string(folder.join(name).with_extension("nz")).unwrap();
        let path = file(name, &program);
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert_eq!(err.matches("`\\\"` for a quote inside a text").count(), count, "{err}");
        assert_eq!(err.matches("error[").count(), count, "{err}");
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good, "{out}{err}");
        assert_eq!(nozomi(&["run", path.to_str().unwrap()]), (true, printed.into(), String::new()), "{name}");
    }

    // It isn't clear where these end.
    for text in ["\"a \"b c", "\"a \"b\n  print c\" d\""] {
        let path = file("open-text", &format!("let main () =\n  print {text}\n"));
        let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(!is_good && !err.contains("+   print"), "{err}");
    }
}

/// The same small program, as someone writes it who comes from there. It runs after `nozomi fix`,
/// or after the one thing that somebody has to decide.
#[test]
fn fix_makes_a_program_of_another_language_run() {
    let rust = include_str!("../../../tests/other-languages/shop.rs");
    let typescript = include_str!("../../../tests/other-languages/shop.ts");
    let go = include_str!("../../../tests/other-languages/shop.go");

    for (name, text, error, (old, new)) in [
        ("rust", rust, "", ("", "")),
        ("typescript", typescript, "there is no type `number`", ("number", "i64")),
        ("go", go, "`items` was moved", ("(items: Vector", "(items: &Vector")),
    ] {
        let path = file(name, text);
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert_eq!(is_good, error.is_empty(), "{name}: {out}{err}");

        if !is_good {
            assert!(err.contains(error) && err.contains("\n1 error\n"), "{name}: {out}{err}");
            let text = std::fs::read_to_string(&path).unwrap();
            std::fs::write(&path, text.replace(old, new)).unwrap();
            let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
            assert!(is_good, "{name}: {out}{err}");
        }

        let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
        let comma = if name == "rust" { "," } else { "" };
        assert_eq!(out, format!("2 items cost 8\nmany (8){comma} tea\n"), "{name}: {err}");

        // What came out of the braces is indented as `nozomi fmt` does it.
        let text = std::fs::read_to_string(&path).unwrap();
        let (before, after) = text.split_once(" = [\n").unwrap();
        let line = before.lines().last().unwrap();
        let indent = &line[..line.len() - line.trim_start().len()];
        let items: Vec<&str> = after.lines().take(3).collect();
        let is_item = |line: &&str| line.starts_with(&format!("{indent}  Item {{ "));
        assert!(items[..2].iter().all(is_item) && items[2] == format!("{indent}]"), "{text}");
    }
}

/// What a call of another language becomes, it becomes in a text too.
#[test]
fn a_call_in_a_text_becomes_one_of_ours() {
    let program = "let twice (n: i64) : i64 = n * 2\n\nlet main () =\n  println!(\"{} or {}\", twice(4), twice(1));\n";
    let path = file("call-in-text", program);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.ends_with("  print \"#{twice 4} or #{twice 1}\"\n"), "{text}");
}

/// `T | null` and what goes with it: the type, a missing value, a name without a value, the
/// question, and the block in which the value is there.
#[test]
fn what_can_be_missing_becomes_an_option() {
    let text = include_str!("../../../tests/other-languages/cheapest.ts");
    let path = file("cheapest", text);
    let (_, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    let text = std::fs::read_to_string(&path).unwrap();

    for line in [
        "  note: String?",
        "  owner: String?",
        "let cheapest (items: Vector<Item>) : Item? =",
        "  let mut best: Item? = None",
        "let find (items: Vector<Item>) (name: String) : Item? =",
        "  None",
        "  if let Some best = best then",
        "    print best.name",
    ] {
        assert!(text.lines().any(|l| l == line), "{line}\n{text}{out}{err}");
    }
}

#[test]
fn a_question_for_null_becomes_is_none() {
    let program = "\
struct Item
  name: String

let find (xs: Vector<Item>) (name: String) : Item? = null

let f (x: Item?) =
  if x == None then print \"a\"
  if None != x then print \"b\"
  if x === undefined then print \"c\"
  if (x !== null) then print x.name
  if x is None then print \"d\"
  if x is not None then print \"e\"
  if (find [] \"a\") == nil then print \"f\"

let main () = f None
";
    let path = file("null", program);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().skip(3).collect();
    let expected = [
        "let find (xs: Vector<Item>) (name: String) : Item? = None",
        "",
        "let f (x: Item?) =",
        "  if x.is_none then print \"a\"",
        "  if x.is_some then print \"b\"",
        "  if x.is_none then print \"c\"",
        "  if let Some x = x then print x.name",
        "  if x.is_none then print \"d\"",
        "  if x.is_some then print \"e\"",
        "  if (find [] \"a\").is_none then print \"f\"",
    ];
    assert_eq!(&lines[..expected.len()], expected, "{text}");
}

/// `E::Lost` has no value, so an `else` can name it. The value of `E::Unknown(n)` stays.
#[test]
fn the_value_of_an_error_stays_where_ok_or_goes() {
    let program = "enum Problem deriving Debug\n  | Unknown u64\n  | Lost\n\n\
                   let find (xs: &Vector<u64>) (n: u64) : Result<u64, Problem> =\n  \
                   let x = xs.iter().find(|x| **x == n).ok_or(Problem::Unknown(n))?\n  \
                   let y = xs.iter().find(|x| **x == n).ok_or(Problem::Lost)?\n  Ok (*x + *y)\n\n\
                   let main () = print \"#{find [1, 2] 3:?}\"\n";
    let path = file("value-of-an-error", program);
    let (_, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    let now = std::fs::read_to_string(path).unwrap();
    assert!(now.contains(".Unknown n)") && !now.contains("else .Unknown"), "{err}\n{now}");
    assert_eq!(output("value-of-an-error", &now), "Err (Unknown 3)\nOk(0)", "{now}");
}

/// Where it is always there, the type has to change, and nobody knows whether it should.
#[test]
fn a_question_for_null_needs_an_option() {
    let path = file("never-null", "let main () =\n  let name = \"Ada\"\n  if name == null then print name\n");
    let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    let help = "a `String` is always there: where it can be missing, its type is `String?`";
    assert!(!is_good && err.contains(help) && err.ends_with("1 error\n"), "{err}");
}

/// A statement on the line of its `if` or its loop.
#[test]
fn a_statement_beside_its_condition_gets_its_word() {
    let program = "\
let f (n: i64) : i64 =
  if (n <= 1) return 1;
  if (n == 2)
    return 5;
  else if (n == 3) return 7;
  else return 2;

let main () =
  let mut i = 0
  while i < 5
    i += 1
    if i == 3: continue
    if i == 4: print \"four\"
    elif i == 2: print \"two\"
    else: print i
  for x in [1, 2]: print x
  while (i > 3) i -= 1;
  for (int k = 0; k < 2; k++) print(k);
  for (const y of [7, 8]) print(y);
  if (i == 3) print \"three\"
  if (!(i == 0)) i = 9
  print (f i)
";
    assert_eq!(printed_after_fix("one-line", program), "1\ntwo\nfour\n5\n1\n2\n0\n1\n7\n8\nthree\n2\n");
}

/// A closure and a choice between two values.
#[test]
fn closures_and_choices_of_others_become_ours() {
    let program = "\
let main () =
  let xs = vec![1, 2, 3];
  let s: i64 = xs.iter().fold(0, |a, b| a + 2 * b);
  let f = |x: i64| x + 1;
  let g = lambda x, y: x - 2 * y
  let size = f(s) > 20 ? \"big\" : f(s) > 10 ? \"middle\" : \"small\";
  println!(\"{} {}\", size, g(9, 1));
  println!(\"{}\", xs.map((x) => x + 1).filter(x => x > 2).map(|x| x.to_string()).join(\", \"));
";
    assert_eq!(printed_after_fix("closures", program), "middle 7\n3, 4\n");
}

/// In Python the condition of a choice stands behind its first value.
#[test]
fn a_choice_of_python_becomes_ours() {
    let program = "\
let sign (x: i64) : string =
  if x == 7: return \"seven\" if x > 0 else \"never\"
  return \"plus\" if x > 0 else \"zero\" if x == 0 else \"minus\"

let main () =
  let xs = [3i64, 4]
  let best = xs[1] if len(xs) > 1 and xs[0] > 2 else 0
  let mut sum = 0
  sum += best if best > 3 else 1
  print(sum if best == 4 else 0)
  print([1 if sum > 3 else 0i64][0])
  print(sign(7), sign(-1), sign(0))
";
    assert_eq!(printed_after_fix("python-choice", program), "4\n1\nseven minus zero\n");
}

/// Python has no word for a new name, and functions where we have methods.
#[test]
fn a_program_of_python_becomes_ours() {
    let program = "\
def total(prices):
    result = 0i64
    for p in prices:
        result += p
    return result

def nothing():
    pass

prices = [3i64, 4, 5]
names = []
names.append(\"Ana\")
name = \"Ben\"
best = max(prices) if len(prices) > 0 else 0
prices.append(6)
nothing()
print(\"total\", total(prices), best)
print(len(prices), sum(prices), min(prices), len(sorted(prices)), str(best))
for i, p in enumerate(names):
    print(i, p)
done = False
count = 0i64
while not done:
    count += 1
    done = not count < 3
if not name == \"Ana\" and not (count == 2):
    print(\"three\")
empty = \"\"
if not empty: print(\"empty\")
for i in range(2): print(i)
for i in range(len(names), 3): print(i)
for i in range(0, 10, 4): print(i)
";
    let printed = "total 18 5\n4 18 3 4 5\n0 Ana\nthree\nempty\n0\n1\n1\n2\n0\n4\n8\n";
    assert_eq!(printed_after_fix("python-names", program), printed);
}

/// A new name is one error, at its first place. A name that is nearly one of ours stays a mistake.
#[test]
fn a_name_without_let_is_one_error() {
    let path = file("new-names", "count = 0u32\ncount += 1\nfor i in 0..count\n  print i\nprint count\ncuont = 5\n");
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert_eq!(err.matches("error[").count(), 2, "{err}");
    assert!(err.contains("`count` is new here, so it needs a `let`"), "{err}");
    assert!(err.contains("+ let mut count = 0u32"), "{err}");
    assert!(err.contains("did you mean `count`?"), "{err}");
}

/// Names of Python that a program has itself stay what they are.
#[test]
fn functions_of_their_own_with_names_of_python_stay() {
    let program = "\
let len (xs: &Vector<i64>) : i64 = xs.sum
let max (x: i64) = x + 100
let str x = x * 2
let not (x: bool) = x
let enumerate (n: i64) = [n, n + 1]
let sorted (x: i64) = x

let apply (range: i64 -> Vector<i64>) =
  for i in range 2
    print i

let main () =
  let prices = [3i64, 4]
  let min = fun x -> x - 1i64
  let best = if len prices > 0 then max 5 else 0
  print best
  print (min 7)
  print (str best)
  for x in enumerate 8
    print x
  if not true then print (sorted 9)
  apply fun n -> [n, n]
";
    let path = file("own-names", program);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), program);
    let (_, out, _) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "105\n6\n210\n8\n9\n9\n2\n2\n");
}

/// Of two sides, either can be the wrong one. Beside a `None` it is sure.
#[test]
fn a_side_gets_its_some_only_beside_a_none() {
    let program = "\
let main () =
  let xs = [3i64, 4]
  let last = if xs.len > 1 then xs.last else 0
";
    let path = file("sides", program);
    let (_, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(err.contains("make one with `Some (…)`"), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), program);
    let program = "\
let main () =
  let x = 3i64
  let half = if x % 2 == 0 then x / 2 else None
  print half.is_none
";
    assert_eq!(printed_after_fix("side-of-none", program), "true\n");
}

/// `low === null || item < low`: only the value that `low` gets needs a `Some`, and never what the
/// loop goes over.
#[test]
fn the_smallest_one_of_javascript_starts_as_none() {
    let program = "\
function cheapest(items) {
  let low = null;
  for (const item of items) {
    if (low === null || item < low) low = item;
  }
  return low;
}

function latest(items) {
  let last = null;
  let count = 0i64;
  for (const item of items) {
    if (last !== null && last > item) count += 1;
    last = item;
  }
  console.log(count);
  return last;
}

function last_place(items, wanted) {
  let found = null;
  for (let i = 0; i < 3; i++) {
    if (items[i] === wanted) found = i;
  }
  return found;
}

const items = [4i64, 2, 8];
const c = cheapest(items);
console.log(c.unwrap);
console.log(latest(items).unwrap);
console.log(last_place(items, 2).unwrap);
";
    assert_eq!(printed_after_fix("smallest", program), "2\n1\n8\n1\n");

    // An Option has no text of its own, so what to print stays a question.
    let path = file("smallest-shown", &program.replace("c.unwrap", "c"));
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(!is_good && err.contains("`i64?` has no `Display`"), "{err}");
    assert!(err.contains("1 error\n"), "{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    let expected = "\
let cheapest items =
  let mut low = None
  for item in items
    if (low.is_none || item < low.unwrap) then low = Some item
  low
";
    assert!(fixed.starts_with(expected), "{fixed}");
}

/// The value may be a struct, which a comparison must not take out.
#[test]
fn a_struct_that_was_asked_for_stays_a_question() {
    let program = "\
struct Item
  name: String
  price: i64

let cheapest (items: Vector<Item>) : Item? =
  let mut best : Item? = None
  for item in items
    if best === null || item.price < best.price then best = Some item.clone
  best

let main () = print (cheapest []).is_none
";
    let path = file("best-struct", program);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(!is_good && err.contains("a `Item?` has no field or method `price`"), "{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert!(fixed.contains("    if best.is_none || item.price < best.price then best = Some item.clone\n"), "{fixed}");
}

/// Written here, with an Option that is compared or assigned.
#[test]
fn an_item_that_becomes_an_option_gets_its_some_there() {
    let program = "\
let last_of items =
  let mut last = None
  for item in items
    last = item
  last

let main () = print (last_of [3i64, 4]).unwrap
";
    assert_eq!(printed_after_fix("item-becomes", program), "4\n");

    let program = "\
let count items =
  let mut n = 0i64
  for item in items
    match item with
      | Some _ -> n += 1
      | None -> ()
  n

let main () = print (count [3i64, 4])
";
    let path = file("item-matched", program);
    let (_, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(err.contains("each item of this is a `i64`"), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), program);
}

/// Names and marks of other languages that stand in lines of ours.
#[test]
fn names_of_other_languages_have_an_edit() {
    let program = "\
import math
import os, sys
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq)]
struct Dog
  name: String

let greet (all: Array<string>) = \"hi \" + all[0]

let main () =
  let mut names: Vector<String> = []
  names = append names \"rex\"
  names = append(names, \"ana\", \"bob\")
  let dog = Rc.new (Dog { name: \"rex\" })
  print \"#{names.len} #{dog.name == names[0]}\"
  print (greet names)
";
    assert_eq!(printed_after_fix("names-of-others", program), "3 true\nhi rex\n");
}

/// What stands behind a value in Rust and TypeScript.
#[test]
fn marks_behind_a_value_become_ours() {
    let program = "\
let read (text: &str) : Result<i64, Error> =
  let n = text.parse::<i64>()?
  Ok (n + 3)

let name (x: String?) = x ?? \"nobody\"

let main () =
  let xs: Vector<i64> = [1, 2, 3]
  let mut doubled = xs.iter().map(|x| x * 2).collect::<Vec<i64>>()
  while let Some(x) = doubled.pop() {
    print x
  }
  let sum = xs.iter().sum::<i64>()
  print sum, (read \"4\").unwrap()
  print (name None)
";
    assert_eq!(printed_after_fix("behind-a-value", program), "6\n4\n2\n6 7\nnobody\n");
}

/// A whole program as someone writes it who comes from Python.
#[test]
fn a_whole_program_of_python_becomes_ours() {
    let program = "\
import math

def evens(n: i64):
    return [x * x for x in range(n) if x % 2 == 0]

def main():
    xs = [3i64, 1, 2]
    more = [x + 1 for x in xs]
    big = [x for x in xs if x > 1]
    print(len(more), len(big), len(evens(5)))
    print(max(xs[1:]), max(xs[:2]))
    print more[0], \"and\", big[1]
";
    assert_eq!(printed_after_fix("whole-python", program), "3 2 3\n2 3\n4 and 2\n");
}

/// A whole program as someone writes it who comes from C.
#[test]
fn a_whole_program_of_c_becomes_ours() {
    let program = "\
#include <stdio.h>
#define MAX 10
#define NAME \"ana\"

struct point {
  double x, y;
  char name[20];
};

typedef int id;
typedef enum { RED, GREEN } color;

static int twice(int n) {
  int result = n * 2;
  return result;
}

double size(struct point p, const char *unit, int parts[]) {
  printf(\"%s %d\\n\", unit, parts[0]);
  return p.x * p.y;
}

int main(void) {
  int xs[3] = {1, 2, 3};
  int grid[2][2] = {{1, 2}, {3, 4}};
  int zeros[5] = {0};
  int i, sum = 0;
  int last;
  char word[] = \"abc\";
  unsigned int n = 3;
  for (int k = 0; k < 3; k++) sum += xs[k];
  last = grid[1][0] + zeros[4];
  do {
    n--;
  } while (n > 1);
  i = twice(MAX);
  printf(\"%d %d %d %d\\n\", sum, i, last, n);
  printf(\"%s %s\\n\", NAME, word);
  return 0;
}
";
    assert_eq!(printed_after_fix("whole-c", program), "6 20 3 1\nana abc\n");
}

/// A whole program as someone writes it who comes from TypeScript.
#[test]
fn a_whole_program_of_ts_becomes_ours() {
    let program = "\
export const greet = (name: string): string => {
  const text = `hi ${name}`;
  return text + \"!\";
};
const add = (a: i64, b: i64): i64 => a + b;
const twice = (f: (x: i64) => i64, x: i64): i64 => f(f(x));
const later = (x?: string) => x ?? \"nobody\";
const count = (all: Array<string>) => all.length;

export function main() {
  console.log(greet(\"ana\"));
  console.log(add(1, 2));
  console.log(twice((x) => x + 3, 1));
  console.log(later(\"b\"));
  const nick: string | null = null;
  console.log(nick ?? \"none\");
  console.log(count([\"a\", \"b\"]));
}
";
    assert_eq!(printed_after_fix("whole-ts", program), "hi ana!\n3\n7\nb\nnone\n2\n");
}

/// A whole program as someone writes it who comes from Rust.
#[test]
fn a_whole_program_of_rust_becomes_ours() {
    let program = "\
pub trait Named {
    fn name(&self) -> String;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dog {
    pub age: u32,
    pub(crate) old: bool,
}

impl Named for Dog {
    fn name(&self) -> String {
        \"rex\".to_string()
    }
}

pub const LIMIT: i64 = 3;
static NAME: &str = \"x\";

fn apply(f: impl Fn(i64) -> i64, x: i64) -> i64 {
    f(x)
}

fn read(text: &str) -> Result<i64, Error> {
    let n = text.parse::<i64>()?;
    Ok(n + LIMIT)
}

fn main() {
    let xs: Vec<i64> = vec![1, 2, 3];
    let mut doubled = xs.iter().map(|x| x * 2).collect::<Vec<i64>>();
    while let Some(x) = doubled.pop() {
        println!(\"{}\", x);
    }
    let sum = xs.iter().sum::<i64>();
    println!(\"{} {}\", sum, apply(|x| x + 1, 4));
    let dog = Dog { age: 3, old: false };
    println!(\"{} {}\", dog.name(), dog == dog.clone());
    println!(\"{} {}\", read(\"4\").unwrap(), NAME);
}
";
    assert_eq!(printed_after_fix("whole-rust", program), "6\n4\n2\n6 5\nrex true\n7 x\n");
}

/// A whole program as someone writes it who comes from Go.
#[test]
fn a_whole_program_of_go_becomes_ours() {
    let program = "\
package main

import \"fmt\"

type Item struct {
	Name string
	Tags []string
}

func apply(f func(int) int, x int) int {
	return f(x)
}

func main() {
	var names []string
	names = append(names, \"ana\")
	var item Item = Item{Name: \"tea\", Tags: []string{\"hot\"}}
	item.Tags = append(item.Tags, \"green\", \"good\")
	squares := make([]int, 0)
	zeros := make([]int, 3)
	ages := make(map[string]int)
	ages[\"ana\"] = 31
	for i := 0; i < 3; i++ {
		squares = append(squares, i*i+zeros[0])
	}
	fmt.Println(len(names), len(squares), len(item.Tags), len(ages))
	fmt.Println(apply(func(n int) int { return n + 1 }, 4))
}
";
    assert_eq!(printed_after_fix("whole-go", program), "1 3 3 1\n5\n");
}

/// `int`, `make` and the like can be names of a program.
#[test]
fn own_functions_with_words_of_other_languages_stay() {
    let program = "\
let int (x: i64) = x
let double (x: i64) = x * 2
let append (xs: Vector<i64>) (x: i64) = xs.len + usize.truncate_from x
let make (xs: &Vector<i64>) = xs.len
let func (x: i64) = x
let var (x: i64) (y: i64) = x + y

struct Pair
  static: bool
  int: i64

let last (i: i64) =
  double i

let two () = ((fun x -> print (x + 1u32)), 3u32)

let main () =
  let (long, n) = two
  long n
  let i = 3i64
  let map = [[1i64, 2], [3, 4]]
  let pair = Pair { static: true, int: 4 }
  _ = var i i
  print (make map[0])
  print (int i + func i + last i)
  if pair.static then print pair.int
";
    let path = file("own-words", program);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), program);
}

/// The code in a text doesn't see that `typedef` is a function of ours.
#[test]
fn an_own_name_in_a_text_is_no_word_of_another_language() {
    for word in ["typedef", "var", "func"] {
        let program = format!(
            "let {word} (n: i64) = n + 1\n\nlet main () =\n  let x = 3\n  \
             print \"#{{if x > 2 then {word} x else {word} 1}}\"\n"
        );
        let path = file(&format!("own-{word}-in-a-text"), &program);
        let (is_good, out, err) = nozomi(&["run", path.to_str().unwrap()]);
        assert!(is_good && out == "4\n", "{word}: {out}{err}");
    }
}

/// `func (a) (B { … })` has the `(…)` and the `{` of a function of Go.
#[test]
fn a_call_of_an_own_func_is_no_function_of_go() {
    for call in [
        "func (Square { side: 2 }) (Square { side: 5 })",
        "func (two) (Square { side: 5 })",
        "func (two) Square { side: 5 }",
    ] {
        let program = format!(
            "struct Square\n  side: i64\n\nlet func (a: Square) (b: Square) = a.side + b.side\n\n\
             let main () =\n  let two = Square {{ side: 2 }}\n  print ({call})\n"
        );
        let path = file("own-func", &program);
        let (is_good, out, err) = nozomi(&["run", path.to_str().unwrap()]);
        assert!(is_good && out == "7\n", "{call}: {out}{err}");
    }

    for word in ["func", "fn", "def"] {
        let program = format!(
            "let {word} (a: i64) (b: i64) (c: i64) = print (a + b + c)\n\n\
             let main () =\n  let one = 1i64\n  {word} one (one + 1) (one + 2)\n"
        );
        let path = file("own-func-line", &program);
        let (is_good, out, err) = nozomi(&["run", path.to_str().unwrap()]);
        assert!(is_good && out == "6\n", "{word}: {out}{err}");
    }
}

/// `nozomi fmt` leaves a `()` after what it doesn't know. `check` tells where it is too much.
#[test]
fn a_call_with_nothing_is_told_and_fixed() {
    let own = "struct Lamp\n  watts: u32\n\nimpl Lamp\n  let is_light &self = self.watts < 10\n  \
               let make () = Lamp { watts: 3 }\n\nlet plain () = 5u32\n";
    let body =
        "let main () =\n  let lamp = Lamp.make()\n  let time = Duration.from_secs 3\n  let mut xs = [2u32, 1]\n  \
                xs.sort()\n  if lamp.is_light() then print \"light\"\n  \
                print \"#{lamp.is_light()} #{lamp.watts()} #{plain()} #{xs.max():?} #{time.as_secs()}\"\n";
    let right =
        "let main () =\n  let lamp = Lamp.make\n  let time = Duration.from_secs 3\n  let mut xs = [2u32, 1]\n  \
                 xs.sort\n  if lamp.is_light then print \"light\"\n  \
                 print \"#{lamp.is_light} #{lamp.watts} #{plain} #{xs.max:?} #{time.as_secs}\"\n";
    let used = "use Rust.std.time.Duration\n\n";
    let other = "mod Lights\n\nuse Crate.Lights.{Lamp, plain}\n";

    for (name, start) in [("own-units", format!("{used}{own}\n")), ("other-units", format!("{other}{used}"))] {
        for is_formatted in [false, true] {
            let path = file(name, &format!("{start}{body}"));
            std::fs::write(path.with_file_name("lights.nz"), own).unwrap();
            let path = path.to_str().unwrap();

            if is_formatted {
                nozomi(&["fmt", path]);
            }

            let (is_good, _, err) = nozomi(&["check", path]);
            assert!(!is_good && err.contains("leave out the `()`"), "{name}: {err}");
            let (is_good, out, err) = nozomi(&["fix", path]);
            assert!(is_good, "{name}: {out}{err}");
            assert_eq!(std::fs::read_to_string(path).unwrap(), format!("{start}{right}"), "{name}");
        }
    }
}

/// What `order` is comes after the `fun`.
#[test]
fn a_call_with_nothing_is_told_once_the_type_is_known() {
    let program = |clone: &str, len: &str| {
        format!(
            "struct Order\n  item: String\n\nlet main () =\n  let orders = [Order {{ item: \"tea\" }}]\n  \
             let item = fun order -> order.item{clone}\n  let size = fun order -> order.item{clone}{len}\n  \
             print \"#{{orders.map item:?}} #{{orders.map size:?}}\"\n"
        )
    };
    let path = file("late-units", &program(".clone()", ".len()"));
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), program(".clone", ".len"));
}

/// Behind the first `()` comes the same error again.
#[test]
fn a_chain_of_calls_with_nothing_is_fixed() {
    // A number that isn't known yet is no function.
    let path = file("open-units", "let main () =\n  let n: u32 = \"3\".parse().unwrap()\n  print ([n, 1].sum() + 1)\n");
    let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(!is_good && err.contains("leave out the `()`"), "{err}");

    let own = "struct Person\n  name: String\n\n\
               impl Person\n  let first &self : String = (self.name.split_once \" \").unwrap.0.clone\n\n\
               let show (all: &Vector<Person>) =\n  let name = ";
    let end = "\n  print name\n\nlet main () = show [Person { name: \"Ana Lu\" }]\n";

    for (old, new) in [
        ("all[0].first().clone().upper()", "all[0].first.clone.upper"),
        ("((all[0].first ()).clone ()).upper ()", "all[0].first.clone.upper"),
    ] {
        let path = file("chain-of-units", &format!("{own}{old}{end}"));
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good, "{out}{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("{own}{new}{end}"));
    }
}

/// Also if the line starts with a `(`.
#[test]
fn a_line_too_far_right_is_told() {
    let program = "struct Button\n  press: u32 -> ()\n\nlet main () =\n  \
                   let b = Button { press: fun x -> print x }\n    (b.press) 3\n";
    let path = file("far-right", program);
    let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(!is_good && err.contains("this line starts with 4 spaces, and the one above it with 2 spaces"), "{err}");
}

/// The arms can be too far left, or the `match` too far right.
#[test]
fn arms_get_an_edit_only_where_there_is_one_place() {
    let arms = |deep: &str| format!("{deep}| 1 -> print \"one\"\n{deep}| _ -> print \"more\"\n");
    let head = "let main () =\n  let n = 1i64\n  for i in 0..2\n    print i\n";
    let (two, four) = (arms("  "), arms("    "));

    for (body, is_sure) in [
        (format!("    match n with\n{four}"), false),
        (format!("    match n with\n{four}  print n\n"), false),
        (format!("    match n with\n{four}    print n\n"), true),
        (format!("  match n with\n{two}"), true),
        (format!("  while false\n    match n with\n{four}"), true),
    ] {
        let program = format!("{head}{body}");
        let path = file("arms", &program);
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert_eq!(is_good, is_sure, "{program}{out}{err}");
        assert!(is_sure || err.contains("belong two to the left?"), "{err}");
        assert!(is_sure || std::fs::read_to_string(&path).unwrap() == program, "{program}");
    }
}

/// Where someone has to decide, there are only words.
#[test]
fn what_needs_a_decision_has_no_edit() {
    for (name, line, message) in [
        ("pointer", "int *p = &total", "only `unsafe` code has pointers"),
        ("table", "let ages = map[string]int{\"ana\": 3}", "a new table is a `Map.new`"),
        ("negative", "print xs[-2:]", "slices use `..`, not `:`"),
        ("two-loops", "let all = [x for y in xs for x in y]", "Nozomi has no list comprehensions"),
        ("chained", "print x?.name", "Nozomi has no `?.`"),
        ("changed-param", "let swap (int *a) (int *b) = ()", "only `unsafe` code has pointers"),
        ("deferred", "defer print 1", "`defer` is not defined"),
    ] {
        let path = file(name, &format!("let main () =\n  {line}\n"));
        let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(!is_good && err.contains(message), "{line}: {err}");
        assert!(!err.contains("nozomi fix"), "{line}: {err}");
    }
}

/// Another file has the one of Rust, so that is meant.
#[test]
fn a_type_of_rust_without_a_use_names_the_own_one_too() {
    let program = "mod Sums\n\nlet main () =\n  let m: BTreeMap<u32, u32> = BTreeMap.new\n  print \"#{m.len} #{Sums.none.len}\"\n";
    let path = file("own-of-rust", program);
    let sums = "use Rust.std.collections.BTreeMap\n\nlet none () : BTreeMap<u32, u32> = BTreeMap.new\n";
    std::fs::write(path.with_file_name("sums.nz"), sums).unwrap();
    let help = "it is from Rust: add `use Rust.std.collections.BTreeMap`. Nozomi's own is `SortedMap`";
    let err = nozomi(&["check", path.to_str().unwrap()]).2;
    assert!(err.contains(&format!("= help: {help}\n")), "{err}");
}

/// In a function of JavaScript a `const` holds any value.
#[test]
fn a_const_of_javascript_becomes_a_let() {
    let program = "\
function last(sizes: i64[]): i64 {
  const all = sizes.length;
  const size = sizes[all - 1];
  return size;
}
function main() {
  const limit = 3i64;
  const sizes = [5i64, 8];
  if (limit > 2) {
    const size = last(sizes);
    console.log(size, limit);
  }
}
";
    let path = file("const-of-js", program);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert_eq!(fixed.matches("const ").count(), 1, "{fixed}");
    assert!(fixed.contains("  const limit = 3i64\n"), "{fixed}");
    let (_, out, _) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "8 3\n");
}

/// A `const` in a function that isn't constant is a `let`, and that has small letters.
#[test]
fn a_const_that_is_not_constant_becomes_a_let() {
    let program = "\
let twice (n: i64) = n * 2

let area (width: i64) =
  const MARGIN = 4i64
  const INNER = width - MARGIN * 2
  const double = twice INNER
  const Third: i64 = INNER + double
  print \"INNER #{INNER} #{double} #{Third:>4}\"
  INNER * INNER

let main () = print (area 20)
";
    let path = file("const-of-a-variable", program);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    let wanted = "\
  const MARGIN = 4i64
  let inner = width - MARGIN * 2
  let double = twice inner
  let third: i64 = inner + double
  print \"INNER #{inner} #{double} #{third:>4}\"
  inner * inner
";
    assert!(fixed.contains(wanted), "{fixed}");
    let (_, out, _) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "INNER 12 24   36\n144\n");

    // `total` is there already, so another name is for the one who writes it.
    let program = "\
let main () =
  let total = 3i64
  const TOTAL = total + 1
  print TOTAL
";
    let path = file("const-with-a-taken-name", program);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(!is_good && err.contains("`total` isn't constant"), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), program);
}

/// Fixes `text`, and gives what it prints then.
fn printed_after_fix(name: &str, text: &str) -> String {
    let path = file(name, text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(err, "");
    out
}

#[test]
fn a_switch_becomes_a_match() {
    let text = "\
function size(n: i64): string {
  switch (n) {
    case 0:
      return \"none\";
    case 1:
    case 2:
      return \"few\"; // or less
    default:
      return \"many\";
  }
}
func grade(n int) {
\tswitch n / 10 {
\tcase 10, 9:
\t\tfmt.Println(\"a\")
\tcase 8: fmt.Println(\"b\")
\tdefault:
\t\tif n > 5 {
\t\t\tfmt.Println(\"c\")
\t\t}
\t}
}
function kind(s: string) {
  let mut k = 0;
  switch (s) {
    case \"a\": k = 1; break;
    case \"b\": {
      k = 2;
      break;
    }
    case \"c\":
      break;
    case \"d\":
      for (const x of [1, 2, 3]) {
        if (x == 3) { break; }
        k += x;
      }
      break;
  }
  console.log(k);
}
func rest(n int) {
\tswitch n {
\tcase 1:
\t\tfmt.Println(\"one\")
\t}
}
rest(1);
rest(2);
console.log(size(1), size(2), size(3));
grade(95);
grade(83);
grade(7);
kind(\"a\");
kind(\"b\");
kind(\"c\");
kind(\"d\");
kind(\"e\");
";
    assert_eq!(printed_after_fix("switch", text), "one\nfew few many\na\nb\nc\n1\n2\n0\n3\n0\n");
}

/// What a `switch` does and a `match` can't is somebody's decision.
#[test]
fn a_switch_that_is_no_match_stays() {
    for (cases, help) in [
        ("(n) {\n  case 1:\n    print 1\n  case 2:\n    print 2\n}", "never goes on into the next"),
        ("{\n  case n > 1:\n    print 1\n}", "`else if … then`"),
        ("n {\n  case MOST:\n    print 1\n}", "indented `| 1 -> ...` arms"),
        ("n {\n  case 1:\n    print 1\n    fallthrough\n  case 2:\n    print 2\n}", "arms"),
        ("(n) {\n  case 1:\n    if (n > 0) { break; }\n    print 1\n    break;\n}", "arms"),
        ("(n) {\n  default:\n    print 1\n    break;\n  case 2:\n    print 2\n}", "arms"),
    ] {
        let text = format!("let n = 1i64\nswitch {cases}\n");
        let path = file("no-match", &text);
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(!is_good && err.contains("not `switch`") && err.contains(help), "{text}{out}{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
}

#[test]
fn types_with_fields_of_other_languages_are_structs() {
    let text = "\
package main

import (
\t\"fmt\"
\t\"strings\"
)

interface User { name: string; age?: int; readonly tags: string[] }
type Pair = {
  left: int,
  right: string,
};
type Point struct {
\tX, Y float64
\tNames map[string][]int
}

let main () =
  let u = { name: \"a\", age: Some 3, tags: [] }
  let p = Pair{right: \"x\", left: 1}
  let mut q = Point{X: 1.0, Y: 2.5, Names: Map.new}
  q.Names.insert \"b\" [1, 2]
  let ws = []string{\"a\", \"b\"}
  let ps = []Pair{{left: 2, right: \"y\"}, p}
  let zs = vec![0u8; 5]
  print \"#{u.name} #{u.age:?} #{u.tags.len} #{q.Y} #{q.Names.len} #{ws:?} #{ps[0].left} #{ps[1].right} #{zs.len}\"
";
    assert_eq!(printed_after_fix("fields", text), "a Some 3 0 2.5 1 [\"a\", \"b\"] 2 x 5\n");
}

/// These words are no words of Nozomi, so a program can have them as names.
#[test]
fn words_of_other_languages_can_be_functions() {
    let text = "\
struct Point
  x: i64

let interface (p: Point) = print p.x
let import (name: &String) = print name
let switch (p: Point) : i64 = p.x + 1

interface Point { x: 5 }
import \"abc\"
print (switch Point { x: 5 })
";
    let path = file("words", text);
    let (is_good, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    assert_eq!(out, "5\nabc\n6\n");
}

/// Two structs have these fields, or none.
#[test]
fn a_struct_without_its_name_needs_the_only_one() {
    for structs in ["struct A\n  x: i64\n\nstruct B\n  x: i64\n", "struct A\n  y: i64\n"] {
        let path = file("nameless", &format!("{structs}\nlet main () =\n  let p = {{ x: 1 }}\n  print p.x\n"));
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(!is_good && err.contains("a struct needs its name"), "{structs}{out}{err}");
    }
}

/// `(name.clone)` had no edit: without its end, the text had one bracket too few.
#[test]
fn a_copy_in_brackets_loses_only_its_clone() {
    let path = file(
        "clone-in-brackets",
        "\
let twice (n: u32) = n * 2

let main () =
  let n = 3u32
  let name = \"ann\"
  let other = (name.clone)
  print \"#{twice (n.clone)} #{other}\"
",
    );
    let (is_good, out, err) = nozomi(&["fix", "--allow-dirty", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert!(fixed.ends_with("  let other = name\n  print \"#{twice n} #{other}\"\n"), "{fixed}");
}

/// `let SUM = …` would look for a variant `SUM`.
#[test]
fn a_const_in_capitals_has_no_edit() {
    let path = file("const-capitals", "const SUM = print \"a\"\nprint \"b\"\n");
    let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(!is_good);
    assert!(err.contains("write `let sum = …`"), "{err}");
    assert!(!err.contains("nozomi fix"), "{err}");
}

/// What changes a constant changes a copy with a name, if that has only one possible place.
#[test]
fn a_changed_constant_gets_a_changeable_value() {
    let text = "\
const NAMES = [\"b\", \"a\"]

let last () =
  if true then print \"last\"
  print \"#{NAMES.pop:?}\"

let main () =
  last
  print \"#{NAMES:?}\"
";
    assert_eq!(printed_after_fix("changed-constant", text), "last\nSome \"a\"\n[\"b\", \"a\"]\n");

    let text = "const SIZES = [2, 1]\n\nfor mut size in SIZES\n  size += 1\n  print \"#{size}\"\n";
    assert_eq!(printed_after_fix("changed-constant", text), "3\n2\n");

    let text = "\
const COUNT = Atomic.new 2u32

let main () =
  let old = COUNT.fetch_add 1 .Relaxed
  print \"#{old}\"
";
    let path = file("constant-with-an-atomic", text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert!(is_good, "{out}{err}{fixed}");
    assert!(fixed.contains("  let count = COUNT\n  let old = count.fetch_add 1 .Relaxed\n"), "{fixed}");
}

/// More than one use, a loop, a part that may not run, and a name that is there already.
#[test]
fn a_changed_constant_without_one_place_keeps_its_help() {
    for (name, body) in [
        ("uses", "  NAMES.sort\n  print \"#{NAMES:?}\"\n"),
        ("while", "  while true\n    NAMES.sort\n"),
        ("for", "  for _ in 0..3\n    NAMES.sort\n"),
        ("then", "  if true then NAMES.sort\n"),
        ("fun", "  print \"#{Some 1i64 |> .map fun _ -> NAMES.pop:?}\"\n"),
        ("name", "  let names = 1i64\n  NAMES.sort\n  print \"#{names}\"\n"),
    ] {
        let text = format!("const NAMES = [\"b\", \"a\"]\n\nlet main () =\n{body}");
        let path = file(&format!("changed-constant-{name}"), &text);
        let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(!is_good && err.contains("`let mut names = NAMES`"), "{name}: {err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "{name}");
    }
}

/// The `const` of TypeScript holds what its line gives.
#[test]
fn a_const_in_a_script_is_a_let() {
    let text = "\
let twice (n: i64) : i64 =
  let sum = n
  sum * 2

const sum = twice 2
const xs: Vector<i64> = [1, sum]
print \"#{sum} #{xs.length}\"
";
    let path = file("const", text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(!is_good, "{out}{err}");
    let text = text.replace("const xs", "let xs");
    assert_eq!(printed_after_fix("const", &text), "4 2\n");

    let text = "let twice (n: i64) : i64 = n * 2\n\nconst most = twice 2\n\nlet show () = print most\n\nshow\n";
    let path = file("const", text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(!is_good && err.contains("`let most () = …`"), "{out}{err}");
}

#[test]
fn fix_puts_what_is_printed_in_one_text() {
    let macros = "\
let main () =
  let n = 3u32
  let xs = vec![1i64, 2, 3]
  let zeros = vec![0u8; 2]
  println!(\"{} {n:?} {:.2} {{x}} #{}\", xs.len(), 2.5, n)
  println!()
  println!(\"{}\", n + 1)
  println!(\"{1} {0}\", n, \"a\")
  print!(\"end {}\\n\", n)
  println!(\"{}\", format!(\"{:>5}|\", n))
  assert_eq!(xs.len(), 3)
  assert!(zeros.len() == 2)
  let t = f\"{n} is {n:03d}\"
  println!(\"{t}\")
";
    let calls = "\
let n = 3u32
let name = \"Ada\"
print(n, \"x\", name)
console.log(\"Hello\")
console.log(\"a\", n, n + 1)
console.log()
fmt.Println(n, \"items cost\", 2.5)
fmt.Printf(\"%s is %5d and %.2f%%\\n\", name, n + 1, 2.5)
printf(\"\\\"%d\\\"\\n\", n)
print fmt.Sprintf(\"many (%d)\", n)
";

    for (text, expected) in [
        (macros, "3 3 2.50 {x} #3\n\n4\na 3\nend 3\n    3|\n3 is 003\n"),
        (calls, "3 x Ada\nHello\na 3 4\n\n3 items cost 2.5\nAda is     4 and 2.50%\n\"3\"\nmany (3)\n"),
    ] {
        let path = file("printed", text);
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good, "{out}{err}");
        let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
        assert_eq!(out, expected, "{err}");
    }

    // Nothing here ends no line, spreads a value over several, or takes a message.
    for (line, help) in [
        ("print!(\"{n}\")", "every `print` ends its line"),
        ("printf(\"%d\", n)", "every `print` ends its line"),
        ("println!(\"{n:#?}\")", "shows a value on one line"),
        ("assert!(n > 2, \"small\")", "say what it checks in a comment"),
    ] {
        let path = file("undecided", &format!("let n = 3u32\n{line}\n"));
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(!is_good && err.contains(help), "{line}: {out}{err}");
    }
}

#[test]
fn a_type_of_another_language_is_renamed_everywhere() {
    let text = "\
struct Item
  name: string
  tags: Vec<string>

let total (xs: Vec<Vec<int>>) (string: string) : int =
  let mut seen: HashMap<string, int> = HashMap.new
  _ = seen.insert string.to_owned 2
  let mut sum = seen.len |> i64.truncate_from
  for x in xs
    sum += x.sum
  sum

let main () =
  let it = Item { name: \"a\".to_string(), tags: [] }
  print \"#{total [[1], [2, 3]] it.name} #{it.tags.len}\"
";
    let path = file("types", text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "7 0\n", "{err}");
}

/// Blocks, loops and results as Rust, C, Go and TypeScript write them.
#[test]
fn fix_takes_blocks_out_of_their_braces() {
    let loops = "\
struct Point {
  x: i64
  y: i64
}

impl Point {
  let sum &self : i64 {
    self.x + self.y
  }
}

const MAX: i64 = 4

let double (n: i64) : i64 { n * 2 }

let main() {
  let p = Point { x: 1, y: 2 }
  let mut i = 0;
  while (i < p.sum) {
    i += 1;
    for k in 0..MAX {
      if k == 1 { continue; }
      if (k > 2) {
        print k
      } else if (k == 0) {
        print \"zero\"
      } else {
        print \"two\"
      }
    }
  }
  loop {
    let small = if i > 5 { \"big\" } else { \"small\" }
    print small
    break
  }
  for i < 9 {
    i += double 1
  }
  for {
    break
  }
  print i
}
";
    let parts = "\
enum Shape { Circle(f64), Rect(f64, f64), Empty }
struct User { name: String, tags: Map<String, u32> }
struct Pair {
  a: u32,
  b: u32
}
enum Color {
  Red,
  Rgb { r: u8, g: u8 },
}

let area (s: &Shape) : f64 = {
  match s {
    Shape::Circle(r) => {
      let two = 2.0
      two * r
    },
    Shape::Rect(a, b) if a > 1.0 => a * b,
    _ => { 0.0 }
  }
}

let main () =
  let u = User { name: \"Ana\", tags: Map.new };
  print u.name
  match u.name.len { 3 => print \"three\", _ => print \"other\" }
  let p = Pair { a: 1, b: 2 }
  if p.a == p.b { return; } else { print \"no\" }
  print \"#{area &(Shape.Circle 1.0)}\"
  let _ = Color.Red
";

    let functions = "\
struct Point
  x: f64
  y: f64

impl Point
  pub fn length(&self) -> f64 {
    (self.x * self.x + self.y * self.y).sqrt
  }
  fn grow(&mut self, by: f64) {
    self.x += by;
  }

fn total(xs: &Vector<i64>, mut start: i64,) -> i64 {
  for x in xs {
    start += x;
  }
  start
}
function add(a: i64, b: i64): i64 { return a + b; }
func both(a, b i64) i64 {
  return a + b
}
def twice(x):
  let y = 2 * x
  for i in 0i64..2:
    if i > 5:
      return y
  return y
def named(x: i64) -> i64:
  return x + 1
void greet(String name) {
  print name
}
async fn wait(n: i64) -> i64 { n }

fn main() {
  let xs = [1, 2];
  print \"#{total &xs 1} #{add 1 2} #{both 1 2} #{twice 4i64} #{named 1}\"
  greet \"ana\"
}
";

    let headers = "\
let split (n: i64) : (i64, i64) = (n / 10, n % 10)

let both (n: i64) : (i64, i64) =
  return n, n + 1

let half (n: i64) : Result<i64, String> =
  if n % 2 == 1 then fail \"odd\"
  return n / 2, nil

let main () =
  let xs = [\"a\", \"b\"]
  for i := 0; i < 2; i++ {
    print i
  }
  for (let i = 0; i <= 2; ++i) print i
  for (int j = 1; j < xs.len; j += 1) {
    print xs[j]
  }
  for i, x := range xs {
    print \"#{i} #{x}\"
  }
  for _, x := range xs {
    print x
  }
  for i := range xs {
    print i
  }
  for (const x of xs) {
    print x
  }
  for (auto x : xs) {
    print x
  }
  let mut sum = 0
  for (int i = 0; i < 3; i++) sum += i;
  for (const x of xs) print x;
  print sum
  a, b := split 42
  let c, d = both 1
  let e = 1, 2
  if x := half 4; x.is_ok {
    print \"#{a} #{b} #{c} #{d} #{e.1}\"
  }
";

    for (text, expected) in [
        (loops, "zero\ntwo\n3\nzero\ntwo\n3\nzero\ntwo\n3\nsmall\n9\n"),
        (functions, "4 3 3 8 2\nana\n"),
        (parts, "Ana\nthree\nno\n2.0\n"),
        (headers, "0\n1\n0\n1\n2\nb\n0 a\n1 b\na\nb\n0\n1\na\nb\na\nb\na\nb\n3\n4 2 1 2 2\n"),
    ] {
        let path = file("braces", text);
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good, "{out}{err}");
        let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
        assert_eq!(out, expected, "{err}");
    }
}

#[test]
fn texts_in_brackets_become_one_text() {
    for (line, expected) in [
        ("print ((\"a\") + \"b\")", "print \"ab\""),
        ("print (((\"a\" + \"b\")))", "print \"ab\""),
        ("print((\"a\" + (name)))", "print \"a#{name}\""),
        ("print (\"a\".upper + ((name).lower))", "print \"#{\"a\".upper}#{name.lower}\""),
        ("print (name + \"!\").len", "print \"#{name}!\".len"),
    ] {
        let path = file("texts-in-brackets", &format!("let main () =\n  let name = \"b\"\n  {line}\n  print name\n"));
        nozomi(&["fix", path.to_str().unwrap()]);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().nth(2).unwrap().trim(), expected);
        let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(is_good, "{text}{err}");
    }

    // Nothing takes a comment away unasked.
    let line = "  print (\"a\" /* why */ + \"b\")";
    let path = file("texts-with-a-comment", &format!("let main () =\n{line}\n"));
    nozomi(&["fix", path.to_str().unwrap()]);
    assert!(std::fs::read_to_string(&path).unwrap().contains(line));
}

#[test]
fn a_reduce_with_a_start_becomes_a_fold() {
    let text = "\
struct Item
  price: i64

let main () =
  let items = [Item { price: 1 }, Item { price: 2 }]
  let total = items.reduce((sum, x) => sum + x.price, 0)
  let more = items.reduce((sum, x) => sum + x.price, 1 + 2);
  let words = [\"a\", \"b\"].reduce((all, w) => all + w, \"\")
  print \"#{total} #{more} #{words}\"
";
    assert_eq!(printed_after_fix("reduce", text), "3 6 ab\n");

    // The same behind our closure.
    let text = "\
let main () =
  let xs = [1i64, 2]
  let a = xs |> .iter |> .reduce (fun a b -> a + b) 10
  let b = xs.reduce (fun a b -> a + b) (20 + 1)
  let c = xs.reduce 5 (+)
  print \"#{a} #{b} #{c}\"
";
    assert_eq!(printed_after_fix("reduce-of-ours", text), "13 24 8\n");

    // The rest of the chain would belong to the start.
    let path = file("reduce-in-a-chain", "let main () =\n  print [1i64].reduce((a, b) => a + b, 0).abs\n");
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(!is_good, "{out}");
    assert!(err.contains("`xs.fold 0 (fun a b -> …)`"), "{err}");
}

#[test]
fn a_printed_list_is_shown_as_debug_text() {
    let text = "\
let show_all (xs: &Vector<i64>) = print xs

let main () =
  let words = [\"a\", \"b\"]
  let pair = (1i64, true)
  let mut ages = Map.new
  ages.insert \"ana\" 3i64
  print words
  print pair
  print ages
  print [1i64, 2]
  show_all [4, 5]
";
    let expected = "[\"a\", \"b\"]\n(1, true)\n{\"ana\": 3}\n[1, 2]\n[4, 5]\n";
    assert_eq!(printed_after_fix("print-list", text), expected);

    // Inside a text, for a type of the program and for what may be missing it is a question.
    for line in ["print words.first", "print \"all: #{words}\"", "print (Point { x: 1 })", "print word"] {
        let path = file(
            "print-question",
            &format!(
                "struct Point\n  x: i64\n\nlet main () =\n  let words = [\"a\"]\n  \
                 let word: Result<i64, String> = Ok 1\n  {line}\n"
            ),
        );
        let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(!is_good && err.contains("missing-impl"), "{line}: {err}");
        assert!(std::fs::read_to_string(&path).unwrap().contains(line), "{line}");
    }
}

#[test]
fn declarations_of_cpp_become_lets() {
    let text = "\
let main () =
  std::vector<int> xs = {1, 2, 3};
  std::vector<std::string> names;
  const std::string word = \"abc\";
  std::map<std::string, int> ages;
  std::vector<std::vector<int>> grid = {{1, 2}, {3}};
  std::vector<int> ys{4, 5};
  names.push \"a\"
  ages.insert \"ana\" 3
  print \"#{xs:?} #{names:?} #{word} #{ages:?} #{grid:?} #{ys:?}\"
";
    let expected = "[1, 2, 3] [\"a\"] abc {\"ana\": 3} [[1, 2], [3]] [4, 5]\n";
    assert_eq!(printed_after_fix("cpp", text), expected);

    // Ten zeros, not a list of two.
    let path = file("cpp-sized", "let main () =\n  std::vector<int> xs(10, 0)\n  print xs.len\n");
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(!is_good && err.contains("write `let xs: Vector<i64> = …`"), "{err}");
}

#[test]
fn a_module_in_braces_is_a_file_of_its_own() {
    let text = "mod shapes {\n  pub fn area(w: f64) -> f64 {\n    w * w\n  }\n}\n\nlet main () = print 1\n";
    let path = file("rust-module", text);
    let (is_good, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(!is_good && err.contains("a module is a file of its own"), "{err}");
    assert!(err.contains("into the file `shapes.nz`") && err.contains("1 error"), "{err}");
}

/// One sign or some spaces too many or too few, and nothing else is wrong.
#[test]
fn a_slip_is_taken_out() {
    let program = "\
struct Item
  name: String
  price: i64

trait Named
  val name_of : &self -> i64 -> String

impl Named for Item
  let name_of &self n = \"#{self.name} #{n}\"

let total (items: &Vector<Item>) (extra: i64) =
  let sum = items.fold 0 (fun sum x -> sum + x.price)
  sum + extra

let main () =
  let items = [Item { name: \"tea\", price: 2 }]
  let mut count = 0i64
  for item in &items
    count += item.price
    print (item.name_of count)
  count = (count + 1) * 2
  print count
  print (total items 1)
";
    let slips = [
        // (right, wrong, what the only error says)
        ("(fun sum x -> sum + x.price)", "(fun sum x -> sum + x.price", "nothing closes this `(`"),
        ("(fun sum x -> sum + x.price)", "((fun sum x -> sum + x.price)", "this `(` is one too many"),
        ("let main () =", "let main (() =", "this `(` is one too many"),
        ("let main () =", "let main ()) =", "this `)` is one too many"),
        ("(extra: i64) =", "(extra: i64)) =", "this `)` is one too many"),
        ("(extra: i64) =", "(extra: i64)", "the first line of a function ends with `=`"),
        ("(item.name_of count)", "item.name_of count)", "a `(` is missing in this line"),
        ("(fun sum x ->", "(sum x ->", "a closure starts with `fun`"),
        ("sum x -> sum", "sum x sum", "a `->` is missing in this line"),
        ("&self -> i64", "&self i64", "a `->` is missing in this line"),
        ("  count = (count", "  count (count", "a `=` is missing in this line"),
        ("  price: i64", "price: i64", "this line starts with no space, and the one above it with 2 spaces"),
        ("  print (total", "    print (total", "this line starts with 4 spaces, and the one above it with 2 spaces"),
        ("  let name_of", "let name_of", "this line starts with no space, like the one above it"),
        ("  sum + extra", "    sum + extra", "this line starts with 4 spaces, and the one above it with 2 spaces"),
        ("  let mut count", "let mut count", "this line starts with no space, and the one above it with 2 spaces"),
        ("  let mut count", "     let mut count", "this line starts with 5 spaces, and the one above it with 2 spaces"),
    ];

    for (right, wrong, message) in slips {
        let text = program.replacen(right, wrong, 1);
        let path = file("slip", &text);
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(err.contains(message) && err.contains("1 error\n"), "{wrong}: {err}");
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good, "{wrong}: {out}{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), program, "{wrong}");
    }
}

/// The value of the next line isn't meant for this `print`.
#[test]
fn a_line_of_its_own_is_no_argument() {
    let text = "let main () =\n  let shout () = print \"called\"\n    shout\n";
    assert_eq!(printed_after_fix("own-line", text), "called\n");
}

/// Two places would be right, and `nozomi fix` doesn't choose one.
#[test]
fn a_slip_with_two_places_is_only_told() {
    for (text, message) in [
        ("let main () =\n  let n = 2i64\n  print (n + 3 * n - (n + 1)\n", "nothing closes this `(`"),
        (
            "let main () =\n  let mut n = 2i64\n  for i in 0..3\n    if i == n then\n      print i\n     n += 1\n  print n\n",
            "this line starts with 5 spaces, and the one above it with 6 spaces",
        ),
    ] {
        let path = file("slip-with-two-places", text);
        let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(!is_good && err.contains(message) && err.contains("1 error\n"), "{err}");
        assert!(!err.contains("  |\n3 -"), "{err}");
    }
}

/// These would be accepted then, and do something else.
#[test]
fn what_may_be_another_mistake_has_no_edit() {
    let swapped = "\
let add (all: &mut Vector<i64>) (more: &Vector<i64>) = all.extend more.iter

let main () =
  let numbers = [1i64]
  let mut all = [2i64]
  add numbers &mut all
  print all.len
";
    let other_name = "\
struct Person
  name: String

let main () =
  let zed = Person { name: \"Zed\" }
  let mut all = [Person { name: \"Ada\" }]
  for mut p in all
    p = &zed
    print p.name
";

    // A copy would get the item, and nobody has that.
    let kept_in_a_copy = "\
let keep<T> (x: T) (all: &mut Vector<T>) = all.push x

let main () =
  let word = \"abc\"
  let all: Vector<&String> = []
  keep &word &mut all
  print \"#{all:?}\"
";
    let path = file("kept-in-a-copy", kept_in_a_copy);
    nozomi(&["fix", path.to_str().unwrap()]);
    assert!(!std::fs::read_to_string(&path).unwrap().contains(".map .clone"));

    for text in [swapped, other_name] {
        let path = file("another-mistake", text);
        let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(!is_good && err.contains("missing-mut-borrow"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
}

/// It is changed three times, but that is one mistake.
#[test]
fn a_name_without_its_mut_is_one_error() {
    let text = "\
let main () =
  let count = 0i64
  let names = [\"b\", \"a\"]
  count += 1
  names.sort
  count += 2
  count *= 2
  print \"#{count} #{names:?}\"
";
    let path = file("one-mut", text);
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert_eq!(err.matches("`count` can't be changed").count(), 1, "{err}");
    assert!(err.contains("`names` can't be changed") && err.contains("2 errors"), "{err}");
    assert_eq!(printed_after_fix("one-mut", text), "6 [\"a\", \"b\"]\n");
}

/// One `0` among floats made each float an error, or offered `0i64`.
#[test]
fn a_whole_number_among_floats_gets_its_point() {
    let program = "\
let half (x: f64) = x / 2.0

let main () =
  let part: f32 = 1.0 / 4.0
  let mixed = [2.0, 2.5, 3.5]
  let low: Vector<f32> = [-128.0, -128.9, -0.5]
  let sum = [1.5, 2.5].fold 0.0 (+)
  let most = [1.5, 2.5].fold 3.0 (fun a b -> if a > b then a else b)
  let empty: Vector<f64> = Vector.filled 4 6.0
  let area = 7.0 * 1.5
  print \"#{part} #{mixed:?} #{low:?} #{sum} #{most} #{empty:?} #{area} #{half 8.0}\"
";

    for right in ["1.0 /", "[2.0", "-128.0", "fold 0.0", "fold 3.0", "4 6.0", "7.0 *", "half 8.0"] {
        let wrong = right.replacen(".0", "", 1);
        let path = file("point", &program.replacen(right, &wrong, 1));
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(err.contains("found a whole number") && err.contains("1 error\n"), "{wrong}: {err}");
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(is_good, "{wrong}: {out}{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), program, "{wrong}");
    }
}

/// Another number is as likely wrong here, or nothing says that it is a float.
#[test]
fn a_whole_number_that_may_be_meant_stays() {
    for text in [
        "let scale (by: f64) (n: u32) = by * n.to_f64\n\nlet main () = print (scale 2 1.5)\n",
        "let main () =\n  let sum = 1 + 2 + 1.5\n  print sum\n",
    ] {
        let path = file("no-point", text);
        let (is_good, _, _) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(!is_good);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    let path = file("no-point", "let main () =\n  let count = 99\n  print \"ok\"\n");
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good && std::fs::read_to_string(&path).unwrap().contains("99i64"), "{out}{err}");
}

#[test]
fn a_function_does_not_see_a_variable_of_the_script() {
    let program = |start: &str| format!("{start} limit = 3\n\nlet show (n: u32) = n + limit\n\nprint (show limit)\n");
    let help = "a function doesn't see the variables of the script: take `limit` as a parameter";
    let constant = format!("{help}, or make it a `const` if it never changes");
    assert_shown("of-the-script", &program("let"), &[(&constant, "")]);
    let err = shown("of-the-script", &program("let mut"));
    assert!(err.contains(&format!("= help: {help}\n")), "{err}");
}

/// Each call of `size` had an error with the same edit in the first line. Another function may
/// give it away on purpose, so that has its own.
#[test]
fn a_function_without_its_borrow_is_one_error() {
    let text = "\
let size (names: Vector<String>) = names.len

let twice (names: Vector<String>) =
  print (size names)
  print (size names)

let main () =
  let names = [\"b\", \"a\"]
  print (size names)
  print (size names)
  print (size names)
  let more = [\"c\"]
  print (size more)
  print (size more)
  twice more.clone
";
    let path = file("one-borrow", text);
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert_eq!(err.matches("`size` only reads `names`: let it take a `&`").count(), 2, "{err}");
    assert!(err.contains("2 errors\n") && err.contains("main.nz:5:") && err.contains("main.nz:10:"), "{err}");
}

/// A list and a Result have what is in them, so the help is about that.
#[test]
fn the_help_names_the_type_inside() {
    let hints = |line: &str| {
        let types = "struct Point\n  x: u32\n\nenum Why\n  | Late\n\nstruct Fine deriving Eq\n  x: u32\n";
        let text = format!("{types}\nlet main () =\n  let p = Point {{ x: 1 }}\n{line}\n  print p.x\n");
        let (_, _, err) = nozomi(&["check", file("inside", &text).to_str().unwrap()]);
        err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).map(str::to_string).collect::<Vec<_>>()
    };
    let point = "`Point` lacks `Eq`: derive it, `struct Point deriving Eq`";
    let why = "`Why` lacks `Eq`: derive it, `enum Why deriving Eq`";
    let pair = "  let a: Result<Point, Why> = Ok p.clone\n  print (a == a)";

    assert!(hints(pair).contains(&point.to_string()), "{:?}", hints(pair));
    assert_eq!(hints("  let a: Result<Fine, Why> = Err Why.Late\n  print (a == a)"), [why]);
    assert_eq!(hints("  print ([(1u32, [p])] == [])"), [point]);
    assert_eq!(hints("  print (p == p)"), ["derive it: `struct Point deriving Eq`"]);

    let all =
        "  let read () : Result<Vector<u32>, String> = Ok (try [\"1\"].map (fun t -> t.parse))\n  print read.is_ok";
    assert!(hints(all).contains(&"`.all_ok` gives all the values, or the first error".to_string()));
    let all = "  let read () : Vector<u32>? = Some (try [Some 1u32])\n  print read.is_some";
    assert_eq!(hints(all), ["`.all_some` gives all the values, or `None`"]);
}

/// What a newcomer writes on the first day, and what `fix` makes of it. Each of them got an edit that
/// led to the next error before.
#[test]
fn the_edit_for_a_first_program_is_right() {
    let cases = [
        // A variant with `::` is no list.
        (
            "enum Expr\n  | Num i64\n  | Neg i64\n\nlet value (e: Expr) =\n  match e with\n    | Expr::Num n -> n\n    | Expr::Neg n -> -n\n\nprint (value (Expr::Neg 3))\n",
            "    | Expr.Num n -> n\n    | Expr.Neg n -> -n\n",
            "-3\n",
        ),
        // The items of a Map are pairs, and its first name is no place.
        (
            "let mut counts: Map<String, u32> = Map.new\ncounts[\"a\"] = 1\nfor name, n := range counts {\n  print \"#{name} #{n}\"\n}\n",
            "for (name, n) in counts\n",
            "a 1\n",
        ),
        (
            "let mut counts: Map<String, u32> = Map.new\ncounts[\"a\"] = 1\nfor name := range counts {\n  print name\n}\n",
            "for name in counts.keys\n",
            "a\n",
        ),
        ("for i := range 3 {\n  print (i + 1i32)\n}\n", "for i in 0..3\n", "1\n2\n3\n"),
        // One edit for all of it, not two that touch.
        ("let n = 2\nlet row = vec![0u8; n + 1]\nprint \"#{row:?}\"\n", "let row = Vector.filled (n + 1) 0u8\n", "[0, 0, 0]\n"),
        ("let rows = vec![vec![1u8; 2]; 2]\nprint \"#{rows:?}\"\n", "let rows = Vector.filled 2 (Vector.filled 2 1u8)\n", "[[1, 1], [1, 1]]\n"),
        // A default of Python.
        (
            "let line length=16 = \"-\".repeat length\n\nprint (line ~length:3)\n",
            "let line ~(length = 16) = \"-\".repeat length\n",
            "---\n",
        ),
        ("let twice (n: u32) : u32 =>\n  n * 2\n\nprint (twice 2)\n", "let twice (n: u32) : u32 =\n", "4\n"),
    ];

    for (i, (wrong, line, printed)) in cases.iter().enumerate() {
        let path = file(&format!("first_program_{i}"), wrong);
        let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
        let fixed = std::fs::read_to_string(&path).unwrap();
        assert!(is_good, "{fixed}\n{out}{err}");
        assert!(fixed.contains(line), "{fixed}\n{out}{err}");
        let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
        assert_eq!(out, *printed, "{fixed}\n{err}");
    }
}

/// Where the right line isn't known, the help says it, and no edit guesses.
#[test]
fn the_help_for_a_first_program_has_no_wrong_edit() {
    let cases = [
        (
            "let mut groups: Map<String, u32> = Map.new\ngroups[\"a\"] ??= 1\nprint groups.len\n",
            "`groups[\"a\"] += 1` starts at 0 in a Map, and `groups[\"a\"].push x` at an empty Vector",
        ),
        (
            "let mut best: u32? = None\nbest ??= 1\nprint \"#{best:?}\"\n",
            "write `if best.is_none then best = Some …` on a line of its own",
        ),
        ("let Clamp (x: i64) : i64 = x.min 9\n\nprint (Clamp 12)\n", "write `clamp`, also where it is called"),
    ];

    for (i, (wrong, help)) in cases.iter().enumerate() {
        let path = file(&format!("first_help_{i}"), wrong);
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(err.contains(&format!("= help: {help}\n")), "{err}");
        assert!(!err.contains("\n+ ") && !err.contains(" + "), "an edit in\n{err}");
    }

    let text = "\
let mut groups: Map<String, u32> = Map.new
let mut best: u32? = None
let mut lists: Map<String, Vector<u32>> = Map.new
groups[\"a\"] += 1
lists[\"a\"].push 3
if best.is_none then best = Some 1
print \"#{groups:?} #{lists:?} #{best:?}\"
";
    let (_, out, err) = nozomi(&["run", file("first_help", text).to_str().unwrap()]);
    assert_eq!(out, "{\"a\": 1} {\"a\": [3]} Some 1\n", "{err}");
}

/// The name of a module stays as the file declares it, in the code and in a `use`.
#[test]
fn fix_keeps_the_name_of_an_own_module() {
    let text = "mod geometry\n\nuse geometry::Rect\n\nlet r = Rect { w: 2, h: 3 }\nprint (geometry::area &r)\n";
    let path = file("own_module", text);
    let module = "struct Rect\n  w: u32\n  h: u32\n\nlet area (r: &Rect) : u32 = r.w * r.h\n";
    std::fs::write(path.with_file_name("geometry.nz"), module).unwrap();
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    assert!(is_good, "{out}{err}");
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert!(fixed.contains("use Crate.geometry.Rect\n") && fixed.contains("(geometry.area r)"), "{fixed}");
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "6\n", "{err}");
}

/// A name from another language leads to what the library has, not to the name that looks alike.
#[test]
fn a_function_of_another_library_leads_to_ours() {
    let cases = [
        ("print (Fs.list_dir \".\").is_ok", "it is called `read_dir`"),
        ("print (Random.pick &[1u32, 2])", "write `let mut rng = Random.rng`, and then `rng.pick &xs` or `rng.shuffle &mut xs`"),
        ("print (Random.randint 1 6)", "`Random.below 6u32` gives a number from 0 to 5"),
        ("print (Process.env \"HOME\")", "`Env.get \"HOME\"` gives one as an Option, and `Env.vars` all of them"),
        ("print (Json.dumps 1)", "`value.to_text` gives the text of a `Json.Value`"),
        (
            "print process.argv",
            "`Env.get \"HOME\"` reads the environment, `Env.args` the arguments, and `Process.exit 1` ends the program",
        ),
        (
            "use Nozomi.Http",
            "HTTP is a package: type `nozomi add http --git https://github.com/nozomi-lang/nozomi`, and then write `use Http`",
        ),
        (
            "use Http",
            "HTTP is a package: type `nozomi add http --git https://github.com/nozomi-lang/nozomi`, and then write `use Http`",
        ),
    ];

    for (i, (line, help)) in cases.iter().enumerate() {
        let path = file(&format!("other_library_{i}"), &format!("{line}\n"));
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        let hints: Vec<&str> = err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).collect();
        assert_eq!(hints, [*help], "{err}");
    }

    let text = "\
let mut rng = Random.rng
let mut xs = [1u32, 2, 3]
rng.shuffle &mut xs
print \"#{(rng.pick &xs).is_some} #{xs.len} #{(Fs.read_dir \".\").is_ok} #{(Env.get \"HOME\").is_some} #{Random.below 6u32 < 6}\"
";
    let (_, out, err) = nozomi(&["run", file("our_library", text).to_str().unwrap()]);
    assert_eq!(out, "true 3 true true true\n", "{err}");
}

/// What other languages write in the first hour, and what stands there in Nozomi.
#[test]
fn a_habit_of_another_language_gets_its_line() {
    let cases = [
        ("type Id = string | number\n", "write `enum Id`, and below it a line for each, such as `| Text String`"),
        (
            "let show (m: Map<String, i64>) = print m.len\n\nshow {\"a\": 1}\n",
            "write `let mut m = Map.new` and `m[\"a\"] = 1`",
        ),
        ("let run f = f ()\n\nrun (move || 1i64)\n", "write `fun () -> …`"),
        (
            "print \"#{Box.new 1i64}\"\n",
            "leave it out: a type can hold itself, as in `next: Node?`, and a new value needs no `Box.new`",
        ),
        (
            "print 1\n\n#[cfg(test)]\nmod tests {\n  fn one() {}\n}\n",
            "tests need no module: write each `#[test]` beside the code, without the braces",
        ),
    ];

    for (i, (wrong, help)) in cases.iter().enumerate() {
        let path = file(&format!("habit_{i}"), wrong);
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(err.contains(&format!("= help: {help}\n")), "{err}");
    }

    let first = "print 1\n\n#[cfg(test)]\nlet one () = ()\n";
    let (_, _, err) = nozomi(&["check", file("habit_cfg", first).to_str().unwrap()]);
    assert!(err.contains("leave it out: tests stand beside the code, and only `nozomi test` runs them"), "{err}");
}

/// A type with a float can't derive `Eq`, so that isn't the help.
#[test]
fn a_float_inside_needs_an_impl() {
    let hints = |line: &str| {
        let types = "enum Value\n  | Null\n  | Float f64\n\nenum Answer\n  | Done\n  | Rows Vector<Value>\n";
        let text = format!("{types}\n{line}\n");
        let (_, _, err) = nozomi(&["check", file("float-inside", &text).to_str().unwrap()]);
        err.lines().filter_map(|l| l.trim().strip_prefix("= help: ")).map(str::to_string).collect::<Vec<_>>()
    };
    let eq = "`Value` holds a float, which has no `Eq`: write `impl Eq for Value`, with `.ieee_eq` for the float";
    let hash = "`Value` holds a float, which has no `Hash`. Its text can be a key, as in `\"#{x}\"`, or a SortedMap \
                takes the value itself, with an `impl Ord for Value`";

    assert_eq!(hints("let main () = print (Value.Null == .Null)"), [eq]);
    assert_eq!(hints("let main () = print ([Answer.Done] == [])"), [eq]);
    assert_eq!(
        hints("let main () = print (Answer.Done == .Done)"),
        [format!("{eq}. Then derive it: `enum Answer deriving Eq`")]
    );
    assert_eq!(hints("struct Half deriving Eq\n  part: Value\n\nlet main () = ()"), [eq]);
    assert_eq!(hints("let main () =\n  let mut all: Map<Value, u32> = Map.new\n  all[.Null] += 1"), [hash]);

    // With its own `==`, the rest can derive it.
    let own = "impl Eq for Value\n  let eq &self other = false\n\nlet main () = print (Answer.Done == .Done)";
    assert_eq!(hints(own), ["derive it: `enum Answer deriving Eq`"]);
}

/// Only `+`, `-`, `*`, `/` and `%` have a form with `=`.
#[test]
fn other_signs_have_no_form_that_assigns() {
    let text = "let main () =
  let mut flags = 1u32
  flags |= 4
  flags &= 5
  flags ^= 1 + 2
  flags <<= 2
  flags +%= 3
  let mut xs = [1u8, 2]
  xs[0] ^= xs[1]
  xs[0] ||= 4
  print (flags, xs[0])
";
    let fixed = "let main () =
  let mut flags = 1u32
  flags = flags || 4
  flags = flags && 5
  flags = flags ^ (1 + 2)
  flags = flags << 2
  flags = flags +% 3
  let mut xs = [1u8, 2]
  xs[0] = xs[0] ^ xs[1]
  xs[0] = xs[0] || 4
  print (flags, xs[0])
";
    let path = file("assigning-signs", text);
    let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
    assert!(err.contains("Nozomi has no `|=`") && err.contains("write `flags = flags || …`"), "{err}");
    let (_, _, err) = nozomi(&["fix", "--allow-dirty", path.to_str().unwrap()]);
    assert_eq!(std::fs::read_to_string(path).unwrap(), fixed, "{err}");
}

#[test]
fn methods_of_other_languages_get_what_to_write() {
    let help = |line: &str| {
        let text = format!("let main () =\n  let mut slot = Some 5u32\n  let bytes = [1u8, 2]\n  {line}\n");
        let (_, _, err) = nozomi(&["check", file("methods-of-others", &text).to_str().unwrap()]);
        err.lines().find_map(|l| l.trim().strip_prefix("= help: ")).unwrap_or(&err).to_string()
    };
    assert_eq!(help("slot.replace 6"), "`replace &mut x (Some value)` puts a value there, and gives the old one");
    assert!(help("print slot.to_vector.len").contains("`| Some v -> [v]` and `| None -> []`"));
    assert_eq!(help("print (bytes.starts_with [1])"), "write `xs.len >= ys.len && xs[..ys.len] == ys`");
    assert!(help("print 2.5.to_bits").contains("`text.parse` reads the same number again"));
    let from = "enum Problem\n  | File String\n\nimpl From<String> for Problem\n  let from text = .File text\n\nlet main () = ()\n";
    let (_, _, err) = nozomi(&["check", file("from-of-rust", from).to_str().unwrap()]);
    assert!(err.contains("a variant such as `| File Io.Error from` lets `try` do it"), "{err}");
}

/// What `check` shows for this program.
fn shown(name: &str, program: &str) -> String {
    let path = file(name, program);
    nozomi(&["check", path.to_str().unwrap()]).2
}

/// `Err .BadLine n`, where the `n` belongs to the variant inside.
#[test]
fn a_variant_inside_another_gets_its_parentheses() {
    let program = |arms: &str| {
        format!(
            "enum Problem\n  | BadLine u32\n  | Sides u32 u32\n  | NoFile\n\nlet show (r: &Result<u32, Problem>) =\n  \
             match r with\n{arms}\n\nlet main () =\n  show (Err .NoFile)\n"
        )
    };
    let arms =
        "    | Ok n -> print n\n    | Err .BadLine n -> print n\n    | Err .Sides a b -> print \"#{a} #{b}\"\n    \
                | Err .NoFile -> print \"none\"";
    let right = arms.replace(".BadLine n", "(.BadLine n)").replace(".Sides a b", "(.Sides a b)");
    assert_eq!(fixed("variant-inside", &program(arms)), program(&right));

    let fewer = program("    | Err (.Sides a) -> print a\n    | Err (.Sides) -> print 1u32\n    | _ -> ()");
    let err = shown("variant-fewer", &fewer);
    assert!(err.contains("+     | Err (.Sides a _) -> print a\n"), "{err}");
    assert!(err.contains("if you don't need what it holds, write `.Sides { .. }`"), "{err}");
}

/// `...rest` of JavaScript, `*rest` of Python and `rest..`.
#[test]
fn the_rest_of_a_list_is_known_from_other_languages() {
    for wrong in ["...rest", "*rest", "rest..", ".. rest", ".. as rest", "rest @ .."] {
        let program = |rest: &str| {
            format!(
                "let main () =\n  let xs = [1u32, 2, 3]\n  match xs with\n    | [first, {rest}] -> print \"#{{first}} \
                 #{{rest:?}}\"\n    | _ -> ()\n"
            )
        };
        assert_eq!(fixed("rest", &program(wrong)), program("..rest"), "{wrong}");
    }

    let all = "let main () =\n  match [1u32] with\n    | [first, ...] -> print first\n    | _ -> ()\n";
    assert_eq!(fixed("rest", all), all.replace("...", ".."));
}

#[test]
fn the_bits_of_other_languages_get_our_signs() {
    let program = |line: &str| {
        format!(
            "let bits (a: u8) (b: u8) (x: bool) (y: bool) =\n  print \"#{{a}} #{{b}} #{{x}} #{{y}}\"\n  {line}\n\n\
             let main () = bits 1 2 true false\n"
        )
    };

    for (wrong, right) in [
        ("print (x | y)", "print (x || y)"),
        ("let c = x | !y\n  print c", "let c = x || !y\n  print c"),
        ("if x | y then print a", "if x || y then print a"),
        ("print (x | y | true)", "print (x || y || true)"),
        ("print (x | y)\n  print (y | x)", "print (x || y)\n  print (y || x)"),
        ("print (a == 1 && (x | y))", "print (a == 1 && (x || y))"),
        ("print (~a)", "print (!a)"),
        ("let c = ~a && b\n  print c", "let c = !a && b\n  print c"),
    ] {
        assert_eq!(fixed("bits-signs", &program(wrong)), program(right), "{wrong}");
    }

    // Two numbers can be meant as bits, or as a yes and a no. Around a `|`, others read `==` and `&&`
    // in another order. And `||` can leave out the call on its right.
    for (line, help) in [
        ("print (a | b)", "write `||`, which also joins the bits of two numbers"),
        ("print (x | a)", "write `||`, which also joins the bits of two numbers"),
        ("print (x | y.clone)", "write `||`, which also joins the bits of two numbers"),
        ("print (a == 1 | b == 2)", "with parentheses around what belongs together"),
        ("print (x | y && x)", "with parentheses around what belongs together"),
        ("if x == y | x then print a", "with parentheses around what belongs together"),
    ] {
        let (is_good, err, now) = fix_as_it_goes("bits-no-guess", &program(line));
        assert!(!is_good && err.contains(help) && !err.contains(" + "), "{line}: {err}");
        assert_eq!(now, program(line));
    }
}

/// What `nozomi fix` says and leaves, also where it can't solve all.
fn fix_as_it_goes(name: &str, program: &str) -> (bool, String, String) {
    let path = file(name, program);
    let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
    (is_good, err, std::fs::read_to_string(&path).unwrap())
}

/// An edit that is only shown looks like one that `nozomi fix` has made.
#[test]
fn it_says_which_edits_it_did_not_make() {
    let one = "struct Post\n  title: String\n  text: String\n\nlet main () =\n  let p = Post { title: \"a\", text: \"b\" }\n  \
               print p.titel\n";
    let (_, err, now) = fix_as_it_goes("not-made", one);
    assert_eq!(now, one);
    let last = err.lines().last().unwrap();
    assert_eq!(last, "1 edit shown above wasn't made: only you know if that is what you want", "{err}");

    let two = one.replace("  print p.titel", "  print p.titel\n  print p.txet");
    let (_, err, _) = fix_as_it_goes("not-made", &two);
    let last = err.lines().last().unwrap();
    assert_eq!(last, "2 edits shown above weren't made: only you know if that is what you want", "{err}");

    // Nothing is shown, so there is nothing to say.
    let (_, err, _) = fix_as_it_goes("not-made", "let main () =\n  let n: u32 = \"a\"\n  print n\n");
    assert!(err.ends_with("1 error\n"), "{err}");
}

/// Of two mistakes in one field, the one that helps is the name.
#[test]
fn the_only_missing_field_is_offered_for_an_unknown_one() {
    let program = |post: &str| {
        format!(
            "struct Post\n  id: u32\n  title: String\n\nlet main () =\n  let id = 1u32\n  let t = \"x\"\n  \
             let p = Post {{ {post} }}\n  print \"#{{p.id}} #{{p.title}} #{{t}}\"\n"
        )
    };

    for (wrong, right) in [("id, t", "id, title: t"), ("id, heading: t", "id, title: t")] {
        let err = shown("only-field", &program(wrong));
        assert!(err.contains("= help: only its field `title` is missing: is this the value for it?"), "{err}");
        assert!(err.contains(&format!("+   let p = Post {{ {right} }}\n")) && err.contains("\n1 error\n"), "{err}");
    }

    // It is no text, so it can't be the title.
    let err = shown("only-field", &program("id, size: 3u32"));
    assert!(err.contains("the field `title` of `Post` is missing") && err.contains("has no field `size`"), "{err}");
}

#[test]
fn all_missing_fields_are_one_error() {
    let program = "struct Post\n  id: u32\n  title: String\n  stars: u32\n  by: String\n\nlet main () =\n  \
                   let p = Post { title: \"x\" }\n  print \"#{p.id} #{p.title} #{p.stars} #{p.by}\"\n";
    let err = shown("missing-fields", program);
    let message = "error[type-mismatch]: the fields `id`, `stars` and `by` of `Post` are missing\n";
    assert!(err.contains(message) && err.contains("\n1 error\n"), "{err}");
    assert!(err.contains("+   let p = Post { title: \"x\", id: ???, stars: ???, by: ??? }\n"), "{err}");
}

/// It is one mistake, however often the variable is used.
#[test]
fn a_variable_that_is_a_result_has_one_error() {
    let program = |rest: &str| {
        format!(
            "struct Reply\n  status: u32\n  body: String\n\nlet get (url: String) : Result<Reply, Error> =\n  \
             Ok Reply {{ status: 200, body: url }}\n\n{rest}\n"
        )
    };
    let uses = "  print b.status\n  if b.status == 200 then\n    print b.body";
    assert_shown(
        "one-error-try",
        &program(&format!("let main () =\n  let b = get \"x\"\n{uses}")),
        &[(
            "it may be an `Err`: write `try` where `b` gets its value; 2 other places need this too",
            "  let b = try get \"x\"",
        )],
    );
    // A parameter gets its value somewhere else. The second `b` is another variable.
    let show = format!("let show (b: Option<Reply>) =\n{uses}\n\n");
    let other = "let other (b: Option<Reply>) =\n  print b.body\n  print b.body\n\n";
    let help = |member: &str, others: &str| {
        format!("it may be `None`: `b.map .{member}`, or take the value out with `if let Some v = b then …`; {others}")
    };
    assert_shown(
        "one-error-parameter",
        &program(&format!("{show}{other}let main () =\n  show None\n  other None")),
        &[(&help("status", "2 other places need this too"), ""), (&help("body", "one other place needs this too"), "")],
    );
}

/// The function says which enum its parameter is.
#[test]
fn an_unknown_variant_of_an_argument_is_looked_for_in_its_enum() {
    let program = "enum State deriving Debug\n  | Food\n  | Health\n\nenum Color deriving Debug\n  | Red\n\n\
                   let word (s: State) = \"#{s:?}\"\n\nlet main () =\n  print (word .Helth)\n  \
                   print (word .Nothing)\n  let s: State = .Money 3\n  print \"#{s:?} #{Color.Red:?}\"\n";
    let has = "it has `Food` and `Health`";
    let all = [("did you mean `.Health`?", "  print (word .Health)"), (has, ""), (has, "")];
    assert_shown("variant-of-argument", program, &all);
    assert!(shown("variant-of-argument", program).contains("`State` has no variant `Nothing`"));
}

#[test]
fn a_mix_of_whole_numbers_and_floats_is_one_error() {
    let program = "let main () =\n  let count: u32 = 3\n  let price = 2.5\n  let mut sum: f64 = 0.0\n  \
                   sum += count * price\n  let all = count * price\n  print \"#{all:.2} #{sum:.2}\"\n";
    let err = shown("mixed-numbers", program);
    assert!(err.contains("+   let all = f64.from count * price\n") && err.contains("\n2 errors\n"), "{err}");
}

#[test]
fn the_word_xor_is_a_sign() {
    let program = "let main () =\n  let (a, b) = (true, false)\n  let c = a xor b\n  print c\n";
    let err = shown("xor", program);
    assert!(err.contains("+   let c = a ^ b\n") && err.contains("\n1 error\n"), "{err}");
    assert!(err.contains("write `^`, for two bools and for the bits of two numbers"), "{err}");
}

/// Each use of the name has the same mistake.
#[test]
fn a_word_as_a_name_is_one_error() {
    let program =
        "let main () =\n  let move = 3u32\n  let next = move + 1\n  print move\n  print \"#{move} #{next}\"\n";
    let err = shown("word-as-name", program);
    assert!(err.contains("`move` is a word of the language, so it can't be a name"), "{err}");
    assert!(err.contains("\n1 error\n"), "{err}");
}

/// What can't be there before the program runs gets no edit.
#[test]
fn a_let_beside_main_can_be_a_const() {
    let main = "\nlet main () = print \"a\"\n";

    for (line, right) in [
        ("let lines = [\"a\", \"b\"]", "const lines = [\"a\", \"b\"]"),
        ("let size = 3", "const size = 3"),
        ("let size = 3u32\nlet price = 2.5", "const size = 3u32"),
    ] {
        let err = shown("let-beside-main", &format!("{line}\n{main}"));
        assert!(err.contains(&format!("\n1 + {right}\n")), "{err}");
    }

    for line in ["let text = Fs.read \"x\"", "let mut count = 0u32", "let (a, b) = (1u32, 2u32)", "print 3u32"] {
        let err = shown("let-beside-main", &format!("{line}\n{main}"));
        assert!(err.contains("put this in `main`, or make it a `const`") && !err.contains(" + "), "{err}");
    }

    // What is wrong elsewhere says nothing about it.
    let usage = "let usage = \"a\nb\"\n\nlet main () = print (usage + 1)\n";
    let err = shown("let-beside-main", usage);
    assert!(err.contains("\n1 + const usage = \"a\n"), "{err}");

    let program = "let words = [\"a\", \"b\"]\n\nlet main () = print words.len\n";
    assert_eq!(fixed("let-beside-main", program), program.replace("let words", "const words"));
    let program = "let size = 3\n\nlet main () = print (size + 1u32)\n";
    assert_eq!(fixed("let-beside-main", program), program.replace("let size", "const size"));
}

#[test]
fn a_member_names_the_types_that_have_it() {
    let types = "struct Post\n  title: String\n  text: String\n\nstruct Item\n  title: String\n  len: u32\n\n";

    for (line, help) in [
        ("let show x = print x.text", "`Post` has a `.text`: write the type, as in `(x: &Post)`"),
        ("let show x = print x.title", "`Item` and `Post` have a `.title`: write which type it is, as in `(x: &Item)`"),
        // A String has one too.
        ("let show x = print x.len", "annotate the binding or parameter this value comes from"),
    ] {
        let err = shown("member-of", &format!("{types}{line}\n\nlet main () = print 1u32\n"));
        assert!(err.contains(&format!("= help: {help}\n")), "{err}");
    }
}

#[test]
fn a_variant_with_fields_is_shown_as_it_is_written() {
    let program =
        "enum Shape\n  | Circle { x: u32, y: u32 }\n  | Dot u32\n\nlet main () =\n  match Shape.Dot 1 with\n    \
                   | .Circle { x } _ -> print x\n    | .Dot a -> print a\n";
    let err = shown("fields-and-more", program);
    assert!(err.contains("nothing can follow the `}`, found `_`") && err.contains("`.Circle { x, .. }`"), "{err}");
    assert!(err.contains("\n1 error\n"), "{err}");
}

/// What a `None` stands for there, only who writes it knows.
#[test]
fn a_value_beside_an_option_has_no_edit() {
    for line in ["if input == \"\" then print 1u32", "if \"q\" != input then print 1u32"] {
        let program = format!("let main () =\n  let input: String? = None\n  {line}\n");
        let err = shown("option-compared", &program);
        assert!(err.contains("= help: one side may be `None`: say what counts then with `.unwrap_or`"), "{err}");
        assert!(!err.contains(" + "), "{err}");
    }
}

#[test]
fn a_loop_at_the_end_gives_no_value() {
    let program = "let find (xs: &Vector<u32>) : usize =\n  for i in 0..xs.len\n    if xs[i] == 3 then return i\n\n\
                   let main () = print (find [1, 3])\n";
    let err = shown("loop-at-end", program);
    assert!(err.contains("the loop can end, and then there is no value: write the one for that below it"), "{err}");
}

/// `"-" * 20` of Python isn't `"-" * "20"`.
#[test]
fn a_text_and_a_list_are_repeated_by_functions() {
    for (wrong, right) in [
        ("let line = \"-\" * 20", "let line = \"-\".repeat 20"),
        ("print (\"-\" * 20)", "print (\"-\".repeat 20)"),
        ("let line = name * (n + 1)", "let line = name.repeat (n + 1)"),
        ("let list = [0u8] * 9", "let list = Vector.filled 9 0u8"),
        ("let list = [name.len + 1] * n", "let list = Vector.filled n (name.len + 1)"),
    ] {
        let err = shown("repeated", &format!("let main () =\n  let name = \"ab\"\n  let n = 2usize\n  {wrong}\n"));
        let has_edit = err.contains(&format!("+   {right}\n"));
        assert!(has_edit && err.contains("`*` doesn't repeat a "), "{wrong}: {err}");
        assert!(err.ends_with("1 error\n"), "{wrong}: {err}");
    }

    let err = shown("repeated", "let main () =\n  let all = [1u8, 2] * 9\n  print all.len\n");
    assert!(err.contains("`Vector.filled n item` makes a list of `n` equal items") && !err.contains("\n2 +"), "{err}");
}

#[test]
fn a_text_grows_with_push_str() {
    let program = |lines: [&str; 4]| {
        format!(
            "let main () =\n  let mut out = \"\"\n  for name in [\"a\", \"b\"]\n    {}\n  print out\n",
            lines.join("\n    ")
        )
    };
    let wrong = ["out += name", "out += \"#{name}, \"", "out += name.repeat 2", "if name == \"a\" then out += \"!\""];
    let right = [
        "out.push_str name",
        "out.push_str \"#{name}, \"",
        "out.push_str (name.repeat 2)",
        "if name == \"a\" then out.push_str \"!\"",
    ];
    assert_eq!(fixed("grows", &program(wrong)), program(right));
}

/// `first xs .is_none` gives `first` a second argument.
#[test]
fn a_method_of_what_a_call_gives_needs_parentheses() {
    let err = shown(
        "method-of-call",
        "let first (xs: &Vector<u32>) = xs.get 0\n\nlet main () =\n  let xs = [1u32]\n  \
         if first xs .is_none && xs.len > 2 then print \"no\"\n",
    );
    assert!(err.contains("+   if (first xs).is_none && xs.len > 2 then print \"no\"\n"), "{err}");
    assert!(err.ends_with("1 error\n"), "{err}");
}

/// One edit for a type, however often its `==` is missing in a function.
#[test]
fn what_a_type_can_derive_is_written_for_it() {
    for (head, right) in [
        ("enum Cell", "enum Cell deriving Eq"),
        ("enum Cell // of a board", "enum Cell deriving Eq // of a board"),
        ("enum Cell deriving Clone", "enum Cell deriving Clone, Eq"),
    ] {
        let err = shown(
            "derive",
            &format!(
                "/// A place.\n{head}\n  | Empty\n  | Full\n\nlet main () =\n  let cells: Vector<Cell> = [.Empty, .Full]\n  \
                 print (cells[0] == cells[1])\n  print (cells[0] == .Full)\n"
            ),
        );
        assert!(err.contains(&format!("2 - {head}\n2 + {right}\n")) && err.ends_with("1 error\n"), "{err}");
    }
}

/// `value.text`, and a `Json.Value` where a String is needed.
#[test]
fn a_variant_is_named_that_holds_what_is_wanted() {
    let err = shown(
        "variant-held",
        "use Nozomi.Json\n\nlet name (value: &Json.Value) : String = value\n\nlet title (value: &Json.Value) = value.text\n\n\
         let main () =\n  let Ok value = Json.parse \"1\" else return\n  print (name &value)\n  print (title &value)\n",
    );
    assert!(err.contains("it can be a `.Text` with a `String` in it: take that out with a `match`"), "{err}");
    assert!(err.contains("it can be a `.Text`: take out what is in it with a `match`"), "{err}");

    let err = shown("bytes", "let size (b: &Vector<u8>) = b.len\n\nlet main () = print (size \"abc\")\n");
    assert!(err.contains("`.bytes` gives the bytes of a text"), "{err}");
}

/// `Playing { left: 3 }`, where `Playing` is a variant.
#[test]
fn a_variant_with_fields_gets_its_dot() {
    let program = |dot: &str| {
        format!(
            "enum State\n  | Playing {{ left: u32 }}\n  | Won\n\nlet left (state: &State) =\n  match state with\n    \
             | Playing {{ left }} -> left\n    | Won -> 0\n\nlet main () =\n  let state = {dot}Playing {{ left: 3 }}\n  \
             print (left state)\n"
        )
    };
    assert_eq!(fixed("variant-dot", &program("")), program("."));
}

#[test]
fn each_statement_gets_a_line_of_its_own() {
    let program = "let main () =\n  let a = 1i32; let b = 2i32\n  if a < b then\n    print a; print b; print a\n";
    let right =
        "let main () =\n  let a = 1i32\n  let b = 2i32\n  if a < b then\n    print a\n    print b\n    print a\n";
    assert_eq!(fixed("semicolons", program), right);

    let program = "let main () =\n  match 1u32 with\n    | 1 -> print \"x\"; print \"y\"\n    | _ -> print \"z\"\n";
    let err = shown("semicolons", program);
    assert!(
        err.contains("= help: each statement has a line of its own, without a `;`") && !err.contains(" + "),
        "{err}"
    );
}

/// `sorted(key=f)` and a `try` block of Python.
#[test]
fn the_named_arguments_and_blocks_of_python_have_help() {
    let err = shown("key", "let main () =\n  let xs = [2u32, 1].sorted(key=fun x -> x)\n  print xs.len\n");
    assert!(err.contains("an argument with a name is `~name:value`, and the others need none"), "{err}");

    let err = shown("sorted", "let main () =\n  let xs = [2u32, 1].sorted(fun x -> x)\n  print xs.len\n");
    assert!(err.contains("and then `sorted.sort_by f`") && !err.contains("\n2 +"), "{err}");

    let err = shown(
        "try",
        "let main () =\n  try\n    print \"a\"\n    print \"a\"\n  except\n    print \"b\"\n  print \"c\"\n",
    );
    assert!(err.contains("Nozomi has no `try / except` blocks") && err.ends_with("1 error\n"), "{err}");
}

#[test]
fn a_method_of_a_number_without_a_type_is_one_error() {
    let best = "let main () =\n  let mut best = 0\n  for gap in [3u32, 9, 4]\n    best = best.max gap\n  print best\n";
    let said = shown("best", best);
    assert!(said.contains("the type of this number isn't known"), "{said}");
    assert!(said.contains("as in `0u32`"), "{said}");
    assert!(said.contains("1 error\n"), "{said}");
    assert_eq!(fixed("best", best), best.replace("best = 0\n", "best = 0u32\n"));

    let power = shown("power", "let main () =\n  let x = 5\n  print (x.pow 2)\n");
    assert!(power.contains("as in `5i64`") && power.contains("1 error\n"), "{power}");

    // No number has this.
    let length = shown("length", "let main () =\n  let x = 5\n  print x.lenght\n");
    assert!(length.contains("`.lenght` can't be looked up"), "{length}");
}

#[test]
fn a_pattern_for_an_option_on_another_value_says_so() {
    let shop =
        "let main () =\n  let shop = \"here\"\n  match shop with\n    | Some s -> print s\n    | None -> print \"-\"\n";
    let said = shown("shop", shop);
    assert!(said.contains("`Some` is for an Option, but this value is a `String`"), "{said}");
    assert!(said.contains("use it as it is, without `Some` and `None`"), "{said}");
    assert!(said.contains("1 error\n"), "{said}");

    let read = "let main () =\n  let read: Result<i64, Error> = Ok 3\n  match read with\n    | Some n -> print n\n    | None -> print \"-\"\n";
    let said = shown("read", read);
    assert!(said.contains("but this value is a `Result<i64, Error>`"), "{said}");
    assert!(said.contains("a Result is `Ok` or `Err`") && !said.contains("match try read"), "{said}");
    assert!(said.contains("1 error\n"), "{said}");

    let said = shown("always", "let main () =\n  let shop = \"here\"\n  print (shop.unwrap_or \"\")\n");
    assert!(said.contains("it is no Option, and always has a value: `.unwrap_or` isn't needed"), "{said}");
}

#[test]
fn a_wrapper_where_the_value_is_wanted_is_left_out() {
    assert_shown(
        "wrapper",
        "let first (text: String) : String = Some text\n\nlet second () : i64 = Ok (1 + 2)\n\nlet third () : String = None\n\nlet main () = print \"#{first \"a\"} #{second} #{third}\"\n",
        &[
            ("the `String` itself is wanted here: leave out the `Some`", "let first (text: String) : String = text"),
            ("the `i64` itself is wanted here: leave out the `Ok`", "let second () : i64 = (1 + 2)"),
            ("a `String` always has a value: one that can be missing is a `String?`", ""),
        ],
    );
}

#[test]
fn an_unknown_variant_shows_the_variants() {
    let program = "enum Kind\n  | Food\n  | Rent\n\nlet word (kind: Kind) =\n  match kind with\n    | Health -> \"health\"\n    | _ -> \"else\"\n\nlet main () = print (word .Food) (word Kind.Health)\n";
    let said = shown("variants", program);
    assert_eq!(said.matches("`Kind` has no variant `Health`").count(), 2, "{said}");
    assert_eq!(said.matches("it has `Food` and `Rent`").count(), 2, "{said}");
}

/// The help and the edit of each pair, in a program that has nothing else wrong.
fn assert_shown(name: &str, program: &str, all: &[(&str, &str)]) {
    let err = shown(name, program);

    for (help, edit) in all {
        assert!(err.contains(&format!("= help: {help}\n")), "{help}\n{err}");
        assert!(edit.is_empty() || err.contains(&format!(" + {edit}\n")), "{edit}\n{err}");
    }

    assert_eq!(err.matches("\nerror[").count() + 1, all.len(), "{err}");
}

/// Only the errors differ, so nothing else is in the message.
#[test]
fn a_fail_with_another_error_names_only_the_errors() {
    let program = "enum Problem\n  | Lost u32\n\nlet find (n: u32) : Result<Vector<String>, Problem> =\n  \
                   fail \"nothing\" if n == 0\n  Ok []\n\nlet main () = print (find 1).is_ok\n";
    let err = shown("fail-other-error", program);
    assert!(err.contains("expected `Problem`, found `String`") && err.contains("\n1 error\n"), "{err}");
}

#[test]
fn an_assert_of_another_language_keeps_what_it_compares() {
    let program = |lines: &str| format!("let twice (n: u32) = n * 2\n\nlet main () =\n{lines}\n");

    for (wrong, right) in [
        ("assert_eq (twice 2) 4", "assert (twice 2) == 4"),
        ("assert_eq(twice 2, 4)", "assert twice 2 == 4"),
        ("assert_ne (twice 2) 5", "assert (twice 2) != 5"),
        ("assertEqual \"ab\".len 2", "assert \"ab\".len == 2"),
        ("debug_assert (twice 2 == 4)", "assert twice 2 == 4"),
    ] {
        let now = fixed("assert-of-others", &program(&format!("  {wrong}")));
        assert_eq!(now, program(&format!("  {right}")), "{wrong}");
    }

    // `assert 1 + 1 == 2` would do, and `assert a && b == c` would not.
    let err = shown("assert-of-others", &program("  assert_eq(twice 2 == 4 && true, true)"));
    assert!(err.contains("write `assert a == b`") && !err.contains(" + "), "{err}");
}

#[test]
fn more_behind_a_method_of_a_result_goes_with_it() {
    let program = "\
struct Item
  name: String

let main () =
  let items = [Item { name: \"a\" }]
  let sizes: Map<String, u32> = Map.new
  print (items.map .name .join \", \")
  print (sizes.get \"x\" .unwrap_or 0)
  let n = items.len .max 3
  print n
";
    let help = "put parentheses around the call to use a method of what it gives: `(f x).method`";
    let space = "a method of what it gives stands without a space before it, as in `xs.sorted.len`";
    assert_shown(
        "method-of-result",
        program,
        &[
            (help, "  print ((items.map .name).join \", \")"),
            (help, "  print ((sizes.get \"x\").unwrap_or 0)"),
            (space, "  let n = items.len.max 3"),
        ],
    );
}

#[test]
fn a_function_of_two_items_sorts_with_another_method() {
    let program =
        "let main () =\n  let mut xs = [(1u32, \"a\"), (2, \"b\")]\n  xs.sort_by (fun a b -> b.0.cmp a.0)\n  \
                   print (xs.max_by (fun a b -> a.0.cmp b.0)).is_some\n";
    let help = |name: &str, other: &str| {
        format!(
            "`{name}` looks at one value of each item, as in `xs.{name} .age`. To compare two items, write `{other}`"
        )
    };
    assert_shown(
        "sort-with",
        program,
        &[
            (&help("sort_by", "sort_with"), "  xs.sort_with (fun a b -> b.0.cmp a.0)"),
            (&help("max_by", "max_with"), "  print (xs.max_with (fun a b -> a.0.cmp b.0)).is_some"),
        ],
    );
}

#[test]
fn a_text_as_an_error_is_a_fail() {
    let program = |first: &str, last: &str| {
        format!(
            "let read (path: &String) : Result<u32, Error> =\n  if path == \"\" then {first} \"no path\"\n  \
             _ = try Fs.read path\n  {last} \"no #{{path}}\"\n\nlet main () = print (try read \"x\")\n"
        )
    };
    assert_eq!(fixed("fail-with-text", &program("return Err", "Err")), program("fail", "fail"));
}

/// `part.share whole`, where the type of `part` comes later than the call.
#[test]
fn a_method_with_a_wrong_result_says_only_that() {
    let program = "\
struct Money deriving Clone, Copy
  cents: i64

impl Money
  let share &self (other: Money) = self.cents * 100 / other.cents

let print_all (sums: &Vector<Money>) =
  for s in sums
    print (bar s sums[0])

let bar part whole =
  let n = part.share whole / 5
  \"#\".repeat n

let main () = print_all [Money { cents: 3 }]
";
    let err = shown("late-result", program);
    assert!(err.contains("error[type-mismatch]: expected `usize`, found `i64`\n"), "{err}");
    assert!(err.contains("  let n = part.share whole / 5\n   |           ^^^^^^^^^^^^^^^^ this is a `i64`\n"), "{err}");
}

/// `Other` is a variant of the library too.
#[test]
fn a_variant_that_the_library_has_too_gets_its_dot() {
    let program = |kinds: &str| {
        format!(
            "enum Kind\n  | Food\n  | Other\n\nlet all () : Vector<Kind> = [{kinds}]\n\nlet main () =\n  \
             for kind in all\n    match kind with\n      | .Food -> print \"food\"\n      | .Other -> print \"other\"\n"
        )
    };
    assert_eq!(fixed("variant-of-both", &program("Food, Other")), program(".Food, .Other"));
}

#[test]
fn an_else_beside_a_name_takes_nothing_out() {
    let program = |pattern: &str| {
        format!(
            "let main () =\n  let xs = [1u32, 2]\n  let {pattern} = xs.get 0 else return\n  print (x + 1)\n  \
             print (x + 2)\n"
        )
    };
    let err = shown("else-beside-name", &program("x"));
    assert!(err.contains("= help: the `else` is for what the pattern leaves out: write `let Some x = …`\n"), "{err}");
    assert!(err.contains("\n1 error\n"), "{err}");
    assert_eq!(fixed("else-beside-name", &program("x")), program("Some x"));
}

/// It can't put the value into a `Some`: the Option is there before the `try`.
#[test]
fn a_try_where_the_option_is_wanted_goes_away() {
    let program = "\
let find (name: &String) : u32? = if name == \"a\" then Some 1 else None

let same (x: u32?) : u32? = x

let both (name: &String) : u32? = same (try find name)

let read (name: &String) : Result<u32, String> =
  let n = try find name |> Option.ok_or \"none\"
  Ok n

let main () = print \"#{both \"b\":?} #{try read \"a\"}\"
";
    let err = shown("needless-try", program);
    assert!(err.contains("help: it is one before the `try` takes the value out: leave out the `try`\n"), "{err}");
    assert!(err.contains(" + let both (name: &String) : u32? = same (find name)\n"), "{err}");
    assert!(err.contains("help: the `try` comes before the `|>`: put parentheses around all of it\n"), "{err}");
    assert!(err.contains(" +   let n = try (find name |> Option.ok_or \"none\")\n"), "{err}");
    assert!(!err.contains("Some (try"), "{err}");
}

#[test]
fn an_operator_of_an_own_type_is_a_method() {
    let program = |more: &str, sum: &str| {
        format!(
            "struct Money deriving Clone, Copy\n  cents: i64\n{more}\nlet main () =\n  \
             let a = Money {{ cents: 1 }}\n  print ({sum}).cents\n"
        )
    };
    let plus = "\nimpl Money\n  let plus self (other: Money) = Money { cents: self.cents + other.cents }\n";
    let none = "only numbers have operators: write a method, and call it with `a.add b`";
    assert_shown("own-operator", &program("", "a + a"), &[(none, "")]);
    assert_shown("own-operator", &program(plus, "a + a"), &[("call its method: `a.plus b`", "")]);

    let none = "only numbers have a `-` before them: write a method, and call it with `a.negated`";
    assert_shown("own-operator", &program("", "-a"), &[(none, "")]);

    let add = plus.replace("impl Money", "impl Add for Money").replace("plus", "add");
    let err = shown("own-operator", &program(&add, "a.add a"));
    let help = "only numbers have operators: write a method, such as `add`, and call it with `a.add b`";
    assert!(err.contains("no trait named `Add`") && err.contains(help), "{err}");
}

#[test]
fn what_a_type_has_is_what_can_be_called() {
    let types =
        "struct Date\n  year: u32\n\nimpl Date\n  let first () = Date { year: 1 }\n  let next &self = self.year + 1\n";
    let program = |end: &str| format!("{types}\nlet main () = print {end}\n");
    assert_shown("what-it-has", &program("Date.today.year"), &[("`Date` has `first`", "")]);
    assert_shown("what-it-has", &program("Date.first.hours"), &[("it has `year` and `next`", "")]);
}

#[test]
fn a_part_with_the_name_of_its_text_says_which_is_which() {
    let program = "enum Problem\n  | Wrong String\n\nlet check (text: &String) : Result<(), Problem> =\n  \
                   let text = text.trim\n  fail .Wrong text if text.is_empty\n  Ok ()\n\n\
                   let main () = print (check \" \").is_ok\n";
    let err = shown("same-name", program);
    let message = "`text` is only a part of the `text` before it, and a text of its own is needed here";
    assert!(err.contains(message) && err.contains("fail .Wrong text.clone if"), "{err}");
}

#[test]
fn the_fmt_of_another_language_shows_what_it_gives_here() {
    let program = "struct Order\n  id: u32\n\nimpl Display for Order\n  let fmt &self f = f.write \"#{self.id}\"\n\n\
                   let main () = print \"#{Order { id: 1 }}\"\n";
    let err = shown("fmt-of-others", program);
    assert!(err.contains("= help: it gives the text, as in `let fmt &self = \"#{self.name}\"`\n"), "{err}");
}

#[test]
fn an_item_of_a_list_is_no_option() {
    let program = "let main () =\n  let xs = [1u32, 2]\n  let i = xs.len\n  print (xs[i].unwrap_or 0)\n  \
                   print (xs[i + 1].unwrap_or 0)\n";
    let help = "`xs[i]` is the item itself, or stops the program: `xs.get i` gives an Option";
    assert_shown("item-or", program, &[(help, "  print ((xs.get i).unwrap_or 0)"), (help, "")]);
}

#[test]
fn a_character_is_pushed_onto_a_text() {
    let program = |line: &str| {
        format!("let main () =\n  let mut all = \"\"\n  for c in \"abc\".chars\n    {line}\n  print all\n")
    };
    assert_eq!(fixed("push-character", &program("all += c")), program("all.push c"));
}

/// What `text` is comes later than the call.
#[test]
fn a_method_after_a_late_call_gets_its_parentheses() {
    let program =
        "let main () = print (plain \"1.200,00\")\n\nlet plain text = text.replace \".\" \"\" .replace \",\" \".\"\n";
    let help = "put parentheses around the call to use a method of what it gives: `(f x).method`";
    let right = "let plain text = (text.replace \".\" \"\").replace \",\" \".\"";
    assert_shown("late-call", program, &[(help, right)]);
}

/// The function is called for the value, so what makes the value goes into one.
#[test]
fn a_value_where_a_function_is_wanted_goes_into_one() {
    let program = |given: &str| {
        format!(
            "let start (make: () -> Vector<u32>) = make ()\n\n\
             let main () =\n  let mut xs = start {given}\n  xs.push 1\n  print xs.len\n"
        )
    };
    let help = "a function is needed here: write `(fun () -> Vector.new)`";
    assert_shown("as-fun", &program("Vector.new"), &[(help, "  let mut xs = start (fun () -> Vector.new)")]);
    let help = "a function is needed here: write `(fun () -> Vector.with_capacity 3)`";
    let right = "  let mut xs = start (fun () -> Vector.with_capacity 3)";
    assert_shown("as-fun-call", &program("(Vector.with_capacity 3)"), &[(help, right)]);
}

#[test]
fn a_result_with_another_error_is_tried() {
    let program = |error: &str, wanted: &str| {
        format!(
            "enum DbError deriving Debug\n  | Lost\n\n\
             impl Display for DbError\n  let fmt &self = \"lost\"\n\n\
             enum Problem\n  | Db DbError from\n  | Empty\n\n\
             let all (n: u32) : Result<Vector<u32>, {error}> =\n  fail .Lost if n == 0\n  Ok [n]\n\n\
             let find (n: u32) : Result<Vector<u32>, {wanted}> = all n\n\n\
             let main () = print (find 1).is_ok\n"
        )
    };
    let right = |wanted: &str| format!("let find (n: u32) : Result<Vector<u32>, {wanted}> = Ok (try all n)");

    for (wanted, help) in [
        ("Problem", "`try` turns its error into the right one: write `Ok (try …)`"),
        ("Error", "`try` makes an `Error` of it: `Ok (try …)`"),
    ] {
        let name = format!("tried-{wanted}");
        assert_shown(&name, &program("DbError", wanted), &[(help, &right(wanted))]);
    }
}

/// Each `try` needs the same variant, so there is one error.
#[test]
fn a_variant_for_another_error_is_written_once() {
    let program = "enum StoreError\n  | Lost\n\nenum ApiError\n  | NotFound\n  // For a client.\n  | Bad String\n\n\
                   let load (n: u32) : Result<u32, StoreError> = if n == 0 then Err .Lost else Ok n\n\n\
                   let one (n: u32) : Result<u32, ApiError> =\n  let a = try load n\n  let b = try load (n + 1)\n  \
                   Ok (a + b)\n\nlet two (n: u32) : Result<u32, ApiError> = Ok (try load n)\n\n\
                   let main () = print ((one 1).is_ok && (two 1).is_ok)\n";
    let help = "add a variant `| Store StoreError from` to `ApiError`, or name one here: `try … else .Variant`; \
                2 other places need this too";
    assert_shown("store-variant", program, &[(help, "")]);
}

/// The lock is a borrow of what the `Mutex` holds.
#[test]
fn a_method_of_what_a_lock_holds_goes_through_its_value() {
    let program = "struct Store\n  names: Vector<String>\n\nimpl Store\n  let count &self = self.names.len\n\n\
                   let main () =\n  let store = Mutex.new Store { names: [] }\n  let held = store.lock\n  \
                   print held.count\n";
    assert_eq!(fixed("lock-value", program), program.replace("held.count", "held.value.count"));
}

#[test]
fn a_field_beside_a_mutex_is_shared() {
    let program = "struct Api\n  names: Mutex<Vector<String>>\n  asked: u64\n\nimpl Api\n  \
                   let answer &self =\n    self.asked += 1\n    self.names.lock.value.len\n\n\
                   let main () =\n  let api = Api { names: Mutex.new [], asked: 0 }\n  print api.answer\n";
    let help = "its `names` is a `Mutex`, so several threads may have it at the same time. Make this field an \
                `Atomic` if it is a number or a `bool`, and put it in a `Mutex` if not. A `&mut self` is only for a \
                value that nothing shares";
    assert_shown("shared-self", program, &[(help, "")]);
}

#[test]
fn a_try_in_a_loop_for_all_cores_comes_before_it() {
    let program = "let load (n: u32) : Result<u32, String> = if n == 0 then Err \"none\" else Ok n\n\n\
                   let main () : Result<(), String> =\n  par for n in 1..4\n    print (try load n)\n  Ok ()\n";
    let help = "do what can fail before the loop, or look at the error right here, with a `match`. Or use a plain \
                `for`";
    assert_shown("try-in-par", program, &[(help, "")]);
}

#[test]
fn a_field_with_the_sign_of_another_language_gets_its_colon() {
    let program = "struct Quote\n  n: u32\n  of: String\n\nlet main () =\n  \
                   let q = Quote { n = 1, of= \"tea\" }\n  print \"#{q.n} #{q.of}\"\n";
    let right = "let q = Quote { n: 1, of: \"tea\" }";
    assert_eq!(fixed("field-equals", program), program.replace("let q = Quote { n = 1, of= \"tea\" }", right));
}

#[test]
fn an_async_behind_the_name_goes_before_it() {
    let program = "let main async () =\n  _ = await Time.sleep (millis 1)\n  print \"late\"\n";
    assert_eq!(fixed("async-after", program), program.replace("main async", "async main"));
}

#[test]
fn a_decorator_names_what_there_is_instead() {
    let program = |line: &str| format!("{line}\nstruct Order\n  id: u32\n\nlet main () = print 1\n");
    let help = "write it behind the name of the type: `struct Order deriving Debug`";
    assert_shown("at-derive", &program("@derive Debug"), &[(help, "")]);
}

/// In TypeScript and Kotlin a name has its value after that.
#[test]
fn an_option_after_a_question_for_nothing_is_still_one() {
    let program = |lines: &str| {
        format!(
            "struct User\n  name: String\n\nlet find (n: u32) : User? = if n == 1 then Some User {{ name: \"Ann\" }} \
             else None\n\nlet load (n: u32) : Result<User, String> = if n == 1 then Ok User {{ name: \"Ann\" }} \
             else Err \"none\"\n\nlet greet (n: u32) : String =\n{lines}\n\nlet main () = print (greet 1)\n"
        )
    };
    let help = |case: &str| {
        format!(
            "`user` is the same after that `if`. Write `let {case} user = … else …` in place of the `let` and the \
             `if`, and then it is the value itself"
        )
    };
    let uses = "  print user.name\n  \"hello #{user.name}\"";

    for (i, (lines, case)) in [
        ("  let user = find n\n  if user.is_none then return \"nobody\"\n", "Some"),
        ("  let user = find n\n  if user.is_none then\n    return \"nobody\"\n", "Some"),
        ("  let user = find n\n  if !user.is_some then return \"nobody\"\n", "Some"),
        ("  let user = find n\n  return \"nobody\" if user.is_none\n", "Some"),
        ("  let user = load n\n  if user.is_err then return \"nobody\"\n", "Ok"),
        ("  let user = find n\n  // There is always one.\n  if user.is_none then return \"nobody\"\n", "Some"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_shown(&format!("still-option-{i}"), &program(&format!("{lines}{uses}")), &[(&help(case), "")]);
    }
}
