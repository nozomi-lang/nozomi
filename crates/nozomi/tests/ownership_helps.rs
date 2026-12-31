//! What an ownership error says to write is right: it solves the problem, brings no other, and the
//! program then does what was meant.

use nozomi_compiler::build::{check, BuildError};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::link::Sources;

const PATH: &str = "main.nz";

fn errors_of(path: &str, text: &str) -> (Vec<CheckError>, Option<Sources>) {
    match check(path, text) {
        Ok(_) => (Vec::new(), None),
        Err(BuildError::Program(errors, sources)) => (errors, Some(sources)),
        Err(BuildError::Tool(e) | BuildError::Elsewhere(e)) => panic!("{path}: {e}"),
    }
}

/// The program with the edits that the help of this error shows.
fn with_help(path: &str, text: &str, error: &CheckError, sources: &Sources) -> Option<String> {
    let edits = &error.fix.as_ref().filter(|f| !f.edits.is_empty())?.edits;
    let mut text = text.to_string();

    for edit in edits.iter().rev() {
        let (file, _, at) = sources.locate(&edit.span);

        if file != path {
            return None;
        }

        text.replace_range(at, &edit.new);
    }

    Some(text)
}

/// The program after someone followed the first help, again and again.
fn followed(program: &str) -> String {
    let mut text = program.to_string();

    for _ in 0..5 {
        let (errors, sources) = errors_of(PATH, &text);
        let (Some(first), Some(sources)) = (errors.first(), sources) else { return text };
        text = with_help(PATH, &text, first, &sources).unwrap_or_else(|| {
            panic!("no edit for `{}`, but {:?}:\n{text}", first.message, first.help);
        });
    }

    panic!("it still has errors:\n{text}");
}

/// Each `was => is` in a program is one mistake, and what the helps make of it.
fn assert_followed(programs: &[&str]) {
    for program in programs {
        let side = |keep: fn((&str, &str)) -> String| -> String {
            let line = |l: &str| l.split_once(" => ").map_or(l.to_string(), |(was, is)| keep((was, is)));
            program.lines().map(|l| line(l) + "\n").collect()
        };
        let (was, is) = (
            side(|(was, _)| was.to_string()),
            side(|(was, is)| {
                let width = was.len() - was.trim_start().len();
                " ".repeat(width) + is
            }),
        );
        assert_eq!(followed(&was), is);
    }
}

/// A help that only says `let mut` would give a program whose change is lost.
#[test]
fn a_change_reaches_what_it_is_meant_for() {
    assert_followed(&[
        // In a function.
        "let grow (n: &u32) = => let grow (n: &mut u32) =\n  n += 1\n\nlet main () =\n  let mut n = 1u32\n  grow &mut n\n  print n",
        "let grow (n: u32) = => let grow (n: &mut u32) =\n  n = n + 1\n\nlet main () =\n  let mut n = 1u32\n  grow n => grow &mut n\n  print n",
        "let fill (xs: &Vector<u32>) = xs.push 1 => let fill (xs: &mut Vector<u32>) = xs.push 1\n\nlet main () =\n  let mut xs = []\n  fill &xs => fill &mut xs\n  print xs.len",
        "let name (t: String?) = => let name (t: &mut (String?)) =\n  t = Some \"a\"\n\nlet main () =\n  let mut t = None\n  name &mut t\n  print \"#{t:?}\"",
        // The new value is used, so the function wants its own.
        "let next (n: u32) : u32 = => let next (mut n: u32) : u32 =\n  n += 1\n  n\n\nlet main () = print (next 1)",
        "let down (n: u32) = => let down (mut n: u32) =\n  while n > 0\n    n -= 1\n\nlet main () = down 3",
        // In a method.
        "struct Bag\n  all: Vector<u32>\n\nimpl Bag\n  let add &self (n: u32) = self.all.push n => let add &mut self (n: u32) = self.all.push n\n\nlet main () =\n  let mut bag = Bag { all: [] }\n  bag.add 1\n  print bag.all.len",
        "struct Bag\n  all: Vector<u32>\n\nimpl Bag\n  let add self (n: u32) = self.all.push n => let add &mut self (n: u32) = self.all.push n\n\nlet main () =\n  let mut bag = Bag { all: [] }\n  bag.add 1\n  print bag.all.len",
    ]);
}

