//! What an ownership error says to write is right: it solves the problem, brings no other, and the
//! program then does what was meant.

use nozomi_compiler::build::{analyze, check, Analysis, BuildError};
use nozomi_compiler::check::CheckError;
use nozomi_compiler::disk::side_by_side;
use nozomi_compiler::link::Sources;
use nozomi_syntax::table::HashMap;
use std::path::{Path, PathBuf};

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
        // A name for a borrow gets another one.
        "let longest (best: &String) (all: &Vector<String>) : &String = => let longest (mut best: &String) (all: &Vector<String>) : &String =\n  \
         for text in all\n    if text.len > best.len then best = text\n  best\n\nlet main () = print (longest \"\" [\"a\"])",
        "let either (one: &u32?) (other: &u32) : u32 = => let either (mut one: &u32?) (other: &u32) : u32 =\n  \
         one = Some other\n  *one.unwrap\n\nlet main () = print (either None &1)",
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
        "for (_, mut all) in ages => for (_, mut all) in &mut ages\n    all.push 1",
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
        "struct Page\n  title: String\n\nlet main () =\n  let pages = [Page { title: \"b\" }]\n  print (pages |> .max_by (fun x -> x.title) |> .unwrap |> .title) => print (pages |> .max_by (fun x -> &x.title) |> .unwrap |> .title)",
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

/// A copy of all that is borrowed, or of too much, would do too, so the smallest one is offered.
#[test]
fn a_borrow_that_is_in_the_way_becomes_a_small_copy() {
    let names = |lines: &str| {
        format!(
            "let main () =\n  let mut names = [\"ann\", \"bob\"]\n  let mut ages: Map<String, u32> = Map.new\n  \
             _ = ages.insert \"ann\" 3\n  {lines}\n  print \"#{{names:?}} #{{ages.len}}\""
        )
    };
    let programs = [
        "let first = &names[0] => let first = names[0].clone\n  names.push \"cy\"\n  print first",
        "let first = names.first |> .unwrap => let first = names.first |> .unwrap |> .clone\n  names.push \"cy\"\n  print first",
        "let long = names.filter fun n -> n.len > 2 => let long = names.filter (fun n -> n.len > 2) |> .map .clone\n  names.push \"cy\"\n  print long.len",
        "let long: Vector<&String> = names.skip 1 => let long: Vector<String> = names.skip 1 |> .map .clone\n  names.push \"cy\"\n  print long.len",
        "let one = names.get 0 => let one = names.get 0 |> .map .clone\n  names.clear\n  print \"#{one:?}\"",
        "for name in names => for name in &names.clone\n    names.push name.clone",
        "for (name, age) in ages => for (name, age) in &ages.clone\n    ages[\"#{name}2\"] = *age",
        "let all = names => let all = &names\n  print all.len",
        "let mut all = names => let mut all = names.clone\n  all.push \"cy\"",
    ]
    .map(names);
    assert_followed(&programs.iter().map(String::as_str).collect::<Vec<_>>());
}

/// A copy of a number or of a `&` costs nothing. A list would be moved.
#[test]
fn a_fun_takes_a_number_or_a_borrow_along() {
    let programs = [
        "let add (n: u32) : ((u32) -> u32) = fun x -> x + n => let add (n: u32) : ((u32) -> u32) = move fun x -> x + n\n\n\
         let main () =\n  let one = add 1\n  print (one 2)",
        "let main () =\n  let mut all: Vector<() -> usize> = []\n  for i in 0usize..2\n    let name = \"#{i}\"\n    \
         all.push fun () -> name.len => all.push move fun () -> name.len\n  for f in all\n    print (f ())",
        "let main () =\n  let mut n = 1u32\n  let add = fun x -> x + n => let add = move fun x -> x + n\n  n = 2\n  print (add n)",
        "let main () =\n  let names = [\"a\", \"b\"]\n  let mut name = &names[0]\n  \
         let first = fun () -> name => let first = move fun () -> name\n  name = &names[1]\n  print \"#{first ()} #{name}\"",
    ];
    assert_followed(&programs);

    let program =
        "let main () =\n  let mut names = [\"a\"]\n  let len = fun () -> names.len\n  names.clear\n  print (len ())\n";
    let (errors, _) = errors_of(PATH, program);
    assert!(errors[0].fix.is_none(), "{:?}", errors[0].fix);
}

