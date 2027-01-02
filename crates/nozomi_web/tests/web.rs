//! What a page gets, from a program on this system.

use nozomi_compiler::json::{parse, quoted, Json};
use nozomi_web::{Page, Stream};
use std::cell::RefCell;

thread_local!(static WRITTEN: RefCell<Vec<(Stream, String)>> = const { RefCell::new(Vec::new()) });

fn page(max_depth: usize) -> Page {
    let write = |stream, text: &str| WRITTEN.with_borrow_mut(|all| all.push((stream, text.to_string())));
    Page { write, clock: || 42_000_000, unix_millis: || 1_700_000_000_123, max_depth }
}

/// The result of a program, what it printed, and its errors.
fn run_with(source: &str, args: &str, input: &str, max_depth: usize) -> (Json, String, String) {
    WRITTEN.take();
    let request = format!("{{\"source\": {}, \"args\": {args}, \"input\": {}}}", quoted(source), quoted(input));
    let result = parse(&nozomi_web::run(&request, &page(max_depth))).unwrap();
    let written = WRITTEN.take();
    let of = |stream| written.iter().filter(|w| w.0 == stream).map(|w| w.1.as_str()).collect::<String>();
    (result, of(Stream::Out), of(Stream::Errors))
}

fn run(source: &str) -> (Json, String, String) {
    run_with(source, "[]", "", Page::MAX_DEPTH)
}

fn json(text: &str) -> Json {
    parse(text).unwrap_or_else(|| panic!("not JSON: {text}"))
}

fn check(source: &str) -> Json {
    json(&nozomi_web::check(source))
}

fn string<'a>(of: &'a Json, field: &str) -> &'a str {
    of.get(field).and_then(Json::str).unwrap_or_else(|| panic!("no `{field}` in {of:?}"))
}

/// The part of `source` that a place is about, as JavaScript takes it.
fn at(source: &str, of: &Json) -> String {
    let units: Vec<u16> = source.encode_utf16().collect();
    let [start, end] = of.get("at").unwrap().items() else { panic!("no place: {of:?}") };
    String::from_utf16(&units[start.usize().unwrap()..end.usize().unwrap()]).unwrap()
}

const MOVED: &str = "\
let take (names: Vector<String>) = print \"#{names.len} 望み 🎌\"

