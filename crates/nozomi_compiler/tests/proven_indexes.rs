//! `ranges.rs` leaves out the check of an index that is always inside its
//! Vector. A wrong proof would read memory that isn't the program's, so each
//! program here reads outside if a proof is kept for too long. It has to stop
//! with the error that the interpreter gives.

use nozomi_compiler::build::{build, to_rust, BuildError};
use nozomi_compiler::check::check_file_facts;
use nozomi_compiler::disk::{for_test, run_new};
use nozomi_compiler::eval::run_checked;
use nozomi_compiler::link::{link, Linked};
use nozomi_compiler::world::Output;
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
let lower (n: &mut usize) =
  n = 0
const FOUR: Vector<u32> = [5, 6, 7, 8]
";

/// What ends a proof, and a program that needs it to end. `xs` has four items, `ys` has two,
/// `zs` none, `a` is 5, `b` is 3, and `one` is 1, which the compiler doesn't know.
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
        "a part, after its last item",
        "let part = &xs[one..one + 2]
for i in 0..=2
  print part[i]",
    ),
    (
        "a part from another place",
        "let part = &xs[one + 1..one + b]
for i in 0..b
  print part[i]",
    ),
    (
        "a part, and a larger number of the same name",
        "let mut n = one
let part = &xs[one..one + n]
n += 2
for i in 0..n
  print part[i]",
    ),
    (
        "a part that is another one now",
        "let mut part = &xs[one..one + b]
for i in 0..b
  part = &ys
  print part[i]",
    ),
    (
        "a part with a list of its own, which gets shorter",
        "let mut part = (numbers 5)[0..b]
_ = part.pop
for i in 0..b
  print part[i]",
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
    (
        "the first item, after a `clear`",
        "if xs.len > 0 then
  xs.clear
  print xs[0]",
    ),
    (
        "the first item, given as `&mut`",
        "if xs.len > 0 then
  empty &mut xs
  print xs[0]",
    ),
    (
        "the first item, a name for the `&mut`",
        "if xs.len > 0 then
  let list = &mut xs
  list.clear
  print xs[0]",
    ),
    (
        "the first item, a `&mut` in a struct",
        "assert (xs.len > 0)
let mut emptier = Emptier { list: &mut xs }
emptier.go
print xs[0]",
    ),
    (
        "the first item, a closure",
        "if xs.len > 0 then
  let empty_it = fun (n: usize) -> xs.truncate (n - 1)
  empty_it one
  print xs[0]",
    ),
    (
        "the first item, in the next round",
        "let rounds: u32 = 9
if xs.len > 0 then
  for _ in 0..rounds
    print xs[0]
    _ = xs.pop",
    ),
    (
        "the first item, after a change in a branch",
        "if xs.len > 0 then
  if one == 1 then xs.clear
  print xs[0]",
    ),
    (
        "the first item, before the test ends",
        "if xs.len > 0 && (one |> fun k ->
  xs.clear
  k == 1) then print xs[0]",
    ),
    (
        "the first item, tested by `is_empty`",
        "while !xs.is_empty
  _ = xs.pop
  print xs[0]",
    ),
    ("the first item of an empty list", "if zs.is_empty then print zs[0]"),
    (
        "the first item, of what it is a part of",
        "let mut bag = Bag { list: move xs, size: 4 }
if bag.list.len > 0 then
  bag.drain
  print bag.list[0]",
    ),
    ("one item too far, after `>`", "if ys.len > 1 then print ys[2]"),
    ("one item too far, after `>=`", "if ys.len >= 2 then print ys[2]"),
    ("one item too far, after `==`", "if ys.len == 2 then print ys[2]"),
    ("one item too far, after `!=`", "if ys.len != 0 then print ys[2]"),
    ("not a limit at all", "if ys.len != 7 then print ys[2]"),
    ("a plain number in the other list", "if xs.len > 2 then print ys[2]"),
    ("a plain number, after one of two tests", "if ys.len > 2 || one == 1 then print ys[2]"),
    ("a plain number, when the test is false", "if ys.len > 2 then print \"no\" else print ys[2]"),
    ("a small number", "if xs.len > 3 then print xs[(one * 7) && 7]"),
    (
        "a match of the length",
        "match ys.len with
  | 0 -> print \"no\"
  | 1 -> print \"no\"
  | _ -> print ys[2]",
    ),
    (
        "a match that doesn't start at 0",
        "match zs.len with
  | 1 -> print \"no\"
  | _ -> print zs[0]",
    ),
    (
        "a match with a test that is false",
        "match zs.len with
  | 0 when one == 9 -> print \"no\"
  | _ -> print zs[0]",
    ),
    (
        "a match with a test that changes the list",
        "match xs.len with
  | 9 when (one |> fun k -> k == 1) -> print \"no\"
  | 4 when (one |> fun k ->
    xs.clear
    k == 9) -> print \"no\"
  | 0 -> print \"no\"
  | _ -> print xs[0]",
    ),
    (
        "a match, and then a change",
        "match xs.len with
  | 0 -> print \"no\"
  | _ ->
    xs.clear
    print xs[0]",
    ),
    (
        "after a match",
        "match zs.len with
  | 0 -> print \"none\"
  | _ -> print zs[0]
print zs[0]",
    ),
    (
        "a match of the items",
        "match ys with
  | [] -> print \"no\"
  | [_] -> print \"no\"
  | _ -> print ys[2]",
    ),
    (
        "a match of what is in the items",
        "match ys with
  | [] -> print \"no\"
  | [_] -> print \"no\"
  | [9, _] -> print \"no\"
  | _ -> print ys[2]",
    ),
    (
        "a match of more items",
        "match ys with
  | [_, _, _, ..] -> print \"no\"
  | _ -> print ys[2]",
    ),
    (
        "after a loop that never ran",
        "for z in zs
  print (z + zs[0])
for _ in 0..zs.len
  print zs[0]
print zs[0]",
    ),
    (
        "the first item, in a loop up to the length",
        "for _ in 0..xs.len
  xs.clear
  print xs[0]",
    ),
    (
        "the first item, in a loop over another list",
        "for x in xs
  print (x + zs[0])",
    ),
    (
        "a written list, one item too far",
        "let list: Vector<u32> = [1, 2, 3]
print list[3]",
    ),
    (
        "a written list that gets shorter",
        "let mut list: Vector<u32> = [1, 2, 3]
list.truncate one
print list[2]",
    ),
    (
        "a written list that is another one in the next round",
        "let mut list: Vector<u32> = [1, 2, 3]
for _ in 0..3
  print list[2]
  list = [1]",
    ),
    (
        "a borrow of another list, in a loop over the first",
        "let mut list = &xs
for x in list
  print (x + list[0])
  list = &zs",
    ),
    (
        "a small number, before a part of the index changes it",
        "let mut i = one * 9
print xs[i - (one |> fun k ->
  i = 1
  k)]",
    ),
    ("a constant list, one item too far", "print FOUR[one + 3]"),
    ("a constant list, with a small number", "print FOUR[(one * 5) && 7]"),
    (
        "a constant list, up to its length",
        "for i in 0..=FOUR.len
  print FOUR[i]",
    ),
    (
        "a constant list, and then a shorter copy",
        "let mut list = FOUR
list.truncate one
for i in 0..FOUR.len
  print list[i]",
    ),
];