/// `others.first` lends one item, and a copy of the list would cost much more.
#[test]
fn one_item_is_copied_and_not_the_whole_list() {
    let pages = |lines: &str| {
        format!(
            "struct Page\n  title: String\n  n: u32\n\nlet main () =\n  \
             let mut pages = [Page {{ title: \"a\", n: 1 }}]\n  {lines}\n    pages.clear\n    print one"
        )
    };
    let programs = [
        "if let Some (Page { title: one, .. }) = pages.get 0 then => if let Some (Page { title: one, .. }) = pages.get 0 |> .map .clone then",
        "if let Some (Page { title: one, .. }) = pages.max_by .n then => if let Some (Page { title: one, .. }) = pages.max_by .n |> .map .clone then",
        "if let Some (Page { title: one, .. }) = pages[0..].last then => if let Some (Page { title: one, .. }) = pages[0..].last |> .map .clone then",
        "if let Some (Page { title: one, .. }) = pages |> .first then => if let Some (Page { title: one, .. }) = pages |> .first |> .map .clone then",
        "if let Some one = pages.first |> .map (fun p -> &p.title) then => if let Some one = pages.first |> .map (fun p -> &p.title) |> .map .clone then",
    ]
    .map(pages);
    assert_followed(&programs.iter().map(String::as_str).collect::<Vec<_>>());
}

/// `last` is older than the loop, and `one` and `two` have what `find` holds.
#[test]
fn a_copy_is_only_offered_where_it_is_enough() {
    let programs = [
        "let main () =\n  let mut names = [\"a\"]\n  let mut last = &names[0]\n  \
         for name in &names\n    last = name\n  names.clear\n  print last\n",
        "let main () =\n  let mut names = [\"a\"]\n  let find = fun (n: &u32) -> [&names[0]]\n  \
         let one = find &1\n  let two = find &2\n  names.clear\n  print \"#{two:?} #{one:?}\"\n",
    ];

    for program in programs {
        let (errors, _) = errors_of(PATH, program);
        assert!(errors[0].fix.is_none(), "{program}\n{:?}", errors[0].fix);
    }
}

/// An Option with a `&mut` in it has no copy. What it lends can have one.
#[test]
fn a_mut_borrow_is_given_away_or_what_it_lends_is_copied() {
    let node = "struct Node\n  name: String\n  next: Vector<Node>\n\nimpl Node\n  let first &mut self : (&mut Node)? = self.next.last_mut\n\n";
    let main = "let main () =\n  let mut root = Node { name: \"root\", next: [] }";
    let programs = [
        format!("{node}{main}\n  let found = root.first\n  let found = found |> .and_then .first => let found = move found |> .and_then .first\n  print found.is_some"),
        format!("{node}{main}\n  let found: Node? = root.first => let found: Node? = root.first |> .map .clone\n  print found.is_some"),
    ];
    assert_followed(&programs.iter().map(String::as_str).collect::<Vec<_>>());
}