#[test]
fn what_gives_a_name_its_value_says_mut() {
    let pages = |lines: &str| {
        format!(
            "struct Page\n  title: String\n  n: u32\n\nlet main () =\n  \
             let mut pages = [Page {{ title: \"a\", n: 1 }}]\n  \
             let mut ages: Map<String, Vector<u32>> = Map.new\n  _ = ages.insert \"x\" [1]\n  {lines}\n  \
             print \"#{{pages.len}} #{{ages:?}}\""
        )
    };
    let programs = [
        "let page = &pages[0] => let page = &mut pages[0]\n  page.n = 2",
        "for page in &pages => for page in &mut pages\n    page.n += 1",
        "for page in pages => for mut page in pages\n    page.title.push '!'",
        "for (_, all) in ages => for (_, all) in &mut ages\n    all.push 1",
        "if let Some all = ages.get \"x\" then all.push 1 => if let Some all = ages.get_mut \"x\" then all.push 1",
        "match ages.get \"x\" with => match ages.get_mut \"x\" with\n    | Some all -> all.push 1\n    | None -> ()",
        "if let Some page = pages.last then page.n += 1 => if let Some page = pages.last_mut then page.n += 1",
    ]
    .map(pages);
    assert_followed(&programs.iter().map(String::as_str).collect::<Vec<_>>());
}

/// The items of `ages.values` have no places with numbers.
#[test]
fn a_loop_over_values_goes_over_the_map_to_change_them() {
    let program =
        "let main () =\n  let mut ages: Map<String, Vector<u32>> = Map.new\n  for all in ages.values\n    all.push 1\n";
    let (errors, _) = errors_of(PATH, program);
    let help = errors[0].help.as_deref().unwrap();
    assert_eq!(help, "to change the values of `ages`, write `for (_, value) in &mut ages`");
}

/// Copying a page for a name that only looks at it would cost a copy for nothing.
#[test]
fn a_borrow_comes_before_a_copy() {
    let pages = |lines: &str| {
        format!(
            "struct Page\n  title: String\n\nlet main () =\n  let pages = [Page {{ title: \"a\" }}]\n  \
             let (ann, bob) = (Page {{ title: \"b\" }}, Page {{ title: \"c\" }})\n  {lines}\n  \
             print \"#{{pages.len}} #{{ann.title}} #{{bob.title}}\""
        )
    };
    let programs = [
        "let page = pages[0] => let page = &pages[0]\n  print page.title",
        "let two = [ann, &bob] => let two = [&ann, &bob]\n  print two.len",
        "let one = if pages.is_empty then ann else &bob => let one = if pages.is_empty then &ann else &bob\n  print one.title",
    ]
    .map(pages);
    assert_followed(&programs.iter().map(String::as_str).collect::<Vec<_>>());
}

/// The edit once cut the text apart, or put `.clone` after what has no place of its own.
#[test]
fn an_edit_is_only_shown_where_it_fits() {
    assert_followed(&[
        "let size (text: String) : usize = text.len\n\nlet main () =\n  let text = \"hello world\"\n  print \"#{text.get (0..6) |> .unwrap} #{size (text.get (8..11) |> .unwrap)}\" => print \"#{text.get (0..6) |> .unwrap} #{size (text.get (8..11) |> .unwrap |> .clone)}\"",
        "struct Page\n  title: String\n\nlet main () =\n  let pages = [Page { title: \"b\" }]\n  print (pages |> .max_by .title |> .unwrap |> .title) => print (pages |> .max_by (fun x -> &x.title) |> .unwrap |> .title)",
    ]);

    for (program, help) in [
        (
            "struct File\n  n: u32\n\nimpl Drop for File\n  let drop &mut self = print self.n\n\nlet main () =\n  let files = [File { n: 1 }]\n  let file: File = files[0]\n  print file.n\n",
            "it can't be copied: borrow it with `&`",
        ),
        (
            "struct Page\n  title: String\n\nimpl Page\n  let name self = self.title\n\nlet main () =\n  let pages = [Page { title: \"b\" }]\n  print (pages |> .max_by Page.name |> .unwrap |> .title)\n",
            "this function takes the item itself, so each one would be copied: let it take a `&`",
        ),
        (
            "let main () =\n  let names = [\"a\"]\n  let full = fun (p: String) -> names.get 0\n  print \"#{names.map full:?}\"\n",
            "copy it in a `fun` that calls this, as in `fun x -> f x |> .map .clone`",
        ),
    ] {
        let (errors, _) = errors_of(PATH, program);
        let said = errors.iter().find(|e| e.help.as_deref() == Some(help));
        let said = said.unwrap_or_else(|| panic!("nothing says `{help}` in\n{program}"));
        assert!(said.fix.is_none(), "{:?}", said.fix);
    }
}
