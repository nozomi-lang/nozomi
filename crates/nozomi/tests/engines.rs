//! `nozomi run` ends a program without a build in the same way as the built one.

use nozomi_compiler::disk::for_test;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(source: &Path, engine: &str, args: &[&str]) -> Output {
    let mut run = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    run.env("NOZOMI_ENGINE", engine).env("NO_COLOR", "1");
    run.arg("run").arg(source).args(args).output().unwrap()
}

/// A program that runs without a build, and built.
struct Both {
    source: PathBuf,
    built: PathBuf,
}

impl Both {
    fn new(name: &str, program: &str) -> Both {
        let folder = for_test(name);
        let (source, built) = (folder.join("main.nz"), folder.join("main"));
        std::fs::write(&source, program).unwrap();
        let mut build = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        let build = build.arg("build").arg(&source).arg("-o").arg(&built).output().unwrap();
        assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
        Both { source, built }
    }

    /// Gives what it ended with in both, and on which of the two outputs it said something.
    fn end(&self, args: &[&str]) -> (i32, String, String) {
        let run = in_engine(&self.source, args);
        let built = ended(Command::new(&self.built).args(args).output().unwrap());
        assert_eq!(built, (run.0, run.1.clone(), without_the_code(&run.2)));
        run
    }
}

fn in_engine(source: &Path, args: &[&str]) -> (i32, String, String) {
    let [new, usual] = ["new", ""].map(|engine| ended(run(source, engine, args)));
    assert_eq!(new, usual);
    new
}

fn ended(out: Output) -> (i32, String, String) {
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (out.status.code().unwrap(), text(out.stdout), text(out.stderr))
}

/// A built program doesn't have its code, so it can't draw the line with the mistake.
fn without_the_code(error: &str) -> String {
    let is_drawn = |line: &str| line.trim_start_matches(|c: char| c == ' ' || c.is_ascii_digit()).starts_with('|');
    let lines = error.lines().filter(|line| !is_drawn(line));
    lines
        .map(|line| {
            if line.trim_start().starts_with("--> ") {
                format!(" {}\n", line.trim_start())
            } else {
                format!("{line}\n")
            }
        })
        .collect()
}

fn both(name: &str, program: &str, args: &[&str]) -> (i32, String, String) {
    Both::new(name, program).end(args)
}

/// Without a `Display`, the program ends with what `#{…:?}` shows, and says how to get better words.
#[test]
fn an_error_without_a_text_says_how_to_get_one() {
    let start = "enum Problem\n  | NotANumber String\n  | Empty\n\nlet read (t: String) : Result<u32, Problem> =\n  \
                 t.parse.map_err (fun _ -> .NotANumber t)\n\n";
    let shown = "error: NotANumber \"x\"\n  = help: an `impl Display for Problem` says it in your words\n";
    let with_try = "let main () =\n  let n = try read \"x\"\n  print n\n";
    let with_type = "let main () : Result<(), Problem> =\n  let n = try read \"x\"\n  print n\n";

    // Each way to fail in a `main` that can end with any error.
    let with_fail = "let main () =\n  let n: u32 = try \"1\".parse\n  fail (Problem.NotANumber \"x\") if n == 1\n";
    let with_else = "let main () =\n  let _: u32 = try \"1\".parse\n  let n: u32 = try \"x\".parse else Problem.NotANumber \"x\"\n  \
                     print n\n";

    for main in [with_try, with_type, with_fail, with_else] {
        let (code, _, err) = both("engines-no-display", &format!("{start}{main}"), &[]);
        assert_eq!((code, err.as_str()), (1, shown), "{main}");
        let display = "impl Display for Problem\n  let fmt &self = \"no number\"\n\n";
        let (code, _, err) = both("engines-display", &format!("{start}{display}{main}"), &[]);
        assert_eq!((code, err.as_str()), (1, "error: no number\n"), "{main}");
    }

    // Another function can still do something with it, so it only has the text.
    let inside = "let all () : Result<u32, Error> = Ok (try read \"x\")\n\nlet main () =\n  print (try all)\n";
    let (_, _, err) = both("engines-no-display", &format!("{start}{inside}"), &[]);
    assert_eq!(err, "error: NotANumber \"x\"\n");
}

