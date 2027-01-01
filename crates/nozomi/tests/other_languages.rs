//! Functions of other languages, in `check/other_languages.rs`.

use nozomi_compiler::disk::for_test;
use std::path::PathBuf;
use std::process::Command;

fn nozomi(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).output().expect("run nozomi");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (out.status.success(), text(&out.stdout), text(&out.stderr))
}

fn file(name: &str, text: &str) -> PathBuf {
    let path = for_test(&format!("other-languages-{name}")).join("main.nz");
    std::fs::write(&path, text).unwrap();
    path
}

/// Each line has a call that does the same as ours, and what it prints.
#[test]
fn fix_writes_our_function() {
    let calls = [
        ("print strlen(text)", "9"),
        ("print \"[#{strings.TrimSpace(text)}]\"", "[one two]"),
        ("print (strings.Contains text \"two\")", "true"),
        ("print strings.HasPrefix(text, \" one\")", "true"),
        ("print strings.Join(names, \"-\")", "b-a"),
        ("print (strings.Split \"a,b\" \",\").len", "2"),
        ("print strings.ReplaceAll(text, \" \", \"\")", "onetwo"),
        ("print \"-\".join(names)", "b-a"),
        ("print (\"-\".join(names) + \"!\")", "b-a!"),
        ("std::sort(xs.begin(), xs.end())\n  print \"#{xs:?}\"", "[1, 2, 3]"),
        ("std::reverse(xs.begin(), xs.end())\n  print \"#{xs:?}\"", "[3, 2, 1]"),
        ("print std::max(xs[0], 2)", "3"),
        ("print math.Sqrt(x)", "1.5"),
        ("print math.Pow(x + 1.0, 2.0)", "10.5625"),
        ("print (math.Pi > 3.0)", "true"),
        ("ages.set(\"Ana\", 3 + 4)\n  print ages.has(\"Ana\")", "true"),
        ("print ages.get(\"Ana\", 0)", "7"),
        ("print (ages.get(\"Ben\", 0) + 1)", "1"),
        ("print (strconv.Itoa(xs[0]) + \"!\")", "3!"),
        ("print (float64(xs[0]) / 2.0)", "1.5"),
        ("print (xs.includes(2) && text.startsWith(\" \"))", "true"),
        ("print os.path.exists(\"/nothing/here\")", "false"),
        ("sys.exit(0)\n  print 1", ""),
    ];

    let mut text = String::from(
        "\
let main () =
  let text = \" one two \"
  let mut xs = [3i64, 1, 2]
  let names = [\"b\", \"a\"]
  let mut ages: Map<String, i64> = Map.new
  let x = 2.25
",
    );
    calls.iter().for_each(|(call, _)| text += &format!("  {call}\n"));

    let path = file("same", &text);
    let (_, _, left) = nozomi(&["fix", path.to_str().unwrap()]);
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    let printed: Vec<&str> = calls.iter().map(|(_, out)| *out).filter(|out| !out.is_empty()).collect();
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert_eq!(out.lines().collect::<Vec<_>>(), printed, "{fixed}\n{left}\n{err}");
}

/// The names of a crate are whole by the time this is looked up.
#[test]
fn a_shared_value_of_rust_is_cloned_by_its_method() {
    let text = "\
use Rust.std.rc.Rc

let main () =
  let shared = Rc.new (String.from \"tea\")
  let other = Rc::clone(&shared)
  print \"#{other} #{Rc.strong_count &shared}\"
";
    let path = file("rc", text);
    let (is_good, out, err) = nozomi(&["fix", path.to_str().unwrap()]);
    let fixed = std::fs::read_to_string(&path).unwrap();
    assert!(is_good && fixed.contains("let other = shared.clone\n"), "{fixed}{out}{err}");
}

/// Where ours does something else for some input, the error says what, and `fix` changes nothing.
#[test]
fn a_function_that_differs_is_only_told() {
    let calls = [
        ("strings.ToUpper text", "`ß`"),
        ("strings.Index text \"a\"", "-1"),
        ("strings.Split text sep", "empty"),
        ("atoi text", "gives 0"),
        ("parseInt text", "NaN"),
        ("Math.round x", "-2.5"),
        ("math.sqrt x", "NaN"),
        ("math.floor x", "i64.truncate_from"),
        ("x.toFixed 1", "#{a:.2}"),
        ("random.randint 1 6", "Random.below"),
        ("ages.count text", "contains_key"),
        ("sys.argv", "Env.args"),
        ("text.split()", "a.words"),
        ("text.length", "bytes"),
        ("std::sort(fs.begin(), fs.end())", "total_cmp"),
    ];

    std::thread::scope(|all| {
        for (i, (call, help)) in calls.iter().enumerate() {
            all.spawn(move || {
                let text = format!(
                    "\
let main () =
  let text = \"a\"
  let sep = \"\"
  let x = 2.5
  let mut fs = [2.5, 1.5]
  let mut ages: Map<String, i64> = Map.new
  let y = {call}
"
                );
                let path = file(&format!("differs-{i}"), &text);
                let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
                assert!(err.contains(help), "{call}: {err}");
                let errors = err.lines().filter(|line| line.starts_with("error")).count();
                assert_eq!(errors, 1, "{call}: {err}");

                let name = call.split([' ', '(']).next().unwrap().replace("::", ".");
                let (is_good, ..) = nozomi(&["fix", path.to_str().unwrap()]);
                assert!(!is_good && std::fs::read_to_string(&path).unwrap().contains(&name), "{call}");
            });
        }
    });
}

/// A function of the program with such a name is that one.
#[test]
fn a_name_of_the_program_stays() {
    let text = "\
struct Strings
  sep: String

impl Strings
  let shout &self (text: &String) = \"#{text}#{self.sep}\"

let strlen (text: &String) = text.len + 1

let main () =
  let strings = Strings { sep: \"!\" }
  print (strings.shout \"a\")
  print (strlen \"a\")
";
    let path = file("own", text);
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert_eq!(out, "a!\n2\n", "{err}");
}

/// What a program prints once it is repaired. The loops are those of C, Go and TypeScript.
fn printed_after_fix(name: &str, body: &str) -> String {
    let path = file(name, &format!("let main () =\n{body}"));
    let (_, _, left) = nozomi(&["fix", path.to_str().unwrap()]);
    let (_, out, err) = nozomi(&["run", path.to_str().unwrap()]);
    assert!(!out.is_empty(), "{}\n{left}{err}", std::fs::read_to_string(&path).unwrap());
    out.replace('\n', " ")
}

#[test]
fn a_loop_with_another_condition_is_a_while() {
    let loops = [
        ("for (int d = 2; d * d <= 30; d++) {\n    print(d);\n  }", "2 3 4 5 "),
        ("for d := 2; d*d <= 30; d++ {\n    print(d)\n  }", "2 3 4 5 "),
        ("for (let d = 1; d < 50; d *= 3) {\n    // each one\n    print(d); // here\n  }", "1 3 9 27 "),
        ("for (int d = 1; d != 4; ++d) { print(d); }", "1 2 3 "),
        ("for (int d = 1; d != 4; ++d) print(d);", "1 2 3 "),
        ("for (int d = 1; d * d < 10; ++d)\n    print(d)\n  print 0i64", "1 2 3 0 "),
        ("for (int d = 3; d > 0; d--) {\n    print(d);\n  }", "3 2 1 "),
        ("for (int d = 1; d * d < 10; d++) {\n    if (d == 2) break;\n    print(d);\n  }", "1 "),
        ("for (let c = 0; c <= 10; c += 5) {\n    print(c);\n  }", "0 5 10 "),
        ("for (let c = 0; c < 10; c += 5) {\n    print(c);\n  }", "0 5 "),
        ("for (double x = 0; x < 1.5; x += 0.5) {\n    print(x);\n  }", "0.0 0.5 1.0 "),
        (
            "for (int a = 1; a * a < 5; a++) {\n    for (int b = a; b * b < 10; b += a) {\n      print(a * 10 + b);\n    }\n  }",
            "11 12 13 22 ",
        ),
        // The same name in the next loop is a new one.
        ("for (int d = 1; d * d < 5; d++) print(d);\n  for (int d = 7; d < 9; d++) print(d);", "1 2 7 8 "),
        // A range would count to what `n` was at first, or lose the `i`.
        ("let mut n = 5i64\n  for (int i = 0; i < n; i++) {\n    n -= 1;\n    print(i);\n  }", "0 1 2 "),
        ("let mut i = 0i64\n  for (i = 0; i < 5; i++) {\n    if (i == 3) break;\n  }\n  print(i);", "3 "),
        ("for (int i = 0; i < 6; i++) {\n    print(i);\n    i++;\n  }", "0 2 4 "),
        ("let mut xs = [1i64]\n  for (int i = 0; i < xs.len; i++) {\n    if (xs.len < 4) xs.push(7);\n    print(xs[i]);\n  }", "1 7 7 7 "),
    ];

    std::thread::scope(|all| {
        for (i, (body, printed)) in loops.iter().enumerate() {
            all.spawn(move || {
                assert_eq!(printed_after_fix(&format!("loop-{i}"), &format!("  {body}\n")), *printed, "{body}")
            });
        }
    });
}

/// These need someone who knows what is meant, so there are only words.
#[test]
fn a_loop_that_may_mean_something_else_is_only_told() {
    let loops = [
        ("for (int d = 1; d * d < 9; d++) {\n    if (d == 2) continue;\n    print(d);\n  }", "before each `continue`"),
        ("let d = 9i64\n  for (int d = 1; d * d < 9; d++) {\n    print 1\n  }\n  print d", "`while d * d < 9`"),
        ("for (int d = 9; d >= 0; d--) {\n    print(d);\n  }", "`for d in (0..=9).rev`"),
        ("for (int d = 9; d > 0; d -= 2) {\n    print(d);\n  }", "`while d > 0`"),
        ("for (int d = 1; d * d < 9; d++) {\n    int d = 5;\n    print(d);\n  }", "`while d * d < 9`"),
    ];

    for (i, (body, help)) in loops.iter().enumerate() {
        let path = file(&format!("told-{i}"), &format!("let main () =\n  {body}\n"));
        let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!is_good && err.contains(help) && text.contains("for (int"), "{body}: {err}\n{text}");
    }
}

/// Each does something else in the language that it is from than its edit would.
#[test]
fn what_would_print_something_else_is_only_told() {
    let fraction = "`f64.from a / f64.from b` gives a fraction";
    let programs = [
        ("grades = [4, 5]\naverage = sum(grades) / len(grades)\nprint(average)\n", fraction),
        ("grades = [4, 5, 3]\nprint(sum(grades) / 2)\n", fraction),
        ("let xs = [1i64, 2, 4]\nconsole.log(xs.length / 2);\n", fraction),
        ("let n = 7i64\nconsole.log(n / 2);\n", fraction),
        ("let n = 7i64\nprint(n, n / 2)\n", fraction),
        ("total = 7i64\nhalf = total / 2\nhalf += 1\nprint(half)\n", fraction),
        ("total = 7\ncount = total // 2\nprint(count)\n", "`//` starts a comment"),
        ("def half(n: int) -> int:\n    return n // 2\n\nprint(half(7))\n", "`//` starts a comment"),
        ("name = \"čaša\"\nprint(len(name))\n", "`a.len` counts bytes, and `a.chars.len` characters"),
        ("let half (n: u32) = n / 2\n\nprint half\n", "nothing calls this function"),
        ("int main() {\n  int mode = 010;\n  printf(\"%d\\n\", mode);\n}\n", "`0o10` is 8"),
        ("int main() {\n  char c = 'a';\n  printf(\"%d\\n\", c);\n}\n", "print \"#{name} is #{age}\""),
    ];

    for (i, (text, help)) in programs.iter().enumerate() {
        let path = file(&format!("else-{i}"), text);
        let path = path.to_str().unwrap();
        let (_, _, first) = nozomi(&["check", path]);
        let (is_good, _, _) = nozomi(&["fix", path]);
        let (_, _, err) = nozomi(&["check", path]);
        assert!(!is_good && (first + &err).contains(help), "{text}: {err}");
    }

    // A `/` of Go, a fraction already, and a comment that is none of Python's.
    for (name, body, printed) in [
        ("whole", "total := 7i64\n  fmt.Println(total / 2)", "3 "),
        ("fraction", "let x = 5.0\n  console.log(x / 2.0);", "2.5 "),
        ("comment", "let n = 2i64\n  m = n + 1 // one more\n  print m", "3 "),
    ] {
        assert_eq!(printed_after_fix(name, &format!("  {body}\n")), printed);
    }
}

/// Beside a float, a number without a point can only be a float. Each prints what it does in C.
#[test]
fn whole_numbers_beside_a_float_get_their_point() {
    for (i, (body, printed)) in [
        ("print (c * 9 / 5 + 32)", "68.0 "),
        ("print (2 * c + 3 * c - 1)", "99.0 "),
        ("print (1 - c / 8)", "-1.5 "),
        ("let mut total: f64 = 0\n  total += 3\n  total = total * 2\n  print total", "6.0 "),
        ("double total = 0;\n  total += 3;\n  print total", "3.0 "),
        ("let mut low = c\n  while low > 0\n    low -= 15\n  print low", "-10.0 "),
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(
            printed_after_fix(&format!("point-{i}"), &format!("  let c = 20.0\n  {body}\n")),
            *printed,
            "{body}"
        );
    }

    // That is `1 * c` in C and Go, and `1.8 * c` in Python and JavaScript.
    for body in ["print (9 / 5 * c + 32)", "print (c * (9 / 5))"] {
        let path = file("no-point", &format!("let main () =\n  let c = 20.0\n  {body}\n"));
        let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(!is_good && err.contains("`9 / 5` is a whole number here, as in C and Go"), "{body}: {err}");
    }
}

#[test]
fn a_loop_over_a_text_goes_over_its_characters() {
    for (i, (body, printed)) in [
        ("for c in text:\n    print(c)", "č a "),
        ("for (const c of text.trim()) {\n    console.log(c);\n  }", "č a "),
        ("for _, c := range text {\n    fmt.Println(c)\n  }", "č a "),
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(printed_after_fix(&format!("text-{i}"), &format!("  let text = \"ča\"\n  {body}\n")), *printed);
    }

    // The bytes in C++, and nobody knows what in the other one.
    for (body, help) in [
        ("for (char c : text) {\n    print c\n  }", "`for c in text.chars` for the characters of a text"),
        ("for line in text\n    print line", "loop over `.chars`, `.bytes`, `.lines` or `.words`"),
    ] {
        let path = file("no-text", &format!("let main () =\n  let text = \"ča\"\n  {body}\n"));
        let (is_good, _, err) = nozomi(&["fix", path.to_str().unwrap()]);
        assert!(!is_good && err.contains(help), "{body}: {err}");
    }
}

/// Nothing is written for these, and there is one error for each.
#[test]
fn what_stays_on_the_line_is_told() {
    let stays = "every `print` ends its line. What stays on the line is written with `Io.write_bytes \"#{n} \".bytes`";

    for (line, help) in [
        ("print(n, end=\" \")", stays),
        ("print!(\"{} \", n)", stays),
        ("printf(\"%d \", n)", stays),
        ("fmt.Print(n, \" \")", stays),
        ("process.stdout.write(\"#{n} \")", stays),
        ("std.cout << n << \" \"", stays),
        ("cout << \"n is \" << n << endl", "write `print \"#{a} and #{b}\"`, with all of the line in one text"),
        ("std.cerr << n << \"\\n\"", "write `eprint \"#{a} and #{b}\"`"),
    ] {
        let text = format!("let main () =\n  let n = 5i64\n  {line}\n");
        let path = file("line", &text);
        let (_, _, err) = nozomi(&["check", path.to_str().unwrap()]);
        assert!(err.contains(help) && err.contains("1 error\n"), "{line}: {err}");
        let (is_good, _, _) = nozomi(&["fix", path.to_str().unwrap()]);
        let fixed = std::fs::read_to_string(&path).unwrap();
        assert!(!is_good && !fixed.contains("print \"") && !fixed.contains("Io."), "{line}: {fixed}");
    }
}
