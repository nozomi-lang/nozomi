//! `ranges.rs` also knows what the functions of a program give each other, and what is in the
//! fields of its structs. A wrong proof would read memory that isn't the program's or lose bits,
//! so each program of `ENDED` does the one thing that such a proof must not miss. It has to stop
//! with the error that the interpreter gives.

use nozomi_compiler::build::{build, build_tests, to_rust, BuildError};
use nozomi_compiler::check::check_file_facts;
use nozomi_compiler::disk::{for_test, run_new};
use nozomi_compiler::eval::run_checked;
use nozomi_compiler::link::{link, Linked};
use nozomi_compiler::world::Output;
use std::process::Command;

/// What a proof must not miss, the functions and types of the case, and what it does. An `@`
/// stands for the number of the case, so that each has its own names. `one` is 1, which the
/// compiler doesn't know.
const ENDED: &[(&str, &str, &str)] = &[
    ("a second call", "let at@ (i: usize) = [5, 6, 7u32][i]", "print (at@ 2)\nprint (at@ (one + 2))"),
    (
        "a call in a function that was read before",
        "let first@ (i: usize) = at@ (i + 1)\nlet at@ (i: usize) = [5, 6, 7u32][i]",
        "print (first@ 1)\nprint (first@ (one + 1))",
    ),
    (
        "a function that calls itself",
        "let down@ (i: usize) (n: u32) : u32 = if n == 0 then [5, 6, 7u32][i] else down@ (i + 1) (n - 1)",
        "print (down@ 0 (u32.truncate_from one + 2))",
    ),
    (
        "a function as a value",
        "let at@ (i: usize) = [5, 6, 7u32][i]",
        "print (at@ 2)\nprint ([0, one + 2].map at@ |> .sum)",
    ),
    (
        "a method behind a `dyn`",
        "trait Look@\n  val at : &self -> usize -> u32\n
struct Three@\n  add: u32\n
impl Look@ for Three@\n  let at &self i = [5, 6, 7u32][i] + self.add",
        "let three = Three@ { add: 1 }\nprint (three.at 2)\nlet other: &dyn Look@ = dyn &three\nprint (other.at (one + 2))",
    ),
    (
        "a method of a type parameter",
        "trait Look@\n  val at : &self -> usize -> u32\n
struct Three@\n  add: u32\n
impl Look@ for Three@\n  let at &self i = [5, 6, 7u32][i] + self.add\n
let ask@<T: Look@> (x: &T) (i: usize) = x.at i",
        "let three = Three@ { add: 1 }\nprint (three.at 2)\nprint (ask@ &three (one + 2))",
    ),
    (
        "the parameter gets another value",
        "let at@ (mut i: usize) (more: usize) =\n  i += more\n  [5, 6, 7u32][i]",
        "print (at@ 2 0)\nprint (at@ 2 one)",
    ),
    (
        "a `&mut` parameter",
        "let raise@ (i: &mut usize) =\n  i += 5\n\nlet at@ (i: usize) = [5, 6, 7u32][i]",
        "let mut i: usize = 1\nprint (at@ i)\nraise@ &mut i\nprint (at@ i)",
    ),
    (
        "a second end of the function",
        "let find@ (n: usize) : usize =\n  return n + 3 if n > 0\n  1",
        "print [5, 6, 7u32][find@ (one - 1)]\nprint [5, 6, 7u32][find@ one]",
    ),
    (
        "a `return` in a loop",
        "let find@ (n: usize) : usize =\n  for i in 0..10\n    return i if i > n + 1\n  0",
        "print [5, 6, 7u32][find@ 20]\nprint [5, 6, 7u32][find@ (one + 1)]",
    ),
    (
        "a match with another arm",
        "let find@ (n: usize) : usize =\n  match n with\n    | 0 -> 2\n    | 1 -> 3\n    | _ -> 0",
        "print [5, 6, 7u32][find@ 0]\nprint [5, 6, 7u32][find@ one]",
    ),
    (
        "a part of a tuple",
        "let pair@ (n: usize) = (n % 3, n % 5)",
        "let (a, b) = pair@ (one + 2)\nprint [5, 6, 7u32][a]\nprint [5, 6, 7u32][b]",
    ),
    (
        "a tuple that changes",
        "let pair@ (n: usize) = (n % 3, n % 3)",
        "let mut p = pair@ one\nprint [5, 6, 7u32][p.0]\np.0 += 2\nprint [5, 6, 7u32][p.0]",
    ),
    (
        "a pattern with two ways",
        "let pair@ (n: usize) = (n + 2, n % 2)",
        "let ((i, 1) | (_, i)) = pair@ (one - 1)\nprint [5, 6, 7u32][i]\nlet ((i, 1) | (_, i)) = pair@ one\nprint [5, 6, 7u32][i]",
    ),
    (
        "a borrow under another name",
        "",
        "let mut n: usize = 0\nlet p = &mut n\np += one + 2\nprint [5, 6, 7u32][n]",
    ),
    (
        "what is in an Option",
        "let find@ (n: usize) : usize? = if n == 0 then None else Some (n + 2)",
        "if let Some i = find@ (one - 1) then print [5, 6, 7u32][i]\nif let Some i = find@ one then print [5, 6, 7u32][i]",
    ),
    (
        "what an iterator gives",
        "struct Up@\n  at: usize\n
impl Iterator for Up@\n  type Item = usize\n
  let next &mut self =\n    return None if self.at > 5\n    self.at += 1\n    Some (self.at - 1)",
        "for i in Up@ { at: one }\n  print [5, 6, 7u32][i]",
    ),
    (
        "a field that another function changes",
        "struct Spot@\n  at: usize\n\nlet shift@ (s: &mut Spot@) =\n  s.at += 3",
        "let mut s = Spot@ { at: 0 }\nprint [5, 6, 7u32][s.at]\nshift@ &mut s\nprint [5, 6, 7u32][s.at]",
    ),
    (
        "a field that is lent",
        "struct Spot@\n  at: usize\n\nlet shift@ (at: &mut usize) =\n  at = 3",
        "let mut s = Spot@ { at: 0 }\nprint [5, 6, 7u32][s.at]\nshift@ &mut s.at\nprint [5, 6, 7u32][s.at]",
    ),
    (
        "a field in a pattern",
        "struct Spot@\n  at: usize\n  name: String\n
impl Spot@\n  let shift &mut self =\n    match &mut *self with\n      | Spot@ { at, .. } -> at = 3",
        "let mut s = Spot@ { at: 0, name: \"a\" }\nprint [5, 6, 7u32][s.at]\ns.shift\nprint [5, 6, 7u32][s.at]",
    ),
    (
        "a field of a changed copy",
        "struct Spot@\n  at: usize\n  size: usize",
        "let s = Spot@ { at: 0, size: 1 }\nprint [5, 6, 7u32][s.at]\nlet t = { s with at: one + 2 }\nprint [5, 6, 7u32][t.at]",
    ),
    (
        "a field of a type with a type parameter",
        "struct Spot@<T>\n  at: usize\n  of: T",
        "let s = Spot@ { at: 0, of: 1u8 }\nprint [5, 6, 7u32][s.at]\nlet t = Spot@ { at: one + 2, of: \"a\" }\nprint t.of\nprint [5, 6, 7u32][t.at]",
    ),
    (
        "a test of a field that changes after it",
        "struct Spot@\n  at: usize\n\nimpl Spot@\n  let shift &mut self =\n    self.at += 3",
        "let mut s = Spot@ { at: one }\nif s.at < 3 then\n  s.shift\n  print [5, 6, 7u32][s.at]",
    ),
    (
        "a test of a field in a loop",
        "struct Spot@\n  at: usize",
        "let mut s = Spot@ { at: one }\nif s.at < 3 then\n  for _ in 0..3\n    print [5, 6, 7u32][s.at]\n    s.at += 1",
    ),
    (
        "a constant struct",
        "struct Spot@\n  at: usize\n\nconst FAR@: Spot@ = Spot@ { at: 7 }",
        "let s = Spot@ { at: one - 1 }\nprint [5, 6, 7u32][s.at]\nprint [5, 6, 7u32][FAR@.at]",
    ),
    (
        "a struct in a constant list",
        "struct Spot@\n  at: usize\n\nconst ALL@: Vector<Spot@> = [Spot@ { at: 1 }, Spot@ { at: 9 }]",
        "let s = Spot@ { at: one - 1 }\nprint [5, 6, 7u32][s.at]\nfor a in ALL@\n  print [5, 6, 7u32][a.at]",
    ),
    (
        "a list in a constant struct",
        "struct Rows@\n  rows: Vector<u32>\n\nconst SHORT@: Rows@ = Rows@ { rows: [1] }\n
let at@ (r: &Rows@) = r.rows[2]",
        "let r = Rows@ { rows: [1, 2, 3] }\nprint (at@ &r)\nprint (at@ SHORT@)",
    ),
    (
        "a field that changes in each item",
        "struct Spot@\n  at: usize",
        "let mut all = [Spot@ { at: 0 }, Spot@ { at: one }]\nprint [5, 6, 7u32][all[0].at]\n
for s in &mut all\n  s.at += 2\nprint [5, 6, 7u32][all[1].at]",
    ),
    (
        "a field in a pattern of a loop",
        "struct Spot@\n  at: usize",
        "let mut all = [Spot@ { at: 0 }, Spot@ { at: one }]\nprint [5, 6, 7u32][all[0].at]\n
for { at } in &mut all\n  at += 2\nprint [5, 6, 7u32][all[1].at]",
    ),
    (
        "a list in a field that gets shorter",
        "struct Rows@\n  rows: Vector<u32>\n\nimpl Rows@\n  let drop_one &mut self =\n    _ = self.rows.pop",
        "let mut r = Rows@ { rows: Vector.filled 3 7 }\nprint r.rows[2]\nr.drop_one\nprint r.rows[2]",
    ),
    (
        "a list with a name that gets a shorter one",
        "struct Named@\n  total: usize\n  items: Vector<u32>",
        "let mut items: Vector<u32> = [1, 2, 3, 4]\nlet a = Named@ { total: 0, items }\nprint a.items[3]\nitems = Vector.filled one 7\nlet b = Named@ { total: a.total, items }\nprint b.items[3]",
    ),
    (
        "a list that another field makes shorter",
        "struct Named@\n  total: usize\n  items: Vector<u32>\n
let shorter@ (items: &mut Vector<u32>) (to: usize) =\n  items.truncate to\n  to",
        "let mut items: Vector<u32> = [1, 2, 3, 4]\nprint items[3]\nlet a = Named@ { total: shorter@ &mut items one, items }\nprint (a.items[3] + u32.truncate_from a.total)",
    ),
    (
        "a `pop` after a `push`",
        "let at@ (one: usize) : u32 =\n  let mut xs: Vector<u32> = [1, 2]\n  xs.push 3\n  _ = xs.pop\n  xs[2]",
        "print (at@ one)",
    ),
    (
        "a loop that pushes and ends early",
        "let at@ (one: usize) : u32 =\n  let mut xs: Vector<u32> = [1, 2]\n  for i in 0u32..3\n    break if usize.from i == one\n    xs.push i\n  xs[4]",
        "print (at@ one)",
    ),
    (
        "a round that ends before its `push`",
        "let at@ (one: usize) : u32 =\n  let mut xs: Vector<u32> = [1, 2]\n  for i in 0u32..3\n    continue if usize.from i == one\n    xs.push i\n  xs[4]",
        "print (at@ one)",
    ),
    (
        "a loop that pushes only sometimes",
        "let at@ (one: usize) : u32 =\n  let mut xs: Vector<u32> = [1, 2]\n  for i in 0u32..3\n    if usize.from i != one then xs.push i\n  xs[4]",
        "print (at@ one)",
    ),
    (
        "a loop that has fewer rounds",
        "let at@ (one: usize) : u32 =\n  let mut xs: Vector<u32> = [1, 2]\n  for i in 0..one + 1\n    xs.push (u32.truncate_from i)\n  xs[4]",
        "print (at@ one)",
    ),
    (
        "a loop over a list that is shorter",
        "let at@ (one: usize) : u32 =\n  let mut xs: Vector<u32> = [1, 2]\n  let more: Vector<u32> = Vector.filled one 5\n  for x in more\n    xs.push x\n  xs[3]",
        "print (at@ one)",
    ),
    (
        "a loop that pushes and takes away",
        "let at@ (one: usize) : u32 =\n  let mut xs: Vector<u32> = [1, 2]\n  for i in 0u32..3\n    xs.push i\n    xs.truncate (one + 2)\n  xs[4]",
        "print (at@ one)",
    ),
    (
        "a loop that pushes to a list of its own",
        "let at@ (one: usize) : u32 =\n  let mut xs: Vector<u32> = [1, 2]\n  for i in 0u32..3\n    let mut xs: Vector<u32> = [i]\n    xs.push i\n  xs[4]",
        "print (at@ one)",
    ),
    (
        "a `push` in a function that is called later",
        "let at@ (one: usize) : u32 =\n  let mut xs: Vector<u32> = [1, 2]\n  let mut more = fun (x: u32) -> xs.push x\n  if one > 1 then more 1\n  xs[2]",
        "print (at@ one)",
    ),
    (
        "a list that gets another one after a `push`",
        "let at@ (one: usize) : u32 =\n  let mut xs: Vector<u32> = [1, 2]\n  xs.push 3\n  xs = Vector.filled one 1\n  xs[2]",
        "print (at@ one)",
    ),
    (
        "a number that fits in a list before another `push`",
        "let at@ (one: usize) : u32 =\n  let mut xs: Vector<u32> = [1, 2]\n  let mut i = one\n  while i < xs.len\n    if xs.len < 3 then xs.push 1\n    i += 1\n  xs[i]",
        "print (at@ one)",
    ),
    (
        "a list in a field that is swapped",
        "struct Rows@\n  rows: Vector<u32>",
        "let mut r = Rows@ { rows: Vector.filled 3 7 }\nprint r.rows[2]\n_ = replace &mut r.rows (Vector.filled one 7)\nprint r.rows[2]",
    ),
    (
        "a list in a field that is made elsewhere",
        "struct Rows@\n  rows: Vector<u32>\n\nlet short@ (n: usize) = Rows@ { rows: Vector.filled n 7 }",
        "let r = Rows@ { rows: Vector.filled 3 7 }\nprint r.rows[2]\nprint (short@ one).rows[2]",
    ),
    (
        "a list in a field of a type parameter",
        "struct Rows@<T>\n  rows: Vector<T>",
        "let r = Rows@ { rows: Vector.filled 3 7u8 }\nprint r.rows[2]\nlet s = Rows@ { rows: Vector.filled one true }\nprint s.rows[2]",
    ),
    (
        "a part of such a list",
        "struct Rows@\n  rows: Vector<u32>",
        "let r = Rows@ { rows: Vector.filled 3 7 }\nprint r.rows[one..3].len\nprint r.rows[one + 1..4].len",
    ),
    (
        "the ends of a part the wrong way around",
        "struct Rows@\n  rows: Vector<u32>",
        "let r = Rows@ { rows: Vector.filled 3 7 }\nprint r.rows[one + 1..one].len",
    ),
    (
        "items that change",
        "let at@ (places: &Vector<usize>) =\n  for i in places\n    print [5, 6, 7u32][*i]",
        "at@ [0, 1, 2]\nlet mut places: Vector<usize> = [0, 1]\nplaces[one] = 3\nat@ &places",
    ),
    (
        "items of a list in a field",
        "struct Rows@\n  rows: Vector<usize>",
        "let mut r = Rows@ { rows: [0, 1] }\nr.rows[one] = 3\nfor i in r.rows\n  print [5, 6, 7u32][i]",
    ),
    (
        "items in a tuple in a field",
        "struct Rows@\n  rows: (Vector<usize>, usize)",
        "let mut r = Rows@ { rows: ([0, 1], 2) }\nr.rows.0[one] = 3\nfor i in r.rows.0\n  print [5, 6, 7u32][i]",
    ),
    (
        "what `map` makes of the items",
        "",
        "print ([0, 1, 2usize].any fun i -> [5, 6, 7u32][i] > 9)\nprint ([0, 1, 2usize].map (_ + one) |> .any fun i -> [5, 6, 7u32][i] > 9)",
    ),
    (
        "a test in a function with the names the other way around",
        "let is_small@ (n: usize) (most: usize) = n < 3 && most < 9",
        "let (n, most) = (one + 2, one)\nif is_small@ most n then print [5, 6, 7u32][n]",
    ),
    (
        "such a test that is false",
        "let is_small@ (n: usize) = n < 3",
        "if !is_small@ (one + 2) then print [5, 6, 7u32][one + 2]",
    ),
    (
        "a name that changes after such a test",
        "let is_small@ (n: usize) = n < 3",
        "let mut n = one\nif is_small@ (n + 1) then\n  n += 1\n  print [5, 6, 7u32][n + 1]",
    ),
    (
        "a shift by too much",
        "let bit@ (n: u8) : u32 = 1 << u32.from n",
        "print (bit@ 31)\nprint (bit@ (u8.truncate_from one + 31))",
    ),
    ("a shift that loses a bit", "let up@ (n: u8) : u8 = n << 4", "print (up@ 15)\nprint (up@ (u8.truncate_from one + 15))"),
    ("a shift of 0 by too much", "let up@ (n: u32) : u32 = 0 << n", "print (up@ 31)\nprint (up@ (u32.truncate_from one + 31))"),
    ("a shift to the right by too much", "let down@ (n: u32) : u32 = 9 >> n", "print (down@ 31)\nprint (down@ (u32.truncate_from one + 31))"),
    ("a shift that may lose bits, by too much", "let up@ (n: u32) : u32 = 9 <<% n", "print (up@ 31)\nprint (up@ (u32.truncate_from one + 31))"),
    (
        "the zeros of 0",
        "let bit@ (n: u32) : u32 = 1 << n",
        "print (bit@ (one.trailing_zeros))\nprint (bit@ (u32.truncate_from (one - 1)).trailing_zeros)",
    ),
    (
        "an `^` of small numbers",
        "",
        "let (a, b) = (one % 3 + 1, one % 2)\nprint [5, 6, 7u32][b]\nprint [5, 6, 7u32][a ^ b]",
    ),
    ("a `-` in front", "let less@ (n: i8) : i8 = -n - 100", "print (less@ 28)\nprint (less@ (i8.truncate_from one + 28))"),
    ("the largest `abs`", "let more@ (n: i8) : i8 = n.abs + 100", "print (more@ 27)\nprint (more@ (-(i8.truncate_from one) - 27))"),
    (
        "a field that another function sets to more than any new struct has",
        "struct Spot@\n  at: usize\n\nlet set@ (s: &mut Spot@) =\n  s.at = 1",
        "let mut s = Spot@ { at: 0 }\nset@ &mut s\nprint [5, 6, 7u32][s.at]\nlet t = Spot@ { at: 3 }\nprint [5, 6, 7u32][t.at]",
    ),
    (
        "a `return` in a function that is called where it is written",
        "",
        "let mut n: usize = 0\nlet k = one |> fun x ->\n  n = 3\n  return x if x == 1\n  n = 0\n  x + 1\nprint k\nprint [5, 6, 7u32][n]",
    ),
    (
        "a test that empties the list that it asks before and after",
        "let empty@ (xs: &mut Vector<u32>) : bool =\n  xs.clear\n  true",
        "let mut xs = [5, 6, 7, 8u32]\nlet i = one - 1\nif xs.len > 3 && empty@ &mut xs && i >= xs.len then print (i - 4)",
    ),
    (
        "a value whose test empties the list that it gives the length of",
        "let empty@ (xs: &mut Vector<u32>) : usize =\n  xs.clear\n  0",
        "let mut xs = [5, 6, 7, 8u32]\nlet i = one - 1\nif i >= (if xs.len > empty@ &mut xs then xs.len else 5) then print (i - 1)",
    ),
    (
        "a test that adds to the list after it asked for the length",
        "",
        "let mut xs = [4u32]\nlet i = one\nif i >= xs.len + (match xs.push 1 with | _ -> 0) then print (i - 2)",
    ),
    (
        "a part whose end adds to the list that its start asks",
        "",
        "let mut xs = [4u32]\nprint [5, 6u32][4 - xs.len..(match xs.push 1 with | _ -> 2)].len",
    ),
    (
        "an argument that adds to the list that the one before asks",
        "let more@ (a: usize) (b: usize) : usize = if a > b then a else b",
        "let mut xs = [4u32]\nprint (more@ xs.len (match xs.push 1 with | _ -> 0) - 2)",
    ),
];