/// The same for `a - b`, which needs no check when `a` is at least `b`.
const SMALLER: &[(&str, &str)] = &[
    (
        "a smaller number",
        "if a >= b then
  a = one
  print (a - b)",
    ),
    (
        "a larger one to take away",
        "if a >= b then
  b += 9
  print (a - b)",
    ),
    (
        "a smaller number in a branch",
        "if a >= b then
  if one == 1 then a = 0
  print (a - b)",
    ),
    (
        "a smaller number in a match",
        "if a >= b then
  match one with
    | 1 ->
      a = 0
    | _ -> print \"no\"
  print (a - b)",
    ),
    (
        "a smaller number in the next round",
        "if a >= b then
  for _ in 0..9
    print (a - b)
    a -= 1",
    ),
    (
        "a larger one to take away in the next round",
        "if a >= b then
  for _ in 0..9
    print (a - b)
    b += 1",
    ),
    (
        "a smaller number in a loop inside the loop",
        "if a >= b then
  for _ in 0..9
    print (a - b)
    for _ in 0..one
      a -= 1",
    ),
    (
        "a smaller number before a `continue`",
        "if a >= b then
  for _ in 0..9
    print (a - b)
    if one == 1 then
      a -= 1
      continue
    print b",
    ),
    (
        "given as `&mut`",
        "if a >= b then
  lower &mut a
  print (a - b)",
    ),
    (
        "a name for the `&mut`",
        "if a >= b then
  let place = &mut a
  place = 0
  print (a - b)",
    ),
    (
        "a closure",
        "if a >= b then
  let change = fun (n: usize) ->
    a = n
  change one
  print (a - b)",
    ),
    (
        "a closure for the other one",
        "if a >= b then
  let change = fun (n: usize) ->
    b = n * 9
  change one
  print (a - b)",
    ),
    (
        "a change before the test ends",
        "if a >= b && (one |> fun k ->
  a = 0
  k == 1) then print (a - b)",
    ),
    (
        "a change in what is taken away",
        "if a >= b then
  print (a - (one |> fun k ->
    b = k * 9
    b))",
    ),
    ("the other way round", "if a >= b then print (b - a)"),
    ("when the test is false", "if a < b then print \"no\" else print (b - a)"),
    ("only one of two tests", "if b >= a || one == 1 then print (b - a)"),
    ("not the same", "if a != b then print (b - a)"),
    ("as large, and one more", "if a >= b then print (a - b - 3)"),
    ("larger, and too much", "if a > b then print (a - (b + 3))"),
    ("larger, in two steps", "if a > b then print (a - 3 - b)"),
    (
        "after the loop",
        "while a >= b
  a -= 1
print (a - b)",
    ),
    (
        "the end of a loop",
        "for i in 0..a
  a = one
  print (a - i)",
    ),
    (
        "the end of a loop that falls",
        "for i in 0..a
  print (a - i)
  a -= 1",
    ),
    (
        "the end of a loop, and one more",
        "for i in 0..a
  print (a - i - 2)",
    ),
    (
        "the end of a loop that ends with it",
        "for i in 0..=a
  print (a - i - 1)",
    ),
    (
        "the number itself, one smaller",
        "let before = a
a = a - 1
print (a - before)",
    ),
    (
        "the number itself, one larger",
        "let before = a
a += 1
print (before - a)",
    ),
    (
        "the same name again",
        "if a >= b then
  let a = one
  print (a - b)",
    ),
    (
        "the number itself, one smaller, and then a test",
        "b = b - 1
if one < b then print (b - one - 2)",
    ),
    (
        "a change in what is taken from",
        "b = 7
print (a + (one |> fun k ->
  a = 9
  assert (a > b)
  k) - b)",
    ),
    (
        "a length, one less",
        "if xs.len > 0 then
  xs.clear
  print (xs.len - 1)",
    ),
    (
        "a name that is made in each round",
        "for i in 0..3
  let top = 2 - i
  if i == 0 then assert (top >= one)
  print (top - one)",
    ),
    (
        "taken away twice",
        "if a >= b then
  a -= b
  a -= b",
    ),
    (
        "a number that wrapped",
        "let c = b -% 9
print (a - c)",
    ),
    (
        "a number of another type",
        "let c = one * 260
let small = u8.truncate_from c
print (usize.from small - c)",
    ),
    (
        "numbers below 0",
        "let (high, low) = (i8.truncate_from (one * 100), i8.truncate_from (one * 156))
if high >= low then print (high - low)",
    ),
    (
        "a length that is smaller now",
        "if xs.len >= b then
  xs.truncate one
  print (xs.len - b)",
    ),
    (
        "two lengths",
        "if xs.len >= ys.len then
  xs.clear
  print (xs.len - ys.len)",
    ),
];