#[test]
fn an_error_shows_its_place_and_the_calls() {
    let program = "\
let third (all: &Vector<u32>) = all[2]

let main () =
  print \"start\"
  print (third [1, 2])
";
    let (code, out, err) = both("engines-error", program, &[]);
    assert_eq!((code, out.as_str()), (1, "start\n"));
    assert!(err.contains("main.nz:1:") && err.contains("in `third`, called at"), "{err}");
}

/// The line is one of the library, so the call in the program that led there is shown too, and only
/// that one.
#[test]
fn an_error_in_the_library_shows_the_call_of_it() {
    let program = "\
let without (all: &mut Vector<u32>) (at: usize) : u32 = all.swap_remove at

let main () =
  let mut all: Vector<u32> = [1, 2]
  let taken = [0usize, 9].map fun at -> without &mut all at
  print \"#{taken:?}\"
";
    let (code, _, err) = both("engines-library", program, &[]);
    let calls: Vec<&str> = err.lines().filter(|line| line.contains("called at")).collect();
    let [of_library, own] = calls[..] else { panic!("{err}") };
    assert!(code == 1 && err.contains("std/vector.nz:"), "{err}");
    assert!(
        of_library.starts_with("  in `Vector.swap_remove`, called at ") && of_library.ends_with("main.nz:1:57"),
        "{err}"
    );
    assert!(own.starts_with("  in `without`, called at ") && own.ends_with("main.nz:5:41"), "{err}");
}

/// The `fun` has no name to show, but the place of its own error counts.
#[test]
fn an_error_in_a_fun_shows_its_place() {
    let program = "\
let half (x: u32) : u32 = 10 / x

let apply (f: u32 -> u32) (x: u32) : u32 = f x

let main () =
  let xs: Vector<u32> = [2, 1, 0]
  let g = fun x -> half x
  print (apply g 5)
  let halves = xs.lazy.map (fun x -> half x)
  print \"#{halves.take 2 |> .collect:?}\"
  print (apply (fun x -> half (x - 5)) 5)
";
    let (code, out, err) = both("engines-fun", program, &[]);
    assert_eq!((code, out.as_str()), (1, "2\n[5, 10]\n"));
    let places = ["main.nz:1:27", "in `half`, called at", "main.nz:11:26", "in `apply`, called at", "main.nz:11:9"];
    assert!(places.iter().all(|place| err.contains(place)), "{err}");
    let (_, out, err) = both("engines-step-by", "let main () =\n  print [1u8, 2].chunks(0).count\n", &[]);
    assert!(out.is_empty() && err.contains("main.nz:2:"), "{err}");
}

/// The type's own method is shown, not the one of the trait.
#[test]
fn an_error_behind_a_dyn_shows_its_place() {
    let program = "\
trait Shared
  val part : &self -> u32 -> u32
  default val twice : &self -> u32 -> u32
  let twice &self n = self.part n * 2

struct Cake
  size: u32

struct Crumb
  size: u32

impl Shared for Cake
  let part &self n = self.size / n

impl Shared for Crumb
  let part &self _ = self.size

let main () =
  let (cake, crumb) = (Cake { size: 8 }, Crumb { size: 1 })
  let all: Vector<&dyn Shared> = [dyn &crumb, dyn &cake]
  print \"#{all.map (fun x -> x.twice 2):?}\"
  print \"#{all.map (fun x -> x.twice 0):?}\"
";
    let (code, out, err) = both("engines-dyn", program, &[]);
    assert_eq!((code, out.as_str()), (1, "[2, 8]\n"));
    let places =
        ["main.nz:13:22", "in `Cake.part`, called at", "main.nz:4:23", "in `Cake.twice`, called at", "main.nz:22:30"];
    assert!(places.iter().all(|place| err.contains(place)), "{err}");
}

