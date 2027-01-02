//! One mistake put into a program that is right: the edit that the first error shows takes it out
//! again.

use nozomi_compiler::build::{check, BuildError};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::link::Sources;

const PATH: &str = "main.nz";

fn errors_of(text: &str) -> Option<(Vec<CheckError>, Sources)> {
    match check(PATH, text) {
        Ok(_) => None,
        Err(BuildError::Program(errors, sources)) => Some((errors, sources)),
        Err(BuildError::Tool(e) | BuildError::Elsewhere(e)) => panic!("{e}"),
    }
}

/// The program with what the first error shows.
fn repaired(text: &str) -> String {
    let (errors, sources) = errors_of(text).unwrap_or_else(|| panic!("it has no error:\n{text}"));
    let first = &errors[0];
    let Some(fix) = &first.fix else { panic!("no edit for `{}`, but {:?}:\n{text}", first.message, first.help) };
    let mut text = text.to_string();

    for edit in fix.edits.iter().rev() {
        let (_, _, at) = sources.locate(&edit.span);
        text.replace_range(at, &edit.new);
    }

    text
}

/// Each mistake is what the program has, and what someone wrote there the first time.
fn assert_taken_out(program: &str, mistakes: &[(&str, &str)]) {
    let messages = errors_of(program).map(|(errors, _)| errors.into_iter().map(|e| e.message).collect::<Vec<_>>());
    assert_eq!(messages, None, "it isn't right:\n{program}");

    for (right, wrong) in mistakes {
        let with_mistake = program.replacen(right, wrong, 1);
        assert_ne!(with_mistake, program, "it has no `{right}`");
        assert_eq!(repaired(&with_mistake), program, "{right} => {wrong}");
    }
}

#[test]
fn a_misspelt_type() {
    let program = "\
use Nozomi.SortedMap

struct Order
  id: u32

enum Status
  | Open
  | Closed

type Price = u32

trait Shown
  val shown : &self -> String

let first<Item> (items: &[Item]) : &Item? = items.first

let priced (order: &Order) : Result<Price, String> = Ok (order.id * 2)

let main () =
  let orders: Vector<Order> = [Order { id: 1 }]
  let seen: SortedMap<String, bool> = SortedMap.new
  let words: Set<char> = Set.new
  let status: Status = .Open
  let pause: Duration = secs 1
  print \"#{first &orders |> .is_some} #{priced &orders[0]:?} #{seen.len} #{words.len} #{pause:?}\"
  print (match status with | .Open -> 1u8 | .Closed -> 2)
";
    assert_taken_out(
        program,
        &[
            ("id: u32", "id: u23"),
            ("= u32", "= u3"),
            ("&[Item]", "&[Itme]"),
            (": &Item?", ": &Iten?"),
            ("(order: &Order)", "(order: &Ordr)"),
            ("Result<Price", "Reslt<Price"),
            ("<Price", "<Prise"),
            ("Vector<Order>", "Vecotr<Order>"),
            ("Vector<Order>", "Vector<Oder>"),
            (": SortedMap<", ": SortdMap<"),
            ("bool>", "bol>"),
            ("Set<char>", "Sett<char>"),
            ("Set<char>", "Set<chr>"),
            (": Status", ": Statsu"),
            (": Duration", ": Duratoin"),
        ],
    );
}

/// The first error of `main`, whose only line is `line`, and what the program is after its edit.
fn first_help(before: &str, line: &str) -> (Option<String>, Option<String>) {
    let program = |line: &str| format!("{before}\nlet main () = {line}\n");
    let (errors, _) = errors_of(&program(line)).unwrap_or_else(|| panic!("{line} is right"));
    let fixed = errors[0].fix.as_ref().map(|_| repaired(&program(line)));
    let line = fixed.map(|text| text.lines().last().unwrap().trim_start_matches("let main () = ").to_string());
    (errors[0].help.clone(), line)
}

/// Each of the two has to fit in the place of the other one.
#[test]
fn a_swap_that_changes_nothing_is_not_offered() {
    let before = "\
struct Room
  width: f64

impl Room
  let area &self (h: f64) (n: f64) = self.width * h * n
  let named &self (h: f64) (name: String) = \"#{name} #{self.width * h}\"

let area (w: f64) (h: f64) = w * h
let named (w: f64) (name: String) = \"#{name} #{w}\"
let joined (a: String) (b: String) = \"#{a}#{b}\"
let sum (a: u8) (b: u8) = a + b
let three (a: String) (b: bool) (c: f64) = \"#{a}#{b}#{c}\"
let same<T> (a: T) (b: T) (c: u8) = c
";

    for (wrong, right) in [
        // Two of one type: it is the value that is wrong.
        ("print (area 3 4.0)", Some("print (area 3.0 4.0)")),
        ("print (area 4.0 3)", Some("print (area 4.0 3.0)")),
        ("print (area \"3\" 4.0)", Some("print (area 3 4.0)")),
        ("print (area 3u8 4.0)", Some("print (area (f64.from 3u8) 4.0)")),
        ("print (joined 1 \"a\")", Some("print (joined \"1\" \"a\")")),
        ("print (joined \"a\" true)", Some("print (joined \"a\" \"true\")")),
        ("print (sum 1.5 2)", None),
        ("print (sum true 2)", None),
        ("print (named 3 \"a\")", Some("print (named 3.0 \"a\")")),
        ("print (same 1u8 2u8 \"a\")", None),
        ("print ((Room { width: 1.0 }).area 3 4.0)", Some("print ((Room { width: 1.0 }).area 3.0 4.0)")),
        ("print ((Room { width: 1.0 }).named 3 \"a\")", Some("print ((Room { width: 1.0 }).named 3.0 \"a\")")),
        // These fit the other way round.
        ("print (named \"a\" 3.0)", Some("print (named 3.0 \"a\")")),
        ("print (three true \"a\" 1.0)", Some("print (three \"a\" true 1.0)")),
        ("print (three 1.0 true \"a\")", Some("print (three \"a\" true 1.0)")),
        ("print (three \"a\" 1.0 true)", Some("print (three \"a\" true 1.0)")),
        ("print ((Room { width: 1.0 }).named \"a\" 3.0)", Some("print ((Room { width: 1.0 }).named 3.0 \"a\")")),
    ] {
        let (help, edit) = first_help(before, wrong);
        assert_eq!(edit.as_deref(), right, "{wrong}: {help:?}");
        let says_swap = help.is_some_and(|h| h.contains("the other way round"));
        let is_swap = right.is_some_and(|right| right.len() == wrong.len());
        assert_eq!(says_swap, is_swap, "{wrong}");
    }
}