fn indented(text: &str, by: usize) -> String {
    text.lines().map(|line| format!("{:by$}{line}\n", "")).collect()
}

fn program(cases: &[(&str, &str)]) -> String {
    let mut text = SHARED.to_string();
    let mut calls = String::new();

    for (i, (_, body)) in cases.iter().enumerate() {
        let start = "let mut xs: Vector<u32> = [1, 2, 3, 4]\nlet mut ys: Vector<u32> = [1, 2]\nlet mut zs: Vector<u32> = Vector.filled (one - 1) 0\nlet (mut a, mut b) = (one + 4, one * 3)";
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
    stops(ENDED, "test-indexes", "is out of bounds for length");
}

#[test]
fn a_comparison_ends_in_time() {
    stops(SMALLER, "test-smaller", "the result of `");
}

/// Every program stops with this error, built as in the interpreter.
fn stops(cases: &[(&str, &str)], folder: &str, message: &str) {
    let source = program(cases);
    let Linked { file, sources, errors, .. } = link("main.nz", &source);
    let shown: Vec<String> = errors.iter().map(|e| format!("{}: {}", sources.place(&e.span), e.message)).collect();
    assert!(shown.is_empty(), "{}", shown.join("\n"));
    let (errors, facts) = check_file_facts(&file);
    let shown: Vec<String> = errors.iter().map(|e| format!("{}: {}", sources.place(&e.span), e.message)).collect();
    assert!(shown.is_empty(), "{}", shown.join("\n"));

    let work = for_test(folder);
    let built = work.join("program");
    build("main.nz", &source, &work, &built, false).unwrap_or_else(|e| panic!("{}", messages(e)));
    let mut wrong = Vec::new();

    for (i, (name, _)) in cases.iter().enumerate() {
        let args = [i.to_string(), "1".to_string()];
        let (result, said) = run_checked(&file, args.to_vec(), Output::Capture(String::new()), facts.clone());
        let Output::Capture(said) = said else { unreachable!() };
        let error = result.expect_err(name).msg;
        assert!(error.contains(message), "{name}: {error}");

        let out = run_new(Command::new(&built).args(&args)).unwrap();
        let (out, err) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));

        if out != said || err.lines().next() != Some(&format!("error: {error}")) {
            wrong.push(format!("== {name}\n--- expected\n{said}{error}\n--- got\n{out}{err}"));
        }
    }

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
    (
        "a part of `n` items",
        "let part = &xs[one..one + b]
for i in 0..b
  print part[i]",
    ),
    (
        "a part of `n` items after a sum",
        "let part = &xs[one + 1..one + 1 + one]
for i in 0..one
  print part[i]",
    ),
    (
        "a part of a plain number of items",
        "let part = &xs[one..one + 3]
print (part[0] + part[2])",
    ),
    (
        "the first items",
        "let part = &xs[..b]
for i in 0..b
  print part[i]",
    ),
    (
        "the first items, with the last one",
        "let part = &xs[0..=b]
for i in 0..=b
  print part[i]",
    ),
    ("the first item", "if xs.len > 0 then print xs[0]"),
    ("the first item, with `!=`", "if xs.len != 0 then print xs[0]"),
    (
        "the first item, with `is_empty`",
        "while !xs.is_empty
  print xs[0]
  _ = xs.pop",
    ),
    (
        "a plain number",
        "return () if xs.len < 3
print (xs[0] + xs[2])",
    ),
    ("a small number", "if xs.len >= 4 then print xs[one && 3]"),
    (
        "a match of the length",
        "match xs.len with
  | 0 -> print \"none\"
  | 1 -> print xs[0]
  | _ -> print xs[1]",
    ),
    (
        "a match of the items",
        "match xs with
  | [] -> print \"none\"
  | [_] -> print xs[0]
  | [2, _] -> print xs[1]
  | _ -> print xs[1]",
    ),
    (
        "the first item, in a loop",
        "for x in xs
  print (x + xs[0])
for i in 1..xs.len
  print (xs[0] + xs[1])",
    ),
    (
        "a written list",
        "let list: Vector<u32> = [1, 2, 3]
print list[2]",
    ),
    (
        "a constant list",
        "print (FOUR[3] + FOUR[one && 3])
for i in 0..FOUR.len
  print FOUR[i]",
    ),
];

