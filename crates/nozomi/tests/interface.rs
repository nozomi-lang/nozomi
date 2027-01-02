//! `nozomi interface` prints a draft of a module's `.nzi`, or writes it.

use nozomi_compiler::disk::side_by_side;
use nozomi_compiler::program::{main_file, source_files};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn nozomi(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

/// A program with one module, `order.nz`. Gives the module's path.
fn module(name: &str, text: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("interface").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("main.nz"), "mod Order\n\nlet main () = print \"hi\"\n").unwrap();
    std::fs::write(folder.join("order.nz"), text).unwrap();
    std::fs::write(folder.join("order.nzi"), "").unwrap();
    std::fs::remove_file(folder.join("order.nzi")).unwrap();
    folder.join("order.nz")
}

fn draft(file: &Path) -> String {
    let (ok, text) = nozomi(&["interface", &file.to_string_lossy()]);
    assert!(ok, "{}: {text}", file.display());
    text
}

/// Nothing calls `ship_all`, so nothing says what `orders` is.
#[test]
fn it_leaves_holes() {
    let file = module(
        "holes",
        r##"use Nozomi.Heap
use Nozomi.Deque

/// What one customer wants.
#[expect(dead-code)]
struct Order deriving Clone
  id: u64
  prices: Vector<u32>

enum State
  | Open
  | Sent u32

const LIMIT: usize = 5

/// Sends every order.
let ship_all orders carrier ~(dry_run = false) =
  for order in orders
    order.send carrier
  dry_run

let same x = x

let queue () : Heap<u32> = Heap.new

let name_of order ~label =
  match order with
    | Some n -> "#{label}#{n.id}"
    | None -> ""

impl Order
  let new id = Order { id, prices: [] }

  /// What it costs.
  let total &self = self.prices.iter |> .sum

  let add &mut self price =
    self.prices.push price
"##,
    );
    let expected = r##"use Nozomi.Heap

/// What one customer wants.
struct Order deriving Clone

enum State
  | Open
  | Sent u32

val LIMIT : usize

/// Sends every order.
val ship_all : _ -> _ -> ~dry_run:bool = false -> bool

val same<A> : A -> A

val queue : () -> Heap<u32>

val name_of : _ -> ~label:_ -> String

impl Order
  val new : u64 -> Self
  /// What it costs.
  val total : &self -> u32
  val add : &mut self -> u32 -> ()
"##;
    assert_eq!(draft(&file), expected);
}

/// The interface decides what is public, so nothing is added to it.
#[test]
fn it_asks_before_it_shows_what_is_private() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/modules/bank/account.nz");
    let path = file.to_string_lossy();
    let (ok, text) = nozomi(&["interface", &path]);
    assert!(!ok && text.contains("is there already"), "{text}");
    let (ok, text) = nozomi(&["interface", "--all", &path]);
    assert!(ok && text.contains("val record : &mut self -> String -> i64 -> ()"), "{text}");
    assert!(text.contains("~note:String = \"cash\" -> Result<(), Refusal>"), "{text}");
}

/// Every program as a module, with its draft as the interface. Only the types
/// that are in both files have to go from one.
#[test]
fn a_draft_fits_its_source() {
    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/programs");
    let files = std::fs::read_dir(programs).unwrap().map(|f| f.unwrap().path());
    let files: Vec<PathBuf> = files.filter(|f| f.extension().is_some_and(|e| e == "nz")).collect();
    let fits = |program: &PathBuf| {
        let name = program.file_stem().unwrap().to_string_lossy();

        // A module can't have statements, and only the `main` of a program takes every error.
        if name == "script" || name == "main_any_error" {
            return;
        }

        let file = module(&name, &std::fs::read_to_string(program).unwrap());
        std::fs::write(file.with_extension("nzi"), draft(&file)).unwrap();
        let (_, errors) = nozomi(&["check", "--json", &file.to_string_lossy()]);
        let is_twice = |e: &&str| e.contains("\"duplicate-name\"") || e.contains("the lines of the trait");
        let errors: Vec<&str> = errors.lines().filter(|e| e.contains("\"level\":\"error\"") && !is_twice(e)).collect();
        assert!(errors.is_empty(), "{errors:#?}");
    };
    side_by_side(&files, fits);
}

