//! A debugger finds the lines of a program in what `nozomi build` makes.

use nozomi_compiler::disk::for_test;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// What `lldb` says after `start` and `then`, with a stop at this line.
#[cfg(target_os = "macos")]
fn stopped_at(program: &Path, line: usize, start: &[&str], then: &str) -> String {
    let stop = format!("breakpoint set --file main.nz --line {line}");
    let asks = [&[&*stop], start, &[then]].concat();
    run(Command::new("lldb").arg("-b").args(asks.iter().flat_map(|ask| ["-o", ask])).arg(program))
}

#[test]
fn a_debug_build_has_the_values_under_their_names() {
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
