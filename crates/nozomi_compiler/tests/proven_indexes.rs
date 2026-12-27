//! `ranges.rs` leaves out the check of an index that is always inside its
//! Vector. A wrong proof would read memory that isn't the program's, so each
//! program here reads outside if a proof is kept for too long. It has to stop
//! with the error that the interpreter gives.

use nozomi_compiler::build::{build, to_rust, BuildError};
use nozomi_compiler::check::check_file_facts;
use nozomi_compiler::eval::{run_checked, Output};
use nozomi_compiler::link::{link, Linked};
use std::process::Command;

/// What the programs below use.
const SHARED: &str = "
struct Bag
  list: Vector<u32>
  size: usize

impl Bag
  let drain &mut self = self.list.clear
  let sum &mut self =
    let mut sum: u32 = 0
    for i in 0..self.list.len
      self.drain
      sum += self.list[i]
    sum

struct View
  over: &Vector<u32>

struct Emptier
  list: &mut Vector<u32>

impl Emptier
  let go &mut self = self.list.clear

struct Holder
  bag: Bag

let empty (xs: &mut Vector<u32>) = xs.clear
let cut (text: &mut String) =
  text = \"a\"
let empty_and_give (xs: &mut Vector<u32>) (n: usize) =
  xs.clear
  n
let other (list: &mut &Vector<u32>) (to: &Vector<u32>) =
  list = to
let numbers (n: usize) : Vector<u32> = Vector.filled n 7
";

