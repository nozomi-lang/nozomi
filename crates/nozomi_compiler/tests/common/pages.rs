//! Random functions that change and lend what is inside the values of a Rust crate: texts, lists,
//! numbers and Maps in the `Page`s of a `Book`, by methods, traits and functions of the crate, by a
//! `fun`, and by a `Bell` that keeps functions. Some are wrong.
//!
//! Each one is there twice. The other time the types are written in Nozomi, so both have to print
//! the same: a copy that is changed instead of the value shows.

use super::Rng;
use std::fmt::Write as _;

pub const WITH_CRATE: &str = "use Rust.shapes.bells.Bell
use Rust.shapes.changes.{
  Book, Page, Turn, Twice, add_text, double_note, double_number, double_page, double_pair,
  double_text, double_votes, turn_numbers, turn_texts,
}
";

pub const IN_NOZOMI: &str = r#"struct Page deriving Debug, Clone
  title: String
  lines: Vector<String>
  counts: Vector<u32>
  votes: Map<String, u32>
  rows: Vector<Vector<String>>
  note: String?
  pair: (String, u32)
  size: u32

let texts (all: &String) : Vector<String> = all.split " " |> .map .clone |> .collect

let new_page () : Page =
  let mut votes = Map.new
  votes["x"] = 1u32
  Page {
    title: "t",
    lines: texts "a b c d",
    counts: [1, 2, 3, 4],
    votes,
    rows: [texts "a b c", texts "d e"],
    note: Some "n",
    pair: ("p", 1),
    size: 7,
  }

struct Book deriving Debug, Clone
  first: Page
  pages: Vector<Page>

impl Book
  let new () : Book = Book { first: new_page, pages: [new_page, new_page] }
  let page &mut self : &mut Page = &mut self.first
  let all_lines &mut self : &mut Vector<String> = &mut self.first.lines

trait Turn
  val turn : &mut self -> ()
  val turn_by : &mut self -> usize -> usize

impl<T> Turn for Vector<T>
  let turn &mut self = self.reverse
  let turn_by &mut self (by: usize) : usize =
    let n = self.len
    self[..by % n].reverse
    self[by % n..].reverse
    self.reverse
    n

trait Twice
  val twice : &mut self -> ()

impl Twice for String
  let twice &mut self =
    self = self.repeat 2

impl<T: Clone> Twice for Vector<T>
  let twice &mut self =
    let more = self.clone
    self.extend more

impl Twice for Map<String, u32>
  let twice &mut self =
    for (_, mut n) in &mut self
      n *= 2

impl Twice for u32
  let twice &mut self =
    self *= 2

impl Twice for Page
  let twice &mut self = self.title.twice

let turn_texts (texts: &mut Vector<String>) = texts.reverse
let turn_numbers (numbers: &mut Vector<u32>) = numbers.reverse
let add_text (texts: &mut Vector<String>) = texts.push "new"
let double_text (text: &mut String) = text.twice
let double_votes (votes: &mut Map<String, u32>) = votes.twice
let double_number (number: &mut u32) = number.twice
let double_page (page: &mut Page) = page.twice
let double_pair (pair: &mut (String, u32)) = pair.0.twice
let double_note (note: &mut (String?)) =
  note = note.clone.map (fun text -> text.repeat 2)

struct Bell
  all: Vector<&String -> usize>

impl Bell
  let new () : Bell = Bell { all: [] }
  let on &mut self (f: &String -> usize) = self.all.push f
  let ring &mut self (text: &String) : usize = self.all.iter.map (fun f -> f text) |> .sum
"#;

/// What both have besides.
pub const PRELUDE: &str = r##"
struct Shelf
  book: Book
  n: usize

let first_line (page: &Page) : String = page.lines[0].clone
let least (page: &Page) : &u32 = if page.counts[0] < page.size then &page.counts[0] else &page.size
let longest (a: &String) (b: &String) : &String = if a.len > b.len then a else b
let older (page: &mut Page) = page.size.twice
let one_more (n: &mut u32) =
  n += 1