/// Nobody needs a copy for a function that only looks at what it gets.
#[test]
fn a_function_that_only_reads_a_value_borrows_it() {
    let page = "struct Page\n  title: String\n\n";
    let main = "let main () =\n  let page = Page { title: \"a\" }";
    let programs = [
        format!("{page}let size (page: Page) : usize = page.title.len => let size (page: &Page) : usize = page.title.len\n\n{main}\n  print (size page)\n  print page.title"),
        format!("{page}let size (page: Page) : usize = page.title.len => let size (page: &Page) : usize = page.title.len\n\n{main}\n  let pages = [page]\n  print (size pages[0])\n  print pages.len"),
        format!("{page}let is_new (page: Page?) : bool = page.is_none => let is_new (page: &(Page?)) : bool = page.is_none\n\n{main}\n  let last = Some page\n  print (is_new last)\n  print last.is_some"),
        format!("{page}impl Page\n  let size self = self.title.len => let size &self = self.title.len\n\n{main}\n  print page.size\n  print page.title"),
        format!("{page}impl Page\n  let name self : &String = &self.title => let name &self : &String = &self.title\n\n{main}\n  print page.name"),
        // These need a value of their own.
        format!("{page}let title_of (page: Page) : String = page.title\n\n{main}\n  print (title_of page) => print (title_of page.clone)\n  print page.title"),
        format!("{page}trait Sized\n  val size: self -> usize\n\nimpl Sized for Page\n  let size self : usize = self.title.len\n\n{main}\n  print page.size => print page.clone.size\n  print page.title"),
        format!("{page}impl Drop for Page\n  let drop &mut self = print self.title\n\nimpl Clone for Page\n  let clone &self : Page = Page {{ title: self.title.clone }}\n\nlet close (page: Page) = print page.title.len\n\n{main}\n  close page => close page.clone\n  print page.title"),
    ];
    assert_followed(&programs.iter().map(String::as_str).collect::<Vec<_>>());
}

/// The first error of each program, whose help has no edit.
#[test]
fn a_help_in_words_says_what_works_here() {
    let file = "struct File\n  n: u32\n\nimpl Drop for File\n  let drop &mut self = print self.n\n\n";

    for (program, help) in [
        (
            "let main () =\n  let mut names = [\"a\"]\n  let last = names.last_mut |> .unwrap\n  names.push \"b\"\n  last.push 'x'\n",
            "finish using `last` before this",
        ),
        (
            "let main () =\n  let mut names = [\"a\"]\n  for mut name in names\n    names.push \"b\"\n    name.push 'x'\n",
            "do this after the loop",
        ),
        (
            "let main () =\n  let names = [\"a\"]\n  let show = move fun () -> print names.len\n  show ()\n  print names.len\n",
            "leave out the `move` if a borrow is enough for the `fun`, or let it use a copy of `names` that has a name of its own",
        ),
        (
            &format!("{file}let main () =\n  let a = File {{ n: 1 }}\n  drop a\n  print a.n\n"),
            "it can't be copied: borrow it with `&` where it is moved",
        ),
        (
            "let main () =\n  let mut all = []\n  if true then\n    let name = \"a\"\n    all.push &name\n  print all.len\n",
            "`all` lasts longer than `name`: make `name` before `all`, or let `all` have values of its own instead of borrows",
        ),
        (
            "let main () =\n  let mut all = []\n  for i in 0u32..2\n    let name = \"#{i}\"\n    all.push &name\n  print all.len\n",
            "`all` lasts longer than `name`: let `all` have values of its own instead of borrows",
        ),
        (
            "let keep (all: &mut Vector<&mut String>) (text: &mut String) =\n  all.push &mut text\n  print text\n\nlet main () =\n  let mut a = \"a\"\n  let mut all = []\n  keep &mut all &mut a\n  print all.len\n",
            "`all` lasts longer than this function, and keeps the borrow: do this first, or let `all` have values of its own instead of borrows",
        ),
        (
            "let first (names: &Vector<String>) : &String =\n  let copy = names.clone\n  &copy[0]\n\nlet main () = print (first [\"a\"])\n",
            "the function gives back a borrow of it: give a copy, made with `.clone`, or take `copy` as a `&` parameter",
        ),
        (
            "let find (name: String) : (() -> &String) = fun () -> &name\n\nlet main () =\n  let name = find \"a\"\n  print (name ())\n",
            "a `fun` can't lend this after it is gone: give a copy, made with `.clone`",
        ),
        (
            "let fill (all: &mut Vector<() -> usize>) =\n  let name = \"a\"\n  all.push fun () -> name.len\n  print name\n\nlet main () = fill &mut []\n",
            "write `move fun`, and as `name` is used later, let the `fun` use a copy of it that has a name of its own",
        ),
        (
            "let main () =\n  let mut names = [\"a\"]\n  let Some name = names.find (fun name -> name.len == 1) else return ()\n  name.push 'x'\n",
            "`find` lends the item only to read it: take its place with `position`, and change `names[at]`",
        ),
        (
            "let main () =\n  let mut names = [\"a\"]\n  if let Some name = names.first then name.push 'x'\n",
            "`first` lends the item only to read it: change `names[0]`",
        ),
        (
            "let main () =\n  let mut names = [\"a\"]\n  let last = names.last.unwrap\n  last.push 'x'\n",
            "`last` lends the item only to read it: `last_mut` lends it to change it",
        ),
    ] {
        let (errors, _) = errors_of(PATH, program);
        let first = errors.first().unwrap_or_else(|| panic!("no error in\n{program}"));
        assert_eq!(first.help.as_deref(), Some(help), "{}\n{program}", first.message);
        assert!(first.fix.is_none(), "{:?}", first.fix);
    }
}

