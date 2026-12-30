//! `nozomi types` prints a program with every type written out.

use nozomi_compiler::disk::side_by_side;
use std::path::{Path, PathBuf};
use std::process::Command;

fn nozomi(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn types(path: &Path) -> String {
    let (ok, text) = nozomi(&["types", &path.to_string_lossy()]);
    assert!(ok, "{}: {text}", path.display());
    text
}

fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("types").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn it_writes_every_type() {
    let file = folder("one").join("scale.nz");
    let program = r##"const LIMIT = 1.5

let scale xs ~(by = 1.0) =
  let mut out = Vector.new
  for x in xs
    out.push (x * by)
  out

let add xs = xs.push LIMIT

let same x = x

let area wide ~high : u32 = wide * high

let main () =
  let mut a = [1.0, 2.0]
  add &mut a
  let (n, words) = (a.len, ["b"])
  let longer = fun x -> x + n
  print "#{longer 1} #{same words:?} #{scale a ~by:2.0 |> .len}"
"##;
    std::fs::write(&file, program).unwrap();
    let expected = r##"const LIMIT: f64 = 1.5

let scale (xs: &Vector<f64>) ~(by: f64 = 1.0) : Vector<f64> =
  let mut out: Vector<f64> = Vector.new
  for x in xs
    out.push (x * by)
  out

let add (xs: &mut Vector<f64>) : () = xs.push LIMIT

let same<A> (x: A) : A = x

let area (wide: u32) ~(high: u32) : u32 = wide * high

let main () : () =
  let mut a: Vector<f64> = [1.0, 2.0]
  add &mut a
  let (n, words): (usize, Vector<String>) = (a.len, ["b"])
  let longer: usize -> usize = fun (x: usize) -> x + n
  print "#{longer 1} #{same words:?} #{scale a ~by:2.0 |> .len}"
"##;
    assert_eq!(types(&file), expected);
}

/// What it prints is a program too, with nothing left to add.
#[test]
fn it_reads_spaces_in_parentheses() {
    let file = folder("spaces").join("main.nz");
    let program = r##"let size ( x ) = x.len
let sum ( (a, b) ) ( /* c */ c /* d */ ) : u32 = a + b + c
let part ( &x ) ~( by = 2 ) ( ~d = 3 ) : usize = x.len + by + d

let main () = print "#{size "a"} #{sum (1, 2) 3} #{part "a" ~by:1 ~d:2}"
"##;
    std::fs::write(&file, program).unwrap();
    let expected = r##"let size (x: &String) : usize = x.len
let sum ((a, b): (u32, u32)) ( /* c */ c: u32 /* d */ ) : u32 = a + b + c
let part (&x: &String) ~(by: usize = 2) (~d:usize = 3) : usize = x.len + by + d

let main () : () = print "#{size "a"} #{sum (1, 2) 3} #{part "a" ~by:1 ~d:2}"
"##;
    let written = types(&file);
    assert_eq!(written, expected);

    std::fs::write(&file, written).unwrap();
    let (ok, text) = nozomi(&["check", &file.to_string_lossy()]);
    assert!(ok, "{text}");
}

#[test]
fn its_output_is_the_same_program() {
    use nozomi_compiler::build::{self, BuildError};

    // Run the two commands in process, without starting three processes per file.
    fn checked<T>(path: &str, result: Result<T, BuildError>) -> T {
        match result {
            Ok(value) => value,
            Err(BuildError::Program(errors, _)) => panic!("{path}: {errors:?}"),
            Err(BuildError::Tool(message) | BuildError::Elsewhere(message)) => panic!("{path}: {message}"),
        }
    }

    let folders = ["tests/programs", "tests/native"].map(|name| std::fs::read_dir(root().join(name)).unwrap());
    let files = folders.into_iter().flatten().map(|f| f.unwrap().path());
    let files: Vec<PathBuf> = files.filter(|f| f.extension().is_some_and(|e| e == "nz")).collect();
    side_by_side(&files, |file| {
        let path = file.to_str().unwrap();
        let source = std::fs::read_to_string(path).unwrap();
        let text = checked(path, build::types(path, &source));
        checked(path, build::check(path, &text));
        assert_eq!(checked(path, build::types(path, &text)), text, "{path}");
    });
}

/// Where a call looks inside a pointer of Rust, this is written too.
#[test]
fn it_writes_what_a_call_looks_inside_of() {
    let file = folder("behind").join("main.nz");
    let program = r##"use Rust.std.rc.Rc
use Rust.std.sync.{Arc, Mutex}

struct Board
  names: Vector<String>

let count (board: &Board) (more: usize) : usize = board.names.len + more
let size (board: &Board) : usize = board.names.len
let add (board: &mut Board) (name: String) = board.names.push name

let main () =
  let around: Rc<Arc<Board>> = Rc.new (Arc.new (Board { names: ["Ada"] }))
  let locked: Mutex<Board> = Mutex.new (Board { names: [] })
  let mut board: Rust.std.sync.MutexGuard<Board> = locked.lock.unwrap
  add (&mut board) "Kit"
  print "#{count around 1} #{count board 2} #{count (Arc.new (Board { names: [] })) 3}"
  print "#{Arc.new (Board { names: [] }) |> size}"
"##;
    std::fs::write(&file, program).unwrap();
    let written = types(&file);
    let calls = r##"  add &mut *board "Kit"
  print "#{count (&*(*around)) 1} #{count (&*board) 2} #{count (&*(Arc.new (Board { names: [] }))) 3}"
  print "#{(&*(Arc.new (Board { names: [] }))) |> size}"
"##;
    assert!(written.ends_with(calls), "{written}");
    std::fs::write(&file, &written).unwrap();
    let (ok, text) = nozomi(&["check", &file.to_string_lossy()]);
    assert!(ok, "{text}{written}");
    assert_eq!(types(&file), written);
}

/// A `&mut` in a value is written in the program, so the written type changes nothing.
#[test]
fn a_mut_in_a_value_is_right_with_its_type() {
    let file = folder("mut").join("main.nz");

    for (value, ty) in [
        ("(&mut name, 1.5)", "(&mut String, f64)"),
        ("[&mut name]", "Vector<&mut String>"),
        ("Some &mut name", "&mut String?"),
        ("(count, 1.5)", "(u32, f64)"),
        ("[names.pop.unwrap]", "Vector<&mut String>"),
        ("Some (counts.pop.unwrap, 1.5)", "(&mut u32, f64)?"),
    ] {
        let program = format!(
            "let keep (name: &mut String) (count: &mut u32) (names: &mut Vector<&mut String>) \
             (counts: &mut Vector<&mut u32>) =\n  let kept = {value}\n  print \"#{{kept:?}} #{{name}} #{{count}} \
             #{{names.len}} #{{counts.len}}\"\n\nlet main () =\n  let mut a = \"a\"\n  let mut b = \"b\"\n  \
             let mut c: u32 = 1\n  let mut d: u32 = 2\n  let mut names = [&mut b]\n  \
             let mut counts = [&mut d]\n  keep (&mut a) (&mut c) (&mut names) &mut counts\n"
        );
        std::fs::write(&file, &program).unwrap();
        let written = types(&file);
        assert!(written.contains(&format!("let kept: {ty} = {value}")), "{written}");
        std::fs::write(&file, &written).unwrap();
        let (ok, text) = nozomi(&["check", &file.to_string_lossy()]);
        assert!(ok, "{text}{written}");
    }
}

/// The files of a module, with the types of their interfaces.
#[test]
fn it_reads_modules() {
    let from = root().join("tests/modules/bank");
    let folder = folder("bank");
    std::fs::copy(from.join("account.nzi"), folder.join("account.nzi")).unwrap();

    for name in ["main.nz", "account.nz"] {
        std::fs::write(folder.join(name), types(&from.join(name))).unwrap();
    }

    let account = std::fs::read_to_string(folder.join("account.nz")).unwrap();
    assert!(account.contains("let larger<T: Ord> (a: T) (b: T) : T = "), "{account}");
    assert!(account.contains("let history &self : &Vector<Entry> = "), "{account}");
    let (ok, out) = nozomi(&["run", &folder.join("main.nz").to_string_lossy()]);
    assert!(ok, "{out}");
    assert_eq!(out, std::fs::read_to_string(from.join("main.out")).unwrap());
}

#[test]
fn optional_futures_and_task_scopes_check_again() {
    let dir = folder("tasks");
    let file = dir.join("later.nz");
    std::fs::write(
        &file,
        "let async one () : u32 = 1

let async main () =
  let later = Some one
  print (await later.unwrap)
",
    )
    .unwrap();
    for path in [file, root().join("benches/channels.nz")] {
        let written = types(&path);
        let copy = dir.join("copy.nz");
        std::fs::write(&copy, &written).unwrap();
        let (ok, errors) = nozomi(&["check", &copy.to_string_lossy()]);
        assert!(ok, "{written}\n{errors}");
    }
}

/// One caller gives a borrow for `T`, and the other one doesn't.
#[test]
fn a_borrow_of_one_caller_is_not_written() {
    let file = folder("callers").join("main.nz");

    for calls in ["#{copy [1u32]:?} #{copy [&name]:?}", "#{copy [&name]:?} #{copy [1u32]:?}"] {
        let program = format!(
            "let copy<T> (all: Vector<T>) : Vector<T> =\n  let mut out = []\n\n  for x in move all\n    out.push x\n\n  \
             out\n\nlet main () =\n  let name = \"a\".clone\n  print \"{calls}\"\n"
        );
        std::fs::write(&file, program).unwrap();
        let text = types(&file);
        assert!(text.contains("let mut out: Vector<T> = []"), "{calls}: {text}");
    }
}

/// The type of a `fun` says what it lends, or the program would be wrong with it.
#[test]
fn it_writes_what_a_fun_lends() {
    let file = folder("lends").join("main.nz");
    let program = r##"let main () =
  let words = ["a", "b"]
  let at = fun i -> &words[i]
  let find = fun word -> words.find fun w -> w == word
  print "#{at 0} #{find "b":?}"
"##;
    std::fs::write(&file, program).unwrap();
    let text = types(&file);

    for line in [
        "  let at: usize -> &String = fun (i: usize) -> &words[i]\n",
        "  let find: String -> &String? = fun (word: String) -> words.find fun (w: &String) -> w == word\n",
    ] {
        assert!(text.contains(line), "{text}");
    }

    std::fs::write(&file, text).unwrap();
    assert_eq!(nozomi(&["run", &file.to_string_lossy()]), (true, "a Some \"b\"\n".into()));
}