/// The place of the `3` isn't a part of the type.
#[test]
fn a_list_of_a_fixed_length_is_the_same_in_both() {
    let source = "const SIGNS: [String; 3] = [\"=\", \"+\", \"-\"]\n\nlet first (xs: [u32; 3]) : u32 = xs[0]\n\n\
                  impl Row\n  let of (xs: [u32; 3]) : Row = Row { xs }\n";
    let file = module("fixed_lengths", source);
    let listed = "val first : [u32; 3] -> u32\nval SIGNS : [String; 3]\n\nstruct Row\n  xs: [u32; 3]\n\nimpl Row\n  \
                  val of : [u32; 3] -> Self\n";
    std::fs::write(file.with_extension("nzi"), listed).unwrap();
    assert_eq!(nozomi(&["check", &file.to_string_lossy()]), (true, String::new()));
    std::fs::write(file.with_extension("nzi"), listed.replace("-> u32", "-> u8").replace("String; 3", "String; 2"))
        .unwrap();
    let (is_good, out) = nozomi(&["check", &file.to_string_lossy()]);
    assert!(!is_good && out.contains("`first` doesn't match its interface"), "{out}");
    assert!(out.contains("`SIGNS` doesn't match its interface") && out.contains("2 errors"), "{out}");
}

/// Whoever changes a function can copy its new line.
#[test]
fn a_changed_function_shows_its_line_for_the_interface() {
    let listed = "val load : &str -> String\nval add : u32 -> ~by:u32 -> u32\nval each : Vector<u32> -> u32\n";
    let source = "let async load (path: &str) : Result<String, Error> = try Fs.read path\n\n\
                  let add (n: u64) ~by = n + u64.from by\n\nlet each (xs: &[u32]) (f: u32 -> u32) : u32? = xs.iter.map(f).max\n";
    let file = module("changed_functions", source);
    std::fs::write(file.with_extension("nzi"), listed).unwrap();
    let (is_good, out) = nozomi(&["check", &file.to_string_lossy()]);
    assert!(!is_good && out.contains("3 errors"), "{out}");

    for right in [
        "val load : &str -> async Result<String, Error>",
        "val add : u64 -> ~by:u32 -> u32",
        "val each : &[u32] -> (u32 -> u32) -> u32?",
    ] {
        assert!(out.contains(&format!("for this one, write `{right}`")), "{right}\n{out}");
    }
}

#[test]
fn optional_types_keep_their_meaning() {
    let source = "let clear (slot: &mut Option<u32>) =
  slot = None

let show (slot: &Option<u32>) = print slot.is_some

let wrap (x: async u32) = Some x

let main () =
  let mut a: u32? = Some 1
  clear &mut a
  show &a
";
    let file = module("options", source);
    let path = file.to_str().unwrap();
    for command in ["check", "fmt", "check"] {
        let (ok, text) = nozomi(&[command, path]);
        assert!(ok, "{command}: {text}");
    }
    let (ok, types) = nozomi(&["types", path]);
    assert!(ok, "{types}");
    for text in [types, draft(&file)] {
        for ty in ["&mut Option<u32>", "&Option<u32>", "(async u32)?"] {
            assert!(text.contains(ty), "{text}");
        }
    }
}

/// The `async` of a `val` line goes with the result.
#[test]
fn an_async_behind_val_goes_before_the_result() {
    for (name, line, help) in [
        ("val-async", "val async twice : u32 -> u32", "write `val twice : u32 -> async u32`"),
        ("val-async-none", "val async twice : u32", "write `val twice : async u32`"),
        ("val-async-pair", "val async twice : u32 -> (u32, u32)", "the `async` comes before the result"),
    ] {
        let file = module(name, "let async twice (n: u32) : u32 = n * 2\n");
        std::fs::write(file.with_extension("nzi"), format!("{line}\n")).unwrap();
        let main = file.with_file_name("main.nz");
        let (ok, text) = nozomi(&["check", &main.to_string_lossy()]);
        assert!(!ok && text.contains("this `val` line can't be read") && text.contains(help), "{line}: {text}");

        if name == "val-async" {
            let (_, text) = nozomi(&["fix", &main.to_string_lossy()]);
            let fixed = std::fs::read_to_string(file.with_extension("nzi")).unwrap();
            assert_eq!(fixed, "val twice : u32 -> async u32\n", "{text}");
        }
    }
}

/// The shell makes an empty `order.nzi` for `nozomi interface order.nz > order.nzi`.
#[test]
fn an_empty_interface_counts_as_none() {
    let file = module("empty", "let two () : u32 = 2\n");
    let own = file.with_extension("nzi");
    std::fs::write(file.with_file_name("main.nz"), "mod Order\n\nlet main () = print Order.two\n").unwrap();
    std::fs::write(&own, "").unwrap();
    assert_eq!(draft(&file), "val two : () -> u32\n");

    std::fs::write(&own, "val two : () -> u32\n").unwrap();
    let (is_good, text) = nozomi(&["interface", &file.to_string_lossy()]);
    assert!(!is_good && text.contains("is there already"), "{text}");
}

