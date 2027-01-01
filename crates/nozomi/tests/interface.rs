//! `nozomi interface` prints a draft of a module's `.nzi`.

use nozomi_compiler::disk::side_by_side;
use std::path::{Path, PathBuf};
use std::process::Command;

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
