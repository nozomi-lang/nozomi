//! Every kind of line in every place where a line can stand: it counts there, or it is an error.
//! The linker once left out what it didn't expect in an `impl`, so a program lost it.

use nozomi_compiler::build::check;

const PLACES: [(&str, &str); 9] = [
    ("the top of a file", "@let main () = print one\n"),
    ("a script", "print \"a\"\n@print \"b\"\n"),
    ("a function", "let main () =\n@  print \"a\"\n"),
    ("a function in a function", "let main () =\n  let g (a: u32) =\n@@    print a\n  g 1\n"),
    ("an impl", "struct Cup\n  n: u32\nimpl Cup\n@  let size &self = self.n\nprint (Cup { n: 1 }).size\n"),
    (
        "the impl of a trait",
        "struct Cup\n  n: u32\ntrait Size\n  val size : &self -> u32\nimpl Size for Cup\n  let size &self = self.n\n@\
         print (Cup { n: 1 }).size\n",
    ),
    (
        "the impl of a trait of the language",
        "struct Cup\n  n: u32\nimpl Display for Cup\n  let fmt &self = \"#{self.n}\"\n@print \"#{Cup { n: 1 }}\"\n",
    ),
    (
        "a trait",
        "struct Cup\n  n: u32\ntrait Size\n  val size : &self -> u32\n@impl Size for Cup\n  let size &self = self.n\n\
         print (Cup { n: 1 }).size\n",
    ),
    ("an extern block", "extern \"c\" as LibC\n  val abs : i32 -> i32\n@print \"a\"\n"),
];

/// Each line has something in it that is wrong, or is right only at the places that stand with it.
const LINES: [(&str, &[&str]); 36] = [
    ("let a = nothing", &[]),
    ("let _ = nothing", &[]),
    ("let wrong a = nothing a", &[]),
    ("unsafe let wrong a = nothing a", &[]),
    ("const WRONG: u32 = nothing", &[]),
    ("const LIMIT: u32 = 3", &["the top of a file", "a script", "a function", "a function in a function"]),
    ("nothing 1", &[]),
    ("print \"c\"", &["a script", "a function", "a function in a function"]),
    ("nothing = 1", &[]),
    ("_ = nothing", &[]),
    ("for a in nothing\n  print a", &[]),
    ("par for a in nothing\n  print a", &[]),
    ("while nothing\n  print \"c\"", &[]),
    ("if nothing then print \"c\"", &[]),
    ("return nothing", &[]),
    ("break", &[]),
    ("continue", &[]),
    ("fail nothing", &[]),
    ("assert nothing", &[]),
    ("defer nothing", &[]),
    ("struct Inner\n  a: Nothing", &[]),
    ("struct Inner\n  a: u32", &["the top of a file", "a script", "an extern block"]),
    ("enum Inner\n  | A Nothing", &[]),
    ("trait Inner\n  val f : &self -> u32", &["the top of a file", "a script"]),
    ("impl Nothing\n  let f &self = nothing", &[]),
    ("type Inner = u32", &["the top of a file", "a script"]),
    ("type Inner", &[]),
    ("val wrong : u32 -> Nothing", &[]),
    ("val wrong : u32 -> u32", &["an extern block"]),
    ("val wrong : (( ->", &[]),
    ("use Crate.Nothing", &[]),
    ("use Nothing.There", &[]),
    ("mod Nowhere", &[]),
    ("extern \"c\" as Lib\n  val f : u32 -> Nothing", &[]),
    ("#[nothing]", &[]),
    ("#[test]\nlet wrong () = assert nothing", &[]),
];

fn with(place: &str, line: &str) -> String {
    let before = place.split('@').next().unwrap();
    let depth = match before.trim_end_matches('\n').lines().last().unwrap_or_default() {
        last if last.ends_with('=') => last.len() - last.trim_start().len() + 2,
        last if last.starts_with("impl") || last.starts_with("  ") => 2,
        _ => 0,
    };
    let lines: String = line.lines().map(|l| format!("{}{l}\n", " ".repeat(depth))).collect();
    let text = place.replace("@@", "@").replace('@', &lines);
    text.replace("print one", "print \"one\"")
}

#[test]
fn a_line_counts_or_is_an_error() {
    let mut wrong = Vec::new();

    for (place, program) in PLACES {
        let plain = with(program, "");
        assert!(check("place.nz", &plain).is_ok(), "{place}:\n{plain}");

        for (line, right_in) in LINES {
            // A trait says that it has a type, and its `impl` which one it is.
            let is_right = right_in.contains(&place) || line == "type Inner" && place == "a trait";
            let source = with(program, line);

            // The `impl` below lacks what the trait asks for then, so that is an error too.
            if check("place.nz", &source).is_ok() && !is_right {
                wrong.push(format!("{place}: {line}"));
            } else if check("place.nz", &source).is_err() && is_right && place != "a trait" {
                wrong.push(format!("{place}, where it is right: {line}"));
            }
        }
    }

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What a line in the wrong place says.
#[test]
fn the_help_says_where_it_goes() {
    use nozomi_compiler::build::BuildError;

    let said = |line: &str| {
        let source = with(PLACES[4].1, line);
        let Err(BuildError::Program(errors, _)) = check("place.nz", &source) else { panic!("no error:\n{source}") };
        (errors.len(), errors[0].message.clone(), errors[0].help.clone().unwrap_or_default())
    };

    for (line, message, help) in [
        (
            "const LIMIT: u32 = 3",
            "a constant goes at the top level of the file",
            "move it out of the `impl`, to the top of the file: then it is `LIMIT`",
        ),
        (
            "val size : &self -> u32",
            "a `val` line goes in a trait or an interface",
            "write the types in its `let` line: `let size &self : u32 = …`",
        ),
        ("print \"c\"", "an `impl` has only functions", "put this in one of its functions"),
        (
            "struct Inner\n  a: u32",
            "an `impl` has only functions",
            "move this out of the `impl`, to the top of the file",
        ),
    ] {
        assert_eq!(said(line), (1, message.into(), help.into()), "{line}");
    }
}
