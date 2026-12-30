//! `nozomi why alloc` says what a function gets memory for. Each function here also runs, and has
//! to get memory exactly when there is something in that list.

use nozomi_compiler::build::BuildError;
use nozomi_compiler::disk::for_test;
use nozomi_compiler::rust::print;
use nozomi_compiler::toolchain::{find, Needs};
use nozomi_compiler::why::{allocations, Why};

/// Counts how often the program gets memory, and prints that at its end.
const COUNTING: &str = r#"
struct Counting;
static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
fn count() { COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 { count(); unsafe { std::alloc::System.alloc(l) } }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) { unsafe { std::alloc::System.dealloc(p, l) } }
    unsafe fn realloc(&self, p: *mut u8, l: std::alloc::Layout, n: usize) -> *mut u8 {
        count();
        unsafe { std::alloc::System.realloc(p, l, n) }
    }
}
#[global_allocator]
static COUNTING: Counting = Counting;
extern "C" fn show_count() { eprintln!("{}", COUNT.load(std::sync::atomic::Ordering::Relaxed)) }
unsafe extern "C" { fn atexit(f: extern "C" fn()) -> i32; }
"#;

/// What the functions below use.
const SHARED: &str = "use Nozomi.Set

struct Tree
  size: usize
  left: Tree?

struct Bag
  names: Vector<String>

impl Bag
  let count &self = self.names.len
  let copied &self = self.names.clone

trait Shape
  val name : &self -> String
  val sides : &self -> usize

struct Square
  size: usize

impl Shape for Square
  let name &self = \"square #{self.size}\"
  let sides &self = 4

struct Rule
  test: usize -> bool

impl Rule
  let passes &self (n: usize) : usize = if (self.test) n then 1 else 0

struct Countdown
  left: usize

impl Iterator for Countdown
  type Item = usize
  let next &mut self =
    return None if self.left == 0
    self.left -= 1
    Some self.left