fn write(file: &Path) -> (bool, String) {
    nozomi(&["interface", "--write", &file.to_string_lossy()])
}

/// What both files would have is only in one of them then.
#[test]
fn it_splits_a_module() {
    let source = r##"use Nozomi.Deque
use Nozomi.Heap

// How far it is.
/// Where an order is.
#[expect(dead-code)]
enum State deriving Eq // for now
  // Nobody has it.
  | Open
  | Sent u32

/// Something with a price.
trait Priced
  /// In cents.
  val cents : &self -> u64
  /// In whole numbers.
  default val euros : &self -> u64
  // Cents are lost.
  let euros &self = self.cents / 100

trait Named
  // Short.
  val name : &self -> String

struct Waiting
  all: Deque<u32>

struct Secret
  value: u32

/// Adds tax to a price.
///
///     assert Order.add_tax 100 == 120
let add_tax (price: u64) = price + price / 5

/// Is it on its way?
let is_sent state =
  match state with
    | Sent _ -> true
    | Open -> false

// Only for this file.
let secret () = Secret { value: 3 }

let count (heap: &Heap<u32>) = heap.len
"##;
    let file = module("split", source);
    let main = file.with_file_name("main.nz");
    let program = "mod Order\n\nuse Nozomi.Deque\n\nlet main () =\n  let w = Order.Waiting { all: Deque.new }\n  \
                   print \"#{w.all.len} #{Order.is_sent (Order.State.Sent 1)}\"\n";
    std::fs::write(&main, program).unwrap();
    let (is_good, text) = write(&file);
    assert!(is_good, "{text}");
    assert!(text.contains("the fields of `Waiting`, so they stay public"), "{text}");

    let interface = r##"use Nozomi.Deque
use Nozomi.Heap

// How far it is.
/// Where an order is.
enum State deriving Eq // for now
  // Nobody has it.
  | Open
  | Sent u32

/// Something with a price.
trait Priced
  /// In cents.
  val cents : &self -> u64
  /// In whole numbers.
  default val euros : &self -> u64

trait Named
  // Short.
  val name : &self -> String

struct Waiting
  all: Deque<u32>

struct Secret

/// Adds tax to a price.
///
///     assert Order.add_tax 100 == 120
val add_tax : u64 -> u64

/// Is it on its way?
val is_sent : &State -> bool

val secret : () -> Secret

val count : &Heap<u32> -> usize
"##;
    assert_eq!(std::fs::read_to_string(file.with_extension("nzi")).unwrap(), interface);
    let left = r##"use Nozomi.Heap

/// Something with a price.
trait Priced
  // Cents are lost.
  let euros &self = self.cents / 100

struct Secret
  value: u32

let add_tax (price: u64) = price + price / 5

/// Is it on its way?
let is_sent state =
  match state with
    | Sent _ -> true
    | Open -> false

// Only for this file.
let secret () = Secret { value: 3 }

let count (heap: &Heap<u32>) = heap.len
"##;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), left);
    assert_eq!(nozomi(&["check", &main.to_string_lossy()]), (true, String::new()));
}

/// What a person wrote there stays: its order, its comments and what it leaves out.
#[test]
fn it_never_writes_over_an_interface() {
    let source = "enum State\n  | Open\n\nlet two () : u32 = 2\n";
    let file = module("written", source);
    let own = file.with_extension("nzi");
    std::fs::write(&own, "// Mine.\n").unwrap();
    let (is_good, text) = write(&file);
    assert!(!is_good && text.contains("is there already"), "{text}");
    let now = [&own, &file].map(|file| std::fs::read_to_string(file).unwrap());
    assert_eq!(now, ["// Mine.\n", source]);
}

#[test]
fn it_writes_nothing_that_has_a_hole() {
    let source = "enum State\n  | Open\n\nlet ship order = order.send\n";
    let file = module("unknown", source);
    let (is_good, text) = write(&file);
    assert!(!is_good && text.contains("nothing says each type of `ship`"), "{text}");
    assert!(!file.with_extension("nzi").exists());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), source);
}

