//! `nozomi run` and `nozomi check` read only the files of `std/core` that a program needs, and check
//! only the functions of the library that it needs.

use nozomi_compiler::build::{check, to_rust, BuildError};
use nozomi_compiler::check::{check_file_typed, check_to_lower, CheckError};
use nozomi_compiler::core::{Function, Kind, Program, Ty};
use nozomi_compiler::link::{link_with_core, Core, Linked, CORE_MAP};
use nozomi_compiler::lower::{lower_all, lower_to_check, lower_to_check_anew, LACKS_CORE};
use nozomi_compiler::rust_crates::CratesFor;

fn linked(path: &str, source: &str, core: Core) -> Linked {
    link_with_core(path, source, false, None, CratesFor::Run, core)
}

/// The files of `std/core` that a program reads.
fn read(source: &str) -> Vec<String> {
    let linked = linked("main.nz", source, Core::Guessed);
    assert!(linked.errors.is_empty(), "{:?}", linked.errors);
    let mut files: Vec<String> =
        linked.sources.files().filter_map(|f| f.0.strip_prefix("std/core/").map(String::from)).collect();
    files.sort();
    files
}

#[test]
fn a_program_reads_only_the_files_it_needs() {
    assert!(read("let main () = print \"Hello!\"\n").is_empty());
    assert!(read("let main () =\n  for i in 0..3\n    print \"#{i}\"\n").is_empty());
    assert_eq!(read("let main () = print \"a b\".words\n"), ["eight.nz", "string.nz", "vector.nz"]);

    let map = "let main () =\n  let mut ages = Map.new\n  ages[\"Ana\"] = 7u32\n  print \"#{ages:?}\"\n";
    assert!(read(map).contains(&"map.nz".to_string()));
}

#[test]
fn only_what_lowering_asks_for_is_checked() {
    let source = "let main () =\n  let mut all = Vector.new\n  all.push 1u32\n  print \"#{all:?}\"\n";
    let linked = linked("main.nz", source, Core::All);
    let (errors, _, all, _) = check_file_typed(&linked.file);
    assert!(errors.is_empty(), "{errors:?}");
    let (errors, _, some, _) = check_to_lower(&linked.file);
    assert!(errors.is_empty(), "{errors:?}");

    assert!(some.exprs.len() * 10 < all.exprs.len(), "{} of {}", some.exprs.len(), all.exprs.len());
    assert!(lower_all(&linked.file, some, &linked.crates).is_ok());
}

#[test]
fn a_function_of_the_library_waits_until_something_calls_it() {
    let checked = |source: &str| {
        let linked = linked("main.nz", source, Core::Guessed);
        let (errors, _, all, _) = check_file_typed(&linked.file);
        assert!(errors.is_empty(), "{errors:?}");
        let (errors, _, some, _) = check_to_lower(&linked.file);
        assert!(errors.is_empty(), "{errors:?}");
        let counts = (some.exprs.len(), all.exprs.len());
        assert!(lower_all(&linked.file, some, &linked.crates).is_ok());
        counts
    };

    let (some, all) = checked("let main () = print \"#{Fs.exists \"a\"}\"\n");
    assert!(some * 10 < all, "{some} of {all}");

    let (some, all) = checked("let main () = print (Path.join \"a\" \"b\")\n");
    assert!(some * 3 < all, "{some} of {all}");
}

/// The code and the line of each mistake in a program.
fn mistakes(source: &str) -> Vec<(&'static str, usize)> {
    let Err(BuildError::Program(errors, _)) = check("main.nz", source) else { panic!("it has a mistake:\n{source}") };
    errors.iter().map(|e| (e.code, source[..e.span.start].matches('\n').count() + 1)).collect()
}