const NAMES: Vector<&String> = [\"a\", \"b\"]
const LETTERS: Vector<char> = ['A', 'C', 'T', 'G']
const WORDS: Vector<String> = [\"one\", \"three\"]
const ROWS: Vector<Vector<usize>> = [[1, 2], [], [4 - 1]]
const SQUARES: Vector<(&String, Square)> = [(\"small\", Square { size: 2 }), (\"large\", Square { size: 9 })]
const PLACES: Vector<Place> = [.In \"a box\", .Nowhere]

enum Place
  | In String
  | Nowhere

let total (rows: &Vector<Vector<usize>>) = rows.iter.map (_.len) |> .sum

let counted (left: usize) =
  let mut sum: usize = 0
  for x in Countdown { left }
    sum += x
  sum

let labels (n: usize) : Vector<String> = Vector.filled n \"label\"
let by_label (n: usize) = (labels n).len
let plus (f: usize -> usize) (n: usize) = f n
let name_of (shape: &dyn Shape) = shape.name.len
let sides_of (shape: &dyn Shape) = shape.sides
";

/// Bodies of functions that get memory: `n` is 100, `text` is a text and `xs` and `names` are lists.
const GETS: &[&str] = &[
    // What changes a constant list, or keeps it, needs one of its own.
    "\n  let mut mine = LETTERS\n  mine.push 'U'\n  mine.len",
    "\n  let mut row = ROWS[n % 2]\n  row.push n\n  row.len",
    "\n  let mut sum = 0\n  for mut row in ROWS\n    row.push n\n    sum += row.len\n  sum",
    "[n, n + 1].len",
    "\"#{n} items\".len",
    "text.upper.len",
    "text.clone.len",
    "text.repeat 3 |> .len",
    "text.replace \"a\" \"b\" |> .len",
    "names.clone.len",
    "names.join \", \" |> .len",
    "xs.sorted.len",
    "\n  let other = xs.reversed\n  other.len + other[0]",
    "\n  let more = xs.iter.map (_ + 1) |> .collect\n  more.len + more[0]",
    "\n  let mut more = xs[0..2].clone\n  more.extend (xs.iter.map (_ + n))\n  more.len",
    "\n  let mut tree = Tree { size: n, left: None }\n  tree = Tree { size: 1, left: Some tree }\n  tree.size",
    "\n  print \"#{n}\"\n  n",
    "\n  let mut seen: Set<usize> = Set.new\n  _ = seen.insert n\n  seen.len",
    "(Rule { test: fun x -> x > n }).passes n",
    "text.split \" \" |> .collect |> .sorted |> .len",
    "\n  let mut all = \"\"\n  all.push_str (if n > 5 then \"#{n}\" else \"few\")\n  all.len",
    "xs[1..3].clone.len",
    "(Vector.filled n true).len",
    "(Vector.filled (n * 50) (n - n)).len",
    "by_label n",
    "plus (fun n -> (labels n).len) n",
    "(Bag { names: labels n }).count",
    "name_of (dyn &Square { size: n })",
    "(Tree { size: n, left: None }).size",
    "\n  let mut all: Vector<usize> = []\n  for i in 0..n\n    all.push i\n  all.len",
    "\n  let mut all = \"\"\n  for i in 0..n\n    all.push_str \"#{i},\"\n  all.len",
    "\n  let mut ages: Map<usize, usize> = Map.new\n  _ = ages.insert n 1\n  ages.len",
    "\n  let bag = Bag { names: [] }\n  let copy = bag.copied\n  copy.len + (labels copy.len).len + [n].len",
    "\n  let empty: Vector<usize> = Vector.with_capacity n\n  empty.len",
    "text.parse.unwrap_or_else (fun problem -> problem.len)",
    "\n  let (all, twice) = xs.map (fun x -> (x, x * 2)) |> .unzip\n  all.len + twice[0]",
    // One block grows, as in a loop.
    "\n  let all: Vector<usize> = [n].pushed 1\n  all.len",
    "\n  let ages: Map<usize, usize> = Map.new.inserted n 1\n  ages.len",
    "\n  let seen = Set.new.inserted n |> .removed &n\n  seen.len",
    "\n  match text.parse with\n    | Ok number -> number\n    | Err problem -> problem.len",
];

/// And of functions that get none.
const GETS_NONE: &[&str] = &[
    "if NAMES[n % 2] == \"a\" then 1 else 0",
    "if LETTERS[n % 4] == 'A' then 1 else 0",
    "LETTERS.len + WORDS[n % 2].len",
    "\n  let word = WORDS[n % 2]\n  word.len",
    "ROWS[n % 2][0] + total ROWS",
    "SQUARES[n % 2].1.size + SQUARES[1].0.len",
    "\n  match PLACES[n % 2] with\n    | .In what -> what.len\n    | .Nowhere -> 0",
    "\n  let mut sum = 0\n  for c in LETTERS\n    if c > 'C' then sum += 1\n  sum",
    "\n  let mut sum = 0\n  for word in WORDS\n    sum += word.len\n  sum",
    "\n  let mut sum = 0\n  for row in ROWS\n    sum += row.len\n    if row.len > 1 then sum += row[1]\n  sum",
    "\n  let mut sum = 0\n  for (name, square) in SQUARES\n    sum += name.len + square.size\n  sum",
    "n * 2",
    "text.len",
    "\"abc\".len",
    "text.trim.len",
    "if text.starts_with \"a\" then 1 else 0",
    "xs[1..3].len",
    "xs.sum",
    "xs.iter.map (_ * 2) |> .max |> .unwrap_or 0",
    "xs.chain xs |> .inspect (fun x -> assert x < 100) |> .scan 0 (fun sum x -> (sum + x, sum)) |> .sum",
    "names.chain names |> .reduce (fun a b -> if b.len > a.len then b else a) |> .map .len |> .unwrap_or 0",
    "xs.map (fun x -> if x > 1 then Some x else None) |> .flatten |> .count",
    "xs.map (fun _ -> xs) |> .flatten |> .sum",
    "if xs.contains 3 then 1 else 0",
    "names[0].len",
    "xs.map (fun x -> (x, x * 2)) |> .first.unwrap.1",
    "names.iter.filter (_.len > 3) |> .count",
    "plus (fun n -> n + 1) n",
    "\n  let mut sum = 0\n  for part in text.split \" \"\n    sum += part.len\n  sum",
    "\n  let mut sum = 0\n  for (i, x) in xs.iter.enumerate\n    sum += i * x\n  sum",
    "counted n",
    "\n  let double = fun (x: usize) -> x * 2\n  double n",
    "sides_of (dyn &Square { size: n })",
    "(Square { size: n }).sides",
    "\n  let mut sum = 0\n  for x in [n, 2, 3]\n    sum += x\n  sum",
    "\n  let mut sum = 0\n  for word in text.words\n    sum += word.len\n  sum",
    "\n  let mut all: Vector<usize> = []\n  all.pop.unwrap_or n",
    "\n  let empty: Vector<usize> = Vector.new\n  empty.len",
    "\n  let empty: Map<usize, usize> = Map.new\n  empty.len",
    "\n  let empty: Set<usize> = Set.new\n  empty.len",
    // Nobody reads why these fail.
    "text.parse.unwrap_or n",
    "text.parse.unwrap_or_else (fun _ -> n)",
    "text.parse_base 16 |> .map_err (fun _ -> n) |> .unwrap_or 7",
    "text.parse.ok.unwrap_or n",
    "if let Ok number = text.parse then number else n",
    "\n  let Ok number = text.parse else return n\n  number",
    "\n  match text.parse with\n    | Ok number when number > n -> number\n    | Ok _ -> 0\n    | Err _ -> n",
    "usize.from (u8.try_from (n * 9) |> .unwrap_or 255)",
    "if u8.try_from (n * 9) |> .is_err then n else 0",
    "usize.from (u32.from (char.try_from 55296u32 |> .unwrap_or '?') % 7u32 |> u8.truncate_from)",
];

fn show(e: BuildError) -> String {
    match e {
        BuildError::Program(errors, sources) => {
            errors.iter().map(|e| nozomi_compiler::report::message(&sources, e, "error")).collect()
        }
        BuildError::Tool(m) | BuildError::Elsewhere(m) => m,
    }
}

/// One function for each body, and a `main` that calls one of them so many times.
fn program(bodies: &[&str]) -> String {
    let mut text = SHARED.to_string();
    let mut arms = String::new();

    for (i, body) in bodies.iter().enumerate() {
        text.push_str(&format!(
            "\nlet case{i} (n: usize) (text: &String) (xs: &Vector<usize>) (names: &Vector<String>) : usize = {body}\n"
        ));
        arms.push_str(&format!("      | {i} -> case{i} n &text &xs &names\n"));
    }

    text + &format!(
        "\nlet main (which: usize) (times: usize) =\n  let n: usize = 100\n  let text = \"a few words here\"\n  let xs: Vector<usize> = [5, 3, 1, 4]\n  let names = labels 3\n  let mut sum: usize = 0\n  for _ in 0..times\n    sum += match which with\n{arms}      | _ -> 0\n  print sum\n"
    )
}

/// Builds a program, and gives a function that runs it with two numbers and says how often it got
/// memory.
fn counting(name: &str, rust: &str) -> impl Fn(usize, usize) -> usize {
    let rust = rust.replacen("fn main() {", "fn main() {\n    unsafe { atexit(show_count) };", 1) + COUNTING;
    let work = for_test(name);
    std::fs::write(work.join("main.rs"), rust).unwrap();
    let mut rustc = find(Needs::Rustc).unwrap().rustc();
    rustc.args(["--edition=2024", "-Cpanic=abort", "-Cdebug-assertions=on", "-o"]).arg(work.join("program"));
    let built = rustc.arg(work.join("main.rs")).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    move |which, times| {
        let mut run = std::process::Command::new(work.join("program"));
        let out = run.args([which.to_string(), times.to_string()]).output().unwrap();
        let text = String::from_utf8_lossy(&out.stderr).trim().to_string();
        text.parse::<usize>().unwrap_or_else(|_| panic!("case {which}: {text}"))
    }
}

/// A fold with a method that takes the collection and gives it back, and the loop that changes it.
const FOLDS: &[(&str, &str)] = &[
    (
        "let counts: Map<usize, usize> = (0..n).fold Map.new fun m i -> m.updated (i % 50) fun x -> x.unwrap_or 0 + 1\n  counts.len",
        "let mut counts: Map<usize, usize> = Map.new\n  for i in 0..n\n    counts[i % 50] += 1\n  counts.len",
    ),
    (
        "let counts: SortedMap<usize, usize> = (0..n).fold SortedMap.new fun m i -> m.updated (i % 50) fun x -> x.unwrap_or 0 + 1\n  counts.len",
        "let mut counts: SortedMap<usize, usize> = SortedMap.new\n  for i in 0..n\n    counts[i % 50] += 1\n  counts.len",
    ),
    (
        "let groups: Map<usize, Vector<usize>> = (0..n).fold Map.new fun m i -> m.updated (i % 5) fun x -> (x.unwrap_or []).pushed i\n  groups.len",
        "let mut groups: Map<usize, Vector<usize>> = Map.new\n  for i in 0..n\n    groups[i % 5].push i\n  groups.len",
    ),
    (
        "let ages: Map<usize, usize> = (0..n).fold Map.new fun m i -> m.inserted i 1 |> .removed &(i / 2)\n  ages.len",
        "let mut ages: Map<usize, usize> = Map.new\n  for i in 0..n\n    _ = ages.insert i 1\n    _ = ages.remove &(i / 2)\n  ages.len",
    ),
    (
        "let ages: SortedMap<usize, usize> = (0..n).fold SortedMap.new fun m i -> m.inserted i 1 |> .removed &(i / 2)\n  ages.len",
        "let mut ages: SortedMap<usize, usize> = SortedMap.new\n  for i in 0..n\n    _ = ages.insert i 1\n    _ = ages.remove &(i / 2)\n  ages.len",
    ),
    (
        "let seen: Set<usize> = (0..n).fold Set.new fun s i -> s.inserted (i % 70) |> .removed &(i / 2)\n  seen.len",
        "let mut seen: Set<usize> = Set.new\n  for i in 0..n\n    _ = seen.insert (i % 70)\n    _ = seen.remove &(i / 2)\n  seen.len",
    ),
    (
        "let all: Vector<usize> = (0..n).fold [0] fun xs i -> xs.pushed i |> .replaced 0 i\n  all.len + all[0]",
        "let mut all: Vector<usize> = [0]\n  for i in 0..n\n    all.push i\n    all[0] = i\n  all.len + all[0]",
    ),
];

#[test]
fn a_collection_that_is_given_back_was_not_copied() {
    let mut source = "use Nozomi.{Set, SortedMap}\n".to_string();
    let mut arms = String::new();

    for (i, body) in FOLDS.iter().flat_map(|(fold, by_loop)| [fold, by_loop]).enumerate() {
        source.push_str(&format!("\nlet case{i} (n: usize) : usize =\n  {body}\n"));
        arms.push_str(&format!("    | {i} -> case{i} n\n"));
    }

    source.push_str(&format!(
        "\nlet main (which: usize) (n: usize) =\n  let count = match which with\n{arms}    | _ -> 0\n  print count\n"
    ));
    let Why { sources, program, .. } = allocations("folds.nz", &source).unwrap_or_else(|e| panic!("{}", show(e)));
    let count = counting("moved-alloc", &print(&program, &sources, &Default::default()).source);

    for (i, (fold, _)) in FOLDS.iter().enumerate() {
        for n in [1, 10, 1000] {
            assert_eq!(count(i * 2, n), count(i * 2 + 1, n), "{fold}, with {n} items");
        }
    }
}

/// `shared.get i` and `shared.len` made a list of borrows of all items first, each time.
#[test]
fn an_item_of_a_shared_list_is_no_new_memory() {
    let source = "use Rust.std.rc.Rc

struct Point
  x: usize

let one (shared: &Rc<Vector<Point>>) (i: usize) : usize = shared[i % 3].x

let maybe (shared: &Rc<Vector<Point>>) (i: usize) : usize = match shared.get i with
  | Some point -> point.x
  | None -> shared.len

let main (which: usize) (times: usize) =
  let shared = Rc.new [Point { x: 1 }, Point { x: 2 }, Point { x: 3 }]
  let mut sum: usize = 0

  for i in 0..times
    sum += if which == 0 then one &shared i else maybe &shared i

  print sum
";
    let Why { sources, program, .. } = allocations("shared.nz", source).unwrap_or_else(|e| panic!("{}", show(e)));
    let count = counting("shared-alloc", &print(&program, &sources, &Default::default()).source);

    for which in [0, 1] {
        assert_eq!(count(which, 10), count(which, 1000), "case {which}");
    }
}

#[test]
fn a_function_gets_memory_when_it_says_so() {
    let bodies: Vec<&str> = GETS.iter().chain(GETS_NONE).copied().collect();
    let Why { functions, sources, program } =
        allocations("cases.nz", &program(&bodies)).unwrap_or_else(|e| panic!("{}", show(e)));
    let count = counting("why-alloc", &print(&program, &sources, &Default::default()).source);
    let mut wrong = Vec::new();

    for (i, body) in bodies.iter().enumerate() {
        let f = functions.iter().find(|f| f.name == format!("case{i}")).unwrap();
        let said: Vec<String> = f.found.iter().map(|f| format!("{}: {}", f.what, f.why)).collect();
        let gets = count(i, 30) > count(i, 10);

        if gets != (i < GETS.len()) {
            wrong.push(format!("the test is wrong: {body} gets memory: {gets}"));
        } else if gets == said.is_empty() {
            wrong.push(format!("{body} gets memory: {gets}, and says {said:?}"));
        }
    }

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A `match move` can put a new value into the box of the one that it takes apart.
#[test]
fn a_box_that_is_filled_again_is_no_new_memory() {
    let source = "enum Expr
  | Num i64
  | Add Expr Expr

let swap (e: Expr) : Expr =
  match move e with
    | .Add a b -> .Add (swap b) (swap a)
    | e -> e

let twice (e: Expr) : Expr =
  match move e with
    | .Add a b -> .Add (.Add a (.Num 1)) b
    | e -> e

let calls (e: Expr) : Expr = swap e

let main () =
  match calls (twice (.Num 1)) with
    | .Num n -> print n
    | _ -> print 0i64
";
    let Why { functions, .. } = allocations("boxes.nz", source).unwrap_or_else(|e| panic!("{}", show(e)));
    let found = |name: &str| {
        let f = functions.iter().find(|f| f.name == name).unwrap();
        f.found.iter().map(|found| found.what.as_str()).collect::<Vec<_>>()
    };
    assert_eq!(found("swap"), Vec::<&str>::new());
    assert_eq!(found("calls"), Vec::<&str>::new());
    assert_eq!(found("twice"), ["`.Add a (.Num 1)`"]);
}