let page_of (book: &mut Book) : &mut Page = &mut book.pages[0]
let show (page: &Page) =
  print "#{page.title} #{page.lines:?} #{page.counts:?} #{page.rows:?} #{page.note:?} #{page.pair:?} #{page.size}"
  print "#{page.votes.len} #{page.votes.get "x" |> .unwrap_or 0}"
let title_of (page: Page) : String = move page.title
let count_in (page: &Page) (f: &String -> usize) : usize = page.lines.map (fun s -> f s) |> .sum

"##;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Page,
    Text,
    Number,
    Texts,
    Numbers,
    Votes,
    Note,
    Pair,
}

use Kind::*;

const KINDS: [Kind; 8] = [Page, Text, Number, Texts, Numbers, Votes, Note, Pair];

/// The names that can be used at one place.
#[derive(Clone, Default)]
struct Names {
    /// A `Book`.
    books: Vec<String>,
    /// Borrows of what is in one, and whether they are a `&mut`.
    lent: Vec<(String, Kind, bool)>,
    /// Texts of its own.
    texts: Vec<String>,
    /// Lists of borrowed pages.
    lists: Vec<String>,
    /// Functions without a parameter: do they give a number?
    funs: Vec<(String, bool)>,
}

struct Gen<'r> {
    rng: &'r mut Rng,
    /// With the crate, and without it.
    out: [String; 2],
    indent: usize,
    count: usize,
}

pub fn function(rng: &mut Rng, name: &str) -> [String; 2] {
    let mut g = Gen { rng, out: Default::default(), indent: 0, count: 0 };
    g.line(&format!("let {name} () ="));
    g.indent = 1;
    let mut names = Names::default();
    g.book(&mut names);
    let count = 4 + g.rng.below(8);
    g.steps(&mut names, count, true);

    for book in names.books {
        g.line(&format!("for page in {book}.pages"));
        g.line("  show page");
        g.line(&format!("show &{book}.first"));
    }

    g.out.iter_mut().for_each(|out| out.push('\n'));
    g.out
}

