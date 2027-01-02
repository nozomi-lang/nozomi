//! Random functions with a `fun` that takes borrows along, from a variable, a field, and from behind a
//! `&mut`. Each of these places gets another borrow: after the `fun` is made, which stays with the
//! earlier one, or in the `fun` itself, which sees that in its next call.

use super::Rng;
use std::fmt::Write as _;

pub const PRELUDE: &str = r#"struct Holder
  text: &String
  many: &Vector<u8>

struct Pair
  first: &mut Holder
  text: &String

struct Best
  word: &mut &String

let twice (f: () -> ()) =
  f ()
  f ()

let with_text (s: &String) (f: &String -> ()) = f s

"#;

/// The places with a `&String`. The first two aren't in a function for the old engine.
const TEXTS: [&str; 8] =
    ["word", "best.word", "holder.text", "pair.first.text", "pair.text", "all[0]", "mine.text", "last"];
const LISTS: [&str; 4] = ["holder.many", "pair.first.many", "mine.many", "numbers"];

struct Gen<'r> {
    rng: &'r mut Rng,
    out: String,
    indent: usize,
    count: usize,
    funs: Vec<Fun>,
    /// Is it for the old engine too? That builds a program where a `fun` stays with what a place had.
    is_for_old: bool,
}

#[derive(Clone)]
struct Fun {
    name: String,
    reads: Vec<&'static str>,
    changes: Option<&'static str>,
}

