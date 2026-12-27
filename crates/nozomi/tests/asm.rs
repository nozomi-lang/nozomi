//! `nozomi asm`: the instructions of a function, below the lines they are for.

use nozomi_compiler::disk::for_test;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The output, or the error, of a run in this folder.
fn nozomi(folder: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).current_dir(folder).output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();

    match out.status.success() {
        true => Ok(text(&out.stdout)),
        false => Err(text(&out.stderr)),
    }
}

const MAIN: &str = "mod Hash

struct Order
  price: u64

impl Order
  let total &self (n: u64) : u64 =
    if n < 2 then self.price else (self.total (n - 1)) +% (self.total (n - 2))

let twice (n: u64) : u64 = n *% 2

let unused (n: u64) : u64 = n

let main (n: u64) =
  let order = Order { price: 3 }
  print \"#{order.total n} #{twice n} #{Hash.mixed n}\"
";

const HASH: &str = "let mixed (n: u64) : u64 =
  if n < 3 then n else (mixed (n - 1)) *% (mixed (n - 3))
";

fn project() -> PathBuf {
    let folder = for_test("asm");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("package.toml"), "[package]\nname = \"shop\"\n").unwrap();
    std::fs::write(folder.join("src/main.nz"), MAIN).unwrap();
    std::fs::write(folder.join("src/hash.nz"), HASH).unwrap();
    folder
}

#[test]
fn it_shows_the_instructions_below_their_lines() {
    let folder = project();

    for args in [&["asm", "total"][..], &["asm", "Order.total", "src/main.nz"]] {
        let shown = nozomi(&folder, args).unwrap();
        let start = shown.lines().position(|l| l.starts_with("Order.total: ")).unwrap_or_else(|| panic!("{shown}"));
        let lines: Vec<&str> = shown.lines().skip(start + 1).collect();
        let place = "src/main.nz:8: if n < 2 then self.price else (self.total (n - 1)) +% (self.total (n - 2))";
        assert!(lines.iter().any(|l| l.ends_with(place)), "{shown}");
        // It calls itself, by its name in the source.
        let calls = |l: &&str| l.starts_with("        ") && l.ends_with(" Order.total");
        assert!(lines.iter().any(calls), "{shown}");
        assert!(!shown.contains("total_0"), "{shown}");
        // Each jump inside the function goes to a label that is there.
        let jump =
            |l: &str| l.split([' ', ',']).next_back().filter(|to| to.starts_with('L')).map(|l| format!("    {l}:"));
        let jumps: Vec<String> = lines.iter().filter(|l| l.starts_with("        ")).filter_map(|l| jump(l)).collect();
        assert!(!jumps.is_empty() && jumps.iter().all(|to| lines.contains(&&**to)), "{shown}");
    }

    let mixed = nozomi(&folder, &["asm", "mixed", "src/hash.nz"]).unwrap();
    assert!(mixed.contains("src/hash.nz:2: if n < 3 then n else"), "{mixed}");
}

#[test]
fn it_says_where_an_inlined_function_is() {
    let shown = nozomi(&project(), &["asm", "twice"]).unwrap();
    let start = "`twice` has no instructions of its own: `rustc` put them into `main`\n\nmain: ";
    assert!(shown.starts_with(start), "{shown}");
    let place = "src/main.nz:10: let twice (n: u64) : u64 = n *% 2\n        ";
    assert!(shown.contains(place) && !shown.contains("print"), "{shown}");
}

#[test]
fn it_says_what_is_wrong_with_the_command() {
    let folder = project();
    let error = |args: &[&str]| nozomi(&folder, args).unwrap_err();

    assert!(error(&["asm"]).contains("`nozomi asm` needs a function and a file, as in `nozomi asm main shop.nz`"));
    assert!(error(&["asm", "--all"]).contains("`nozomi asm` has no `--all`"));
    assert!(error(&["asm", "twise"]).contains("there is no function `twise`"));
    assert!(error(&["asm", "twise"]).contains("did you mean `twice`?"));
    assert!(error(&["asm", "unused"]).contains("a function that the program never calls isn't in it"));
    assert!(error(&["asm", "main", "shop.nz"]).contains("shop.nz"));
}
