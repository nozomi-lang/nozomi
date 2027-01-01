//! The two engines of `nozomi run` end a program in the same way.

use nozomi_compiler::disk::for_test;
use std::path::Path;
use std::process::{Command, Output};

fn run(source: &Path, engine: &str, args: &[&str]) -> Output {
    let mut run = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    run.env("NOZOMI_ENGINE", engine).env("NO_COLOR", "1");
    run.arg("run").arg(source).args(args).output().unwrap()
}

/// Gives what it ended with in both, and on which of the two outputs it said something.
fn both(name: &str, program: &str, args: &[&str]) -> (i32, String, String) {
    let source = for_test(name).join("main.nz");
    std::fs::write(&source, program).unwrap();
    let [old, new, usual] = ["old", "new", ""].map(|engine| run(&source, engine, args));
    assert_eq!(new, old, "{}", String::from_utf8_lossy(&new.stderr));
    assert_eq!(usual, old);
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (old.status.code().unwrap(), text(old.stdout), text(old.stderr))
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

#[test]
fn a_recursion_without_an_end_stops() {
    let program = "let rec down (n: u64) : u64 = 1 + down (n + 1)\n\nlet main () = print (down 0)\n";
    let (code, _, err) = both("engines-deep", program, &[]);
    assert!(code == 1 && err.contains("100,000 nested calls"), "{err}");
    let (_, _, err) = both("engines-main", "let main () =\n  main\n  print \"never\"\n", &[]);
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

    for engine in ["old", "new"] {
        let ended = run(&source, engine, &[]);
        let said = String::from_utf8_lossy(&ended.stderr).into_owned();
        assert_eq!((ended.status.code(), &*ended.stdout), (Some(1), &b"1000\n"[..]), "{engine}: {said}");
        assert!(said.starts_with("error: the call stack is too deep ("), "{engine}: {said}");
        assert!(!said.contains("100,000"), "{engine}: {said}");
    }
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

    for (args, code, out) in cases {
        let (ended, said, _) = both("engines-arguments", program, args);
        assert_eq!((ended, said.as_str()), (code, out), "{args:?}");
    }

    let (code, out, _) = both("engines-arguments", program, &["--help"]);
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

/// The new one says what it is missing.
#[test]
fn a_program_for_the_old_engine_runs_too() {
    let source = for_test("engines-missing").join("main.nz");
    let program = "\
let main () =
  let mut stock: Map<String, u32> = Map.new
  stock[\"tea\"] += 2
  print stock.len
";
    std::fs::write(&source, program).unwrap();
    assert_eq!(run(&source, "", &[]).stdout, b"1\n");
    let new = run(&source, "new", &[]);
    assert_eq!(new.status.code(), Some(99));
    assert!(String::from_utf8(new.stderr).unwrap().starts_with("the new engine doesn't have "));
}
