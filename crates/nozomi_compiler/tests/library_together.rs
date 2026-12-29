//! Any two modules of the library work in one program, and all of them do. A
//! built program gets only the parts of the runtime that it needs, and these
//! may not be in each other's way.
//!
//! These need `rustc`.

use nozomi_compiler::build::{build, BuildError};
use nozomi_compiler::disk::{for_test, run_new};
use nozomi_compiler::link::library_modules;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// What a program does with a part of the library, and what that prints.
struct Part {
    name: &'static str,
    waits: bool,
    code: &'static str,
    prints: &'static str,
}

const fn part(name: &'static str, code: &'static str, prints: &'static str) -> Part {
    Part { name, waits: false, code, prints }
}
const fn waiting(name: &'static str, code: &'static str, prints: &'static str) -> Part {
    Part { name, waits: true, code, prints }
}

const MODULES: &[Part] = &[
    part("Set", "print (Set.from ['a', 'b', 'b']).len", "2"),
    part(
        "Json",
        r##"match Json.parse "{\"a\": [1, null]}" with
    | Ok value -> print value.to_text
    | Err e -> print "#{e}""##,
        r#"{"a":[1,null]}"#,
    ),
    part("Math", "print (Math.gcd 12 18)", "6"),
    part("Random", "print (Random.below 1u32)", "0"),
    waiting(
        "Time",
        r#"let start = Time.now
  _ = await Time.sleep (millis 1)
  print (start.elapsed.as_millis >= 1)"#,
        "true",
    ),
    waiting(
        "Channel",
        r#"let queue: Channel<u32> = Channel.new 1
  _ = await queue.send 5
  match await queue.recv with
    | Ok n -> print n
    | Err _ -> print "closed""#,
        "5",
    ),
    waiting(
        "CoreChannel",
        r#"let queue: CoreChannel<u32> = CoreChannel.new 1
  _ = await queue.send 6
  match await queue.recv with
    | Ok n -> print n
    | Err _ -> print "closed""#,
        "6",
    ),
    part(
        "Mutex",
        r#"let count: Mutex<u32> = Mutex.new 0
  *count.lock.value += 1
  print count.lock.value"#,
        "1",
    ),
    waiting(
        "Net",
        r#"let listener = (Net.listen "127.0.0.1:0").unwrap
  let (here, there) = await join (Net.connect listener.address) listener.accept
  let (here, there) = (here.unwrap, there.unwrap)
  _ = await here.write_text "hello"
  _ = here.finish
  print (await there.read_all).unwrap.len"#,
        "5",
    ),
    part("Fs", r#"print (Fs.exists "nothing/here")"#, "false"),
    part("Path", r#"print (Path.join "a" "b")"#, "a/b"),
    part("Env", "print Env.args.len", "0"),
    part("Process", r#"print (Process.run "true" []).is_ok"#, "true"),
    part(
        "C",
        r#"let hi = (C.Text.from "hi").unwrap
  print ((unsafe C.read_text hi.start).unwrap_or "")"#,
        "hi",
    ),
    part("List", "print (List.from ['a', 'b']).len", "2"),
    part(
        "Block",
        r#"let block: Block<u32> = Block.new 3
  print block.len"#,
        "3",
    ),
    part(
        "Texts",
        r#"let mut words = Texts.new
  words.push "word"
  print words[0]"#,
        "word",
    ),
    part(
        "Pool",
        r#"let mut pool = Pool.new
  let id = pool.add "item"
  print pool[id]"#,
        "item",
    ),
    part(
        "Deque",
        r#"let mut both: Deque<u32> = Deque.new
  both.push_front 7
  print both.len"#,
        "1",
    ),
    part(
        "Heap",
        r#"let mut heap: Heap<u32> = Heap.new
  heap.push 3
  heap.push 4
  print heap.pop.unwrap"#,
        "4",
    ),
    part(
        "SortedMap",
        r#"let mut sorted: SortedMap<u32, u32> = SortedMap.new
  _ = sorted.insert 2 20
  print sorted.keys.len"#,
        "1",
    ),
    part(
        "Test",
        r#"let mut cases: u32 = 0
  Test.check ~cases:7 fun gen ->
    cases += 1
    assert gen.string.chars.count <= 100
  print cases"#,
        "7",
    ),
    part(
        "Verify",
        r#"let step (n: &u32) (by: &u32) = if n < 3 then Some (n + by) else None
  let result = Verify.check 0 ~actions:[1] ~step ~rules:[] ~can_stop:(fun n -> n == 3)
  print result.is_ok"#,
        "true",
    ),
];

/// Parts of the language that bring a part of the runtime along.
const LANGUAGE: &[Part] = &[
    part(
        "Lanes",
        r#"let four: f32x4 = f32x4.all 1.5
  print four.sum"#,
        "6.0",
    ),
    part(
        "Threads",
        r#"let total: Atomic<u32> = Atomic.new 0
  par for i in 0..4
    _ = total.fetch_add i .Relaxed
  print (total.load .Relaxed)"#,
        "6",
    ),
    waiting(
        "Tasks",
        r#"await Task.scope fun tasks ->
    tasks.spawn_isolated (Time.sleep (millis 1))
  print "done""#,
        "done",
    ),
];

/// Traits of crates with methods that types of the library have too, such as `map`, `all` and
/// `sorted`.
const TRAITS: &str = "\
use Rust.futures.{FutureExt, SinkExt, StreamExt, TryFutureExt, TryStreamExt}
use Rust.itertools.Itertools
use Rust.rayon.prelude.*
use Rust.std.io.{BufRead, Read, Write}
use Rust.tokio.io.{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt}
";
const CRATES: &str = r#"[package]
name = "traits"

[rust]
futures = "0.3"
itertools = "0.14"
rayon = "1"
tokio = { version = "1", features = ["io-util"] }
"#;

/// Builds a program with all of these parts, and runs it.
fn works_together(parts: &[&Part], work: &Path) -> Result<(), String> {
    works_with("", Path::new("main.nz"), parts, work)
}
/// The same with these lines at the start.
fn works_with(uses: &str, main: &Path, parts: &[&Part], work: &Path) -> Result<(), String> {
    let mut source = uses.to_string();

    for part in parts.iter().filter(|p| library_modules().any(|m| m == p.name)) {
        source += &format!("use Nozomi.{}\n", part.name);
    }

    for part in parts {
        let start = if part.waits { "let async" } else { "let" };
        source += &format!("\n{start} use_{} () =\n  {}\n", part.name.to_lowercase(), part.code);
    }

    source += if parts.iter().any(|p| p.waits) { "\nlet async main () =\n" } else { "\nlet main () =\n" };

    for part in parts {
        let start = if part.waits { "await " } else { "" };
        source += &format!("  {start}use_{}\n", part.name.to_lowercase());
    }

    let program = work.join("program");
    build(&main.to_string_lossy(), &source, work, &program, false).map_err(|e| match e {
        BuildError::Tool(m) | BuildError::Elsewhere(m) => format!("{m}\n{source}"),
        BuildError::Program(errors, _) => {
            let errors: Vec<_> = errors.iter().map(|e| format!("error[{}]: {}\n", e.code, e.message)).collect();
            format!("{}{source}", errors.concat())
        }
    })?;
    let out = run_new(&mut Command::new(&program)).map_err(|e| e.to_string())?;
    let printed = String::from_utf8_lossy(&out.stdout);
    let expected: String = parts.iter().map(|p| format!("{}\n", p.prints)).collect();

    if out.status.success() && printed == expected {
        Ok(())
    } else {
        Err(format!("--- expected\n{expected}--- got\n{printed}{}", String::from_utf8_lossy(&out.stderr)))
    }
}

/// Tries each of these programs, a few at a time.
fn all_work(programs: &[Vec<&Part>]) {
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(4);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(parts) = programs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let names: Vec<_> = parts.iter().map(|p| p.name).collect();
                    let names = names.join("-");
                    let work = for_test(&format!("together-{names}"));

                    if let Err(e) = works_together(parts, &work) {
                        failures.lock().unwrap().push(format!("== {names}\n{e}"));
                    }

                    let _ = std::fs::remove_dir_all(&work);
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    assert!(failures.is_empty(), "{} of {} failed:\n{}", failures.len(), programs.len(), failures.join("\n"));
}

fn every_part() -> Vec<&'static Part> {
    MODULES.iter().chain(LANGUAGE).collect()
}

/// A new module needs a line in `MODULES`.
#[test]
fn every_module_is_tried() {
    let mut tried: Vec<_> = MODULES.iter().map(|p| p.name).collect();
    let mut all: Vec<_> = library_modules().collect();
    tried.sort();
    all.sort();
    assert_eq!(tried, all);
}

#[test]
fn all_modules_work_in_one_program() {
    all_work(&[every_part()]);
}

/// What a program brings in with a `use` is only there in that file, and the types of the library
/// have their own methods.
#[test]
fn traits_of_crates_change_nothing_in_the_library() {
    let work = for_test("together-with-traits");
    let main = work.join("main.nz");
    std::fs::write(work.join("package.toml"), CRATES).unwrap();
    std::fs::write(&main, "").unwrap();
    works_with(TRAITS, &main, &every_part(), &work).unwrap_or_else(|e| panic!("{e}"));
}

/// Something that one of them needs could be there only because of another.
#[test]
fn each_module_works_alone() {
    all_work(&every_part().into_iter().map(|p| vec![p]).collect::<Vec<_>>());
}

/// A program for each pair would be hundreds of builds, so a few pairs share one.
/// The parts are the points of a square, and every two points are on one line. That
/// is so if the side is a prime number and a line that leaves the square comes back
/// at the other side.
#[test]
fn any_two_modules_work_in_one_program() {
    let parts = every_part();
    let side = [5, 7, 11].into_iter().find(|side| side * side >= parts.len()).unwrap();
    let line = |points: &dyn Fn(usize) -> (usize, usize)| -> Vec<&Part> {
        let at = (0..side).map(points).map(|(x, y)| x * side + y % side);
        at.filter_map(|at| parts.get(at).copied()).collect()
    };
    let mut programs: Vec<_> = (0..side).map(|x| line(&|y| (x, y))).collect();

    for slope in 0..side {
        programs.extend((0..side).map(|start| line(&|x| (x, start + slope * x))));
    }

    programs.retain(|parts| !parts.is_empty());

    for (i, a) in parts.iter().enumerate() {
        for b in &parts[i + 1..] {
            let has = |program: &Vec<&Part>, part: &Part| program.iter().any(|p| p.name == part.name);
            assert!(programs.iter().any(|p| has(p, a) && has(p, b)), "{} and {}", a.name, b.name);
        }
    }

    all_work(&programs);
}