/// What ends a proof, and a program that needs it to end. `xs` has four items,
/// `ys` has two, and `one` is 1, which the compiler doesn't know.
const ENDED: &[(&str, &str)] = &[
    (
        "push to the longer one",
        "if ys.len <= xs.len && ys.len == 2 then
  for _ in 0..one + 2
    ys.push 1
  for i in 0..ys.len
    print xs[i]",
    ),
    (
        "push in the loop",
        "if ys.len <= xs.len then
  let mut i: usize = 0
  while i < ys.len
    ys.push 1
    print xs[i]
    i += 1",
    ),
    (
        "pop, from the end",
        "for i in (0..xs.len).reversed
  _ = xs.pop
  _ = xs.pop
  print xs[i]",
    ),
    (
        "the length itself, from the end",
        "for i in (0..=xs.len).reversed
  print xs[i]",
    ),
    (
        "pop",
        "for i in 0..xs.len
  _ = xs.pop
  print xs[i]",
    ),
    (
        "pop before the last item",
        "let last = xs.len - 1
print xs[last]
_ = xs.pop
print xs[last]",
    ),
    (
        "truncate",
        "for i in 0..xs.len
  xs.truncate one
  print xs[i]",
    ),
    (
        "clear",
        "let mut i: usize = 0
while i < xs.len
  xs.clear
  print xs[i]
  i += 1",
    ),
    (
        "remove",
        "for i in 0..xs.len
  _ = xs.remove 0
  print xs[i]",
    ),
    (
        "split_off",
        "for i in 0..xs.len
  _ = xs.split_off one
  print xs[i]",
    ),
    (
        "moved, and made again",
        "for i in 0..xs.len
  ys = move xs
  xs = [1]
  print xs[i]",
    ),
    (
        "retain",
        "for i in 0..xs.len
  xs.retain (_ > 3)
  print xs[i]",
    ),
    (
        "a new Vector",
        "for i in 0..xs.len
  xs = [1]
  print xs[i]",
    ),
    (
        "a new Vector that is made from its own length",
        "let n = xs.len + 1
xs = Vector.filled (xs.len + 1) 0
print xs[n - 1]
xs = Vector.filled (xs.len - 2) 0
print xs[n - 1]",
    ),
    (
        "a new Vector in a branch",
        "let n = xs.len
if one == 1 then xs = [1]
print xs[n - 1]",
    ),
    (
        "a new Vector in a match",
        "let n = xs.len
match one with
  | 1 ->
    xs = [1]
  | _ -> print \"no\"
print xs[n - 1]",
    ),
    (
        "`replace`",
        "for i in 0..xs.len
  _ = replace (&mut xs) [1]
  print xs[i]",
    ),
    (
        "`replace` of what it is a part of",
        "let mut holder = Holder { bag: Bag { list: move xs, size: 4 } }
let n = holder.bag.list.len
_ = replace (&mut holder.bag) Bag { list: [], size: 0 }
print holder.bag.list[n - 1]",
    ),
    (
        "given as `&mut`",
        "for i in 0..xs.len
  empty &mut xs
  print xs[i]",
    ),
    (
        "given as `&mut` before the index is worked out",
        "let n = xs.len
let last = empty_and_give (&mut xs) (n - 1)
xs[last] = 5",
    ),
    (
        "a name for the `&mut`",
        "let n = xs.len
let list = &mut xs
list.clear
print xs[n - 1]",
    ),
    (
        "a `&mut` in a struct",
        "let n = xs.len
let mut emptier = Emptier { list: &mut xs }
emptier.go
print xs[n - 1]",
    ),
    (
        "a closure",
        "let n = xs.len
let empty_it = fun (n: usize) -> xs.truncate (n - 1)
empty_it one
print xs[n - 1]",
    ),
    (
        "a closure that is called in the loop",
        "for i in 0..xs.len
  [1, 2].map (fun (x: u32) -> xs.truncate one) |> .count |> print
  print xs[i]",
    ),
    (
        "a method that changes a field",
        "let mut bag = Bag { list: move xs, size: 4 }
print bag.sum",
    ),
    (
        "a method of what it is a part of",
        "let mut bag = Bag { list: move xs, size: 4 }
for i in 0..bag.list.len
  bag.drain
  print bag.list[i]",
    ),
    (
        "another value for what it is a part of",
        "let mut holder = Holder { bag: Bag { list: move xs, size: 4 } }
for i in 0..holder.bag.list.len
  holder.bag = Bag { list: numbers one, size: 1 }
  print holder.bag.list[i]",
    ),
    (
        "two Vectors change places",
        "for i in 0..xs.len
  let held = move xs
  xs = move ys
  ys = held
  print xs[i]",
    ),
    (
        "the index grows",
        "for mut i in 0..xs.len
  i += one
  print xs[i]",
    ),
    (
        "the index grows before the test",
        "let mut i: usize = 0
while i < xs.len
  i += 1
  print xs[i]",
    ),
    (
        "the index grows in a branch",
        "let mut i: usize = 0
while i < xs.len
  if i == 3 then i += 1
  print xs[i]
  i += 1",
    ),
    (
        "another value for the index",
        "for mut i in 0..xs.len
  i = one * 4
  print xs[i]",
    ),
    (
        "another value for the index, in the index",
        "let mut i: usize = 9
print xs[i - (one |> fun k ->
  i = 0
  k)]",
    ),
    (
        "another value for the index in a closure",
        "for mut i in 0..xs.len
  let grow = fun (n: usize) ->
    i += n * 9
  grow one
  print xs[i]",
    ),
    (
        "another value for the index, through a `&mut`",
        "for mut i in 0..xs.len
  let place = &mut i
  place += 9
  print xs[i]",
    ),
    (
        "the index falls and grows again",
        "let mut i = xs.len
while i > 0
  i -= 1
  print xs[i]
  i += 2
  print xs[i]",
    ),
    (
        "one step too far",
        "for i in 0..xs.len
  print xs[i + 1]",
    ),
    (
        "the length itself",
        "for i in 0..=xs.len
  print xs[i]",
    ),
    (
        "after the loop",
        "let mut i: usize = 0
while i < xs.len
  i += 1
print xs[i]",
    ),
    (
        "after a `break`",
        "let mut i: usize = 0
while i < xs.len
  i += 1
  break if i == xs.len
  continue if i < 9
print xs[i]",
    ),
    (
        "before a `continue`",
        "let mut i: usize = 0
while i < xs.len
  if i == 2 then
    xs.truncate one
    i = 0
    print xs[i + 1]
    continue
  i += 1",
    ),
    (
        "a `break` after a change",
        "let n = xs.len
while one > 0
  if n > 2 then
    xs.clear
    break
  print n
print xs[n - 1]",
    ),
    (
        "a nested loop",
        "for i in 0..xs.len
  for j in 0..xs.len
    if j == 1 then xs.truncate one
  print xs[i + 0]",
    ),
    (
        "the next round of a loop around it",
        "let n = xs.len
let rounds: u32 = 3
for _ in 0..rounds
  print xs[n - 1]
  _ = xs.pop",
    ),
    (
        "the outer index in the shorter list",
        "for i in 0..xs.len
  for j in 0..ys.len
    print \"#{ys[j]} #{ys[i]}\"",
    ),
    (
        "a shadowed list",
        "let n = xs.len
let xs: Vector<u32> = [1]
print xs[n - 1]",
    ),
    (
        "a shadowed index",
        "for i in 0..xs.len
  let i = i + 4
  print xs[i]",
    ),
    (
        "a shadowed list that is made in each round",
        "let rounds: usize = 3
for round in 0..rounds
  let list = numbers (3 - round)
  let last: usize = 2
  print list.len
  if last < list.len || round > 0 then print list[last]",
    ),
    (
        "an index of another type",
        "for i in 0..xs.len
  let small = u8.truncate_from (i + 254)
  print xs[usize.from small]",
    ),
    (
        "an index that wrapped",
        "for i in 0..xs.len
  print xs[i -% 1]",
    ),
    (
        "a length that was read before",
        "let n = xs.len
xs.truncate one
for i in 0..n
  print xs[i]",
    ),
    (
        "a length that was read in the test",
        "let n = xs.len
if n <= xs.len && (one |> fun k ->
  xs.clear
  k == 1) then print xs[n - 1]",
    ),
    (
        "the length of the other one",
        "for i in 0..xs.len
  print ys[i]",
    ),
    (
        "a list that is as long, until it isn't",
        "if xs.len == 4 then
  let mut zs = Vector.filled xs.len 0
  for i in 0..xs.len
    zs[i] = xs[i]
  _ = zs.pop
  for i in 0..xs.len
    zs[i] = xs[i]",
    ),
    (
        "a list that was as long before the other one grew",
        "let mut zs = Vector.filled xs.len 0
xs.push 5
for i in 0..xs.len
  zs[i] = xs[i]",
    ),
    (
        "a part, with the places of the whole",
        "let part = &xs[1..3]
for i in 0..xs.len
  print part[i]",
    ),
    (
        "a part, by the length of the whole",
        "for i in 0..xs.len
  print (&xs[1..3])[i]",
    ),
    (
        "a borrow of another list",
        "let mut list = &xs
for i in 0..list.len
  list = &ys
  print list[i]",
    ),
    (
        "a borrow in a struct",
        "let mut view = View { over: &xs }
for i in 0..view.over.len
  view.over = &ys
  print view.over[i]",
    ),
    (
        "a borrow of another list, through a `&mut`",
        "let mut list = &xs
let n = list.len
other (&mut list) &ys
print list[n - 1]",
    ),
    (
        "the smaller of two lengths, for the longer one",
        "for i in 0..xs.len.max ys.len
  print ys[i]",
    ),
    (
        "a list in a list",
        "let mut rows = [numbers 3, numbers 1]
for i in 0..rows[0].len
  rows[0] = numbers 1
  print rows[0][i]",
    ),
    (
        "a list in another item",
        "let rows = [numbers 3, numbers 1]
for i in 0..rows[0].len
  print rows[1][i]",
    ),
    (
        "the test is false",
        "let i = xs.len
if i < xs.len then print \"no\" else print xs[i]",
    ),
    (
        "only one of two tests",
        "for i in 0..xs.len
  let at = i + 3
  if at < xs.len || one == 1 then print xs[at]",
    ),
    (
        "a list in a match",
        "let n = xs.len
match &mut xs with
  | list when n > 9 -> print list.len
  | list -> list.clear
print xs[n - 1]",
    ),
    (
        "pop after the item is read",
        "for i in 0..xs.len
  print xs[i]
  _ = xs.pop",
    ),
    (
        "the index was inside before a loop that raises it, in three others",
        "let rounds: u32 = 2
for _ in 0..rounds
  for _ in 0..rounds
    for _ in 0..rounds
      let mut i = one
      if i < xs.len then
        while one > 0
          print xs[i]
          i += 1",
    ),
    (
        "another value for a name that the index is made of",
        "let mut i = one * 9
let at = i - (one |> fun k ->
  i = xs.len - 1
  k)
print xs[at]",
    ),
    (
        "a branch where the index is smaller",
        "let mut i: usize = 0
if one > 1 then
  i = xs.len - 1
else
  i = xs.len
print xs[i]",
    ),
    (
        "a closure that runs twice",
        "let n = xs.len
let show = fun (k: usize) ->
  print xs[n - 1]
  xs.truncate k
show one
show one",
    ),
    (
        "the bytes of a text that gets shorter",
        "let mut text = \"four\"
for i in 0..text.len
  text = \"a\"
  print text.bytes[i]",
    ),
    (
        "the bytes of a text that is cleared",
        "let mut text = \"four\"
for i in 0..text.len
  text.clear
  print text.bytes[i]",
    ),
    (
        "the bytes of a text that is given as `&mut`",
        "let mut text = \"four\"
let n = text.len
cut &mut text
print text.bytes[n - 1]",
    ),
    (
        "the bytes of another text",
        "let (long, short) = (\"four\", \"a\")
let mut bytes = long.bytes
for i in 0..bytes.len
  bytes = short.bytes
  print bytes[i]",
    ),
    (
        "the bytes of another text, by the length of the first",
        "let (long, short) = (\"four\", \"a\")
let mut text = &long
for i in 0..text.len
  text = &short
  print text.bytes[i]",
    ),
];