/// Two traits have a method with this name, and the error shows only the name.
#[test]
fn an_error_in_a_method_that_two_traits_have() {
    let program = "\
trait Shared
  val part : &self -> u32

trait Other
  val part : &self -> u32

struct Cake
  size: u32

impl Shared for Cake
  let part &self = 8 / self.size

impl Other for Cake
  let part &self = 9 / self.size

let other<T: Other> (x: &T) = x.part

let main () =
  let all: Vector<&dyn Shared> = [dyn &Cake { size: 2 }]
  print all[0].part
  print (other Cake { size: 0 })
";
    let (code, out, err) = both("engines-two-traits", program, &[]);
    assert_eq!((code, out.as_str()), (1, "4\n"), "{err}");
    assert!(err.contains("in `Cake.part`, called at") && err.contains("main.nz:16:31"), "{err}");
}

/// `next` runs for a `for`, and stops in the middle of a chain.
#[test]
fn an_error_in_an_iterator_shows_its_place() {
    let program = "\
struct Down
  left: u32

impl Iterator for Down
  type Item = u32

  let next &mut self =
    self.left -= 1
    Some (self.left * 2)

let main () =
  for x in Down { left: 2 }.lazy.map (fun x -> x + 1)
    print x
";
    let (code, out, err) = both("engines-iterator", program, &[]);
    assert_eq!((code, out.as_str()), (1, "3\n1\n"));
    assert!(err.contains("main.nz:8:5") && err.contains("main.nz:12:12"), "{err}");
}

#[test]
fn a_recursion_without_an_end_stops() {
    let program = "let rec down (n: u64) : u64 = 1 + down (n + 1)\n\nlet main () = print (down 0)\n";
    let source = for_test("engines-deep").join("main.nz");
    std::fs::write(&source, program).unwrap();
    let (code, _, err) = in_engine(&source, &[]);
    assert!(code == 1 && err.contains("100,000 nested calls"), "{err}");
    std::fs::write(&source, "let main () =\n  main\n  print \"never\"\n").unwrap();
    let (_, _, err) = in_engine(&source, &[]);
    assert!(err.contains("in `main`, called at"), "{err}");
}

/// The calls take all of the stack before there are 100,000. How many that are differs.
#[test]
fn a_recursion_with_large_calls_stops() {
    let mut body = String::new();

    for depth in 1..=40 {
        let space = "  ".repeat(2 * depth - 1);
        body += &format!("{space}match n with\n{space}  | 0 -> 0\n{space}  | _ ->\n");
    }

    body += &format!("{}1 + down (n - 1)\n", "  ".repeat(81));
    let main = "let main () =\n  print (down 1000)\n  print (down 99_000)\n";
    let program = format!("let rec down (n: u64) : u64 =\n{body}\n{main}");
    let source = for_test("engines-large-calls").join("main.nz");
    std::fs::write(&source, program).unwrap();
    let ended = run(&source, "new", &[]);
    let said = String::from_utf8_lossy(&ended.stderr).into_owned();
    assert_eq!((ended.status.code(), &*ended.stdout), (Some(1), &b"1000\n"[..]), "{said}");
    assert!(said.starts_with("error: the call stack is too deep ("), "{said}");
    assert!(!said.contains("100,000"), "{said}");
}

#[test]
fn main_gives_a_code_or_an_error() {
    let fails = "\
let main () : Result<(), String> =
  print \"start\"
  Err \"no more tea\"
";
    assert_eq!(both("engines-fails", fails, &[]), (1, "start\n".into(), "error: no more tea\n".into()));
    let (code, out, _) = both("engines-code", "let main () : u8 =\n  print \"seven\"\n  7\n", &[]);
    assert_eq!((code, out.as_str()), (7, "seven\n"));
}

#[test]
fn main_reads_its_arguments() {
    let program = "\
/// Repeats a word.
let main (word: String) ~(times: u32 = 2) ~(loud = false) =
  for _ in 0..times
    print (if loud then word.upper else word.clone)
";
    let cases: [(&[&str], i32, &str); 5] = [
        (&["tea"], 0, "tea\ntea\n"),
        (&["tea", "--times", "1", "--loud"], 0, "TEA\n"),
        (&["tea", "--times", "many"], 2, ""),
        (&[], 2, ""),
        (&["tea", "--quiet"], 2, ""),
    ];
    let program = Both::new("engines-arguments", program);

    for (args, code, out) in cases {
        let (ended, said, _) = program.end(args);
        assert_eq!((ended, said.as_str()), (code, out), "{args:?}");
    }

    let (code, out, _) = program.end(&["--help"]);
    assert!(code == 0 && out.contains("Repeats a word.") && out.contains("--times"), "{out}");
}