let main () =
  let all = [\"望み\", \"🎌\"]
  take all
  print \"#{all.len}\"
";

#[test]
fn a_move_is_explained_with_a_change() {
    let result = check(MOVED);
    assert_eq!(result.get("needs_build"), Some(&Json::Null));
    let [e] = result.get("diagnostics").unwrap().items() else { panic!("{result:?}") };
    assert_eq!((string(e, "code"), string(e, "level")), ("use-after-move", "error"));
    assert_eq!(at(MOVED, e), "all");
    let [label] = e.get("labels").unwrap().items() else { panic!("{e:?}") };
    assert_eq!((at(MOVED, label).as_str(), string(label, "text")), ("all", "it was moved here"));
    assert!(string(e, "help").contains("`&`"), "{}", string(e, "help"));

    let [suggestion] = e.get("suggestions").unwrap().items() else { panic!("{e:?}") };
    assert_eq!(suggestion.get("is_safe"), Some(&Json::Bool(false)));
    let edits = suggestion.get("edits").unwrap().items();
    let changed = changed(MOVED, edits);
    assert!(changed.contains("(names: &Vector<String>)"), "{changed}");
    assert_eq!(check(&changed).get("diagnostics").unwrap().items(), &[]);

    let text = string(e, "text");
    assert!(text.starts_with("error[use-after-move]: "), "{text}");
    assert!(text.contains("--> main.nz:6:12\n") && text.contains("1 + let take (names: &Vector<String>) ="), "{text}");
    assert!(text.ends_with("= run `nozomi explain use-after-move` to learn more\n"), "{text}");
}

/// The text after the edits, with places in UTF-16 units.
fn changed(source: &str, edits: &[Json]) -> String {
    let mut units: Vec<u16> = source.encode_utf16().collect();

    for edit in edits.iter().rev() {
        let [start, end] = edit.get("at").unwrap().items() else { panic!("{edit:?}") };
        units.splice(start.usize().unwrap()..end.usize().unwrap(), string(edit, "text").encode_utf16());
    }

    String::from_utf16(&units).unwrap()
}

#[test]
fn warnings_come_in_order_and_can_be_safe_to_fix() {
    let source = "let main () =\n  let mut a = \"🎌\"\n  print a\n  let b: u32 = 1\n";
    let result = check(source);
    let found: Vec<_> = result.get("diagnostics").unwrap().items().iter().collect();
    let codes: Vec<_> = found.iter().map(|w| (string(w, "level"), string(w, "code"))).collect();
    assert_eq!(codes, [("warning", "unused-mut"), ("warning", "unused-variable")]);
    let [suggestion] = found[0].get("suggestions").unwrap().items() else { panic!("{found:?}") };
    assert_eq!(suggestion.get("is_safe"), Some(&Json::Bool(true)));
    assert!(changed(source, suggestion.get("edits").unwrap().items()).contains("  let a = \"🎌\"\n"));
    assert!(string(found[0], "text").contains("run `nozomi fix` to apply this, or"));
}

#[test]
fn check_says_what_only_a_build_can_run() {
    let needs = |source: &str| {
        let result = check(source);
        assert_eq!(result.get("diagnostics").unwrap().items(), &[]);
        result.get("needs_build").unwrap().clone()
    };
    let word = |word: &str| Json::Str(word.to_string());
    assert_eq!(needs("let main () = print \"1\""), Json::Null);
    assert_eq!(needs("let twice (n: u32) = n * 2\n"), Json::Null);
    assert_eq!(needs("use Rust.rand\n\nlet main () = print \"1\"\n"), word("crates"));
    assert_eq!(needs("let main () = print (Rust.regex.escape \"a.b\")"), word("crates"));
    assert_eq!(needs("let main () = print \"#{Rust.std.cmp.max 1 2}\""), word("crates"));
    assert_eq!(needs("// Rust.regex\nlet main () = print \"Rust.regex\""), Json::Null);
    let sleeps = "let async main () =\n  let done = await Time.sleep (millis 1)\n  print \"#{done:?}\"\n";
    assert_eq!(needs(sleeps), word("async"));
    assert_eq!(needs("let main () =\n  let c: Channel<u32> = Channel.new 3\n  print \"#{c.len}\""), Json::Null);
    assert_eq!(needs("let main () =\n  let l = try Net.listen \"127.0.0.1:0\"\n  print l.address"), word("async"));
    assert_eq!(needs("let main () = print \"#{Time.now.elapsed} #{millis 2}\""), Json::Null);
    assert_eq!(needs("let main () = print \"#{Task.cores > 0}\""), Json::Null);
    let own_names = "\
struct Task
  net_total: u32

impl Task
  let new () = Self { net_total: 1 }

let main () = print \"#{Task.new.net_total} #{Time.now.elapsed.as_secs > 0.0}\"
";
    assert_eq!(needs(own_names), Json::Null);
    let parallel = "let main () =\n  let n: u32 = 3\n  par for i in 0..n\n    print i\n";
    assert_eq!(needs(parallel), Json::Null);
    let entry = "let main () =\n  let mut m: Map<u8, u32> = Map.new\n  m[1] = 1\n  \
                 if let Some n = m.get_mut 1 then n += 1\n  print \"#{m:?}\"\n";
    assert_eq!(needs(entry), Json::Null);
    assert_eq!(run(entry).1, "{1: 2}\n");
    let chain = "let next (numbers: &Vector<u32>) (seen: &mut u32) : Lazy<u32> =\n  seen += 10\n  \
                 numbers.lazy.map fun n -> n + 1\n\nlet main () =\n  let mut seen = 1u32\n  \
                 print \"#{(next [1u32, 2] &mut seen).collect:?} #{seen}\"\n";
    assert_eq!(needs(chain), Json::Null);
    assert_eq!(run(chain).1, "[2, 3] 11\n");
    let mutex =
        "let main () =\n  let m: Mutex<u32> = Mutex.new 1\n  *m.lock.value += 1\n  print \"#{*m.lock.value}\"\n";
    assert_eq!(needs(mutex), Json::Null);
    assert_eq!(run(mutex).1, "2\n");
    let c = "extern \"c\" as LibC\n  val abs : i32 -> i32\n\nlet main () =\n  unsafe\n    print \"#{LibC.abs (-3)}\"\n";
    assert_eq!(needs(c), word("other"));

    for (source, why) in [("use Rust.rand\nlet main () = print 1", "crates"), (sleeps, "async"), (c, "other")] {
        assert_eq!(run(source).0, Json::Object(vec![("needs_build".into(), word(why))]));
    }

    // For its tests, only they count.
    let needs = |tests: &str| json(&nozomi_web::test(tests, &page(9))).get("needs_build").cloned();
    assert_eq!(needs("use Rust.rand\n\n#[test]\nlet adds () = assert (1u32 == 1)\n"), Some(word("crates")));
    assert_eq!(needs(&format!("{sleeps}\n#[test]\nlet adds () = assert (1u32 == 1)\n")), None);
    assert_eq!(needs("#[test]\nlet async sleeps () = await Time.sleep (millis 1)\n"), Some(word("async")));
    let inputs = "use Nozomi.Test\n\n#[test]\nlet same () =\n  Test.check fun gen ->\n    let n = gen.u32\n    \
                  assert (n == n)\n";
    assert_eq!(needs(inputs), Some(word("other")));

    assert_eq!(run(parallel).1, "0\n1\n2\n");
}

/// What a crate has isn't known, but the syntax is.
#[test]
fn a_program_with_crates_still_has_syntax_errors() {
    let result = check("use Rust.rand\n\nlet main () = (1\n");
    let [e] = result.get("diagnostics").unwrap().items() else { panic!("{result:?}") };
    assert_eq!(string(e, "code"), "syntax");
}

#[test]
fn format_writes_the_program_or_says_what_is_wrong() {
    let result = json(&nozomi_web::format("let main () =\n    print \"望み\""));
    assert_eq!(result, Json::Object(vec![("text".into(), Json::Str("let main () =\n  print \"望み\"".into()))]));
    let source = "// 🎌\nlet main () = (1\n";
    let result = json(&nozomi_web::format(source));
    let [e] = result.get("diagnostics").unwrap().items() else { panic!("{result:?}") };
    assert_eq!(string(e, "code"), "syntax");
}

#[test]
fn run_gives_the_exit_code_and_writes_to_the_page() {
    let source = "\
let main (name: String) ~(loud: bool = false) =
  eprint \"to #{name}\"
  let first = Io.read_line
  let rest = Io.read_all
  print \"#{first:?} #{rest:?} #{loud} #{Io.read_line:?}\"
  fail \"no more\" if loud
";
    let (result, out, errors) = run_with(source, r#"["望み"]"#, "a\r\nb\nc", 100);
    assert_eq!(result, json(r#"{"exit": 0}"#));
    assert_eq!((out.as_str(), errors.as_str()), ("Some \"a\" \"b\\nc\" false None\n", "to 望み\n"));

    let (result, _, errors) = run_with(source, r#"["x", "--loud"]"#, "", 100);
    assert_eq!((result, errors.as_str()), (json(r#"{"exit": 1}"#), "to x\nerror: no more\n"));
    let (result, _, errors) = run(source);
    assert_eq!((result, errors.as_str()), (json(r#"{"exit": 2}"#), "usage: main NAME [--loud]\n"));
}

#[test]
fn a_page_supplies_the_time() {
    let (.., out, _) = run("let main () = print \"#{Time.unix_secs} #{Time.unix_millis}\"\n");
    assert_eq!(out, "1700000000 1700000000123\n");
}

#[test]
fn run_says_where_a_program_stopped() {
    let source = "let main () =\n  let all: Vector<String> = [\"🎌\"]\n  print \"望み #{all[1 + 1]}\"\n";
    let (result, ..) = run(source);
    let stopped = result.get("stopped").unwrap();
    assert_eq!(string(stopped, "message"), "index 2 is out of bounds for length 1");
    assert_eq!(at(source, stopped), "1 + 1");
    assert!(string(stopped, "text").contains("--> main.nz:3:"), "{stopped:?}");
}

#[test]
fn run_starts_nothing_that_has_errors() {
    let (result, out, _) = run("let main () =\n  print \"a\"\n  print b\n");
    let [e] = result.get("diagnostics").unwrap().items() else { panic!("{result:?}") };
    assert_eq!((string(e, "code"), out.as_str()), ("unknown-name", ""));
    assert!(nozomi_web::run("not JSON", &page(1)).contains("{"));
}

#[test]
fn too_many_calls_are_an_error() {
    let source =
        "let down (n: u32) : u32 = if n == 0 then 0 else 1 + down (n - 1)\n\nlet main (n: u32) = print \"#{down n}\"\n";
    let depth = |n: usize, max| run_with(source, &format!("[\"{n}\"]"), "", max);
    assert_eq!(depth(150, 160).1, "150\n");
    let (result, ..) = depth(170, 160);
    let message = string(result.get("stopped").unwrap(), "message").to_string();
    assert!(message.starts_with("the call stack is too deep ("), "{message}");
    assert!(string(result.get("stopped").unwrap(), "text").contains("--> main.nz:1:"));
    assert_eq!(depth(170, 300).1, "170\n");

    // Each call takes more of the stack here, so fewer fit.
    let nested = "let down (n: u32) : u32 = if n == 0 then 0 else ".to_string()
        + &"(1 + ".repeat(30)
        + "down (n - 1)"
        + &")".repeat(30)
        + "\n\nlet main (n: u32) = print \"#{down n}\"\n";
    let calls = |n: usize| run_with(&nested, &format!("[\"{n}\"]"), "", 160).0;
    assert_eq!(calls(10), json(r#"{"exit": 0}"#));
    assert!(calls(50).get("stopped").is_some());

    // So does each through a function that the library calls.
    let inside = "\
let down (n: u32) : u32 =
  if n == 0 then return 0
  let one = [n - 1]
  one.lazy.filter (fun x -> x < 1000) |> .map (fun x -> down x + 1) |> .sum

let main (n: u32) = print \"#{down n}\"
";
    let calls = |n: usize| run_with(inside, &format!("[\"{n}\"]"), "", 160).0;
    assert_eq!(calls(50), json(r#"{"exit": 0}"#));
    assert!(calls(150).get("stopped").is_some());

    // And a `drop` that runs inside other steps.
    let ends = "\
struct Part
  name: u32

impl Drop for Part
  let drop &mut self =
    for i in 0u32..1
      if self.name > i then
        for k in 0u32..1
          if self.name > k then
            let text = \"#{(1 + (1 + (1 + (Part { name: self.name - 1 }).name)))}\"
            print text.len

let main (n: u32) =
  let part = Part { name: n }
  print \"built #{part.name}\"
";
    let calls = |n: usize| run_with(ends, &format!("[\"{n}\"]"), "", 160).0;
    assert_eq!(calls(20), json(r#"{"exit": 0}"#));
    assert!(calls(100).get("stopped").is_some());
}

#[test]
fn constants_are_worked_out() {
    let source = "const A = [1u32, 2].sum\nconst MOST: u32 = A + 1\n\nlet main () = print MOST\n";
    assert_eq!(check(source).get("diagnostics").unwrap().items(), &[]);
    assert_eq!(run(source).1, "4\n");
}

/// A browser has none of these, so this system isn't asked either.
#[test]
fn files_programs_and_the_environment_are_errors() {
    let source = r##"let show (what: String) (result: Result<String, Io.Error>) =
  match result with
    | Ok text -> print "#{what}: #{text}"
    | Err e -> print "#{what}: #{e}"

let main () =
  show "read" (Fs.read "Cargo.toml")
  show "folder" Env.current_dir
  show "run" (Process.read "ls" [])
  print "#{Fs.exists "Cargo.toml"} #{Env.get "PATH":?} #{Env.vars.len}"
"##;
    let (result, out, _) = run(source);
    assert_eq!(result, json(r#"{"exit": 0}"#), "{out}");
    let expected = "\
read: Cargo.toml: there are no files in a browser
folder: the current folder: there are no folders in a browser
run: cannot run `ls`: there are no other programs in a browser
false None 0
";
    assert_eq!(out, expected);
}

#[test]
fn time_and_random_numbers_work() {
    let source = "\
let main () =
  let start = Time.now
  let mut rng = Random.rng
  let n = rng.below 6u32
  print \"#{start.elapsed} #{n < 6}\"
";
    assert_eq!(run(source).1, "0ns true\n", "{:?}", run(source));
}

#[test]
fn test_runs_each_test() {
    let source = "\
/// Doubles it.
///
///     assert twice 2 == 4
let twice (n: u32) : u32 = n * 2

#[test]
let works () =
  print \"望み\"
  assert (twice 4 == 8)

#[test]
let breaks () = assert (twice 4 == 9)

let main () = print \"#{twice 1}\"
";
    let result = json(&nozomi_web::test(source, &page(100)));
    let tests = result.get("tests").unwrap().items();
    let is_ok: Vec<_> = tests.iter().map(|t| t.get("ok") == Some(&Json::Bool(true))).collect();
    assert_eq!(is_ok, [true, true, false], "{result:?}");
    assert_eq!((string(&tests[1], "name"), string(&tests[1], "output")), ("works", "望み\n"));
    assert_eq!(tests[1].get("stopped"), Some(&Json::Null));
    let stopped = tests[2].get("stopped").unwrap();
    assert_eq!(string(stopped, "message"), "this isn't true\n  left:  8\n  right: 9");
    assert_eq!(at(source, stopped), "(twice 4 == 9)");
    assert!(json(&nozomi_web::test("let main () = x", &page(1))).get("diagnostics").is_some());
}

/// Each token with its kind: `print:function`.
fn tokens(source: &str) -> Vec<String> {
    let result = json(&nozomi_web::tokens(source));
    let kinds = result.get("kinds").unwrap().items();
    let units: Vec<u16> = source.encode_utf16().collect();
    let mut last = 0;

    let token = |t: &Json| {
        let [start, end, kind] = t.items() else { panic!("{t:?}") };
        let (start, end) = (start.usize().unwrap(), end.usize().unwrap());
        assert!(last <= start && start < end, "{source:?}: {t:?} after {last}");
        last = end;
        let text = String::from_utf16(&units[start..end]).unwrap();
        let kind = kinds[kind.usize().unwrap()].str().unwrap();
        assert!(kind == "string" || text.trim() == text, "{source:?}: {text:?}");
        format!("{text}:{kind}")
    };
    result.get("tokens").unwrap().items().iter().map(token).collect()
}

fn assert_tokens(source: &str, expected: &str) {
    assert_eq!(tokens(source).join(" "), expected, "{source}");
}

#[test]
fn tokens_have_a_kind() {
    assert_tokens(
        "let add (a: u32) b = f a b // 望み",
        "let:keyword add:function (:punctuation a:variable ::punctuation u32:type ):punctuation b:variable \
         =:operator f:function a:variable b:variable // 望み:comment",
    );
    assert_tokens(
        "xs.map (fun x y -> x) |> .sum",
        "xs:variable .:punctuation map:function (:punctuation fun:keyword x:variable y:variable ->:operator \
         x:variable ):punctuation |>:operator .:punctuation sum:variable",
    );
    assert_tokens(
        "a.then b |> .match c",
        "a:variable .:punctuation then:function b:variable |>:operator .:punctuation match:function c:variable",
    );
    assert_tokens(
        "  | Some x -> g 0..n",
        "|:operator Some:type x:variable ->:operator g:function 0:number .:operator .:operator n:variable",
    );
    assert_tokens(
        "let xs: Vector<u8> = a < b",
        "let:keyword xs:variable ::punctuation Vector:type <:punctuation u8:type >:punctuation =:operator \
         a:variable <:operator b:variable",
    );
    assert_tokens(
        "#[test]\nval f : A -> A",
        "#:punctuation [:punctuation test:keyword ]:punctuation val:keyword f:function ::punctuation A:type \
         ->:operator A:type",
    );
}

#[test]
fn the_holes_of_a_text_have_tokens_of_their_own() {
    assert_tokens(
        r##""🎌\n#{f "a#{b}":>5}\u{41}""##,
        "\"🎌:string \\n:escape #{:punctuation f:function \"a:string #{:punctuation b:variable }:punctuation \
         \":string :>5:string }:punctuation \\u{41}:escape \":string",
    );
    assert_tokens(r##"r"\n#{a}" '\'' 'x'"##, r##"r"\n#{a}":string ':string \':escape ':string 'x':string"##);
}

#[test]
fn a_program_that_does_not_parse_has_tokens() {
    for source in [
        "\"",
        "\"#{",
        "\"#{a",
        "\"#{a\"",
        "\"\\",
        "\"\\u{",
        "'",
        "/*",
        "let",
        "~",
        "#[",
        "x.",
        "\"#{\"#{\"#{",
        ")",
        "\u{1f38c}",
        "b\"",
        "r\"",
        "\"\"\"a\"\"\"",
    ] {
        tokens(source);
    }

    // Any part of a real program, also one that starts or ends in a text.
    let source = include_str!("../../../examples/orders.nz");

    for (i, _) in source.char_indices().step_by(7) {
        tokens(&source[..i]);
        tokens(&source[i..]);
    }
}

/// A value can have a very long way to its last part. Nobody can look at the stack of a page, and
/// one that is full ends the page.
#[test]
fn a_value_in_a_value_in_a_value_is_no_crash() {
    let list = |use_it: &str| {
        format!(
            "\
enum List deriving Eq, Hash
  | End
  | Item u32 List

let main (n: u32) =
  let mut list = List.End
  for i in 0..n
    list = List.Item i list
{use_it}
  print \"done\"
"
        )
    };
    let run = |source: &str, n: usize| {
        let (result, out, _) = run_with(source, &format!("[\"{n}\"]"), "", 130);
        (result.get("stopped").map(|stopped| string(stopped, "message").to_string()), out)
    };

    // Freeing it, also where the program sees the end of each part, takes no more than a short one.
    assert_eq!(run(&list(""), 300_000), (None, "done\n".into()));
    let parts = "\
struct Part
  name: u32
  next: Option<Part>

impl Drop for Part
  let drop &mut self = if self.name < 2 then print \"end of #{self.name}\"

let main (n: u32) =
  let mut part = Part { name: 0, next: None }
  for i in 1..n
    part = Part { name: i, next: Some part }
  print \"built\"
";
    assert_eq!(run(parts, 300_000), (None, "built\nend of 1\nend of 0\n".into()));

    for use_it in [
        "  let text = \"#{list:?}\"",
        "  let other = list.clone",
        "  assert (list == &list)",
        "  let mut all = Map.new\n  all.insert list 1u32",
    ] {
        let source = list(use_it);
        assert_eq!(run(&source, 50), (None, "done\n".into()), "{use_it}");
        let (message, out) = run(&source, 100_000);
        let message = message.expect(use_it);
        assert!(message.starts_with("the call stack is too deep (this value"), "{use_it}: {message}");
        assert_eq!(out, "");
    }
}