fn indented(text: &str, by: usize) -> String {
    text.lines().map(|line| format!("{:by$}{line}\n", "")).collect()
}

fn program(cases: &[(&str, &str)]) -> String {
    let mut text = SHARED.to_string();
    let mut calls = String::new();

    for (i, (_, body)) in cases.iter().enumerate() {
        let start = "let mut xs: Vector<u32> = [1, 2, 3, 4]\nlet mut ys: Vector<u32> = [1, 2]";
        text += &format!("\nlet case_{i} (one: usize) =\n{}{}", indented(start, 2), indented(body, 2));
        calls += &format!("    | {i} -> case_{i} one\n");
    }

    format!(
        "{text}\nlet main (which: usize) (one: usize) =\n  match which with\n{calls}    | _ -> print \"no such case\"\n"
    )
}

fn messages(e: BuildError) -> String {
    match e {
        BuildError::Tool(m) | BuildError::Elsewhere(m) => m,
        BuildError::Program(errors, sources) => {
            errors.iter().map(|e| format!("{}: {}\n", sources.place(&e.span), e.message)).collect()
        }
    }
}

#[test]
fn a_proof_ends_in_time() {
    let source = program(ENDED);
    let Linked { file, sources, errors, .. } = link("main.nz", &source);
    let shown: Vec<String> = errors.iter().map(|e| format!("{}: {}", sources.place(&e.span), e.message)).collect();
    assert!(shown.is_empty(), "{}", shown.join("\n"));
    let (errors, facts) = check_file_facts(&file);
    let shown: Vec<String> = errors.iter().map(|e| format!("{}: {}", sources.place(&e.span), e.message)).collect();
    assert!(shown.is_empty(), "{}", shown.join("\n"));

    let work = std::env::temp_dir().join(format!("nozomi-test-{}-indexes", std::process::id()));
    let built = work.join("program");
    build("main.nz", &source, &work, &built, false).unwrap_or_else(|e| panic!("{}", messages(e)));
    let mut wrong = Vec::new();

    for (i, (name, _)) in ENDED.iter().enumerate() {
        let args = [i.to_string(), "1".to_string()];
        let (result, said) = run_checked(&file, args.to_vec(), Output::Capture(String::new()), facts.clone());
        let Output::Capture(said) = said else { unreachable!() };
        let error = result.expect_err(name).msg;
        assert!(error.contains("is out of bounds for length"), "{name}: {error}");

        let out = Command::new(&built).args(&args).output().unwrap();
        let (out, err) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));

        if out != said || err.lines().next() != Some(&format!("error: {error}")) {
            wrong.push(format!("== {name}\n--- expected\n{said}{error}\n--- got\n{out}{err}"));
        }
    }

    let _ = std::fs::remove_dir_all(&work);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `replace` works out the new value before the place.