/// The sort of Rust may notice this, and would panic.
#[test]
fn an_order_that_contradicts_itself_ends_no_engine() {
    let source = for_test("engines-order").join("main.nz");
    let program = "\
struct Card deriving Debug
  n: u32

impl Ord for Card
  let cmp &self (other: &Card) = if (self.n * 31 + other.n * 17 + self.n * other.n * 7 + 3) % 11 % 3 == 0 then -1 else 1

impl Eq for Card
  let eq &self (other: &Card) = self.n == other.n

let main () =
  for size in 21u32..200
    let mut all: Vector<Card> = []
    for i in 0..size
      all.push (Card { n: (i * 7919) % 101 })
    all.sort
  print \"sorted somehow\"
";
    std::fs::write(&source, program).unwrap();
    let ended = run(&source, "new", &[]);
    assert_eq!(ended.stdout, b"sorted somehow\n", "{}", String::from_utf8_lossy(&ended.stderr));
}

/// An `impl Ord` orders the values, and a derived `==` still compares their fields. The functions of
/// a type that is `Copy` get copies.
#[test]
fn an_own_order_says_nothing_about_a_derived_equality() {
    let program = "\
struct Card deriving Eq, Copy
  suit: u32
  rank: u32

impl Ord for Card
  let cmp &self other = self.rank.cmp other.rank

struct Word deriving Eq
  text: String

impl Ord for Word
  let cmp &self other = self.text.len.cmp other.text.len

struct Hour deriving Copy
  n: u32

impl Eq for Hour
  let eq &self other = self.n % 12 == other.n % 12

let main () =
  let (one, other, high) = (Card { suit: 1, rank: 2 }, Card { suit: 0, rank: 2 }, Card { suit: 0, rank: 9 })
  print \"#{one < high} #{one < other} #{one <= other} #{one == other} #{[one] == [other]} #{(one, 1u8) < (high, 1)}\"
  let mut cards = [high, one, other]
  cards.sort
  print \"#{cards.map (fun card -> card.suit):?} #{cards.max.unwrap.rank} #{cards.contains other}\"
  let (a, b) = (Word { text: \"tea\" }, Word { text: \"pot\" })
  print \"#{a <= b} #{a < b} #{a == b} #{a != b}\"
  print \"#{Hour { n: 1 } == Hour { n: 13 }} #{[Hour { n: 1 }] == [Hour { n: 2 }]}\"
";
    let (code, out, err) = both("engines-own-order", program, &[]);
    let wanted = "true false true false false true\n[1, 0, 0] 9 true\ntrue false false true\ntrue false\n";
    assert_eq!((code, out.as_str(), err.as_str()), (0, wanted, ""));
}

/// Nobody has written the call of `drop`, so the error doesn't show one.
#[test]
fn an_error_in_a_drop_shows_its_place() {
    let program = "\
struct Loud
  n: usize

let item (i: usize) : u32 = [5u32, 6][i]

impl Drop for Loud
  let drop &mut self = print \"drop #{item self.n}\"

let work (n: usize) =
  let _a = Loud { n: 0 }
  let _b = Loud { n }
  print \"work\"

let main () =
  let _never = Loud { n: 0 }
  work 1
  work 7
";
    let (code, out, err) = both("engines-drop", program, &[]);
    assert_eq!((code, out.as_str()), (1, "work\ndrop 6\ndrop 5\nwork\n"), "{err}");
    let places = ["main.nz:4:39", "in `item`, called at", "main.nz:7:38", "in `work`, called at", "main.nz:17:3"];
    assert!(places.iter().all(|place| err.contains(place)) && !err.contains("in `drop`"), "{err}");

    let program = "\
struct Loud
  n: u32

impl Drop for Loud
  let drop &mut self =
    drop (Loud { n: self.n + 1 })
    if self.n == 0 then print \"never\"

let main () = drop (Loud { n: 0 })
";
    let source = for_test("engines-deep-drop").join("main.nz");
    std::fs::write(&source, program).unwrap();
    let said = String::from_utf8(run(&source, "new", &[]).stderr).unwrap();
    assert!(said.contains("100,000 nested calls") && said.contains("main.nz:6:5"), "{said}");
}

#[cfg(unix)]
#[test]
fn files_that_stay_open() {
    let program = "\
use Nozomi.Fs

struct Log
  file: Fs.Writer
  name: String

let make (path: &String) (name: String) : Result<Log, Io.Error> = Ok Log { file: try (Fs.create path), name }

let work (dir: &String) : Result<(), Io.Error> =
  let path = \"#{dir}/a.txt\"
  let mut log = try (make path \"first\")
  let mut other = try (Fs.create \"#{dir}/b.txt\")

  for i in 0u32..5
    try (log.file.write \"line #{i}\\n\")
    try (other.write i)

  try (log.file.write_bytes [104, 105, 10])
  print \"before: #{(try (Fs.read path)).len}\"
  try (log.file.flush)
  print \"after: #{(try (Fs.read path)).len} #{log.name}\"
  drop other
  print \"#{try (Fs.read \"#{dir}/b.txt\")}\"
  try (log.file.write \"end\\n\")
  drop log

  let mut file = try (Fs.open path)
  let mut text = \"old\"
  print \"[#{try (file.read &mut text)}]\"
  print \"[#{try (file.read &mut text)}]\"
  let mut part = try (Fs.open_range path (3..20))
  print \"[#{try (part.read &mut text)}]\"
  let mut bytes = [1u8]
  let mut again = try (Fs.open path)
  print \"#{(try (again.read_byte_lines &mut bytes)).len} #{(try (again.read_bytes &mut bytes)).len}\"
  try (Fs.write_bytes path [255, 10])
  let mut wrong = try (Fs.open path)

  match wrong.read &mut text with
    | Ok x -> print \"read #{x}\"
    | Err why -> print \"#{why} [#{text}]\"

  let no = Fs.open \"#{dir}/not/here\"
  print \"#{no.is_err} #{(Fs.create \"#{dir}/not/here\").is_err}\"
  let mut stays = try (Fs.create path)
  try (stays.write \"never written\")
  let xs = [1u8]
  print xs[bytes.len + 1]
  Ok ()

let main (dir: String) =
  match work dir with
    | Ok () -> print \"done\"
    | Err why -> print \"#{why}\"
";
    let dir = for_test("engines-open-files");
    let (code, out, err) = both("engines-open", program, &[dir.to_str().unwrap()]);
    let said = "\
before: 0
after: 38 first
01234
[line 0
line 1
line 2
line 3
line 4
hi
end
]
[]
[line 1
line 2
]
42 0
d/a.txt: stream did not contain valid UTF-8 []
true true
"
    .replace("d/a.txt", dir.join("a.txt").to_str().unwrap());
    assert_eq!((code, out), (1, said), "{err}");
    assert!(err.contains("out of bounds for length 1"), "{err}");
    // An error ends the program before the rest is written.
    assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"");
}

/// What `Mutex` and `Pool` stop a program for.
#[test]
fn errors_in_raw_memory_show_the_call() {
    let program = "\
use Nozomi.{Mutex, Pool}

let add (n: &Mutex<u32>) =
  let mut first = n.lock
  *first.value += 1
  *n.lock.value += 1

let look (names: &Pool<u32>) (other: &Pool<u32>) =
  for id in other.ids
    print names[id]

let main (what: String) =
  let n = Mutex.new 1
  *n.lock.value += 1
  print n.lock.value
  if what == \"lock\" then add &n

  let mut names: Pool<u32> = Pool.new
  _ = names.add 7
  let mut other: Pool<u32> = Pool.new
  _ = other.add 8
  _ = other.add 9
  look &names &other
";
    let source = for_test("engines-memory").join("main.nz");
    std::fs::write(&source, program).unwrap();
    let cases = [
        ("lock", "2\n", "this thread has the lock already, so it would wait forever", "main.nz:6:4"),
        ("pool", "2\n7\n", "this pool has no item with this id", "main.nz:10:11"),
    ];

    for (what, out, error, place) in cases {
        let (code, said, err) = in_engine(&source, &[what]);
        assert_eq!((code, said.as_str()), (1, out), "{err}");
        assert!(err.contains(error) && err.contains(place), "{err}");
    }
}

/// And the tests can ask what the engine is missing.
#[test]
fn a_program_that_needs_a_build_runs_too() {
    let source = for_test("engines-missing").join("main.nz");
    let program = "\
let async main () = print 7u32
";
    std::fs::write(&source, program).unwrap();
    assert_eq!(run(&source, "", &[]).stdout, b"7\n");
    let new = run(&source, "new", &[]);
    assert_eq!(new.status.code(), Some(99));
    assert!(String::from_utf8(new.stderr).unwrap().starts_with("the new engine doesn't have "));
}

/// Files that are read or written as a whole, and everything else that `Fs`, `Env` and `Process`
/// ask, with an error of each.
#[test]
fn what_the_system_says() {
    let program = "\
use Nozomi.{Env, Fs, Path, Process}

let show<T: Debug> (what: &String) (answer: &Result<T, Io.Error>) =
  match answer with
    | Ok x -> print \"#{what}: #{x:?}\"
    | Err why -> print \"#{what}: #{why}\"

let files (dir: &String) : Result<(), Io.Error> =
  let at = \"#{dir}/a.txt\"
  try (Fs.write at \"one\\n\")
  try (Fs.append at 2u8)
  show \"read\" (Fs.read at)
  try (Fs.write_bytes at [104, 105, 255])
  try (Fs.append_bytes at [10])
  show \"bytes\" (Fs.read_bytes at)
  show \"no text\" (Fs.read at)
  try (Fs.copy at \"#{dir}/b.txt\")
  try (Fs.rename at \"#{dir}/c.txt\")
  try (Fs.mkdir_all \"#{dir}/d/e\")
  print \"#{Fs.exists at} #{Fs.is_file \"#{dir}/c.txt\"} #{Fs.is_dir \"#{dir}/d\"}\"
  let about = try (Fs.metadata \"#{dir}/b.txt\")
  print \"#{about.size} #{about.is_file} #{about.is_dir} #{about.is_link} #{about.modified > 0}\"

  for entry in (try (Fs.read_dir dir))
    print \"#{entry.name} #{entry.is_dir}\"

  try (Fs.remove \"#{dir}/b.txt\")
  Fs.remove_all dir

let errors () =
  let no = \"not/here\"
  show \"read\" (Fs.read no)
  show \"read_bytes\" (Fs.read_bytes no)
  show \"write\" (Fs.write no \"x\")
  show \"write_bytes\" (Fs.write_bytes no [1])
  show \"append\" (Fs.append no \"x\")
  show \"append_bytes\" (Fs.append_bytes no [1])
  show \"metadata\" (Fs.metadata no)
  show \"read_dir\" (Fs.read_dir no)
  show \"remove\" (Fs.remove no)
  show \"remove_all\" (Fs.remove_all no)
  show \"rename\" (Fs.rename no \"there\")
  show \"copy\" (Fs.copy no \"there\")
  show \"canonicalize\" (Path.canonicalize no)
  show \"set_current_dir\" (Env.set_current_dir no)
  show \"run\" (Process.run no [])

let main () =
  let dir = Env.args.first.unwrap
  show \"files\" (files \"#{dir}/files\")
  (Fs.mkdir_all \"#{dir}/files\").unwrap
  show \"files\" (files \"#{dir}/files\")
  errors
  print \"#{Env.get \"NOZOMI_NOT_SET\":?} #{Env.vars.len > 0} #{Env.current_dir.is_ok}\"
  print \"before\"
  let said = Process.run \"sh\" [\"-c\", \"cat; echo $LEVEL >&2; exit 3\"] ~env:[(\"LEVEL\", \"7\")] ~input:\"hi\"
  show \"run\" said
  show \"run_bytes\" (Process.run_bytes \"printf\" [\"ab\"])
";
    let folder = for_test("engines-system-files");
    let (code, out, err) = both("engines-system", program, &[folder.to_str().unwrap()]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let some = [
        "bytes: [104, 105, 255, 10]\n",
        "4 true false false true\nb.txt false\nc.txt false\nd true\nfiles: ()\n",
        "rename: not/here to there: No such file",
        "before\nrun: Output { code: Some 3, signal: None, stdout: \"hi\", stderr: \"7\\n\" }\n",
    ];
    assert!(some.iter().all(|part| out.contains(part)), "{out}");
}

/// The largest and the smallest numbers of 128 bits, one step too far.
#[test]
fn numbers_of_128_bits_stop_where_others_do() {
    let program = "\
let main (which: u32) =
  let (a, b): (u128, i128) = (u128.MAX - u128.from which, i128.MIN + i128.from which)
  let (zero, one): (i128, i128) = (b - b, -1)
  let mut n = a
  match which with
    | 0 -> print (a + 1)
    | 1 -> print (1 - a)
    | 2 -> print (a * 2)
    | 3 -> print (b / zero)
    | 4 -> print (a % (a - a))
    | 5 -> print (a << 128)
    | 6 -> print (a << 1)
    | 7 -> print (b >> -1)
    | 8 -> print (-(b - 8))
    | 9 -> print ((b - 9) / one)
    | 10 -> print (b - 10).abs
    | 11 -> print (a.pow 2)
    | 12 -> print one.isqrt
    | 13 -> print (a.clamp 2 1)
    | 14 -> n += 15
    | 15 -> print [a, 16].sum
    | 16 -> print [b, 2].product
    | 17 -> print (u64.try_from a).unwrap
    | 18 -> print [1i64, 2][usize.truncate_from a]
    | _ -> print \"fine #{n}\"
";
    let program = Both::new("engines-wide", program);

    for which in 0..19 {
        let (code, out, err) = program.end(&[&which.to_string()]);
        assert!(code == 1 && out.is_empty() && err.contains(&format!("main.nz:{}:", which + 6)), "{which} {out}{err}");
    }
}

/// A Duration that would be too long or below zero, in both forms of each operator.
#[test]
fn durations_stop_at_their_ends() {
    let program = "\
let main (which: u32) =
  let (most, mut time, zero, below) = (nanos u64.MAX, nanos 3, which - which, -1i8)
  match which with
    | 0 -> print (most + time)
    | 1 -> print (time - most)
    | 2 -> print (most * 2)
    | 3 -> print (u128.MAX * most)
    | 4 -> print (time * below)
    | 5 -> print (time / below)
    | 6 -> print (time / zero)
    | 7 -> time += most
    | 8 -> time -= most
    | 9 -> time *= i128.MAX
    | 10 -> time *= below
    | 11 -> time /= zero
    | _ -> print time
";
    let long = "a Duration can't be longer than 584 years";
    let (below, zero) = ("a Duration can't be below zero", "division by zero");
    let errors = [long, below, long, long, below, below, zero, long, below, long, below, zero];
    let program = Both::new("engines-durations", program);

    for (which, error) in errors.into_iter().enumerate() {
        let (code, out, text) = program.end(&[&which.to_string()]);
        let is_there =
            text.starts_with(&format!("error: {error}\n")) && text.contains(&format!("main.nz:{}:", which + 4));
        assert!(code == 1 && out.is_empty() && is_there, "{which} {text}");
    }
}

/// Where a list can be anything that a `for` goes through, a range becomes one.
#[test]
fn a_range_goes_into_a_vector() {
    let program = "\
let main () =
  let mut all: Vector<u32> = [1]
  all.extend (20..22)
  all.extend (7..=7)
  all.extend (5..5)
  print \"#{all:?}\"
";
    assert_eq!(both("engines-range", program, &[]), (0, "[1, 20, 21, 7]\n".into(), String::new()));
}

/// The same with the lines of a `nozomi repl` that only define something.
#[test]
fn a_file_without_a_main_runs_nothing() {
    let program = "let twice (n: u32) = n * 2\n";
    let source = for_test("engines-no-main").join("main.nz");
    std::fs::write(&source, program).unwrap();
    assert_eq!(in_engine(&source, &[]), (0, String::new(), String::new()));
}