/// The last step of these is written in words. The calls give away a new value without a name, or call
/// the function by another name.
const IN_WORDS: [(&str, &str); 3] = [
    ("get_mut_places.nz", "`from_shared` changes this argument"),
    ("mutex_without_mut.nz", "`change_through_a_borrow` changes this argument"),
    ("value-without-a-type.nz", "this function gets a copy, so what is there wouldn't change"),
];

/// Each edit that a help shows for a program in `tests/ownership-errors` solves its error. If that
/// brings another one, as `&mut` in a function does for its calls, the help of that one solves it.
#[test]
fn the_helps_of_all_ownership_errors_lead_to_a_right_program() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/ownership-errors");
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "nz"));
    files.sort();

    let results = side_by_side(&files, |file| try_helps(file.to_str().unwrap()));
    let tried: usize = results.iter().map(|(count, _)| count).sum();
    let wrong: Vec<String> = results.into_iter().flat_map(|(_, wrong)| wrong).collect();
    assert!(tried > 150, "only {tried} edits were tried");
    assert!(wrong.is_empty(), "{} of {tried} edits are wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// How many edits the errors of a program show, and what is wrong with them.
fn try_helps(path: &str) -> (usize, Vec<String>) {
    let text = std::fs::read_to_string(path).unwrap();
    let (errors, sources) = errors_of(path, &text);
    let Some(sources) = sources else { return (0, Vec::new()) };
    let known: Vec<String> = errors.iter().map(|e| e.message.clone()).collect();
    let mut tried = 0;
    let mut wrong = Vec::new();

    for error in &errors {
        assert!(error.help.is_some(), "{path}: no help for `{}`", error.message);
        let Some(mut text) = with_help(path, &text, error, &sources) else { continue };
        tried += 1;

        for step in 0.. {
            let (left, sources) = errors_of(path, &text);

            if left.len() < known.len() {
                break;
            }

            let count = |all: &mut dyn Iterator<Item = &String>, of: &String| all.filter(|m| *m == of).count();
            let is_new = |e: &&CheckError| {
                count(&mut left.iter().map(|e| &e.message), &e.message) > count(&mut known.iter(), &e.message)
            };
            let new = left.iter().find(is_new);

            if new.is_some_and(|e| IN_WORDS.iter().any(|(file, m)| path.ends_with(file) && *m == e.message)) {
                break;
            }

            let next = new.and_then(|e| with_help(path, &text, e, sources.as_ref().unwrap()));

            match next.filter(|_| step < 4) {
                Some(next) => text = next,
                None => {
                    let new = new.map_or("the same errors are left", |e| &e.message);
                    wrong.push(format!("{path}: {}\n    {:?}\n    => {new}", error.message, error.help));
                    break;
                }
            }
        }
    }

    (tried, wrong)
}

/// With a copy of `two`, the pair would take `one` too, which is still used.
#[test]
fn an_edit_that_brings_a_new_error_isnt_shown() {
    let program = |end: &str| {
        format!(
            "struct Pair<T>\n  left: T\n  right: T\n\nlet main () =\n  let one = \"one\"\n  let two = \"two\"\n  \
             let pair = Pair {{ left: one, right: &two }}\n  print \"#{{pair.left}} #{{pair.right}}{end}\"\n"
        )
    };

    for (end, is_shown) in [("", true), (" #{one}", false)] {
        let (errors, _) = errors_of(PATH, &program(end));
        let [error] = &errors[..] else { panic!("{errors:?}") };
        assert_eq!(error.fix.is_some(), is_shown, "{:?}", error.fix);
        assert!(error.help.is_some());
    }
}

/// The next mistake was there before, and it is no reason to leave out the edit of the first one.
#[test]
fn an_edit_is_shown_if_another_mistake_is_left() {
    let program = "\
let main () =
  let names = [\"ann\"]
  names.push \"bob\"
  let other = names
  print \"#{names.len} #{other.len}\"
";
    let (errors, sources) = errors_of(PATH, program);
    let text = with_help(PATH, program, &errors[0], &sources.unwrap()).expect("an edit");
    let (errors, _) = errors_of(PATH, &text);
    assert_eq!(errors.iter().map(|e| e.code).collect::<Vec<_>>(), ["use-after-move"]);
}
/// Whether the result of a `fun` can be a borrow depends on what is done with it.
#[test]
fn a_fun_gives_a_borrow_where_that_is_enough() {
    let pages = |lines: &str| {
        format!(
            "struct Page\n  title: String\n  n: u32\n\nstruct Shown\n  by: (&Page) -> String\n\n\
             let keep (titles: Vector<String>) = titles\n\nlet main () =\n  \
             let pages = [Page {{ title: \"a\", n: 1 }}]\n  {lines}"
        )
    };
    let programs = [
        "let titles = pages.map fun p -> p.title => let titles = pages.map fun p -> &p.title\n  print titles.len",
        "let of = fun (p: &Page) -> p.title => let of = fun (p: &Page) -> &p.title\n  print (of &pages[0])",
        "let all = pages.map fun p -> (p.title, p.n) => let all = pages.map fun p -> (&p.title, p.n)\n  print all.len",
        "let all = pages.filter_map fun p -> if p.n > 0 then Some p.title else None => \
         let all = pages.filter_map fun p -> if p.n > 0 then Some &p.title else None\n  print all.len",
        "let all = (0..1).map fun i -> pages[i].title => let all = (0..1).map fun i -> &pages[i].title\n  print all.count",
        // Here it has to be a text of its own.
        "let all: Vector<String> = pages.map fun p -> p.title => \
         let all: Vector<String> = pages.map fun p -> p.title.clone\n  print all.len",
        "let titles = pages.map fun p -> p.title => let titles = pages.map fun p -> p.title.clone\n  print (keep titles).len",
        "let shown = Shown { by: fun p -> p.title } => let shown = Shown { by: fun p -> p.title.clone }\n  \
         print ((shown.by) &pages[0])",
    ]
    .map(pages);
    assert_followed(&programs.iter().map(String::as_str).collect::<Vec<_>>());
}

/// `|>` comes after the operators and after a `try`.
#[test]
fn the_parentheses_go_around_all_steps() {
    assert_followed(&[
        "let main () =\n  let ids = [4u32, 2]\n  \
         let next = 1 + ids.map (fun id -> id * 2) |> .max |> .unwrap_or 0 => \
         let next = 1 + (ids.map (fun id -> id * 2) |> .max |> .unwrap_or 0)\n  print next",
        "let main () =\n  let ids = [4u32, 2]\n  \
         let left = 2 * 5usize - ids |> .len => let left = 2 * 5usize - (ids |> .len)\n  print left",
        "let read (text: &String) : Result<u32, String> =\n  \
         let n = try text |> .trim |> .parse => let n = try (text |> .trim |> .parse)\n  Ok n\n\n\
         let main () = print \"#{read \" 5 \":?}\"",
    ]);
}

/// Several parts of a value need one `move`, unless the value is needed later.
#[test]
fn a_value_is_taken_whole_for_several_parts() {
    let program = |lines: &str| {
        format!(
            "struct Task\n  name: String\n  note: String\n\nenum Command\n  | Add {{ name: String, note: String }}\n  \
             | Remove {{ name: String }}\n\nstruct Args\n  file: String\n  command: Command\n\n\
             let make (args: Args) =\n  {lines}\n\nlet main () =\n  \
             print (make Args {{ file: \"tasks\", command: .Remove {{ name: \"sew\" }} }}).name\n"
        )
    };
    let programs = [
        "match args.command with => match move args.command with\n    \
         | .Add { name, note } -> Task { name, note }\n    \
         | .Remove { name } -> Task { name, note: args.file }",
        "match args.command with => match move args.command with\n    \
         | .Add { name, .. } -> Task { name, note: \"\" }\n    | _ -> Task { name: \"\", note: \"\" }",
        "let task = match args.command with\n    \
         | .Add { name, note } -> Task { name, note } => | .Add { name, note } -> Task { name: name.clone, note: note.clone }\n    \
         | .Remove { name } -> Task { name, note: args.file.clone } => | .Remove { name } -> Task { name: name.clone, note: args.file.clone }\n  \
         if let .Add { note, .. } = &args.command then print note\n  task",
    ]
    .map(program);
    assert_followed(&programs.iter().map(String::as_str).collect::<Vec<_>>());
}

/// `move xs.zip ys` moves what `zip` gives, and `xs` stays where it is.
const PAIRS: &str = "\
struct Item
  name: String
  note: String?

let names (items: Vector<Item>) (also: &[u32]) : Vector<String> =
  let mut out = []
  LOOP
  out

let main () =
  let items = [Item { name: \"a\", note: Some \"b\" }, Item { name: \"c\", note: None }]
  print \"#{names items [1, 2]:?}\"
";

#[test]
fn a_loop_over_steps_takes_the_values_of_the_first_list() {
    let program = |lines: &str| PAIRS.replace("LOOP", lines);
    let programs = [
        "for (item, n) in move items.zip also => for (item, n) in (move items).zip also\n    if *n > 1 then out.push item.name",
        "for (item, n) in items.zip also => for (item, n) in (move items).zip also\n    if *n > 1 then out.push item.name",
        "for (i, item) in move items.enumerate => for (i, item) in (move items).enumerate\n    if i > 0 then out.push item.name",
        "for (item, n) in move items.zip also => for (item, n) in (move items).zip also\n    \
         match item.note with => match move item.note with\n      | Some note when *n > 0 -> out.push note\n      | _ -> ()",
    ]
    .map(program);
    assert_followed(&programs.iter().map(String::as_str).collect::<Vec<_>>());
}

#[test]
fn a_help_says_no_move_that_stands_there() {
    let lines = "for (item, n) in move items.zip also\n    \
                 match item.note with\n      | Some note when *n > 0 -> out.push note\n      | _ -> ()";
    let program = PAIRS.replace("LOOP", lines);
    let help = |program: &str| errors_of(PATH, program).0[0].help.clone().unwrap();
    assert_eq!(
        help(&program),
        "take the values themselves with `(move items)` in the loop and `move` in the `match` or `for`, or copy this \
         with `.clone`"
    );
    // Here only a copy works.
    assert_eq!(help(&program.replace("(items: Vector<Item>)", "(items: &Vector<Item>)")), "copy it with `.clone`");
    assert_eq!(help(&program.replace("\n  out\n", "\n  print items.len\n  out\n")), "copy it with `.clone`");
}

/// The editor tries no edit while someone writes, and has the same ones once they are asked for.
#[test]
fn the_editor_offers_the_edits_of_check() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/ownership-errors");
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "nz"));
    let shown = |errors: &[CheckError]| -> Vec<String> {
        errors.iter().map(|e| format!("{:?} {} {:?} {:?}", e.span, e.message, e.help, e.fix)).collect()
    };

    side_by_side(&files, |file| {
        let path = file.to_str().unwrap();
        let text = std::fs::read_to_string(file).unwrap();
        let mut analysis = analyze(path, &text, &HashMap::default());
        analysis.try_edits();
        assert_eq!(shown(&analysis.errors), shown(&errors_of(path, &text).0), "{path}");
    });

    let program = "struct Page\n  title: String\n\nlet main () =\n  let pages = [Page { title: \"a\" }]\n  \
                   let titles = pages.map fun p -> p.title\n  print titles.len\n";
    let mut analysis = analyze(PATH, program, &HashMap::default());
    let edit = |a: &Analysis| a.errors[0].fix.as_ref().unwrap().edits[0].new.clone();
    assert_eq!(edit(&analysis), ".clone");
    analysis.try_edits();
    assert_eq!(edit(&analysis), "&");
}

/// One `move` is enough where nobody needs the value later, and then nothing has to be copied.
#[test]
fn a_value_that_nobody_needs_later_is_moved() {
    let value = "enum Value deriving Debug\n  | Null\n  | Text String\n\n";
    let change = "enum Change\n  | Drop String\n  | Put { table: String, rows: Vector<String> }\n\n\
                  struct Store\n  names: Vector<String>\n\n";
    assert_followed(&[
        // One part of it.
        &format!("{value}let truth (value: Value) : Result<bool, Value> =\n  match value with => match move value with\n    | .Null -> Ok true\n    | other -> Err other\n\nlet main () = print \"#{{truth .Null:?}}\""),
        // A tuple that is made there.
        &format!("{value}let fit (value: Value) (n: u32) : Result<Value, String> =\n  match (value, n) with => match move (value, n) with\n    | (.Null, _) -> Ok .Null\n    | (value, 0) -> Ok value\n    | _ -> Err \"no\"\n\nlet main () = print \"#{{fit .Null 1:?}}\""),
        // The loop and the `match` need each other's `move`.
        &format!("{change}impl Store\n  let apply &mut self (change: Change) =\n    match change with => match move change with\n      | .Drop name -> self.names.push name\n      | .Put {{ table, rows }} ->\n        self.names.push table\n        self.names.extend rows\n\n  let all &mut self (changes: Vector<Change>) =\n    for change in changes => for change in move changes\n      self.apply change\n\nlet main () =\n  let mut store = Store {{ names: [] }}\n  store.all [.Drop \"a\", .Put {{ table: \"b\", rows: [\"c\"] }}]\n  print store.names.len"),
        // It is needed later, so a copy is right.
        &format!("{value}let both (value: Value) : (Value, String) =\n  let text: String = match value with\n    | .Text text -> text => | .Text text -> text.clone\n    | _ -> \"none\"\n  (value, text)\n\nlet main () = print \"#{{both .Null:?}}\""),
        "let all (names: Vector<String>) =\n  let mut first = []\n  for name in names\n    first.push name => first.push name.clone\n  (first, names)\n\nlet main () = print \"#{all [\"a\"]:?}\"",
    ]);
}

/// A `.clone` would take memory for a copy that is thrown away at once.
#[test]
fn what_is_cheap_to_copy_is_added_without_a_list() {
    assert_followed(&[
        "let add (out: &mut Vector<u8>) (text: &String) (more: &[u8]) =\n  out.extend text.bytes => out.extend text.bytes.iter\n  out.extend more => out.extend more.iter\n  out.extend more[1..] => out.extend more[1..].iter\n\nlet main () =\n  let mut out = []\n  add &mut out \"ab\" [1, 2]\n  print out.len",
        "let add (out: &mut Vector<String>) (more: &[String]) =\n  out.extend more => out.extend more.clone\n\nlet main () =\n  let mut out = []\n  add &mut out [\"a\"]\n  print out.len",
    ]);
}