#[test]
fn an_argument_that_changes_a_list_leaves_its_check() {
    let case = "let mut rows = [numbers 1, numbers 2]
let n = rows.len
_ = replace &mut rows[n - 1] (one |> fun k ->
  rows = []
  numbers k)";
    let rust = to_rust("main.nz", &program(&[("", case)])).unwrap_or_else(|e| panic!("{}", messages(e)));
    let of_case = rust.source.split("\nfn case_0").nth(1).unwrap().split("\nfn ").next().unwrap().to_string();
    assert!(!of_case.contains("nz::inside"), "{of_case}");
}

/// Loops in which every index is inside.
const PROVEN: &[(&str, &str)] = &[
    (
        "a range up to the length",
        "for i in 0..xs.len
  xs[i] += 1
  print xs[i]",
    ),
    (
        "a range from its end",
        "for i in (0..xs.len).reversed
  xs[i] += 1
  print xs[i]",
    ),
    (
        "a `while` up to the length",
        "let mut i: usize = 0
while i < xs.len
  xs[i] += 1
  i += 1",
    ),
    (
        "the length in a name",
        "let n = xs.len
for i in 0..n
  print xs[i]",
    ),
    (
        "from the end",
        "let mut i = xs.len
while i > 0
  i -= 1
  print xs[i]",
    ),
    (
        "a pair of items",
        "for i in 1..xs.len
  xs[i] += xs[i - 1]",
    ),
    (
        "the next item",
        "for i in 0..xs.len - 1
  xs[i] += xs[i + 1]",
    ),
    ("a test before", "if one < xs.len then print xs[one]"),
    (
        "the smaller of two lengths",
        "for i in 0..xs.len.min ys.len
  print (xs[i] * ys[i])",
    ),
    (
        "two lists that are as long",
        "assert (xs.len == ys.len * 2)
let zs = ys
let ws = xs
if zs.len == ws.len then
  for i in 0..zs.len
    print (zs[i] * ws[i])",
    ),
    (
        "a list that is made for it",
        "let mut zs = Vector.filled xs.len 0
for i in 0..xs.len
  zs[i] = xs[i]",
    ),
    (
        "round and round",
        "for i in 0..one * 9
  print xs[i % xs.len]",
    ),
    (
        "a field",
        "let mut bag = Bag { list: move xs, size: 0 }
for i in 0..bag.list.len
  bag.list[i] += 1
  bag.size += 1",
    ),
    (
        "a borrow in a struct",
        "let view = View { over: &xs }
for i in 0..view.over.len
  print view.over[i]",
    ),
    (
        "a part",
        "let part = &xs[1..3]
for i in 0..part.len
  print part[i]",
    ),
    (
        "the other list changes",
        "for i in 0..xs.len
  ys.push xs[i]",
    ),
    (
        "the bytes of a text",
        "let text = \"four\"
let bytes = text.bytes
for i in 0..bytes.len
  print bytes[i]",
    ),
    (
        "the bytes of a text, asked for each time",
        "let text = \"four\"
for i in 0..text.len
  print text.bytes[i]
for i in 0..text.bytes.len
  print text.bytes[i]",
    ),
];

#[test]
fn an_index_below_the_length_has_no_check() {
    for case in PROVEN {
        let rust = to_rust("main.nz", &program(&[*case])).unwrap_or_else(|e| panic!("{}: {}", case.0, messages(e)));
        let of_case = rust.source.split("\nfn case_0").nth(1).unwrap().split("\nfn ").next().unwrap().to_string();
        assert!(of_case.contains("nz::inside"), "{}:\n{of_case}", case.0);
        assert!(!of_case.contains("nz::at"), "{}:\n{of_case}", case.0);
    }
}