/// The error is where the type is written, and not where its other name is used.
#[test]
fn an_unknown_type_behind_another_name() {
    let program = "\
type Price = i64

let twice (price: Price) = price * 2

let main () = print \"#{twice 4}\"
";
    assert_taken_out(program, &[("= i64", "= int"), ("= i64", "= i46")]);
}

/// A trait is no type, and neither is a module that has none of its own name.
#[test]
fn a_type_is_only_near_to_a_type() {
    let program =
        "trait Shown\n  val shown : &self -> String\n\nlet f (x: Shwn) (y: Jsn) = 1u8\n\nlet main () = print 1u8\n";
    let (errors, _) = errors_of(program).unwrap();
    let shown: Vec<_> = errors.iter().map(|e| (e.message.as_str(), &e.help)).collect();
    assert_eq!(shown, [("there is no type `Shwn`", &None), ("there is no type `Jsn`", &None)]);
}

#[test]
fn a_misspelt_name_that_needs_no_path() {
    let program = "\
struct Order
  id: u32

impl Order
  let make id = Self { id }

const LIMIT: u32 = 3

let doubled (n: u32) = n * 2

let main () =
  let order = Order.make LIMIT
  let price = 3u32
  let other = Order { id: doubled price }
  assert price == LIMIT
  print \"#{order.id} #{Json.parse \"1\" |> .is_ok}\"
  print (u32.from 1u8 + other.id)
  print (secs 2)
";
    assert_taken_out(
        program,
        &[
            ("print \"", "pirnt \""),
            ("print \"", "pritn \""),
            ("assert", "asert"),
            ("secs", "sces"),
            ("make LIMIT", "make LIMTI"),
            ("doubled price", "doubeld price"),
            ("doubled price", "doubled pirce"),
            ("Order.make", "Ordr.make"),
            ("Order { id: d", "Ordre { id: d"),
            ("Json", "Jsno"),
            ("u32.from", "u23.from"),
        ],
    );
}

