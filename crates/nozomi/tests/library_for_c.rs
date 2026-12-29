//! `nozomi build --c`: a Nozomi file as a library with a header, for a program in C.

#![cfg(unix)]

use nozomi_compiler::disk::for_test;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The code that it ends with, or none if a signal stopped it, and what it says.
fn run(program: &str, folder: &Path, args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(program).args(args).current_dir(folder).output().unwrap();
    (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

fn nozomi(folder: &Path, args: &[&str]) -> (Option<i32>, String) {
    run(env!("CARGO_BIN_EXE_nozomi"), folder, args)
}

/// A folder with `pricing.nz` and its interface.
fn files(name: &str, interface: &str, code: &str) -> PathBuf {
    let folder = for_test(&format!("for-c-{name}")).canonicalize().unwrap();
    fs::write(folder.join("pricing.nzi"), interface).unwrap();
    fs::write(folder.join("pricing.nz"), code).unwrap();
    folder
}

/// `out/pricing.h` and both libraries.
fn make(folder: &Path) {
    assert_eq!(nozomi(folder, &["build", "--c", "pricing.nz", "-o", "out"]), (Some(0), String::new()));
}

/// What the program in C says, with each of the two libraries.
fn in_c(folder: &Path, program: &str) -> (Option<i32>, String) {
    fs::write(folder.join("main.c"), program).unwrap();
    let shared = if cfg!(target_os = "macos") { "out/libpricing.dylib" } else { "out/libpricing.so" };

    let said = ["out/libpricing.a", shared].map(|library| {
        let warnings = ["-std=c11", "-Wall", "-Wextra", "-Wpedantic", "-Werror"];
        let link = ["main.c", library, "-Wl,-rpath,out", "-lm", "-o", "app"];
        let (code, out) = run("cc", folder, &[&warnings[..], &link].concat());
        assert!(code == Some(0), "{library}: {out}");
        run("./app", folder, &[])
    });

    assert_eq!(said[0], said[1]);
    said[0].clone()
}

const NUMBERS_NZI: &str = "\
/// Prices for a shop.

/// One thing to buy.
struct Item deriving Copy, Clone
  id: u32
  /// Without tax.
  cents: u64
  is_new: bool

struct Order
  item: Item
  /// How many.
  count: i16
  next: *const Order

/// The price of so many.
///
/// It stops if that is too much for a number.
val total : Order -> u64
val add_tax : &mut Item -> f64 -> ()
val is_cheap : &Item -> bool
val narrow : i8 -> u8 -> i16 -> u16 -> i32 -> i64 -> f32 -> usize -> isize -> i64
val item : u32 -> Item
val swap : *mut u32 -> *mut u32 -> ()
val length : &Order -> usize
val count_down : i32 -> i32
val nothing : () -> ()
";

const NUMBERS: &str = "\
let total order = order.item.cents * u64.truncate_from order.count
let add_tax item rate =
  item.cents = u64.truncate_from (f64.from item.cents * (1.0 + rate))
let is_cheap item = item.cents < 100
let narrow a b c d e f g h i =
  i64.from a + i64.from b + i64.from c + i64.from d + i64.from e + f + i64.truncate_from g
    + i64.truncate_from h + i64.truncate_from i
let item id = Item { id, cents: 250, is_new: true }
let swap a b =
  // SAFETY: C gives two places.
  unsafe
    let kept = a.read
    a.write b.read
    b.write kept
let length order = if order.next.is_null then 1 else 1 + length (unsafe &*order.next)
let count_down int = int - 1
let nothing () = ()
";

const NUMBERS_IN_C: &str = "\
#include \"out/pricing.h\"
#include \"out/pricing.h\"
#include <stdio.h>
int main(void) {
  pricing_Item tea = pricing_item(7);
  printf(\"%u %llu %d\\n\", tea.id, (unsigned long long)tea.cents, tea.is_new);
  pricing_add_tax(&tea, 0.2);
  pricing_Order last = { { 1, 5, false }, 2, NULL };
  pricing_Order order = { tea, 3, &last };
  printf(\"%llu %d %d\\n\", (unsigned long long)pricing_total(order), pricing_is_cheap(&tea), pricing_is_cheap(&last.item));
  printf(\"%lld\\n\", (long long)pricing_narrow(-1, 2, -3, 4, -5, 6, 7.5f, 8, -9));
  uint32_t a = 1, b = 2;
  pricing_swap(&a, &b);
  pricing_nothing();
  printf(\"%u %u %zu %d\\n\", a, b, pricing_length(&order), pricing_count_down(4));
  return 3;
}
";

#[test]
fn a_program_in_c_calls_it() {
    let folder = files("numbers", NUMBERS_NZI, NUMBERS);
    make(&folder);
    let expected = "7 250 1\n900 0 1\n9\n2 1 2 3\n";
    assert_eq!(in_c(&folder, NUMBERS_IN_C), (Some(3), expected.into()));

    let header = fs::read_to_string(folder.join("out/pricing.h")).unwrap();

    for part in [
        "// Made by `nozomi build --c pricing.nz`. Changes here are lost.\n",
        "/// Prices for a shop.\n",
        "/// One thing to buy.\nstruct pricing_Item {\n    uint32_t id;\n    /// Without tax.\n    uint64_t cents;\n",
        "    const pricing_Order *next;\n",
        "/// The price of so many.\n///\n/// It stops if that is too much for a number.\n\
         uint64_t pricing_total(pricing_Order order);\n",
        "void pricing_add_tax(pricing_Item *item, double rate);\n",
        "bool pricing_is_cheap(const pricing_Item *item);\n",
        "int32_t pricing_count_down(int32_t int_);\n",
        "void pricing_nothing(void);\n",
    ] {
        assert!(header.contains(part), "{part}\n\n{header}");
    }
}

const STOPS_IN_C: &str = "\
#include \"out/pricing.h\"
int main(int count, char **args) {
  (void)args;
  return count > 1 ? (int)pricing_left(NULL) : (int)pricing_less(0);
}
";

/// C can't catch anything, so the process ends there.
#[test]
fn a_stop_says_why_and_ends_the_process() {
    let interface = "val less : u32 -> u32\nval left : &u32 -> u32\n";
    let folder = files("stops", interface, "let less x = x - 1\nlet left x = *x\n");
    make(&folder);
    let (code, said) = in_c(&folder, STOPS_IN_C);
    assert_eq!(code, None);
    assert!(said.starts_with("error: ") && said.ends_with("\n --> pricing.nz:1:14\n"), "{said}");
    let said = run("./app", &folder, &["null"]);
    assert_eq!(said, (None, "error: `pricing_left` got a null pointer as its `x`\n".into()));
}

const LISTS_NZI: &str = "\
struct Item deriving Copy, Clone
  id: u32
  cents: u64

val total : &Vector<Item> -> u64
/// How often the word is there.
val count : &String -> &String -> usize
val both : &Vector<u8> -> usize -> &Vector<*const Item> -> usize
val fill : *mut u32 -> usize -> ()
";

const LISTS: &str = "\
let total items = items.map(_.cents).sum
let count text word = text.split(\" \").filter(_ == word).count
let both items items_len more = items.len + items_len + more.len
let fill to count =
  // SAFETY: C has space for so many.
  for i in 0..count
    unsafe (to.add i).write (u32.truncate_from i * 2)
";

const LISTS_IN_C: &str = "\
#include \"out/pricing.h\"
#include <stdio.h>
#include <string.h>
int main(void) {
  pricing_Item items[] = { { 1, 250 }, { 2, 100 } };
  printf(\"%d %d\\n\", (int)pricing_total(items, 2), (int)pricing_total(NULL, 0));
  const char *text = \"red \\xc3\\xa9t\\xc3\\xa9 red blue\";
  printf(\"%zu %zu %zu\\n\", pricing_count(text, strlen(text), \"red\", 3), pricing_count(text, 9, \"\\xc3\\xa9t\\xc3\\xa9\", 5),
         pricing_count(NULL, 0, NULL, 0));
  const pricing_Item *more[] = { items, items + 1 };
  uint8_t bytes[] = { 1, 2, 3 };
  printf(\"%zu\\n\", pricing_both(bytes, 3, 10, more, 2));
  uint32_t space[3];
  pricing_fill(space, 3);
  printf(\"%u %u %u\\n\", space[0], space[1], space[2]);
  return 0;
}
";

/// Nothing is copied: C gives a pointer and how many there are.
#[test]
fn it_reads_texts_and_lists_of_c() {
    let folder = files("lists", LISTS_NZI, LISTS);
    make(&folder);
    assert_eq!(in_c(&folder, LISTS_IN_C), (Some(0), "350 0\n2 1 1\n15\n0 2 4\n".into()));
    let header = fs::read_to_string(folder.join("out/pricing.h")).unwrap();

    for part in [
        "uint64_t pricing_total(const pricing_Item *items, size_t items_len);\n",
        "size_t pricing_count(const char *text, size_t text_len, const char *word, size_t word_len);\n",
        "size_t pricing_both(const uint8_t *items, size_t items_len_, size_t items_len, \
         const pricing_Item *const *more, size_t more_len);\n",
    ] {
        assert!(header.contains(part), "{part}\n\n{header}");
    }
}

const WRONG_IN_C: &str = "\
#include \"out/pricing.h\"
int main(int count, char **args) {
  (void)args;
  if (count == 1) return (int)pricing_count(\"\\xff\", 1, \"a\", 1);
  return count == 2 ? (int)pricing_count(\"a\", 1, NULL, 1) : (int)pricing_total(NULL, 2);
}
";

#[test]
fn a_wrong_text_or_list_of_c_stops() {
    let folder = files("wrong-lists", LISTS_NZI, LISTS);
    make(&folder);
    let stops = |why: &str| (None, format!("error: {why}\n"));
    assert_eq!(in_c(&folder, WRONG_IN_C), stops("`pricing_count` got bytes that aren't UTF-8 as its `text`"));
    assert_eq!(run("./app", &folder, &["1"]), stops("`pricing_count` got a null pointer as its `word`"));
    assert_eq!(run("./app", &folder, &["1", "2"]), stops("`pricing_total` got a null pointer as its `items`"));
}

#[test]
fn it_says_what_c_cannot_have() {
    let interface = "\
struct Item
  id: u32
struct Named
  name: String
struct Grid<T>
  x: T
enum Kind
  | A
type Id = distinct u32
trait Priced
  val price : &self -> u32
val LIMIT : u32
";
    let folder = files("refused", interface, "const LIMIT = 5u32\n");
    let (code, out) = nozomi(&folder, &["build", "--c", "pricing.nz", "-o", "out"]);
    assert_eq!(code, Some(1));

    for (line, what) in [
        (5, "`Grid` can't be in a library for C: it is generic"),
        (7, "`Kind` can't be in a library for C: C can't check that a value is one of its cases"),
        (9, "`Id` can't be in a library for C: C has no `distinct` types"),
        (10, "`Priced` can't be in a library for C: it is a trait"),
        (12, "`LIMIT` can't be in a library for C: it is a constant"),
    ] {
        assert!(out.contains(&format!("error[not-for-c]: {what}\n")), "{what}\n{out}");
        assert!(out.contains(&format!(" --> pricing.nzi:{line}:1\n")), "{line}\n{out}");
    }

    let interface = "struct Item\n  name: String\nval ok : u32 -> u32\n";
    let folder = files("refused-field", interface, "let ok x = x\n");
    let (_, out) = nozomi(&folder, &["build", "--c", "pricing.nz", "-o", "out"]);
    assert!(out.contains("`Item` can't be in a library for C: its field `name` is a `String`"), "{out}");
}

/// Each type that C can't have, with what helps.
#[test]
fn the_help_names_a_type_that_works() {
    let item = "struct Item\n  id: u32\n";

    for (i, (types, code, why, help)) in [
        ("String -> u32", "let f x = 1", "it takes a `String`", "write a `&String`"),
        ("Vector<u32> -> u32", "let f x = 1", "it takes a `Vector<u32>`", "write a `&Vector<u32>`"),
        ("&mut String -> ()", "let f x = x.push 'a'", "it takes a `&mut String`", "a `*mut u8` and a `usize`"),
        ("&mut Vector<u32> -> ()", "let f x = x.push 1", "it takes a `&mut Vector<u32>`", "a `*mut u32` and a `usize`"),
        ("&Vector<String> -> ()", "let f x = ()", "it takes a `&Vector<String>`", "one at a time"),
        ("&Vector<char> -> ()", "let f x = ()", "it takes a `&Vector<char>`", "write a `u32`"),
        ("u32 -> String", "let f x = \"#{x}\"", "it gives a `String`", "a `*mut u8` and a `usize`"),
        ("u32 -> Vector<u32>", "let f x = [x]", "it gives a `Vector<u32>`", "a `*mut u32` and a `usize`"),
        ("() -> (u32, u32)", "let f () = (1, 2)", "it gives a `(u32, u32)`", "a struct with these fields in"),
        ("u32 -> u32?", "let f x = Some x", "it gives a `u32?`", "a `&mut u32` for the value"),
        ("u32 -> Result<u32, String>", "let f x = Ok x", "it gives a `Result<u32, String>`", "an `i32` that says"),
        ("Map<u32, u32> -> u32", "let f x = 1", "it takes a `Map<u32, u32>`", "structs of these"),
        ("(u32 -> u32) -> u32", "let f x = x 1", "it takes a `(u32) -> u32`", "what the function would give"),
        ("*const String -> ()", "let f x = ()", "it takes a `*const String`", "write a `*const u8`"),
        ("&Item -> &Item", "let f x = x", "it gives a `&Item`", "write the `Item` itself"),
        ("i128 -> ()", "let f x = ()", "it takes a `i128`", "write two `u64`"),
    ]
    .into_iter()
    .enumerate()
    {
        let folder = files(&format!("type-{i}"), &format!("{item}val f : {types}\n"), &format!("{code}\n"));
        let (is_made, out) = nozomi(&folder, &["build", "--c", "pricing.nz", "-o", "out"]);
        assert_eq!(is_made, Some(1), "{types}");
        assert!(out.contains(&format!("`f` can't be in a library for C: {why}\n --> pricing.nzi:3:1\n")), "{out}");
        assert!(out.lines().any(|l| l.starts_with("  = help: ") && l.contains(help)), "{help}\n{out}");
    }
}

#[test]
fn it_asks_for_what_it_needs() {
    let folder = files("asks", "val ok : u32 -> u32\n", "let ok x = x\n");
    let refused = |args: &[&str], why: &str| {
        let (code, out) = nozomi(&folder, &[&["build", "--c"], args].concat());
        assert!(code == Some(1) && out.contains(why), "{why}\n{out}");
    };
    refused(&["pricing.nz"], "`--c` needs a file and a folder, as in `nozomi build --c prices.nz -o prices`");
    refused(&["pricing.nz", "-o", "out", "--debug"], "`--debug` is for a program, and `--c` makes none");
    refused(&["pricing.nz", "-o", "out", "--crate"], "`--crate` is for Rust and `--c` is for C");
    fs::write(folder.join("my-prices.nz"), "let ok x = x\n").unwrap();
    refused(&["my-prices.nz", "-o", "out"], "`my-prices` can't be one: use letters, digits and `_`");
    fs::write(folder.join("none.nz"), "let ok x = x\n").unwrap();
    refused(&["none.nz", "-o", "out"], "`none.nzi` has to list what C can use, and there is no such file");
    fs::write(folder.join("pricing.h"), "int own;\n").unwrap();
    refused(&["pricing.nz", "-o", "."], "`./pricing.h` isn't from `nozomi build --c`, and would be lost");
    make(&folder);
    make(&folder);
}