/// The same for what needs no check: the function that is looked at, and the code of the case.
const PROVEN: &[(&str, &str, &str, &str)] = &[
    ("an index from a `match`", "at", "let index@ (c: char) : usize =\n  match c with\n    | 'a' -> 0\n    | 'b' -> 1\n    | _ -> 2
let at@ (c: char) = [5, 6, 7u32][index@ c]", "print (at@ 'c')"),
    (
        "a parameter of all calls",
        "bit",
        "let bit@ (n: u8) : u64 = 1 << u64.from n",
        "for n in 0u8..64\n  print (bit@ n)\nprint (bit@ (u8.truncate_from (one % 9)))",
    ),
    (
        "a list that never changes its length",
        "at",
        "struct Rows@\n  rows: Vector<u32>\n
impl Rows@\n  let at &self (side: bool) (n: usize) = self.rows[(if side then 3 else 0) + n % 3]\n
let at@ (r: &Rows@) (side: bool) (n: usize) : u32 =\n  let first = if side then 3 else 0\n  r.rows[first..first + 3].fold 0 (||) + r.rows[first + n % 3]",
        "let mut r = Rows@ { rows: Vector.filled 6 0 }\nr.rows[one] = 5\nprint (r.at true one)\nprint (at@ &r (one == 1) 7)",
    ),
    (
        "a list with a name that becomes a field",
        "at",
        "struct Named@\n  items: Vector<u32>\n  total: u32\n
impl Named@\n  let at &self (n: usize) = self.items[n % 4]\n
let at@ (n: &Named@) (i: usize) : u32 = n.items[i % 4]",
        "let items: Vector<u32> = [1, 2, 3, 4]\nlet n = Named@ { items, total: 0 }\nprint (n.at one + at@ &n 7 + n.total)",
    ),
    (
        "a list that `push` makes",
        "at",
        "struct Pushed@\n  items: Vector<u32>\n
impl Pushed@\n  let new () =
    let mut items: Vector<u32> = [1, 2]\n    items.push 3\n    for i in 1..3\n      items.push items[i]\n    for x in [7, 8]\n      items.push x\n    Self { items }\n
let at@ (n: &Pushed@) (i: usize) : u32 = n.items[i % 7]",
        "print (at@ &Pushed@.new 6)",
    ),
    (
        "an index that fits before a `push`",
        "double",
        "let double@ (xs: &mut Vector<u32>) =\n  for i in 0..xs.len\n    xs.push xs[i]",
        "let mut xs = [1, 2, 3u32]\ndouble@ &mut xs\nprint xs.len",
    ),
    (
        "steps from a constant list",
        "walk",
        "const STEPS@: Vector<(i8, i8)> = [(1, 2), (-1, 0), (0, -2)]\n
let is_inside@ (x: i8) (y: i8) = x >= 0 && x < 8 && y >= 0 && y < 8\n
let walk@ (steps: &Vector<(i8, i8)>) (x: i8) (y: i8) : i8 =
  let mut last = 0
  for (dx, dy) in steps
    let (mut a, mut b) = (x + dx, y + dy)
    while is_inside@ a b
      last = b * 8 + a
      a += dx
      b += dy
  last",
        "for x in 0i8..8\n  print (walk@ STEPS@ x (x / 2))",
    ),
    (
        "a list that `any` goes through",
        "is_near",
        "const STEPS@: Vector<(i8, i8)> = [(1, 2), (-1, 0), (0, -2)]\n
let is_near@ (x: i8) (y: i8) = STEPS@.any fun (dx, dy) -> x + dx == 4 && y + dy == 4",
        "print (is_near@ (i8.truncate_from (one % 5)) 6)",
    ),
    (
        "the places of the bits",
        "bit",
        "struct Bits@\n  left: u64\n
impl Iterator for Bits@\n  type Item = u32\n
  let next &mut self =\n    return None if self.left == 0\n    let at = self.left.trailing_zeros\n    self.left = self.left && self.left - 1\n    Some at\n
let bit@ (n: u32) : u64 = 1 << u64.from n",
        "for n in Bits@ { left: u64.from one * 40 }\n  print (bit@ n)",
    ),
    (
        "a test in a small function",
        "at",
        "let is_small@ (n: usize) = n < 3\nlet at@ (n: usize) : u32 = if is_small@ (n +% 1) then [5, 6, 7u32][n +% 1] else 0",
        "print (at@ one)",
    ),
    (
        "a test of a field",
        "step",
        "struct Spot@\n  at: u8\n\nimpl Spot@\n  let step &mut self =\n    if self.at < 200 then self.at += 1\n",
        "let mut s = Spot@ { at: u8.truncate_from one }\ns.step\nprint s.at",
    ),
];

fn indented(text: &str) -> String {
    text.lines().map(|line| format!("  {line}\n")).collect()
}

fn program<'a>(cases: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let (mut text, mut calls) = (String::new(), String::new());

    for (i, (types, body)) in cases.enumerate() {
        text += &format!("{types}\n\nlet case@ (one: usize) =\n{}\n", indented(body)).replace('@', &i.to_string());
        calls += &format!("    | {i} -> case{i} one\n");
    }

    format!("{text}\nlet main (which: usize) (one: usize) =\n  match which with\n{calls}    | _ -> print \"no such case\"\n")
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
fn nothing_is_missed_between_functions() {
    let source = program(ENDED.iter().map(|c| (c.1, c.2)));
    let Linked { file, sources, errors, .. } = link("main.nz", &source);
    let (more, facts) = check_file_facts(&file);
    let shown = errors.iter().chain(&more).map(|e| format!("{}: {}", sources.place(&e.span), e.message));
    let shown: Vec<String> = shown.collect();
    assert!(shown.is_empty(), "{}\n{source}", shown.join("\n"));

    let work = for_test("test-between");
    let built = work.join("program");
    build("main.nz", &source, &work, &built, false).unwrap_or_else(|e| panic!("{}", messages(e)));
    let mut wrong = Vec::new();

    for (i, (name, ..)) in ENDED.iter().enumerate() {
        let args = [i.to_string(), "1".to_string()];
        let (result, said) = run_checked(&file, args.to_vec(), Output::Capture(String::new()), facts.clone());
        let Output::Capture(said) = said else { unreachable!() };
        let error = result.map_or_else(|e| e.msg, |_| format!("it ends well, with {said:?}"));
        let is_right =
            ["out of bounds", "the result of `", "can't move the bits of `"].iter().any(|m| error.contains(m));
        assert!(is_right, "{name}: {error}");

        let out = run_new(Command::new(&built).args(&args)).unwrap();
        let (out, err) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));

        if out != said || err.lines().next() != Some(&format!("error: {error}")) {
            wrong.push(format!("== {name}\n--- expected\n{said}{error}\n--- got\n{out}{err}"));
        }
    }

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `nozomi run` builds this one too.
#[test]
fn a_borrow_in_a_tuple_changes_a_number() {
    let source = "let main () =\n  let mut n: usize = 0\n  let p = (&mut n, 1u8)\n  *p.0 += 3\n  print p.1\n  print [5, 6, 7u32][n]";
    let work = for_test("test-between-tuple");
    let built = work.join("program");
    build("main.nz", source, &work, &built, false).unwrap_or_else(|e| panic!("{}", messages(e)));
    let err = run_new(&mut Command::new(&built)).unwrap().stderr;
    let err = String::from_utf8_lossy(&err);
    assert!(err.starts_with("error: index 3 is out of bounds for length 3"), "{err}");
}

