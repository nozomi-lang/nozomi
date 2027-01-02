//! A debugger finds the lines of a program in what `nozomi build` makes.

use nozomi_compiler::disk::for_test;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(target_os = "macos")]
use std::sync::LazyLock;

const CART: &str = r##"mod Prices

struct Item
  name: String
  price: u64
  count: u64

let cost (item: &Item) : u64 =
  let full = item.price * item.count
  let less = if item.count > 2 then full / 10 else 0
  full - less

let total (items: &Vector<Item>) : u64 =
  let mut sum = 0
  for item in items
    let price = cost item
    sum += price
  sum

let main (count: u64) =
  let items = [Item { name: "tea", price: 300, count }, Item { name: "cup", price: 900, count: 1 }]
  let all = total &items
  print "#{all}"
  let text = "#{Prices.largest [count, 7]} #{Prices.largest ["a", "b"]}"
  print text
"##;

/// Each type that it is called with gives a function of its own, for the same lines.
const PRICES: &str = "let largest<T: Clone + Ord> (all: Vector<T>) : T =
  let mut best = all[0].clone
  for one in move all
    if one > best then
      best = one
  best
";

fn project(name: &str, main: &str) -> PathBuf {
    let folder = for_test(name);
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("package.toml"), "[package]\nname = \"cart\"\n").unwrap();
    std::fs::write(folder.join("src/main.nz"), main).unwrap();
    std::fs::write(folder.join("src/prices.nz"), PRICES).unwrap();
    folder
}

fn run(command: &mut Command) -> String {
    let out = command.output().unwrap_or_else(|e| panic!("{command:?}: {e}"));
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{command:?}: {text}");
    text
}

fn build(folder: &Path, args: &[&str]) -> PathBuf {
    run(Command::new(env!("CARGO_BIN_EXE_nozomi"))
        .args(["build", "src/main.nz", "-o", "cart"])
        .args(args)
        .current_dir(folder));
    folder.join("cart")
}

/// The lines of a file of the program where a debugger can stop.
fn lines(program: &Path, file: &str, count: usize) -> BTreeSet<usize> {
    if cfg!(target_os = "macos") {
        // `1: file = 'main.nz', line = 9, exact_match = 0, locations = 1`, and below it
        // `1.1: where = cart`cost + 8 at main.nz:9:14, address = …`.
        let asks = (1..=count).flat_map(|n| ["-o".to_string(), format!("breakpoint set --file {file} --line {n}")]);
        let shown = run(Command::new("lldb").arg("-b").args(asks).args(["-o", "breakpoint list"]).arg(program));
        let name = file.rsplit('/').next().unwrap();
        let place = format!(" at {name}:");
        let after = shown.split(&place).skip(1);
        return after.filter_map(|rest| rest.split([':', ',']).next()?.trim().parse().ok()).collect();
    }

    // `main.nz      9      0x1234      x`
    let shown = run(Command::new("objdump").arg("--dwarf=decodedline").arg(program));
    let name = file.rsplit('/').next().unwrap();
    shown.lines().filter_map(|l| l.strip_prefix(name)?.split_whitespace().next()?.parse().ok()).collect()
}

#[test]
fn a_debugger_finds_each_line() {
    if !can_debug() {
        return;
    }

    let folder = project("debugger", CART);

    for args in [&["--debug"][..], &[]] {
        let program = build(&folder, args);
        let main = lines(&program, "src/main.nz", CART.lines().count());
        let prices = lines(&program, "src/prices.nz", PRICES.lines().count());
        // In an optimised program, what a line does can be all in the library.
        let (of_main, of_prices): (&[usize], &[usize]) = if args.is_empty() {
            (&[24, 25], &[])
        } else {
            (&[9, 10, 11, 14, 15, 16, 17, 21, 22, 23, 24, 25], &[2, 3, 4, 5, 6])
        };
        assert!(of_main.iter().all(|line| main.contains(line)), "{args:?}: {main:?}");
        assert!(of_prices.iter().all(|line| prices.contains(line)), "{args:?}: {prices:?}");
    }
}

/// Can `lldb` stop a program here at all? It may not be installed, and a Mac can forbid it.
#[cfg(target_os = "macos")]
fn can_debug() -> bool {
    static CAN: LazyLock<bool> = LazyLock::new(|| {
        let folder = for_test("debugger-at-all");
        std::fs::write(folder.join("tiny.rs"), "fn main() {\n    println!(\"hi\");\n}\n").unwrap();
        // A program that Nozomi has nothing to do with.
        run(Command::new("rustc").args(["-g", "tiny.rs"]).current_dir(&folder));
        let asks = ["-b", "-o", "breakpoint set --file tiny.rs --line 2", "-o", "run"];
        let shown = Command::new("lldb").args(asks).arg(folder.join("tiny")).output();
        shown.is_ok_and(|shown| String::from_utf8_lossy(&shown.stdout).contains("stop reason = breakpoint"))
    });

    if !*CAN {
        eprintln!("skipped: `lldb` can't stop a program here");
    }

    *CAN
}
#[cfg(not(target_os = "macos"))]
fn can_debug() -> bool {
    true
}