/// `Path.join` and the others are checked late or never, and the program around them is not.
#[test]
fn a_mistake_around_a_function_that_waits_is_found() {
    let of_trait = |trait_rest: &str, method: &str| {
        format!(
            "\
trait Place
  val path : &self -> String
{trait_rest}
struct Home
  at: String

impl Place for Home
  let path &self = {method}

let show (place: &dyn Place) = print place.path

let main () = show (dyn &Home {{ at: \"a\" }})
"
        )
    };

    // Called by `main`.
    assert_eq!(mistakes("let main () = print (Path.join \"a\" 5)\n"), [("type-mismatch", 1)]);

    // Behind a `dyn`.
    assert_eq!(mistakes(&of_trait("", "Path.parent &self.at")), [("type-mismatch", 8)]);

    // In the trait's own method, which nothing calls.
    let inside = "
  default val inside : &self -> &String -> String
  let inside &self name = Path.join self.path 5
";
    assert_eq!(mistakes(&of_trait(inside, "self.at.clone")), [("type-mismatch", 5)]);

    // What a function lends is known without its body: `components` calls others of the library.
    let lent = "\
let eat (path: String) = path.len

let main () =
  let path = \"a/b\".upper
  let parts = Path.components &path
  let n = eat path
  print \"#{parts.len} #{n}\"
";
    assert_eq!(mistakes(lent), [("borrow-conflict", 6)]);

    let moved = "\
use Nozomi.Deque

trait Queue
  val add : &mut self -> String -> ()

struct Line
  all: Deque<String>

impl Queue for Line
  let add &mut self item =
    self.all.push_back item
    print item

let fill (queue: &mut dyn Queue) = queue.add \"a\".upper

let main () =
  let mut line = Line { all: Deque.new }
  fill (dyn &mut line)
  print line.all.len
";
    assert_eq!(mistakes(moved), [("use-after-move", 12)]);

    let changed = "\
use Nozomi.Deque

let main () =
  let mut line = Deque.new
  line.push_back \"a\".upper
  let first = line.iter.next
  _ = line.pop_front
  print \"#{first:?}\"
";
    assert_eq!(mistakes(changed), [("borrow-conflict", 7)]);
}

/// A constant may not reach outside of the program, also not through a function that waits.
#[test]
fn a_constant_that_calls_a_function_that_waits_is_found() {
    assert_eq!(mistakes("const THERE = Fs.exists \"a\"\n\nlet main () = print THERE\n"), [("const-call", 1)]);
    let inside = "let main () =\n  const AT = Time.unix_secs\n  print AT\n";
    assert_eq!(mistakes(inside), [("const-call", 2)]);
}

/// The guess can be too small, so without any file of `std/core` lowering has to say so.
#[test]
fn lowering_says_that_a_file_is_missing() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/programs");
    let entries = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());
    let mut paths: Vec<_> = entries.filter(|p| p.extension().is_some_and(|e| e == "nz")).collect();
    paths.sort();
    let step = std::env::var("EVERY").map_or(9, |n| n.parse().unwrap());
    let mut missing = 0;

    for path in paths.iter().step_by(step) {
        let source = std::fs::read_to_string(path).unwrap();
        let linked = linked(&path.to_string_lossy(), &source, Core::None);
        let (errors, _, typed, _) = check_to_lower(&linked.file);
        assert!(linked.errors.is_empty() && errors.is_empty(), "{}: {errors:?}", path.display());

        if let Err(errors) = lower_all(&linked.file, typed, &linked.crates) {
            let codes: Vec<_> = errors.iter().map(|e| e.code).collect();
            assert_eq!(codes, [LACKS_CORE], "{}", path.display());
            missing += 1;
        }
    }

    assert!(missing > 0);
}

/// A check lowers only the functions again that the last round found something new about. Here it
/// lowers all of them, and the result is the same. A debug build also compares each function.
#[test]
fn a_function_that_is_taken_again_is_the_same() {
    for folder in ["programs", "ownership-errors"] {
        let folder = format!("{}/../../tests/{folder}", env!("CARGO_MANIFEST_DIR"));
        let entries = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());

        for path in entries.filter(|p| p.extension().is_some_and(|e| e == "nz")) {
            is_the_same_again(&path.to_string_lossy(), &std::fs::read_to_string(&path).unwrap());
        }
    }
}