#[test]
fn a_misspelt_name_after_a_dot() {
    let program = "\
struct Order deriving Clone
  id: u32

impl Order
  let make id = Self { id }

enum Status
  | Open
  | Closed u32

let main () =
  let order = Order.make 1
  let mut words = [\"b\", \"a\"]
  words.sort
  let status: Status = .Open
  let all = [order].map .clone |> .map .id
  let next = Status.Closed (i64.MAX |> u32.truncate_from)
  let read: Result<Json.Value, Json.Problem> = Json.parse \"1\"
  let lanes = f32x4.all (f32.from 1u8)
  for one in [status, next]
    match one with
      | .Open -> print \"open\"
      | Status.Closed n -> print n
  print \"#{words.len} #{all:?} #{lanes:?} #{read.is_ok} #{words[0].trim.upper}\"
";
    assert_taken_out(
        program,
        &[
            ("Order.make", "Order.mkae"),
            ("words.sort", "words.sotr"),
            (" = .Open", " = .Opne"),
            (".map .clone", ".map .colne"),
            (".map .id", ".map .idd"),
            ("Status.Closed (", "Status.Closd ("),
            ("i64.MAX", "i64.MXA"),
            ("u32.truncate_from", "u32.trunctae_from"),
            ("f32x4.all", "f32x4.al"),
            ("f32.from", "f32.frmo"),
            ("Json.parse", "Json.prase"),
            ("Json.Value", "Json.Valeu"),
            ("| .Open ->", "| .Oepn ->"),
            ("| Status.Closed n", "| Statsu.Closed n"),
            ("| Status.Closed n", "| Status.Colsed n"),
            ("words.len}", "words.length}"),
            ("words.len}", "words.lne}"),
            ("trim.upper", "tirm.upper"),
            ("trim.upper", "trim.toUpperCase"),
        ],
    );
}

#[test]
fn a_misspelt_field() {
    let program = "\
struct Order
  id: u32
  name: String

enum Event
  | Sent { order: u32, to: String }
  | Lost

let main () =
  let name = \"a\"
  let first = Order { id: 1, name }
  let second = Order {
    id: 2,
    name: \"b\"
  }
  let third = { second with name: \"c\" }
  let Order { id, .. } = third
  let event = Event.Sent { order: id, to: \"d\" }
  match event with
    | .Sent { order, to } -> print \"#{order} #{to} #{first.name} #{first.id}\"
    | .Lost -> print \"lost\"
";
    assert_taken_out(
        program,
        &[
            ("{ id: 1", "{ di: 1"),
            ("name: \"b\"", "naem: \"b\""),
            ("with name", "with nmae"),
            ("1, name }", "1, nmae }"),
            ("{ order: id", "{ ordre: id"),
        ],
    );

    // The name of a variable stays.
    let short = |right: &str, wrong: &str| repaired(&program.replacen(right, wrong, 1));
    let value = short("name = \"a\"", "nmae = \"a\"");
    assert!(value.contains("Order { id: 1, name: nmae }"), "{value}");
    let pattern = short("| .Sent { order, to }", "| .Sent { ordr, to }");
    assert!(pattern.contains("| .Sent { order: ordr, to }"), "{pattern}");
}

#[test]
fn a_field_with_another_name() {
    let helps = |program: &str| -> Vec<(String, Option<String>)> {
        errors_of(program).unwrap().0.into_iter().map(|e| (e.message, e.help)).collect()
    };
    let given = |given: &str| {
        format!(
            "struct Order\n  id: u32\n  name: String\n  town: String\n\nlet main () = print (Order {{ {given} }}).id\n"
        )
    };
    let and = |message: &str, help: &str| (message.to_string(), Some(help.to_string()));

    assert_eq!(
        helps(&given("id: 1, town: \"b\", title: \"a\"")),
        [and("`Order` has no field `title`", "only its field `name` is missing: is this the value for it?")]
    );
    assert_eq!(
        helps(&given("id: 1, title: \"a\"")),
        [
            and("the fields `name` and `town` of `Order` are missing", "add them, with a typed hole for each value"),
            and("`Order` has no field `title`", "its fields are `id`, `name` and `town`"),
        ]
    );
    // It is near to `town`, which has its value.
    assert_eq!(
        helps(&given("town: \"b\", name: \"a\", torn: 1u32")),
        [and("`Order` has no field `torn`", "only its field `id` is missing: is this the value for it?")]
    );
}

#[test]
fn two_arguments_the_other_way_round() {
    let program = "\
struct Order
  id: u32

impl Order
  let move_by &mut self (n: u32) (why: &String) =
    self.id += n + (u32.truncate_from why.len)

enum Event
  | Sent u32 String
  | Lost

let add (all: &mut Vector<u32>) (n: u32) = all.push n

let label (name: &String) (n: i64) (is_new: bool) = \"#{name} #{n} #{is_new}\"

let main () =
  let mut all = [1]
  add &mut all (1 + 1)
  let mut order = Order { id: 1 }
  order.move_by 2 \"because of it\"
  print (label \"a\" (-3) true)
  let sums = all.iter.scan 0 (fun sum n -> (sum + n, sum))
  let event = Event.Sent 3 \"x\"
  print \"#{all:?} #{order.id} #{sums.len}\"
  match event with
    | .Sent n name -> print \"#{n} #{name}\"
    | .Lost -> print \"lost\"
";
    assert_taken_out(
        program,
        &[
            ("add &mut all (1 + 1)", "add (1 + 1) &mut all"),
            ("2 \"because of it\"", "\"because of it\" 2"),
            ("\"a\" (-3) true", "(-3) \"a\" true"),
            ("\"a\" (-3) true", "true (-3) \"a\""),
            ("\"a\" (-3) true", "\"a\" true (-3)"),
            ("Sent 3 \"x\"", "Sent \"x\" 3"),
        ],
    );
}

#[test]
fn a_number_where_a_text_belongs_and_the_other_way() {
    let program = "\
let greet (name: String) (times: u32) = \"#{name} #{times}\"

let main () =
  let words = [\"a\", \"5\"]
  let count = 2u32
  print (greet \"3\" 4)
  print (greet \"#{count + 1}\" (4 * count))
  print (words.contains \"true\")
  let half: f64 = 0.5
  if count == 7 then print \"#{half} #{words[0]}\"
";
    assert_taken_out(
        program,
        &[
            ("\"3\" 4", "3 4"),
            ("\"3\" 4", "\"3\" \"4\""),
            ("\"a\", \"5\"", "\"a\", 5"),
            ("contains \"true\"", "contains true"),
            ("= 0.5", "= \"0.5\""),
            ("== 7", "== \"7\""),
        ],
    );
    let shown = |right: &str, wrong: &str| repaired(&program.replacen(right, wrong, 1));
    assert!(shown("\"#{count + 1}\"", "(count + 1)").contains("greet (\"#{count + 1}\")"));
    assert!(shown("\"3\" 4", "count 4").contains("greet \"#{count}\" 4"));
    let sides = program.replacen("\"3\" 4", "(if count > 1 then 1 else \"b\") 4", 1);
    assert!(errors_of(&sides).unwrap().0[0].fix.is_none());
}

#[test]
fn a_value_that_belongs_in_another() {
    let program = "\
type Id = distinct u32

let half (n: i64) : i64? = if n % 2 == 0 then Some (n / 2) else None

let checked (n: i64) : Result<i64, String> =
  if n < 0 then fail \"negative\"
  Ok (n + 1)

let named (n: i64) : String? =
  match n with
    | 1 -> Some \"one\"
    | 2 -> Some \"two\"
    | _ -> None

let shown (id: Id) (n: i64?) = \"#{id.value} #{n:?}\"

let main () =
  let first = 3
  let title: String? = Some \"a b\"
  print (shown (Id.from 3) (Some first))
  print \"#{half 4:?} #{checked 2:?} #{title:?} #{named 1:?}\"
";
    assert_taken_out(
        program,
        &[
            ("Some (n / 2)", "n / 2"),
            ("Ok (n + 1)", "n + 1"),
            ("(Id.from 3)", "3"),
            ("(Some first)", "first"),
            ("Some \"a b\"", "\"a b\""),
            ("Some \"one\"", "\"one\""),
            ("Some \"two\"", "\"two\""),
        ],
    );
}

#[test]
fn a_number_of_another_type() {
    let program = "\
let half (x: f64) = x / 2.0

let twice (n: i64) = n * 2

let main () =
  let n = 3i32
  let small = 4u8
  let price: f64 = 10.0
  print (half 3.0)
  print (half (f64.from n))
  print (twice (i64.from (n + 1)))
  print (price * f64.from n)
  print (f64.from n / price)
  print (price / 4.0)
  print (n + (i32.from small))
  print ((i32.from small) - n)
";
    assert_taken_out(
        program,
        &[
            ("x / 2.0", "x / 2"),
            ("= 10.0", "= 10"),
            ("half 3.0", "half 3"),
            ("(f64.from n)", "n"),
            ("(i64.from (n + 1))", "(n + 1)"),
            ("price / 4.0", "price / 4"),
            ("(i32.from small))", "small)"),
        ],
    );
    let shown = |right: &str, wrong: &str| repaired(&program.replacen(right, wrong, 1));
    assert_eq!(
        shown("(i32.from small) - n", "small - n"),
        program.replace("(i32.from small) - n", "i32.from small - n")
    );
    assert_eq!(shown("price * f64.from n", "price * n"), program.replace("* f64.from n", "* (f64.from n)"));
}

/// Errors are only told together if each of them stays when the others are repaired.
#[test]
fn a_misspelt_name_is_one_error() {
    let count = |line: &str| {
        let text = format!("let twice (n: u8) = n * 2\n\nlet main () =\n  {line}\n");
        let (errors, _) = errors_of(&text).unwrap_or_else(|| panic!("{line} is right"));
        errors.into_iter().map(|e| e.message).collect::<Vec<_>>()
    };
    // The type of these numbers follows from what the right name gives.
    assert_eq!(count("print (twice ([3, 1].smu))"), ["a `Vector<whole number>` has no field or method `smu`"]);
    assert_eq!(count("print (twcie 3)"), ["`twcie` is not defined"]);
    assert_eq!(count("print (Vector.filld 3 1u8).len"), ["`Vector.filld` isn't defined"]);
    // Nothing gives these one, also with the right name.
    let unknown = "the type of this number isn't known";
    assert_eq!(count("print ([3, 1].lne)"), ["a `Vector<whole number>` has no field or method `lne`", unknown]);
}

#[test]
fn a_missing_argument_is_named() {
    let known = "\
let price (name: String) (count: u32) (each: f64) = \"#{name} #{count} #{each}\"

let area (w: f64) (h: f64) = w * h
";
    let help = |line: &str| first_help(known, line).0.unwrap();
    assert_eq!(help("print (price \"a\" 2.0)"), "the second argument is missing, a `u32`");
    assert_eq!(help("print (price 3 2.0)"), "the first argument is missing, a `String`");
    assert_eq!(help("print (\"a\" |> price 2.0)"), "the second argument is missing, a `u32`");
    assert_eq!(help("print ([1u8].fold (fun a b -> a + b))"), "the first argument is missing");
    // It looks like a function that waits for the rest.
    let rest = "a `u32` and a `f64` are missing, and there is no currying";
    assert_eq!(help("print (price \"a\")"), rest);
    // Either of them can be the one.
    assert_eq!(help("print (area 2.0)"), "a `f64` is missing, and there is no currying");
    assert_eq!(help("print (price true 2.0)"), "it takes a `String`, a `u32` and a `f64`");
    assert_eq!(help("print (area 1.0 2.0 3.0)"), "it takes only a `f64` and a `f64`");
    // The `n` can be the right one: only its size is open.
    let (help, edit) = first_help(known, "\n  for n in [1, 2]\n    print (price \"a\" n 4u32 2.0)");
    assert_eq!((help.unwrap(), edit), ("it takes only a `String`, a `u32` and a `f64`".into(), None));
}

#[test]
fn a_result_inside_an_option_is_named() {
    let known = "let longest (name: String?) : usize = name.map .len |> .unwrap_or 0\n\n";
    let help = |line: &str| first_help(known, line).0.unwrap();
    let first = "what is in it may be an `Err`: take the value out of that first, with `try`";
    assert_eq!(help("print (longest (Some (Fs.read \"a\")))"), first);
    let of_result =
        "\n  let read (name: String) : Result<String, String> = Ok (Fs.read name)\n  print (read \"a\").is_ok";
    assert_eq!(help(of_result), first);
    // A function that nothing calls can be in it too.
    let waits = "what is in it needs an argument, a `usize`";
    assert_eq!(help("print (longest (Some (\"a\".repeat)))"), waits);
}

#[test]
fn a_value_that_a_fun_gives_back_can_be_tried() {
    let known = "let two (read: u32 -> Result<u32, String>) = print \"#{read 2:?}\"\n\
                 let half (n: u32) : Result<u32, String> = Ok (n / 2)\n\n";
    let (help, _) = first_help(known, "\n  two fun n ->\n    let m = half n\n    Ok (m + 1)");
    assert_eq!(help.unwrap(), "it may be an `Err`: write `try` where `m` gets its value");
}

/// Another value for a key that isn't there leaves no Option.
#[test]
fn a_try_needs_the_option_of_a_map() {
    let known = "let one (ages: &Map<String, u32>) : u32? = Some (try ages.get \"a\" 3)\n\n";
    let (help, edit) = first_help(known, "print \"#{one Map.new:?}\"");
    let leave_out = "`try` needs the Option of `a.get b`: leave out the other value";
    assert_eq!((help.unwrap().as_str(), edit), (leave_out, None));
}

#[test]
fn a_try_of_a_function_says_what_it_waits_for() {
    let known = "let half (n: u32) : Result<u32, String> = Ok (n / 2)\n\n";
    let (help, _) = first_help(known, "\n  let n = try half |> .max 3\n  print n");
    assert_eq!(help.unwrap(), "nothing calls this function: it needs a `u32`");
}

#[test]
fn a_function_that_nothing_calls_is_named() {
    let help = |line: &str| first_help("let half (x: f64) = x / 2.0\n", line).0.unwrap();
    let uncalled = "nothing calls this function: it needs a `f64`";
    assert_eq!(help("print half"), uncalled);
    assert_eq!(help("print (half + 1.0)"), uncalled);
    assert_eq!(help("print (half == half)"), uncalled);
}

#[test]
fn an_argument_too_many_is_taken_out() {
    let program = "\
let price (name: String) (count: u32) (each: f64) = \"#{name} #{count} #{each}\"

let half (x: f64) = x / 2.0

let main () =
  let xs = [1u32, 2]
  print (price \"a\" 3 (half 4.0))
  print (price \"b\" (xs.len |> u32.truncate_from) 2.0)
  print (xs.map (fun x -> x + 1)).len
";
    assert_taken_out(
        program,
        &[
            ("(half 4.0)", "half 4.0"),
            ("price \"b\"", "price true \"b\""),
            ("price \"b\"", "price \"b\" true"),
            ("2.0)\n  print (xs", "2.0 'c')\n  print (xs"),
            ("x + 1)", "x + 1) 3"),
        ],
    );
}

#[test]
fn a_misspelt_name_in_a_use_line() {
    let program = "\
use Nozomi.Heap
use Nozomi.Json.Value

let is_null (v: Value) = match v with | .Null -> true | _ -> false

let main () =
  let heap: Heap<u32> = Heap.new
  print \"#{heap.len} #{is_null .Null}\"
";
    assert_taken_out(
        program,
        &[("Nozomi.Heap", "Nozomi.Haep"), ("Nozomi.Heap", "Noozmi.Heap"), ("Json.Value", "Json.Vlaue")],
    );
}

#[test]
fn a_misspelt_trait_or_case() {
    let program = "\
use Nozomi.Json

trait HasArea
  val area : &self -> f64

enum Shape deriving Clone
  | Square { side: f64 }
  | Circle { radius: f64 }

impl HasArea for Shape
  let area &self = match self with
    | Square { side } -> side * side
    | Circle { radius } -> radius * radius

impl Display for Shape
  let fmt &self = \"a shape\"

let shown<T: HasArea> (shape: &T) = shape.area

let half (n: u32) : Result<u32, String> =
  if n % 2 == 0 then Ok (n / 2) else Err \"odd\"

let larger (n: u32) : u32? =
  if n > 2 then Some n else None

let is_null (v: Json.Value) = match v with | .Null -> true | _ -> false

let main () =
  let count = Atomic.new 1u32
  let words = [\" a\"].map String.upper
  print \"#{shown &(Shape.Square { side: 2.0 })} #{Shape.Circle { radius: 1.0 }}\"
  print \"#{half 2:?} #{larger 3:?} #{words.len} #{is_null .Null} #{count.load .Relaxed}\"
";
    assert_taken_out(
        program,
        &[
            ("deriving Clone", "deriving Clnoe"),
            ("impl HasArea", "impl HasAera"),
            ("impl Display", "impl Dispaly"),
            ("<T: HasArea>", "<T: HasAera>"),
            ("shape.area", "shape.arae"),
            ("Ok (n", "Okk (n"),
            ("Err ", "Er "),
            ("Some n", "Sme n"),
            ("else None", "else Nne"),
            ("(v: Json.Value)", "(v: Jsno.Value)"),
            (".Relaxed", ".Realxed"),
            ("String.upper", "String.uppre"),
            ("Shape.Square {", "Shape.Sqaure {"),
        ],
    );
}

#[test]
fn a_missing_try() {
    let program = "\
let count (text: &String) : Result<u32, String> =
  if text.is_empty then Err \"empty\" else Ok 3

let list () : Result<Vector<u32>, String> = Ok [1, 2]

let twice (n: u32) = n * 2

let main () : Result<(), String> =
  let first: u32 = try count \"a\"
  let sum = first + (try count \"b\")
  print (twice (try count \"c\"))
  print sum
  Ok ()
";
    assert_taken_out(
        program,
        &[("= try count", "= count"), ("(try count \"b\")", "count \"b\""), ("(try count \"c\")", "(count \"c\")")],
    );
    let of = "let list () : Result<Vector<u32>, String> = Ok [1]\nlet some () : u32? = Some 1\n";
    let help = |line: &str| first_help(of, line).0.unwrap();
    let by_try = "it may be an `Err`: `try` takes the value out, or returns the `Err`";
    assert_eq!(help("print list.len"), by_try);
    assert_eq!(help("\n  for x in list\n    print x"), by_try);
    // It has no Option to give back.
    let by_hand = "it may be `None`: take the value out with `if let Some v = x then …` or `x.unwrap_or other`";
    assert_eq!(help("print (some + 1)"), by_hand);
    // The next line of the input is a text, or nothing.
    let text = "\n  let name = Io.read_line\n  print \"Hi #{name}\"";
    assert!(help(text).contains("or `x.unwrap_or \"\"`, or ask for debug output"), "{}", help(text));
    assert!(help("print \"#{some}\"").contains("or `x.unwrap_or other`, or ask for debug output"));
    // The function that `try` would leave is the `fun`.
    let of_fun = "it may be an `Err`: take the value out with `match x with …` or `x.unwrap_or other`";
    assert_eq!(help("print ([1u8].map (fun _ -> list.len)).len"), of_fun);
}

#[test]
fn a_name_has_the_type_that_is_written() {
    let program = |line: &str| format!("let some () : u32? = Some 1\n\nlet main () =\n  {line}\n  print (n + 1)\n");
    let count = |line: &str| errors_of(&program(line)).map_or(0, |(errors, _)| errors.len());
    assert_eq!(count("let n: u32 = some.unwrap_or 2"), 0);
    assert_eq!(count("let n: u32 = some"), 1);
    assert_eq!(count("let n: u32 = \"1\""), 1);
    let constant = "const N: u32 = \"1\"\n\nlet main () = print (N + 1)\n";
    assert_eq!(errors_of(constant).map_or(0, |(errors, _)| errors.len()), 1);
}

/// `try Some m` would only hide the mistake before it.
#[test]
fn a_value_made_here_is_not_taken_out() {
    let program = |value: &str| format!("let held (m: u32?) : u32? = {value}\n\nlet main () = print 1u8\n");
    let help = errors_of(&program("Some m")).unwrap().0[0].help.clone();
    assert_eq!(help.unwrap(), "the `u32?` itself is wanted here: leave out the `Some`");
    assert_eq!(repaired(&program("Some m")), program("m"));
}

#[test]
fn what_stands_for_a_call_is_said_once() {
    let count = |line: &str| {
        let text = format!("let half (x: f64) = x / 2.0\nlet some () : u32? = Some 1\nlet main () = print ({line})\n");
        errors_of(&text).unwrap_or_else(|| panic!("{line} is right")).0.len()
    };
    assert_eq!(count("half + 1.0"), 1);
    assert_eq!(count("some + 1"), 1);
}

/// A `main` without a written type can fail as soon as a `try` is in it. So the first one is offered.
#[test]
fn the_first_try_of_a_main_is_offered() {
    let known = "let save (n: u32) : Result<(), String> = if n == 0 then Err \"no\" else Ok ()\n\n\
                 let list () : Result<Vector<u32>, String> = Ok [1]\n";
    let main = |body: &str| format!("{known}\nlet main () =\n{body}  print 1u8\n");
    let help = |body: &str| errors_of(&main(body)).unwrap().0[0].help.clone().unwrap();

    let (wrong, right) = ("  let xs = list\n  print xs.len\n", "  let xs = try list\n  print xs.len\n");
    assert_eq!(help(wrong), "it may be an `Err`: write `try` where `xs` gets its value");
    assert_eq!(repaired(&main(wrong)), main(right));
    assert!(errors_of(&main(right)).is_none());

    assert_eq!(help("  save 1\n"), "it may be an `Err`: `try` returns it, and `_ = …` ignores it");
    assert_eq!(repaired(&main("  save 1\n")), main("  try save 1\n"));
    assert!(errors_of(&main("  try save 1\n")).is_none());

    // This function gives a number, so no `try` can leave it.
    let other = "  print other\n\nlet other () : u8 =\n  save 1\n  4\n\nlet last () =\n";
    assert_eq!(help(other), "use it, or throw it away with `_ = …`");
    assert_eq!(repaired(&main(other)), main(&other.replace("  save 1", "  _ = save 1")));
}

/// A `main` without a written type ends with any error, also with one that it makes.
#[test]
fn a_main_passes_on_every_error() {
    let main = |body: &str| {
        format!(
            "enum Bad\n  | Empty\n\nlet check (text: &String) : Result<(), Bad> = if text.is_empty then Err .Empty else Ok ()\n\n\
             let main () =\n{body}\n"
        )
    };
    let errors = |body: &str| errors_of(&main(body)).map_or(vec![], |(errors, _)| errors);

    for body in [
        "  try check \"a\"\n  print (try Fs.read \"a\").len",
        "  let text = try Fs.read \"a\"\n  fail Bad.Empty if text.is_empty\n  fail \"short\" if text.len < 3",
        "  fail Bad.Empty if Env.args.is_empty\n  let n: u32 = try \"1\".parse\n  print n",
        "  let text = try Fs.read \"a\" else Bad.Empty\n  try Fs.write \"b\" text",
    ] {
        assert!(errors(body).is_empty(), "{body}: {:?}", errors(body));
    }

    // The Result on the last line is the one that `main` gives, and a `try` makes it one of any kind.
    let body = "  fail Bad.Empty if Env.args.is_empty\n  Fs.write \"b\" \"c\"";
    let told = errors(body);
    assert_eq!(told[0].message, "the error of this function is `Io.Error`, and this is `Bad`");
    assert_eq!(told[0].help.as_deref(), Some("with a `try` before its last line, `main` can end with any error"));
    assert_eq!(repaired(&main(body)), main(&body.replace("  Fs.write", "  try Fs.write")));
}

/// What comes out of a value with an unknown type has no error of its own.
#[test]
fn an_unknown_type_is_told_once() {
    let count = |text: &str| errors_of(text).map_or(0, |(errors, _)| errors.len());
    assert_eq!(count("let main () =\n  let x = nothing.here\n  for y in x\n    print (y.a + y.b)\n"), 1);
    assert_eq!(count("let main () =\n  let f = fun x -> x.size + x.other\n  print 1u8\n"), 1);
    assert_eq!(count("let main () =\n  let f = fun x -> x.size\n  let g = fun y -> y.size\n  print 1u8\n"), 2);
}

/// In `(a + b) / 2` the 2 is what needs a point, and not what stands before it.
#[test]
fn a_number_beside_floats_gets_its_point() {
    let text = |line: &str| format!("let main () =\n  let (a, b) = (1.5, 2.5)\n  {line}\n");
    let wrong = "print ((a + b) / 2)";
    let (errors, sources) = errors_of(&text(wrong)).unwrap();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(
        (&errors[0].message[..], sources.text(&errors[0].span)),
        ("expected a number with a point, found a whole number", "2")
    );
    assert_eq!(repaired(&text(wrong)), text("print ((a + b) / 2.0)"));
    // A range counts, and its number stays whole.
    let (errors, _) = errors_of(&text("for i in 0..3\n    print (a * i)")).unwrap();
    assert!(errors.iter().all(|e| e.fix.as_ref().is_none_or(|f| f.edits.iter().all(|e| !e.new.contains('.')))));
}

/// `split` gives any number of parts, and a tuple has as many as are written.
#[test]
fn a_vector_is_no_tuple() {
    let help = |line: &str| first_help("", &format!("\n  let line = \"a=1\"\n  {line}")).0.unwrap();
    assert_eq!(
        help("let (a, b) = line.split \"=\"\n  print \"#{a} #{b}\""),
        "take it apart with `let [a, b] = … else …`. For a text, `split_once` gives a pair, as an Option"
    );
    assert_eq!(
        help("let (a, b, c) = [1u8, 2, 3]\n  print \"#{a} #{b} #{c}\""),
        "take it apart with `let [a, b, c] = … else …`"
    );
}

/// `people.map .age |> .sum / 2` divides the step.
#[test]
fn steps_before_an_operator_need_parentheses() {
    let program = "let main () =\n  let ages = [3i64, 5]\n  print ((ages.map (_ + 1) |> .sum) / 2)\n";
    let mistakes = [
        ("((ages.map (_ + 1) |> .sum) / 2)", "(ages.map (_ + 1) |> .sum / 2)"),
        ("((ages.map (_ + 1) |> .sum) - 2)", "(ages.map (_ + 1) |> .sum - 2)"),
        ("((ages.map (_ + 1) |> .sum) * 2 + 1)", "(ages.map (_ + 1) |> .sum * 2 + 1)"),
    ];

    for (right, wrong) in mistakes {
        let program = program.replace("((ages.map (_ + 1) |> .sum) / 2)", right);
        assert_taken_out(&program, &[(right, wrong)]);
        assert_eq!(errors_of(&program.replace(right, wrong)).unwrap().0.len(), 1);
    }

    // Each edit is for its own steps.
    let two = "let main () =\n  let a = [1u32, 2]\n  print (a.skip 1 |> .count + a.skip 2 |> .count + 1)\n";
    let (errors, sources) = errors_of(two).unwrap();
    let marked = errors.iter().map(|e| {
        let edits = &e.fix.as_ref().unwrap().edits;
        sources.text(&(edits[0].span.start..edits[1].span.end)).to_string()
    });
    assert_eq!(marked.collect::<Vec<_>>(), ["a.skip 1 |> .count", "a.skip 2 |> .count"]);

    // The `-1` is meant as an argument here.
    let argument = "let main () = print (Some 3i32 |> .unwrap_or (-1))\n";
    assert_taken_out(argument, &[("(-1)", "-1")]);
}

/// A `Json.Value` is wanted, and there is a text.
#[test]
fn a_value_gets_the_variant_that_holds_it() {
    let program = "\
enum Value
  | Nothing
  | Text String
  | Number f64
  | Many Vector<Value>

let show (v: Value) = match v with
  | .Nothing | .Many _ -> print \"?\"
  | .Text s -> print s
  | .Number n -> print n

let main () =
  let first: Value = .Text \"tea\"
  show first
  show (.Number 1.5)
  show (.Many [])
  show .Nothing
";
    assert_taken_out(program, &[("= .Text \"tea\"", "= \"tea\""), ("(.Number 1.5)", "1.5")]);

    // Two hold a text, so nobody knows which one is meant.
    let two = program.replace("  | Number f64", "  | Name String\n  | Number f64");
    let two = two.replace(".Nothing | .Many _", ".Nothing | .Many _ | .Name _").replace("= .Text \"tea\"", "= \"tea\"");
    let (errors, _) = errors_of(&two).unwrap();
    assert!(errors[0].help.is_none() && errors[0].fix.is_none(), "{errors:?}");
}

/// `&mut u32?` is an Option with a borrow in it.
#[test]
fn a_borrow_of_an_option_needs_parentheses() {
    let program = "\
let clear (slot: &mut (u32?)) =
  *slot = None

let main () =
  let mut x = Some 3u32
  clear &mut x
  print \"#{x:?}\"
";
    assert!(errors_of(program).is_none());
    let wrong = program.replace("&mut (u32?)", "&mut u32?").replace("*slot = None", "_ = slot.take");
    let (errors, _) = errors_of(&wrong).unwrap();
    let says = "`&mut u32?` is an Option with a borrow in it: a borrow of an Option is a `&mut (u32?)`";
    assert!(!errors.is_empty());

    for e in errors {
        assert!(e.help.as_ref().is_some_and(|help| help.starts_with(says)) && e.fix.is_none(), "{e:?}");
    }
}

#[test]
fn a_loop_uses_up_what_has_a_next() {
    let program = "\
struct Count
  left: u32

impl Iterator for Count
  type Item = u32
  let next &mut self =
    return None if self.left == 0
    self.left -= 1
    Some self.left

let main () =
  let count = Count { left: 3 }
  for x in move count
    print x
";
    assert_taken_out(program, &[("in move count", "in count")]);
}

/// The word that looks alike gives nothing, so it isn't what was meant.
#[test]
fn a_sorted_copy_is_made_first() {
    let of = "let mut ages: Map<String, u32> = Map.new\n  ages[\"ann\"] = 3\n  let names = [\"bob\", \"ann\"]";
    let main = |line: &str| format!("let main () =\n  {of}\n  {line}\n");
    let first = |line: &str| {
        let (mut errors, _) = errors_of(&main(line)).unwrap();
        (errors[0].help.take().unwrap(), errors[0].fix.take())
    };
    let cases = [
        (
            "print (names.sorted_by .len |> .len)",
            "sort a copy: `let mut sorted = xs.clone`, and then `sorted.sort_by f`",
        ),
        (
            "print (ages.sorted_by .1 |> .len)",
            "sort its pairs: `let mut pairs = map.to_vector`, and then `pairs.sort_by (fun pair -> pair.1)`",
        ),
        (
            "print (ages.filter (fun (_, age) -> age > 2) |> .len)",
            "`.to_vector` gives its pairs: `map.to_vector.filter (fun (key, value) -> …)`",
        ),
    ];

    for (line, help) in cases {
        let (said, fix) = first(line);
        assert_eq!(said, help);
        assert!(fix.is_none(), "{fix:?}");
    }

    let right = "let mut sorted = names.clone\n  sorted.sort_by .len\n  let mut pairs = ages.to_vector\n  \
                 pairs.sort_by (fun pair -> pair.1)\n  let old = ages.to_vector.filter (fun (_, age) -> age > 2)\n  \
                 print \"#{sorted:?} #{pairs:?} #{old:?}\"";
    let wrong = errors_of(&main(right)).map(|(errors, _)| errors);
    assert!(wrong.is_none(), "{wrong:?}");
}

/// Without a name that is near, the help says what there is.
#[test]
fn what_there_is_follows_an_unknown_name() {
    let of = "struct Cup\n  size: u32\n  color: String\n\nimpl Cup\n  let show &self = print self.color\n\nstruct One\n  size: u32\n\n\
              let main () =\n  let cup = Cup { size: 1, color: \"red\" }\n  let one = One { size: 2 }\n  \
              print \"#{cup.size} #{cup.color} #{one.size}\"\n  cup.show\n";
    let help = |line: &str| errors_of(&format!("{of}  {line}\n")).unwrap().0[0].help.clone().unwrap();
    assert_eq!(help("print cup.weight_in_grams"), "it has `size`, `color` and `show`");
    assert_eq!(help("print one.weight_in_grams"), "it has `size`");
    assert_eq!(help("print (one.size.weight_in_grams)"), "`nozomi guide Integer` shows what it has");
    assert_eq!(help("print ([1u32].weight_in_grams)"), "`nozomi guide Vector` shows what it has");
    assert_eq!(help("print (Fs.weight_in_grams \"a\")"), "`nozomi guide Fs` shows what it has");
}

#[test]
fn the_type_for_try_is_what_the_function_gives() {
    let text = "\
enum Bad
  | Empty

let check (n: u32) : Result<(), Bad> =
  fail .Empty if n == 0

let read (text: &String) =
  let n: u32 = try text.parse
  try check n
  Ok n

let main () = print (try read \"3\")
";
    let help = errors_of(text).unwrap().0[0].help.clone().unwrap();
    assert!(help.contains("`: Result<u32, Error>`"), "{help}");
}

#[test]
fn a_derive_of_serde_says_what_it_needs() {
    let (errors, _) = errors_of("struct Cup deriving Serialize\n  size: u32\n\nlet main () = ()\n").unwrap();
    let help =
        "the crate `serde` has it: `nozomi add serde --features derive`, and then `deriving Rust.serde.Serialize`";
    assert_eq!(errors[0].help.as_deref(), Some(help));
    assert!(errors[0].fix.is_some());
}

/// The mistake is at the `let`, and its uses further down show it.
#[test]
fn a_name_for_nothing_leads_to_the_let() {
    let main = |line: &str| format!("let main () =\n  let mut xs = [3u32, 1, 2]\n  {line}\n");

    for line in ["print s[0]", "print s.len", "for x in s\n    print x", "print s.len\n  print s[0]"] {
        let (errors, _) = errors_of(&main(&format!("let s = xs.sort\n  {line}"))).unwrap();
        assert_eq!(errors.len(), 1, "{line}");
        let e = &errors[0];
        assert_eq!(e.notes[0].1, "this changes something and gives nothing, so `s` is only a `()`", "{line}");
        let help = "`.sorted` gives a new list, and `.sort` changes the one that is there";
        assert_eq!(e.help.as_deref(), Some(help), "{line}");
        assert!(e.fix.is_some(), "{line}");
    }

    let help = |line: &str| errors_of(&main(line)).unwrap().0[0].help.clone().unwrap();
    assert_eq!(
        help("let s = xs.sort_by (fun x -> x % 3)\n  print s.len"),
        "sort a copy: `let mut s = xs.clone`, and then `s.sort_by …`"
    );
    assert_eq!(help("let s = xs.push 4\n  print s.len"), "leave out the `let s =`");
    let right = "let s = xs.sorted\n  print \"#{s[0]} #{s.len} #{xs.len}\"";
    assert_eq!(repaired(&main(&right.replace("sorted", "sort"))), main(right));
    assert!(errors_of(&main(right)).is_none());
}

/// The errors of a program, and for each one the lines that its notes lead to, with what they say.
fn led_to(path: &str) -> Vec<(usize, Vec<String>)> {
    let path = format!("{}/../../tests/{path}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap();
    let Err(BuildError::Program(errors, sources)) = check(&path, &text) else { panic!("{path} has errors") };
    let note = |(at, note): &(_, String)| {
        let place = sources.place(at);
        let place = place.rsplit(['/', '\\']).next().unwrap();
        let line = place.rsplit_once(':').unwrap().0;
        format!("{line}: {note}")
    };
    errors.iter().map(|e| (sources.position(e.span.start).0, e.notes.iter().map(note).collect())).collect()
}

/// Nobody has to write how a function takes what it gets, and so the error is at the caller.
#[test]
fn an_error_leads_to_the_body_that_causes_it() {
    let led = led_to("ownership-errors/taken_by_a_body/main.nz");
    let notes = ["main.nz:6: `item` is borrowed from here", "view.nz:5: `title` takes `item`, because of this"];
    assert_eq!(led, [(7, notes.map(String::from).to_vec())]);

    let kept: Vec<_> =
        led_to("ownership-errors/kept_by_a_body/main.nz").into_iter().map(|e| e.1[1..].to_vec()).collect();
    let add = "store.nz:2: `add` takes `item`, because of this";
    assert_eq!(kept, [vec![add], vec!["store.nz:6: `add_twice` takes `item`, because of this", add]]);

    let needed: Vec<_> = led_to("ownership-errors/needed_by_a_body.nz").into_iter().map(|e| e.1).collect();
    let show = "needed_by_a_body.nz:7: `show` takes `item`, because of this";
    assert_eq!(needed[0][1], "needed_by_a_body.nz:4: `title` takes `item`, because of this");
    assert_eq!(needed[1], ["needed_by_a_body.nz:13: `show_twice` takes `item`, because of this", show]);
    // Its type says that it takes a value.
    assert_eq!(needed[2], [""; 0]);
    assert_eq!(needed[3], [show]);
}

#[test]
fn a_missing_mut_leads_to_the_change() {
    let program = "\
let empty names = names.clear

let forget (names: &Vector<String>) = empty names

let main () =
  let mut all = [\"a\"]
  empty all
  forget &all
";
    let (errors, sources) = errors_of(program).unwrap();
    let led =
        errors.iter().map(|e| (e.code, e.notes.iter().map(|n| (sources.position(n.0.start).0, &n.1[..])).collect()));
    let led: Vec<(_, Vec<_>)> = led.collect();
    let empty = vec![(1, "`empty` changes `names`, because of this")];
    let changed = [("not-mutable", empty.clone()), ("missing-mut-borrow", empty)];
    assert_eq!(led, changed);
}

/// The same for the type of what it gives.
#[test]
fn a_wrong_type_leads_to_the_value_in_the_body() {
    let led = led_to("type-errors/given_by_a_body.nz").into_iter().map(|e| e.1);
    let of = |line: u32, function: &str, ty: &str| {
        format!("given_by_a_body.nz:{line}: `{function}` gives a `{ty}`, because of this")
    };
    let expected = [
        vec![of(12, "area", "u32?")],
        vec![of(9, "doubled", "f64?"), of(6, "cost", "f64?")],
        vec![of(15, "kind", "String?")],
        vec![of(17, "only", "u32?")],
        vec![of(6, "cost", "f64?")],
        vec![],
    ];
    assert_eq!(led.collect::<Vec<_>>(), expected);
}

#[test]
fn a_comma_is_missing_between_two_fields() {
    let program = "\
enum Fault deriving Debug
  | Missing { name: String, count: u32 }
  | Late {
      name: String,
      // How long it has taken.
      days: u32,
      cost: u32
    }

struct Tea deriving Debug
  name: String
  cups: u32

let days (fault: &Fault) : u32 =
  match fault with
    | .Missing { name: _, count } -> count
    | .Late { days, cost, name: _ } -> days * cost

let main () =
  let mint = Tea { name: \"mint\", cups: 3 }
  let more = { mint with name: \"oolong\", cups: 4 }
  let fault = Fault.Missing { name: more.name.clone, count: 3 }
  print \"#{more:?} #{days &fault}\"
  print (days &(.Late { name: \"x\", days: 2, cost: 1 }))
";
    assert_taken_out(
        program,
        &[
            ("String, count", "String count"),
            ("String,\n", "String\n"),
            ("u32,\n", "u32\n"),
            ("_, count", "_ count"),
            ("days, cost", "days cost"),
            ("\"mint\", cups", "\"mint\" cups"),
            ("\"oolong\", cups", "\"oolong\" cups"),
            ("clone, count", "clone count"),
            ("2, cost", "2 cost"),
        ],
    );
}