/// What `lldb` says after `start` and `then`, with a stop at this line.
#[cfg(target_os = "macos")]
fn stopped_at(program: &Path, line: usize, start: &[&str], then: &str) -> String {
    let stop = format!("breakpoint set --file main.nz --line {line}");
    let asks = [&[&*stop], start, &[then]].concat();
    run(Command::new("lldb").arg("-b").args(asks.iter().flat_map(|ask| ["-o", ask])).arg(program))
}

#[test]
fn a_debug_build_has_the_values_under_their_names() {
    if !can_debug() {
        return;
    }

    let program = build(&project("debugger-values", CART), &["--debug"]);

    #[cfg(target_os = "macos")]
    {
        let shown = stopped_at(&program, 11, &["run 3"], "frame variable");
        assert!(shown.contains(") full = 900\n") && shown.contains(") less = 90\n"), "{shown}");

        // It stops only once at a line that makes a text of several values.
        let shown = stopped_at(&program, 24, &["run 3"], "continue");
        assert_eq!(shown.matches("stop reason = breakpoint").count(), 1, "{shown}");
        assert!(shown.contains("exited with status = 0"), "{shown}");
    }

    #[cfg(not(target_os = "macos"))]
    {
        let shown = run(Command::new("objdump").arg("--dwarf=info").arg(program));
        let has = |name: &str| shown.lines().any(|l| l.contains("DW_AT_name") && l.ends_with(&format!(": {name}")));
        assert!(has("full") && has("less"), "no `full` or `less` in the names");
    }
}

/// The script in `editors/lldb` shows each value as the program prints it.
#[cfg(target_os = "macos")]
#[test]
fn lldb_shows_values_as_the_program_prints_them() {
    if !can_debug() {
        return;
    }

    let values = [
        ("texts", r#"["one", "żwei", "", "\"q\" \\ \n\u{1b}"]"#),
        ("empty", "nothing"),
        ("nested", "[[1u32, 2], [], [3]]"),
        ("bytes", "[1u8, 200]"),
        ("array", "three"),
        ("small", "(-5i8, 7u8, 'é', '\\'', true, \"two\")"),
        ("large", "[340282366920938463463374607431768211455u128]"),
        ("floats", "[0.1, 2.0, -0.0, 123456789.125, 1e15, 999999999999999.0, 1e-7, f64.INFINITY, 0.0 / 0.0]"),
        ("halves", "[0.1f32, 16777216f32, f32.MAX]"),
        ("item", r#"Item { name: "tea", price: 300, tags: [] }"#),
        ("some", "Some (Some (-1.5))"),
        ("none", "[Some [1u32], None]"),
        ("good", "[checked 1, checked 0]"),
        ("colours", "[Colour.Red, Colour.Blue]"),
        ("shapes", "[Shape.Dot, Shape.Box (-1) 2.5, Shape.Deep (Some (-3)), Shape.Deep None]"),
        ("tree", "Tree.Node (Tree.Node Tree.Leaf 1 Tree.Leaf) 2 Tree.Leaf"),
        ("chain", "Chain.More (-1) (Chain.More 2 Chain.End)"),
        ("counts", "counted"),
        ("set", "Set.from [3u32, 4]"),
        ("unit", "[(), ()]"),
        ("range", "0u32..5"),
    ];
    let lets: String = values.iter().map(|(name, value)| format!("  let {name} = {value}\n")).collect();
    let shows: String = values.iter().map(|(name, _)| format!("  print \"#{{{name}:?}}\"\n")).collect();
    let program = format!(
        r#"struct Item
  name: String
  price: u32
  tags: Vector<String>

enum Colour
  | Red
  | Blue

enum Shape
  | Dot
  | Box i32 f64
  | Deep (Option<i32>)

enum Tree
  | Leaf
  | Node Tree u32 Tree

enum Chain
  | End
  | More i32 Chain

let checked (n: i32) : Result<(), String> =
  if n > 0 then Ok () else Err "not #{{n}}"

// What is taken out leaves a gap.
let counted () : Map<String, Vector<u32>> =
  let mut counts: Map<String, Vector<u32>> = Map.new
  counts["a"] = [3]
  counts["b"] = []
  counts["c"] = [4, 5]
  let _ = counts.remove "b"
  counts

let main () =
  let three: [u16; 3] = [1, 2, 3]
  let nothing: Vector<u32> = []
{lets}{shows}  print "end"
"#
    );
    let folder = project("debugger-formats", &program);
    let built = build(&folder, &["--debug"]);
    let printed = run(&mut Command::new(&built));
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../editors/lldb/nozomi.py");
    let load = format!("command script import {}", script.display());
    let shown = stopped_at(&built, program.lines().count(), &[&load, "run"], "frame variable");

    for ((name, _), printed) in values.iter().zip(printed.lines()) {
        let start = format!(") {name} = ");
        let line =
            shown.lines().find_map(|line| line.split_once(&start)).unwrap_or_else(|| panic!("{name}: {shown}")).1;
        // What is in it can come after it.
        let seen = line.strip_suffix(" {}").or(line.strip_suffix(" {")).unwrap_or(line);
        assert_eq!(seen, printed, "{name}: {shown}");
    }
}