/// The error that says to run it is in another file, and goes when it has run.
#[test]
fn it_works_while_another_file_has_errors() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("interface/needed");
    let _ = std::fs::remove_dir_all(&folder);
    let put = |file: &str, text: &str| {
        let path = folder.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    };
    put("shop/package.toml", "[package]\nname = \"shop\"\n");
    put("shop/src/lib.nz", "mod Table\n");
    put("shop/src/lib.nzi", "use Crate.Table.Table\n");
    let table = "struct Table\n  rows: Vector<String>\n\nimpl Table\n  let new rows = Table { rows }\n  \
                 let count &self = self.rows.len\n";
    let table = put("shop/src/table.nz", table);
    put("app/package.toml", "[package]\nname = \"app\"\n\n[dependencies]\nshop = { path = \"../shop\" }\n");
    let app = "use Shop.Table\n\nlet main () = print (Table.new [\"a\"]).count\n";
    let app = put("app/src/main.nz", app).to_string_lossy().into_owned();
    let (is_good, text) = nozomi(&["check", &app]);
    assert!(!is_good && text.contains("there is no `table.nzi` that lists it"), "{text}");

    let (is_good, text) = write(&table);
    assert!(is_good, "{text}");
    assert_eq!(nozomi(&["check", &app]), (true, String::new()));

    // The same for an error that stays.
    let file = module("beside_errors", "enum State\n  | Open\n\nlet show (all: &Vector<State>) = all.len\n");
    let main = "mod Order\n\nlet main () =\n  let n: String = 3\n  print (Order.show &[Order.Open])\n";
    std::fs::write(file.with_file_name("main.nz"), main).unwrap();
    assert_eq!(draft(&file), "enum State\n  | Open\n\nval show : &Vector<State> -> usize\n");
    let (is_good, text) = write(&file);
    assert!(is_good, "{text}");
}

/// They have traits, type parameters, types with borrows, and derives of Rust crates.
#[test]
fn a_program_stays_as_it_was() {
    let wanted = ["tests/modules/", "/ray_tracer", "/markdown", "/logs"];
    assert!(written("some", &wanted) > 40);
}

/// The same for all programs here, which takes minutes, so it only has to pass before a release.
#[test]
#[ignore]
fn every_program_stays_as_it_was() {
    assert!(written("all", &[""]) > 80);
}

/// Each module of these programs that has no interface gets one, and `check` says what it said. Gives
/// how many they are.
fn written(name: &str, wanted: &[&str]) -> usize {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join("interface").join(name);
    let _ = std::fs::remove_dir_all(&to);
    let is_wanted = |path: &Path| wanted.iter().any(|part| path.to_string_lossy().contains(part));
    let mut programs = Vec::new();
    // The packages that examples use don't change meanwhile.
    copy(&root.join("packages"), &to.join("packages"));

    for (folder, place) in [
        ("examples", "examples"),
        ("comparisons", "comparisons"),
        ("tests/modules", "modules"),
        ("packages", "written/packages"),
    ] {
        for entry in std::fs::read_dir(root.join(folder)).unwrap() {
            let from = entry.unwrap().path();

            if from.is_dir() && is_wanted(&from) {
                let program = to.join(place).join(from.file_name().unwrap());
                copy(&from, &program);
                programs.push(program);
            }
        }
    }

    let written = AtomicUsize::new(0);
    side_by_side(&programs, |program| {
        let files: Vec<PathBuf> =
            source_files(program).into_iter().filter(|f| f.extension().unwrap() == "nz").collect();
        let is_main = |file: &&PathBuf| main_file(file).is_none();
        let mains: Vec<&PathBuf> = files.iter().filter(is_main).collect();
        // Without the numbers of the lines, which are others now.
        let check = || -> Vec<String> {
            let texts = mains.iter().map(|main| nozomi(&["check", &main.to_string_lossy()]).1);
            texts.map(|text| text.chars().filter(|c| !c.is_ascii_digit() && !" \n".contains(*c)).collect()).collect()
        };
        let before = check();

        for file in files.iter().filter(|f| !is_main(f) && !f.with_extension("nzi").exists()) {
            let (is_good, text) = write(file);
            assert!(is_good, "{}: {text}", file.display());
            written.fetch_add(1, Ordering::Relaxed);
        }

        assert_eq!(check(), before, "{}", program.display());
    });
    written.into_inner()
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();

    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let to = to.join(path.file_name().unwrap());

        if !path.is_dir() {
            std::fs::copy(&path, &to).unwrap();
        } else if !path.ends_with("target") {
            copy(&path, &to);
        }
    }
}