/// Two functions: one with all the places, and `name`, which calls that.
pub fn function(rng: &mut Rng, name: &str, is_for_old: bool) -> String {
    let mut g = Gen { rng, out: String::new(), indent: 0, count: 0, funs: Vec::new(), is_for_old };
    let more = if is_for_old { "" } else { " (word: &mut &String) (best: &mut Best)" };
    g.line(&format!(
        "let {name}_with{more} (holder: &mut Holder) (pair: &mut Pair) (all: &mut Vector<&String>) (words: \
         &Vector<String>) (few: &Vector<u8>) ="
    ));
    g.indent = 1;
    g.line("let mut mine = Holder { text: words[1], many: few }");
    g.line("let mut last = &words[2]");
    g.line("let mut numbers = few");

    for _ in 0..4 + g.rng.below(6) {
        g.statement(1);
    }

    for fun in g.funs.clone() {
        g.line(&format!("{} ()", fun.name));
    }

    if !is_for_old {
        g.line("print \"#{word} #{best.word}\"");
    }

    g.line("print \"#{holder.text} #{pair.first.text} #{pair.text} #{all:?}\"");
    g.line("print \"#{mine.text} #{last} #{holder.many:?} #{pair.first.many:?} #{mine.many:?} #{numbers:?}\"");
    g.out.push('\n');
    let text = "let NAME (seed_n: i32) =
  let words = [\"a\", \"bc\", \"def\", \"#{seed_n}\"]
  let (few, none) = ([1, 2, 3], [])
  let (mut word, mut other) = (&words[0], &words[1])
  let mut holder = Holder { text: &words[0], many: &few }
  let mut first = Holder { text: &words[3], many: &none }
  let mut pair = Pair { first: &mut first, text: &words[2] }
  let mut best = Best { word: &mut other }
  let mut all = [&words[0], &words[2]]
  NAME_withMORE &mut holder &mut pair &mut all words few
  print \"#{word} #{holder.text} #{first.text} #{first.many:?} #{other} #{all:?}\"

";
    let (text, more) = match is_for_old {
        true => (text.replace("  let mut best = Best { word: &mut other }\n", ""), ""),
        false => (text.into(), " &mut word &mut best"),
    };
    g.out + &text.replace("MORE", more).replace("NAME", name)
}

impl Gen<'_> {
    fn line(&mut self, text: &str) {
        writeln!(self.out, "{}{text}", "  ".repeat(self.indent)).unwrap();
    }
    fn name(&mut self, of: &str) -> String {
        self.count += 1;
        format!("{of}{}", self.count)
    }

    fn place(&mut self) -> &'static str {
        if self.rng.chance(1, 4) {
            *self.rng.pick(&LISTS)
        } else {
            self.text()
        }
    }
    fn text(&mut self) -> &'static str {
        *self.rng.pick(if self.is_for_old { &TEXTS[2..] } else { &TEXTS })
    }
    /// What this place can get.
    fn value(&mut self, place: &str) -> String {
        if LISTS.contains(&place) {
            let other = *self.rng.pick(&LISTS);
            return if self.rng.chance(2, 3) || other == place { "few".into() } else { other.into() };
        }

        match self.rng.below(5) {
            0 => "last".into(),
            1 => "mine.text".into(),
            n => format!("&words[{}]", n - 1),
        }
    }
    fn look(&mut self, place: &str) -> String {
        match (LISTS.contains(&place), self.rng.below(3)) {
            (true, 0) => format!("print {place}.len"),
            (true, _) => format!("print \"#{{{place}:?}}\""),
            (false, 0) => format!("print {place}"),
            (false, 1) => format!("print \"#{{{place}}} #{{{place}.len}}\""),
            (false, _) => format!("with_text {place} fun it -> print it.upper"),
        }
    }

    /// Calls what changes this place for the last time.
    fn end_changes(&mut self, place: &str) {
        self.end(|fun| fun.changes == Some(place));
    }
    fn end(&mut self, is_over: impl Fn(&Fun) -> bool) {
        let (over, rest) = std::mem::take(&mut self.funs).into_iter().partition(is_over);
        self.funs = rest;
        let over: Vec<Fun> = over;

        for fun in over {
            if self.rng.chance(1, 2) {
                self.line(&format!("{} ()", fun.name));
            }
        }
    }
    /// The place gets something else now.
    fn end_all_of(&mut self, place: &str) {
        self.end_changes(place);

        if self.is_for_old {
            self.end(|fun| fun.reads.contains(&place));
        }
    }

    fn replace(&mut self) {
        let place = self.place();
        let value = self.value(place);
        self.end_changes(&value);
        self.end_all_of(place);
        self.line(&format!("{place} = {value}"));
    }
    /// A `fun` that stays with what it took along.
    fn new_look(&mut self) {
        let (name, place, other) = (self.name("look"), self.place(), self.place());
        [place, other].iter().for_each(|place| self.end_changes(place));
        let (one, two) = (self.look(place), self.look(other));

        if self.rng.chance(1, 3) {
            self.line(&format!("let {name} = fun () ->"));
            self.line(&format!("  {one}"));
            self.line(&format!("  {two}"));
        } else {
            self.line(&format!("let {name} = fun () -> {one}"));
        }

        self.funs.push(Fun { name, reads: vec![place, other], changes: None });
    }
    /// A `fun` that changes what it reads.
    fn new_change(&mut self) {
        let (name, place) = (self.name("change"), self.place());
        let value = self.value(place);
        self.end_changes(&value);
        self.end_all_of(place);
        let (before, after) = (self.look(place), self.look(place));
        self.line(&format!("let {name} = fun () ->"));
        self.line(&format!("  {before}"));
        self.line(&format!("  {place} = {value}"));

        if self.rng.chance(1, 2) {
            self.line(&format!("  {after}"));
        }

        self.funs.push(Fun { name, reads: Vec::new(), changes: Some(place) });
    }
    fn call(&mut self) {
        if self.funs.is_empty() {
            return self.new_look();
        }

        let fun = self.rng.pick(&self.funs).name.clone();
        let call = if self.rng.chance(1, 3) { format!("twice {fun}") } else { format!("{fun} ()") };
        self.line(&call);
    }
    /// Each round has a `fun` of its own, and may replace what the last one left.
    fn rounds(&mut self, depth: usize) {
        let place = self.text();
        self.end_all_of(place);
        let look = self.look(place);
        let of = std::mem::take(&mut self.funs);
        self.line("for each in words");
        self.indent += 1;
        self.line(&format!("let shown = fun () -> {look}"));

        if self.is_for_old {
            self.line("shown ()");
        }

        self.line(&format!("if each.len > {place}.len then {place} = each"));

        if depth > 0 {
            self.statement(depth - 1);
        }

        for fun in std::mem::replace(&mut self.funs, of) {
            self.line(&format!("{} ()", fun.name));
        }

        if !self.is_for_old {
            self.line("shown ()");
        }

        self.indent -= 1;
    }

    fn statement(&mut self, depth: usize) {
        match self.rng.below(10) {
            0..3 => self.new_look(),
            3..5 => self.new_change(),
            5..8 => self.replace(),
            8 => self.call(),
            _ if depth > 0 => self.rounds(depth),
            _ => self.replace(),
        }
    }
}