/// Every `-` gives at least 0.
const LARGE_ENOUGH: &[(&str, &str)] = &[
    ("a test", "if a >= b then print (a - b)"),
    ("the test the other way round", "if b <= a then print (a - b)"),
    ("when the test is false", "print (if a < b then 0 else a - b)"),
    (
        "a return",
        "return () if b > a
print (a - b)",
    ),
    (
        "an `assert`",
        "assert (a >= b && one > 0)
print (a - b)",
    ),
    ("larger, and one less", "if a > b then print (a - b - 1)"),
    ("larger, and one less in two ways", "if a > b then print ((a - 1 - b) + (a - (b + 1)))"),
    (
        "a loop",
        "while a >= b
  a -= b",
    ),
    (
        "up to the number",
        "for i in 0..a
  print (a - i - 1)",
    ),
    (
        "up to the number, from the end",
        "for i in (0..a).reversed
  print (a - 1 - i)",
    ),
    (
        "up to a length",
        "for i in 0..xs.len
  print (xs.len - i)",
    ),
    ("two lengths", "if xs.len >= ys.len then print (xs.len - ys.len)"),
    ("a length, one less", "if xs.len > 0 then print (xs.len - 1)\nif !ys.is_empty then print ys[ys.len - 1]"),
    (
        "a part of it",
        "let half = a / 2
print (a - half)",
    ),
    ("the smaller one", "print (a - a.min b)"),
    (
        "other names change",
        "if a >= b then
  let mut sum = one
  for i in 0..xs.len
    sum = (sum + (a - b)) % 9
  print sum",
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

#[test]
fn a_number_minus_a_smaller_one_has_no_check() {
    for case in LARGE_ENOUGH {
        let rust = to_rust("main.nz", &program(&[*case])).unwrap_or_else(|e| panic!("{}: {}", case.0, messages(e)));
        let of_case = rust.source.split("\nfn case_0").nth(1).unwrap().split("\nfn ").next().unwrap().to_string();
        // The first one is `one - 1`.
        assert!(of_case.contains("nz::Fits::sub"), "{}:\n{of_case}", case.0);
        assert_eq!(of_case.matches("nz::Num::sub").count(), 1, "{}:\n{of_case}", case.0);
    }
}

/// Shifts that lose a bit or go too far, though something is known about them.
const TOO_FAR: &[(&str, &str)] = &[
    ("as many places as bits", "for i in 0u32..33\n  _ = 1u32 << i"),
    ("none is left of 0 either", "for i in 0u32..33\n  _ = (a / 9 |> u32.truncate_from) << i"),
    ("one place too many", "let low = u8.truncate_from (a % 8)\n_ = low << 5\n_ = (low + 3) << 5"),
    ("to the right", "for i in 0u32..33\n  _ = 9u32 >> i"),
    ("without a look at the bits", "for i in 0u32..33\n  _ = 9u32 <<% i"),
    ("the zeros of 0", "for n in (0..2u32).reversed\n  _ = 1u32 << n.trailing_zeros"),
    ("a negative number", "let n = i32.truncate_from (a % 9)\n_ = 1i32 << n\n_ = 1i32 << (n - 6)"),
    (
        "more than the highest bit",
        "let bits = u8.truncate_from (a % 6 || b % 9)\n_ = 1u8 << bits\n_ = 1u8 << (bits + 1)",
    ),
];

/// Shifts that always fit.
const SMALL_SHIFTS: &[(&str, &str)] = &[
    ("a range", "for i in 0u32..32\n  print (1u32 << i)"),
    ("a rest", "print (1u64 << u64.from (a % 64))"),
    ("some of the bits", "print ((a && 7) << 3)"),
    ("both ways", "let n = u32.truncate_from (a % 32)\nprint ((9u32 >> n) + (9u32 <<% n) % 5)"),
    ("either bits", "print (1u64 << (u64.from (a % 5) || u64.from (b % 40)))"),
    ("either bits, but not both", "print (1u64 << (u64.from (a % 5) ^ u64.from (b % 40)))"),
    ("a test", "let n = u8.truncate_from (a % 256)\nif n < 8 then print (1u8 << n)"),
    ("the place of a bit", "if a > 0 then print (1u64 << u64.from a.trailing_zeros)"),
    ("without the sign", "let n = i32.truncate_from (a % 50) - 25\nprint (1i32 << n.abs)"),
    ("the other sign", "let n = i32.truncate_from (a % 25)\nlet m = 0 - n\nprint (1i32 << -m)"),
];

#[test]
fn a_shift_loses_no_bits_unseen() {
    stops(TOO_FAR, "test-shifts", "bits");
}

#[test]
fn a_small_shift_has_no_check() {
    for case in SMALL_SHIFTS {
        let rust = to_rust("main.nz", &program(&[*case])).unwrap_or_else(|e| panic!("{}: {}", case.0, messages(e)));
        let of_case = rust.source.split("\nfn case_0").nth(1).unwrap().split("\nfn ").next().unwrap().to_string();
        let checked = ["nz::Int::shl", "nz::Int::wrap_shl", "nz::Int::shr"].iter().any(|f| of_case.contains(f));
        assert!(of_case.contains("nz::Fits::") && !checked, "{}:\n{of_case}", case.0);
    }
}

/// Counters that a loop takes one step too far.
const ONE_TOO_MANY: &[(&str, &str)] = &[
    ("a round too many", "let few = u32.truncate_from one * 1000\nlet mut n = 0u8\nfor i in 0..256u32\n  if i < few then n += 1"),
    ("one more after the loop", "let few = u32.truncate_from one * 1000\nlet mut n = 0u8\nfor i in 0..255u32\n  if i < few then n += 1\nprint n\nprint (n + 1)"),
    (
        "one more after a `break` in the last round",
        "let few = u32.truncate_from one * 1000\nlet mut n = 0u8\nfor i in 0..255u32\n  n += 1\n  if i == few - 746 then break\nprint n\nprint (n + 1)",
    ),
    ("one more in the last round", "let few = u32.truncate_from one * 1000\nlet mut n = 0u8\nfor i in 0..255u32\n  if i < few then n += 1\n  if n == 255 then print (n + 1)"),
    ("two in each round", "let few = u32.truncate_from one * 1000\nlet mut n = 0u8\nfor i in 0..128u32\n  if i < few then n += 1\n  n += 1"),
    ("another start", "let few = u32.truncate_from one * 1000\nlet mut n = u8.truncate_from one\nfor i in 0..255u32\n  if i < few then n += 1"),
    ("a loop in a loop", "let few = u32.truncate_from one * 1000\nlet mut n = 0u8\nfor i in 0..16u32\n  for k in 0..16u32\n    if i + k < few then n += 1"),
    ("a second loop", "let few = u32.truncate_from one * 1000\nlet mut n = 0u8\nfor i in 0..200u32\n  if i < few then n += 1\nfor i in 0..56u32\n  if i < few then n += 1"),
    (
        "both ways through a round",
        "let mut n = 0u8\nfor i in 0..256u32\n  if i % 2 == 0 then\n    n += 1\n    continue\n  n += 1",
    ),
    ("down", "let few = u32.truncate_from one * 1000\nlet mut n = 0i8\nfor i in 0..129u32\n  if i < few then n -= 1"),
];

/// Counters that can't get further than the loop has rounds.
const COUNTED: &[(&str, &str)] = &[
    (
        "a number of rounds that nobody knows",
        "let mut n = 0u64\nfor i in 0..u64.from one\n  if i % 3 == 0 then n += 1\nprint n",
    ),
    ("as many as there is room for", "let mut n = 0u8\nfor i in 0..255u32\n  if i % 3 == 0 then n += 1\nprint n"),
    (
        "two in each round",
        "let mut n = 1u8\nfor i in 0..127u32\n  if i % 3 == 0 then n += 1\n  if i % 5 == 0 then n += 1\nprint n",
    ),
    (
        "a loop in a loop",
        "let mut n = 0u8\nfor i in 0..15u32\n  for k in 0..17u32\n    if i % 3 == k then n += 1\nprint n",
    ),
    (
        "a loop that may end before",
        "let mut n = 0u8\nfor i in 0..255u32\n  if i % 7 == 6 then break\n  n += 1\nprint n",
    ),
];

#[test]
fn a_counter_ends_in_time() {
    stops(ONE_TOO_MANY, "test-counters", "the result of `");
}

#[test]
fn a_counter_below_the_number_of_rounds_has_no_check() {
    for case in COUNTED {
        let rust = to_rust("main.nz", &program(&[*case])).unwrap_or_else(|e| panic!("{}: {}", case.0, messages(e)));
        let of_case = rust.source.split("\nfn case_0").nth(1).unwrap().split("\nfn ").next().unwrap().to_string();
        // The first one is `one + 4`.
        assert_eq!(of_case.matches("nz::Num::add").count(), 1, "{}:\n{of_case}", case.0);
    }
}

/// Neither side of a comparison may be NaN.
const NOT_IN_ORDER: &[(&str, &str)] = &[
    ("the first of <", "let none = (0.5 - f64.from (u32.truncate_from one)).sqrt\nprint (none < 1.0)"),
    ("the second of <", "let none = (0.5 - f64.from (u32.truncate_from one)).sqrt\nprint (1.0 < none)"),
    ("the first of <=", "let none = (0.5 - f64.from (u32.truncate_from one)).sqrt\nprint (none <= 1.0)"),
    ("the second of <=", "let none = (0.5 - f64.from (u32.truncate_from one)).sqrt\nprint (1.0 <= none)"),
    ("the first of >", "let none = (0.5 - f64.from (u32.truncate_from one)).sqrt\nprint (none > 1.0)"),
    ("the second of >", "let none = (0.5 - f64.from (u32.truncate_from one)).sqrt\nprint (1.0 > none)"),
    ("the first of >=", "let none = (0.5 - f64.from (u32.truncate_from one)).sqrt\nprint (none >= 1.0)"),
    ("the second of >=", "let none = (0.5 - f64.from (u32.truncate_from one)).sqrt\nprint (1.0 >= none)"),
    ("both", "let none = f32.from (0.5 - f64.from (u32.truncate_from one)).sqrt\nprint (none >= none)"),
];

#[test]
fn a_nan_is_in_no_order() {
    stops(NOT_IN_ORDER, "test-order", "a NaN can't be ordered");
}

/// Nothing can be an `Empty`, so the values of the first three take no memory. A list of them can
/// have more items than there are bytes, and then twice its length doesn't fit. Making such a list
/// takes years without optimization, so this only reads the code.
#[test]
fn a_list_of_what_takes_no_memory_can_be_longer() {
    let items =
        [("Empty?", true), ("Result<(), Empty>", true), ("Either", true), ("u8?", false), ("Result<(), u8>", false)];

    for (item, can_be_longer) in items {
        let source = format!(
            "enum Empty\n\nenum Either\n  | One\n  | Other Empty\n
let twice (all: &Vector<{item}>) = all.len + all.len\n\nlet main () = print (twice [])\n"
        );
        let rust = to_rust("main.nz", &source).unwrap_or_else(|e| panic!("{item}: {}", messages(e))).source;
        assert_eq!(rust.contains("nz::Num::add(vector_len"), can_be_longer, "{item}");
        assert_eq!(rust.contains("nz::Fits::add(vector_len"), !can_be_longer, "{item}");
    }
}

/// A range can have more items than any list, and built, steps over them cost nothing. So the
/// number of an item needs all 64 bits. The interpreter takes each step, which would need years.
#[test]
fn a_range_can_be_longer_than_any_list() {
    let source = "let main () =
  match (0u64..18_000_000_000_000_000_000).lazy.enumerate.skip 10_000_000_000_000_000_000 |> .first with
    | Some (i, _) -> print \"#{i + i}\"
    | None -> print \"none\"\n";
    let work = for_test("test-long-range");
    let built = work.join("program");
    build("main.nz", source, &work, &built, false).unwrap_or_else(|e| panic!("{}", messages(e)));

    let out = run_new(&mut Command::new(&built)).unwrap();
    let (out, err) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.is_empty() && err.contains("the result of `+` doesn't fit in `usize`"), "{out}{err}");
}