impl Gen<'_> {
    fn line(&mut self, s: &str) {
        self.two_lines(s, s);
    }
    /// Nozomi changes a part of a list in another way than a crate does.
    fn two_lines(&mut self, with_crate: &str, in_nozomi: &str) {
        for (out, s) in self.out.iter_mut().zip([with_crate, in_nozomi]) {
            writeln!(out, "{:1$}{s}", "", self.indent * 2).unwrap();
        }
    }
    fn new(&mut self, name: &str) -> String {
        self.count += 1;
        format!("{name}{}", self.count)
    }
    fn book(&mut self, names: &mut Names) {
        // Some of them are in a value of Nozomi.
        if self.rng.chance(1, 4) {
            let shelf = self.new("shelf");
            self.line(&format!("let mut {shelf} = Shelf {{ book: Book.new, n: 1 }}"));
            return names.books.push(format!("{shelf}.book"));
        }

        let book = self.new("book");
        self.line(&format!("let mut {book} = Book.new"));
        names.books.push(book);
    }

    /// A place in a book, or what a borrow of one leads to.
    fn place(&mut self, names: &Names, kind: Kind, changes: bool) -> String {
        let is_good = |l: &&(String, Kind, bool)| l.1 == kind && (l.2 || !changes);
        let lent: Vec<_> = names.lent.iter().filter(is_good).map(|l| l.0.clone()).collect();

        if !lent.is_empty() && self.rng.chance(1, 2) {
            return self.rng.pick(&lent).clone();
        }

        if kind == Page {
            let book = self.rng.pick(&names.books).clone();
            return match self.rng.below(12) {
                0..=2 | 5..=7 => format!("{book}.first"),
                3 if changes => format!("{book}.page"),
                4 if changes => format!("(page_of &mut {book})"),
                n => format!("{book}.pages[{}]", n % 2),
            };
        }

        if kind == Texts && changes && self.rng.chance(1, 6) {
            return format!("{}.all_lines", self.rng.pick(&names.books));
        }

        let page = self.place(names, Page, changes);
        let i = self.rng.below(2);
        let one_of: &[String] = &match kind {
            Page => unreachable!("it is above"),
            Text => vec![
                format!("{page}.title"),
                format!("{page}.lines[{i}]"),
                format!("{page}.rows[{i}][{}]", self.rng.below(2)),
                format!("{page}.pair.0"),
            ],
            Number => vec![format!("{page}.size"), format!("{page}.counts[{i}]"), format!("{page}.pair.1")],
            Texts => vec![format!("{page}.lines"), format!("{page}.rows[{i}]")],
            Numbers => vec![format!("{page}.counts")],
            Votes => vec![format!("{page}.votes")],
            Note => vec![format!("{page}.note")],
            Pair => vec![format!("{page}.pair")],
        };
        self.rng.pick(one_of).clone()
    }
    /// The same behind a `&` or a `&mut`, which a name with a borrow needn't.
    fn borrow(&mut self, names: &Names, kind: Kind, changes: bool) -> String {
        let place = self.place(names, kind, changes);
        format!("{}{place}", if changes { "&mut " } else { "&" })
    }

    /// A `&String`.
    fn text(&mut self, names: &Names, depth: usize) -> String {
        match self.rng.below(8) {
            0 => "\"lit\"".into(),
            1 if !names.texts.is_empty() => self.rng.pick(&names.texts).clone(),
            2 if self.rng.chance(1, 2) => format!("(first_line {})", self.borrow(names, Page, false)),
            3 if depth < 2 => {
                let (a, b) = (self.text(names, depth + 1), self.text(names, depth + 1));
                format!("(longest {} {})", as_borrow(&a), as_borrow(&b))
            }
            4 => format!("{}.upper", self.place(names, Text, false)),
            _ => self.place(names, Text, false),
        }
    }
    /// A `usize`.
    fn number(&mut self, names: &Names) -> String {
        let counting: Vec<_> = names.funs.iter().filter(|f| f.1).map(|f| f.0.clone()).collect();

        match self.rng.below(7) {
            0 if !counting.is_empty() => format!("{} ()", self.rng.pick(&counting)),
            0 | 1 => format!("{}.len", self.place(names, Texts, false)),
            2 => format!("{}.len", self.place(names, Numbers, false)),
            3 => format!("(usize.from (least {}))", self.borrow(names, Page, false)),
            4 => format!("({}.map .len |> .sum)", self.place(names, Texts, false)),
            5 => format!("count_in {} (fun s -> s.len)", self.borrow(names, Page, false)),
            _ => format!("{}.len", self.text(names, 1)),
        }
    }
    /// Prints something of what is there.
    fn look(&mut self, names: &Names) {
        let line = match self.rng.below(9) {
            0 | 1 => format!("print {}", self.text(names, 0)),
            2 => format!("print ({})", self.number(names)),
            3 => format!("print {}", self.place(names, Number, false)),
            4 => format!("print ({}.get \"x\" |> .unwrap_or 0)", self.place(names, Votes, false)),
            5 => {
                let note = self.place(names, Note, false);
                self.line(&format!("match {note} with"));
                self.line("  | Some s -> print s");
                "  | None -> print \"none\"".into()
            }
            6 => {
                let list = self.place(names, Texts, false);
                self.line(&format!("if let [a, .., b] = {list} then"));
                "  print \"#{a} #{b}\"".into()
            }
            7 => format!("print (title_of {}.clone)", self.place(names, Page, false)),
            _ => {
                let kind = *self.rng.pick(&[Texts, Numbers, Note, Pair]);
                format!("print \"#{{{}:?}}\"", self.place(names, kind, false))
            }
        };
        self.line(&line);
    }

    fn change(&mut self, names: &Names) {
        let kind = *self.rng.pick(&KINDS);

        if matches!(kind, Page | Number) && self.rng.chance(1, 4) {
            let (function, x) = (if kind == Page { "older" } else { "one_more" }, self.borrow(names, kind, true));
            return self.line(&format!("{function} {x}"));
        }

        let x = self.place(names, kind, true);
        let n = self.rng.below(5);
        let line = match kind {
            Text => match n {
                0 => format!("{x}.twice"),
                1 => format!("double_text &mut {x}"),
                2 => format!("{x}.push_str {}", as_borrow(&self.text(names, 1))),
                3 => format!("{x} = {}.upper", self.text(names, 1)),
                _ => format!("{x}.push '+'"),
            },
            Number => match n {
                0 => format!("{x}.twice"),
                1 => format!("double_number &mut {x}"),
                2 => format!("{x} = {}", self.place(names, Number, false)),
                3 => format!("{x} += {}", self.place(names, Number, false)),
                _ => format!("{x} += 1"),
            },
            Texts => match self.rng.below(8) {
                0 => format!("{x}.twice"),
                1 => format!("add_text &mut {x}"),
                2 => format!("{x}.push {}.clone", self.text(names, 1)),
                3 => format!("turn_texts &mut {x}"),
                4 => format!("print ({x}.turn_by {})", 1 + self.rng.below(5)),
                5 => format!("{x}.swap 0 1"),
                6 => format!("{x} = {}.clone", self.place(names, Texts, false)),
                _ => return self.two_lines(&format!("{x}[1..].turn"), &format!("{x}[1..].reverse")),
            },
            Numbers => match n {
                0 => format!("{x}.turn"),
                1 => format!("turn_numbers &mut {x}"),
                2 => format!("{x}.push {}", self.place(names, Number, false)),
                3 => return self.two_lines(&format!("{x}[..=2].turn"), &format!("{x}[..=2].reverse")),
                _ => format!("{x}.sort"),
            },
            Votes => match n {
                0 => format!("{x}[\"x\"] += 1"),
                1 => format!("double_votes &mut {x}"),
                2 => format!("{x}[{}.clone] = 5", self.text(names, 1)),
                _ => format!("_ = {x}.insert \"x\" {}", self.place(names, Number, false)),
            },
            Page => match n {
                0 => format!("{x}.twice"),
                1 => format!("double_page &mut {x}"),
                2 => format!("{x} = {}.clone", self.place(names, Page, false)),
                _ => format!("{x}.title.push '!'"),
            },
            Note => match n {
                0 | 1 => format!("double_note &mut {x}"),
                2 => format!("{x} = None"),
                _ => format!("{x} = Some {}.clone", self.text(names, 1)),
            },
            Pair => match n {
                0 | 1 => format!("double_pair &mut {x}"),
                2 => format!("{x} = ({}.clone, 3)", self.text(names, 1)),
                // Not for a crate yet, so it is rare.
                3 if self.rng.chance(1, 8) => {
                    self.line(&format!("let (_, mut n) = &mut {x}"));
                    "n += 1".into()
                }
                _ => format!("{x}.1 += 2"),
            },
        };
        self.line(&line);
    }

    fn steps(&mut self, names: &mut Names, count: usize, is_first: bool) {
        for _ in 0..count {
            let step = self.rng.below(25);

            // What was borrowed before a change mustn't be used after it, most often.
            if matches!(step, 0..=6 | 11 | 16) && self.rng.chance(4, 5) {
                let at = self.rng.below(names.lent.len() + 1);
                names.lent.drain(..at);
                names.funs.clear();
                names.lists.clear();
            }

            match step {
                0..=6 => self.change(names),
                7..=10 => self.look(names),
                11..=13 => {
                    let kind = *self.rng.pick(&KINDS);
                    // A text and a list in a Rust value are not Nozomi's own, so no `&mut` leads there.
                    let changes = matches!(kind, Page | Number) && self.rng.chance(2, 3);
                    let (name, of) = (self.new("lent"), self.borrow(names, kind, changes));
                    self.line(&format!("let {name} = {of}"));
                    names.lent.push((name, kind, changes));
                }
                14 => {
                    let (name, text) = (self.new("line"), self.text(names, 0));
                    self.line(&format!("let {name} = {}", as_borrow(&text)));
                    names.lent.push((name, Text, false));
                }
                15 => {
                    let (name, text) = (self.new("own"), self.text(names, 0));
                    self.line(&format!("let mut {name} = {text}.clone"));
                    names.texts.push(name);
                }
                16 | 17 if is_first => self.a_loop(names),
                18 if is_first => {
                    let (name, counts) = (self.new("f"), self.rng.chance(1, 2));

                    if counts {
                        let n = self.number(names);
                        let moves = if self.rng.chance(1, 10) { "move " } else { "" };
                        self.line(&format!("let {name} = {moves}fun () -> {n}"));
                    } else {
                        self.line(&format!("let {name} = fun () ->"));
                        self.indent += 1;
                        self.change(names);
                        self.line("print \".\"");
                        self.indent -= 1;
                    }

                    names.funs.push((name, counts));
                }
                19 if !names.funs.is_empty() => {
                    let (name, counts) = self.rng.pick(&names.funs).clone();
                    self.line(&if counts { format!("print ({name} ())") } else { format!("{name} ()") });
                }
                20 | 21 if is_first => self.bell(names),
                22 if names.lists.is_empty() => {
                    let (list, page) = (self.new("list"), self.borrow(names, Page, false));
                    self.line(&format!("let mut {list} = [{page}]"));
                    names.lists.push(list);
                }
                22 | 23 if !names.lists.is_empty() => {
                    let (list, page) = (self.rng.pick(&names.lists).clone(), self.borrow(names, Page, false));
                    let line = match self.rng.below(3) {
                        0 => format!("print {list}[0].title"),
                        1 => format!("print ({list}.map .size |> .sum)"),
                        _ => format!("{list}.push {}", page.trim_start_matches('&')),
                    };
                    self.line(&line);
                }
                24 => {
                    let (name, book) = (self.new("found"), self.rng.pick(&names.books).clone());
                    self.line(&format!(
                        "let {name} = {book}.pages.iter.find (fun page -> page.size > 7) |> .unwrap_or &{book}.first"
                    ));
                    names.lent.push((name, Page, false));
                }
                _ if self.rng.chance(1, 8) => self.book(names),
                _ => self.change(names),
            }
        }
    }

    fn a_loop(&mut self, names: &Names) {
        let mut inner = names.clone();
        let changes = self.rng.chance(1, 2);
        let (item, before) = (self.new("it"), if changes { "mut " } else { "" });

        match self.rng.below(4) {
            0 => {
                let book = self.rng.pick(&names.books).clone();
                self.line(&format!("for {before}{item} in {book}.pages"));
                inner.lent.push((item, Page, changes));
            }
            1 => {
                let list = self.place(names, Texts, changes);
                self.line(&format!("for {before}{item} in {list}"));
                inner.lent.push((item, Text, changes));
            }
            2 => {
                let list = self.place(names, Numbers, changes);
                self.line(&format!("for {before}{item} in {list}"));
                inner.lent.push((item, Number, changes));
            }
            _ => self.line(&format!("for _{item} in 0usize..2")),
        }

        self.indent += 1;
        let count = 1 + self.rng.below(3);
        self.steps(&mut inner, count, false);
        self.line("print \"-\"");
        self.indent -= 1;
    }

    /// Something that keeps functions, which keep a borrow or what is their own. It has a block
    /// of its own, since they keep it until the end.
    fn bell(&mut self, names: &Names) {
        let bell = self.new("bell");
        self.line("if true then");
        self.indent += 1;
        self.line(&format!("let mut {bell} = Bell.new"));

        for _ in 0..1 + self.rng.below(4) {
            match self.rng.below(9) {
                0..=2 => {
                    let text = self.text(names, 0);
                    self.line(&format!("print ({bell}.ring {})", as_borrow(&text)));
                }
                3 => self.look(names),
                4 if self.rng.chance(1, 3) => self.change(names),
                _ => {
                    let moves = if self.rng.chance(1, 10) { "move " } else { "" };
                    let n = self.number(names);
                    self.line(&format!("{bell}.on ({moves}fun s -> s.len + {n})"));
                }
            }
        }

        self.line(&format!("print ({bell}.ring \"ab\")"));
        self.indent -= 1;
    }
}

/// What a call takes as a `&String`.
fn as_borrow(text: &str) -> String {
    match text.contains(['(', ' ', '"']) || !text.contains('.') {
        true if text.ends_with(".upper") => format!("({text})"),
        true => text.into(),
        false if text.ends_with(".upper") => format!("({text})"),
        false => format!("&{text}"),
    }
}