/// What the functions of a program share doesn't depend on which of them asks first: the types in
/// another type, whether a value has a `clone`, and the errors in the types of a function.
#[test]
fn a_function_says_the_same_if_another_one_asked_before() {
    let in_a_type = "\
use Nozomi.SortedMap

let none (names: &Vector<String>) : Vector<&String> =
  names.fold [] fun found name ->
    found

let main () =
  let names = [\"a\", \"b\"]
  let counts = names.fold Map.new fun counts name ->
    let mut counts: Map<&String, u32> = counts
    counts[&name] += 1
    counts
  let sorted: SortedMap<String, u32> = names.fold SortedMap.new fun sorted name ->
    _ = sorted.insert &name 1
    sorted
";
    let with_a_clone = "\
struct Inner
  name: String

impl Clone for Inner
  let clone &self = Inner { name: self.name.clone }

struct Outer
  inner: Inner

let twice (outer: &Outer) = [outer.clone, outer.clone]

let eat outer = count outer

let count outer =
  let kept = [outer]
  kept.len

let main () =
  let outer = Outer { inner: Inner { name: \"a\" } }
  print \"#{(twice &outer).len} #{eat outer}\"
";
    let refused = "\
let lost (n: u32) : &mut Vector<u32> =
  let mut all = [n]
  &mut all

let one () = (lost 1).len

let two () = (lost 2).len

let eat names = count names

let count names =
  let kept = [names]
  kept.len

let main () =
  print \"#{one} #{two} #{eat [\"a\", \"b\"]}\"
";

    for source in [in_a_type, with_a_clone, refused] {
        is_the_same_again("main.nz", source);
    }
}

/// The pattern owns `task` in the arm, and only looks at it in the guard. `eat` needs a round more,
/// and there the guard must not find what the arm left.
#[test]
fn a_function_finds_nothing_of_an_earlier_round() {
    let source = "\
struct Task
  name: String

let find (name: &String) : Task? = Some Task { name: name.clone }

let is_first (task: Task) = task.name == \"a\"

let eat names = count names

let count names =
  let kept = [names]
  kept.len

let main () =
  let found = match find \"a\" with
    | Some task when is_first task -> 1u32
    | _ -> 0
  print \"#{found} #{eat [\"a\", \"b\"]}\"
";
    let Err(BuildError::Program(errors, _)) = check("main.nz", source) else { panic!("it has a mistake") };
    let [e] = &errors[..] else { panic!("{errors:?}") };
    assert_eq!((e.code, e.notes.len()), ("move-out-of-borrow", 0), "{e:?}");
    is_the_same_again("main.nz", source);
}

fn is_the_same_again(path: &str, source: &str) {
    let all = linked(path, source, Core::All);
    let typed = || check_to_lower(&all.file).2;
    let again = lower_to_check(&all.file, typed(), &all.crates);
    let anew = lower_to_check_anew(&all.file, typed(), &all.crates);
    assert!(all_of(again) == all_of(anew), "{path}\n{source}");
}

/// Each function here learns only from the next one, so that is more than `MOST_ROUNDS`.
#[test]
fn a_check_that_needs_many_rounds_is_the_same() {
    let steps: String = (0..40).map(|i| format!("let step_{i} names = step_{} names\n\n", i + 1)).collect();
    let last = "let step_40 names =\n  let kept = [names]\n  kept.len\n\n";
    let main = "let main () =\n  let names = [\"a\"]\n  print \"#{step_0 names}\"\n";
    let source = format!("{steps}{last}{main}");
    assert!(check("main.nz", &source).is_ok());
    is_the_same_again("main.nz", &source);

    let wrong = source + "  print \"#{names.len}\"\n";
    let Err(BuildError::Program(errors, _)) = check("main.nz", &wrong) else { panic!("it has a mistake") };
    assert_eq!(errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["use-after-move"]);
}

/// `more_2` is a name in two functions, and one of them puts a borrow there. The rounds of a check
/// once had no end here.
#[test]
fn a_check_ends() {
    let source = "\
let one () =
  let mut kept = []
  let mut more = kept
  more.push \"a\".upper
  more

let two (n: u32) (more: &mut Vector<String>) (name: &String) =
  let n = n + 1
  more.push name
  n

let main () =
  let name = \"b\".upper
  let mut all = [\"a\".upper]
  let n = two 1 &mut all &name
  print \"#{n} #{all.len} #{one.len}\"
";
    let (say, hear) = std::sync::mpsc::channel();
    std::thread::spawn(move || say.send(check("main.nz", source).map(drop)));
    let found = hear.recv_timeout(std::time::Duration::from_secs(60)).expect("the check has no end");
    let Err(BuildError::Program(errors, _)) = found else { panic!("it has a mistake") };
    let [e] = &errors[..] else { panic!("{errors:?}") };
    let line = source[..e.span.start].lines().count();
    // Nothing in the other function is the reason.
    assert_eq!((e.code, line, e.notes.len()), ("move-out-of-borrow", 9, 0));
}

/// The functions and what is known about the program, or its mistakes. The number in `count_012` is
/// left out: it depends on the functions that lowering only tried before it.
fn all_of(lowered: Result<Program, Vec<CheckError>>) -> String {
    let text = lowered.map_or_else(
        |errors| format!("{errors:?}"),
        |p| {
            let notes = (&p.borrows, &p.typed_borrows, &p.named_values, &p.own_names, &p.warnings);
            let types = (&p.types[..], &p.dyns, &p.rust_types, &p.twins, &p.changing_stored);
            format!("{:?} {notes:?} {types:?} {:?}", &p.fns[..], p.piped_indexes)
        },
    );
    text.split("_0").map(|part| part.trim_start_matches(|c: char| c.is_ascii_digit())).collect()
}

/// How many functions of a Map have a body, of all that a program needs.
fn bodies(source: &str) -> (usize, usize) {
    let linked = linked("main.nz", source, Core::All);
    let (errors, _, typed, _) = check_to_lower(&linked.file);
    assert!(errors.is_empty(), "{errors:?}");
    let program = lower_to_check(&linked.file, typed, &linked.crates).unwrap_or_else(|e| panic!("{e:?}"));
    let is_map = |t: &Ty| matches!(t.strip(), Ty::Named(name, _) if name == CORE_MAP);
    let is_of_map = |f: &&Function| is_map(f.params.first().map_or(&f.ret, |p| &p.1));
    let in_map: Vec<_> = program.fns.iter().filter(is_of_map).collect();
    (in_map.iter().filter(|f| !matches!(f.body.kind, Kind::Todo)).count(), in_map.len())
}

#[test]
fn a_check_looks_into_a_map_only_for_borrows_and_functions() {
    let map = |ty: &str, value: &str, then: &str| {
        let line = format!("  let mut all: Map<i32, {ty}> = Map.new\n  _ = all.insert 1 {value}\n{then}");
        format!("let main () =\n  let name = \"a\".upper\n{line}  print \"#{{all.len}} #{{name}}\"\n")
    };
    let (plain, all) = bodies(&map("Vector<String>", "[\"a\"]", ""));
    assert!(plain == 0 && all >= 3, "{plain} of {all}");
    assert!(bodies(&map("&String", "&name", "")).0 > 0);
    assert!(bodies(&map("i32", "2", "  all = all.updated 1 fun n -> n.unwrap_or 0 + 1\n")).0 > 0);
}

/// A check leaves out what `nozomi build` lowers, and has to find the same mistakes.
#[test]
fn a_check_finds_what_a_build_finds() {
    let wrong = [
        // In a method that only the Map calls.
        "struct Box<T>
  item: T
  more: String

let eat<T> (x: T) = ()

impl<T: Clone> Clone for Box<T>
  let clone &self =
    let more = self.more.clone
    eat more
    Self { item: self.item.clone, more }

let main () =
  let mut all: Map<i32, Box<i32>> = Map.new
  _ = all.insert 1 Box { item: 2, more: \"\" }
  let other = all.clone
  print other.len
",
        "struct Loud
  name: String

impl Drop for Loud
  let drop &mut self =
    let name = self.name
    print name

let main () =
  let mut all: Map<i32, Loud> = Map.new
  _ = all.insert 1 Loud { name: \"a\" }
  print all.len
",
        // What the Map keeps, and what it lends.
        "let main () =
  let mut ages: Map<&String, i32> = Map.new

  if true then
    let name = \"ann\".upper
    _ = ages.insert &name 1

  print ages.len
",
        "let main () =
  let mut all: Map<String, &mut i32> = Map.new
  let mut n = 1
  _ = all.insert \"a\" &mut n
  let x = all.get_mut \"a\"
  n += 1
  print \"#{x.is_some} #{n}\"
",
        "let main () =
  let mut ages: Map<String, Vector<i32>> = Map.new
  let list = [1]
  _ = ages.insert \"ann\" list
  let first = ages.get \"ann\"
  _ = ages.insert \"bob\" [2]
  print \"#{first:?} #{list:?}\"
",
    ];

    for source in wrong {
        let errors = |found: Result<(), BuildError>| match found {
            Err(BuildError::Program(errors, _)) => {
                errors.into_iter().map(|e| (e.code, e.span, e.message, e.notes, e.help)).collect::<Vec<_>>()
            }
            _ => panic!("it has a mistake: {source}"),
        };
        let found = errors(check("main.nz", source).map(drop));
        assert_eq!(found, errors(to_rust("main.nz", source).map(drop)), "{source}");
    }
}