/// What `main` gives a function isn't all that it gets.
#[test]
fn a_test_gives_more_than_the_program() {
    let source = "let at (i: usize) = [5, 6, 7u32][i]\n
struct Spot\n  at: usize\n\nlet of (s: &Spot) = [5, 6, 7u32][s.at]\n
let main () = print (at 2 + of &Spot { at: 1 })\n
#[test]\nlet a_number () = assert at 3 == 1\n
#[test]\nlet a_field () = assert of &Spot { at: 3 } == 1\n";
    let work = for_test("test-between-tests");
    let (program, tests, _) = build_tests("main.nz", source, &work).unwrap_or_else(|e| panic!("{}", messages(e)));
    assert_eq!(tests.len(), 2);

    for i in 0..2 {
        let err = run_new(Command::new(&program).args([i.to_string(), "1 1".into()])).unwrap().stderr;
        let err = String::from_utf8_lossy(&err);
        assert!(err.starts_with("error: index 3 is out of bounds for length 3"), "{err}");
    }
}

#[test]
fn what_other_functions_say_takes_the_checks_away() {
    let mut wrong = Vec::new();

    for (name, function, types, body) in PROVEN {
        let source = program([(*types, *body)].into_iter());
        let rust = to_rust("main.nz", &source).unwrap_or_else(|e| panic!("{name}: {}", messages(e)));
        let code = rust
            .source
            .split("\nfn ")
            .find(|f| f.starts_with(&format!("{function}_")) || f.starts_with(&format!("{function}0_")));
        let code = code.unwrap_or_else(|| panic!("{name}: no `{function}` in\n{}", rust.source));
        let checks = [
            "nz::Num::add",
            "nz::Num::sub",
            "nz::Num::mul",
            "nz::Int::shl",
            "nz::Int::shr",
            "nz::Int::wrap_shl",
            "nz::at",
            "nz::vector_part(",
        ];

        if checks.iter().any(|check| code.contains(check)) {
            wrong.push(format!("== {name}\n{code}"));
        }
    }

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
