//! Random functions with a `fun` that lends what it gets or what is outside, kept in a variable,
//! called and given to other functions, while what it lends is changed. Some are wrong.

use super::Rng;
use std::fmt::Write as _;

pub const PRELUDE: &str = r#"struct Person deriving Debug, Clone
  name: String
  age: u32

struct Pair<T> deriving Debug
  a: T
  b: usize

let apply<T, U> (x: &T) (f: &T -> U) : U = f x

let twice<U> (f: usize -> U) : (U, U) = (f 0, f 1)

let pick (all: &Vector<Person>) (f: &Vector<Person> -> &Person) : &Person = f all

let better (a: &Person) (b: &Person) (f: &Person -> &Person -> &Person) : &Person = f a b

let person (name: &String) (age: u32) = Person { name: name.upper, age }

let with_own (f: &Person -> &Person) : u32 =
  let own = person "own" 50
  (f own).age

struct Look
  age: &Person -> u32

struct Choice
  one: &Person -> &Person

"#;

/// What a `fun` gets.
#[derive(Clone, Copy, PartialEq)]
enum Given {
    Person,
    People,
    Number,
}

/// What a `fun` gives back.
#[derive(Clone, Copy, PartialEq)]
enum Lent {
    Person,
    Name,
    Maybe,
    Both,
    List,
    Pair,
    Age,
}

/// What a `fun` with a `&mut Person` gives back.
#[derive(Clone, Copy)]
enum Part {
    Age,
    Whole,
    Name,
}

/// The names that can be used at one place.
#[derive(Clone, Default)]
struct Names {
    persons: Vec<String>,
    lent: Vec<String>,
    lists: Vec<String>,
    numbers: Vec<String>,
    /// Variables with a `&Person`, which can get another one: also parameters, and names of loops
    /// and patterns.
    kept: Vec<String>,
    funs: Vec<(String, Vec<Given>, Lent)>,
    changing: Vec<(String, Part)>,
    results: Vec<(String, Lent)>,
}

struct Gen<'r> {
    rng: &'r mut Rng,
    out: String,
    indent: usize,
    count: usize,
    /// May a `fun` lend a `&mut`? `run` builds such a program, so it isn't interpreted.
    changes: bool,
    /// A loop starts only up to here. The whole program would run for minutes with a function that
    /// has loops in loops and is called in others.
    deepest: usize,
}

pub fn function(rng: &mut Rng, name: &str, changes: bool) -> String {
    let mut g = Gen { rng, changes, out: String::new(), indent: 0, count: 0, deepest: 1 };
    let last = g.rng.chance(1, 2).then(|| g.lending(&format!("{name}_last")));
    g.deepest = 3;
    g.line(&format!("let {name} (seed_n: i32) ="));
    g.values();

    let lists = vec!["people".into(), "others".into()];
    let funs = last.into_iter().collect();
    let mut names = Names { persons: vec!["zed".into()], lists, funs, ..Names::default() };
    g.fun(&mut names, 0);
    let steps = 4 + g.rng.below(7);
    g.steps(&mut names, steps);

    for _ in 0..2.min(names.results.len()) {
        let (name, of) = g.rng.pick(&names.results).clone();
        g.line(&format!("print {}", shown(&name, of)));
    }

    g.line("print \"end:#{seed_n} #{count}\"");
    g.out.push('\n');
    g.out
}

/// A result as something that `print` takes.
fn shown(name: &str, of: Lent) -> String {
    match of {
        Lent::Person => format!("{name}.name"),
        Lent::Name | Lent::Age => name.into(),
        Lent::Maybe | Lent::Both => format!("\"#{{{name}:?}}\""),
        Lent::List => format!("{name}.len"),
        Lent::Pair => format!("{name}.a.name"),
    }
}

/// In parentheses if it isn't one word.
fn alone(part: &str) -> String {
    match part.contains(' ') && !part.starts_with('(') {
        true => format!("({part})"),
        false => part.into(),
    }
}

/// The name of a `&Person`.
fn name_of(part: &str) -> String {
    match part.strip_prefix('&') {
        Some(place) => format!("&{place}.name"),
        None => format!("&{part}.name"),
    }
}

impl Gen<'_> {
    fn line(&mut self, s: &str) {
        writeln!(self.out, "{:1$}{s}", "", self.indent * 2).unwrap();
    }
    fn new(&mut self, letter: &str) -> String {
        self.count += 1;
        format!("{letter}{}", self.count)
    }

    fn values(&mut self) {
        self.indent = 1;
        self.line("let mut people = [person \"Ada\" 36, person \"Bob\" 40]");
        self.line("let mut others = [person \"Cy\" 7, person \"Di\" 70]");
        self.line("let mut zed = person \"Zed\" 1");
        self.line("let mut count = 0u32");
        self.line("let mut ages = [0u32]");
    }

    /// A function of the module that lends what it gets, and may give a parameter another borrow.
    fn lending(&mut self, name: &str) -> (String, Vec<Given>, Lent) {
        let mut names = Names::default();
        let mut given = vec![Given::Person];
        given.extend((0..self.rng.below(3)).map(|_| *self.rng.pick(&[Given::Person, Given::Person, Given::People])));
        let params = self.params(&given, &mut names, 2);

        self.line(&format!("let {name}{params} : &Person ="));
        self.values();
        let own = names.clone();

        // What is made here can't be lent, so it is seldom used.
        if self.rng.chance(1, 4) {
            names.lists.push("others".into());
        }

        let steps = 2 + self.rng.below(4);
        self.steps(&mut names, steps);
        self.line("print \"last:#{zed.name} #{count} #{people.len} #{others.len} #{ages.len}\"");
        let from = if self.rng.chance(1, 2) { &own } else { &names };
        let value = self.person(from, 0);
        self.line(&value);
        self.indent = 0;
        self.out.push('\n');
        (name.into(), given, Lent::Person)
    }
    /// ` (x1: &Person) (mut x2: &Person)`, whose names can be used from then on. One of `mutable`
    /// can get another borrow.
    fn params(&mut self, given: &[Given], names: &mut Names, mutable: usize) -> String {
        let mut params = String::new();

        for kind in given {
            let x = self.new("x");
            let is_mut = *kind == Given::Person && self.rng.chance(1, mutable);
            let (ty, place) = match kind {
                Given::Person => ("&Person", &mut names.lent),
                Given::People => ("&Vector<Person>", &mut names.lists),
                Given::Number => ("usize", &mut names.numbers),
            };
            place.push(x.clone());
            write!(params, " ({}{x}: {ty})", if is_mut { "mut " } else { "" }).unwrap();

            if is_mut {
                names.kept.push(x);
            }
        }

        params
    }

    fn index(&mut self, names: &Names) -> String {
        match names.numbers.is_empty() || self.rng.chance(1, 2) {
            true => self.rng.below(2).to_string(),
            false => format!("({} % 2)", self.rng.pick(&names.numbers)),
        }
    }
    fn test(&mut self, names: &Names) -> String {
        let mut all: Vec<String> = Vec::new();
        all.extend(names.persons.iter().chain(&names.lent).map(|p| format!("{p}.age > 37")));
        all.extend(names.lists.iter().map(|l| format!("{l}.len > 1")));
        all.extend(names.numbers.iter().map(|n| format!("{n} == 0")));
        self.rng.pick(&all).clone()
    }

    fn list(&mut self, names: &Names) -> String {
        match names.lists.is_empty() {
            true => "people".into(),
            false => self.rng.pick(&names.lists).clone(),
        }
    }

    /// A `&Person`.
    fn person(&mut self, names: &Names, depth: usize) -> String {
        if depth < 2 && self.rng.chance(1, 5) {
            let (test, a, b) = (self.test(names), self.person(names, depth + 1), self.person(names, depth + 1));
            return format!("(if {test} then {a} else {b})");
        }

        if depth < 2 && !names.lists.is_empty() && self.rng.chance(1, 8) {
            let list = self.rng.pick(&names.lists).clone();
            let (i, other) = (self.index(names), self.person(names, depth + 1));
            return format!("({list}.get {i} |> .unwrap_or {})", alone(&other));
        }

        let funs: Vec<_> = names.funs.iter().filter(|f| f.2 == Lent::Person).cloned().collect();

        if depth < 2 && !funs.is_empty() && self.rng.chance(2, 5) {
            let fun = self.rng.pick(&funs).clone();
            return format!("({})", self.call(&fun, names));
        }

        let mut all: Vec<String> = names.persons.iter().map(|p| format!("&{p}")).collect();
        all.extend(names.lent.iter().cloned());

        for list in &names.lists {
            let i = self.index(names);
            all.push(format!("&{list}[{i}]"));
        }

        match all.is_empty() {
            true => "&zed".into(),
            false => self.rng.pick(&all).clone(),
        }
    }
    fn call(&mut self, (name, given, _): &(String, Vec<Given>, Lent), names: &Names) -> String {
        let mut call = name.clone();

        for g in given {
            let arg = match g {
                Given::Person if self.rng.chance(1, 12) => format!("(person \"tmp\" {})", self.rng.below(50)),
                Given::Person => alone(&self.person(names, 1)),
                Given::People => self.list(names),
                Given::Number => self.index(names),
            };
            write!(call, " {arg}").unwrap();
        }

        call
    }
    fn body(&mut self, names: &Names, of: Lent) -> String {
        let a = self.person(names, 0);

        match of {
            Lent::Person => a,
            Lent::Name => name_of(&a),
            Lent::Maybe if names.lists.is_empty() => format!("Some {}", alone(&a)),
            Lent::Maybe => {
                let list = self.rng.pick(&names.lists).clone();
                format!("{list}.get {}", self.index(names))
            }
            Lent::Both => {
                let b = self.person(names, 0);
                format!("({a}, {})", name_of(&b))
            }
            Lent::List => format!("[{a}, {}]", self.person(names, 0)),
            Lent::Pair => format!("Pair {{ a: {a}, b: 1 }}"),
            Lent::Age => format!("{}.age", a.trim_start_matches('&')),
        }
    }

    /// `let f1 = fun (x2: &Person) -> …`
    fn fun(&mut self, names: &mut Names, depth: usize) {
        if self.changes && self.rng.chance(1, 7) {
            return self.changing_fun(names);
        }

        let f = self.new("f");
        let of = [Lent::Person, Lent::Name, Lent::Maybe, Lent::Both, Lent::List, Lent::Pair, Lent::Age];
        let of = if self.rng.chance(1, 3) { Lent::Person } else { *self.rng.pick(&of) };
        // Half of them lend only what they get.
        let mut inner = match self.rng.chance(1, 2) {
            true => Names { funs: names.funs.clone(), ..Names::default() },
            false => names.clone(),
        };
        let kinds = [Given::Person, Given::Person, Given::Person, Given::People, Given::Number];
        let given: Vec<_> = (0..1 + self.rng.below(5) / 4).map(|_| *self.rng.pick(&kinds)).collect();
        let params = self.params(&given, &mut inner, 4);

        if inner.persons.is_empty() && inner.lent.is_empty() && inner.lists.is_empty() {
            (inner.persons, inner.lists) = (names.persons.clone(), names.lists.clone());
        }

        let moves = if self.rng.chance(1, 16) { "move " } else { "" };
        let head = format!("let {f} = {moves}fun{params} ->");

        if depth > 1 || self.rng.chance(1, 2) {
            let body = self.body(&inner, of);
            self.line(&format!("{head} {body}"));
        } else {
            self.line(&head);
            self.indent += 1;

            if self.rng.chance(2, 5) {
                self.line(if moves.is_empty() { "count += 1" } else { "ages.push 1" });
            }
            if self.rng.chance(1, 8) {
                self.line("ages.push 2");
                self.line("print ages.len");
            }
            if self.rng.chance(2, 5) {
                self.fun(&mut inner, depth + 1);
            }
            if self.rng.chance(1, 3) {
                let (body, test) = (self.body(&inner, of), self.test(&inner));
                self.line(&format!("return {body} if {test}"));
            }

            let kept: Vec<_> = names.kept.iter().chain(&inner.kept).cloned().collect();

            if self.rng.chance(2, 5) && !kept.is_empty() {
                let (kept, value) = (self.rng.pick(&kept).clone(), self.person(&inner, 0));
                self.line(&format!("{kept} = {value}"));
            }

            let body = self.body(&inner, of);
            self.line(&body);
            self.indent -= 1;
        }

        names.funs.push((f, given, of));
    }
    fn changing_fun(&mut self, names: &mut Names) {
        let (f, x) = (self.new("f"), self.new("x"));
        let part = *self.rng.pick(&[Part::Age, Part::Age, Part::Whole, Part::Name]);
        let given = match part {
            Part::Age => format!("&mut {x}.age"),
            Part::Whole => format!("&mut *{x}"),
            Part::Name => format!("&{x}.name"),
        };
        self.line(&format!("let {f} = fun ({x}: &mut Person) ->"));
        self.indent += 1;

        if self.rng.chance(1, 3) {
            self.line("count += 1");
        }
        if self.rng.chance(1, 2) {
            self.line(&format!("{x}.age += 1"));
        }
        if self.rng.chance(1, 5) && !matches!(part, Part::Whole) {
            self.line(&format!("return {given} if {x}.age > 40"));
        }

        self.line(&given);
        self.indent -= 1;
        names.changing.push((f, part));
    }
    fn call_changing(&mut self, names: &mut Names) {
        let (f, part) = self.rng.pick(&names.changing).clone();
        let (m, i) = (self.new("m"), self.index(names));
        let place = self.rng.pick(&["zed".into(), format!("people[{i}]"), format!("others[{i}]")]).clone();
        self.line(&format!("let {m} = {f} &mut {place}"));

        for _ in 0..self.rng.below(3) {
            match part {
                _ if self.rng.chance(1, 2) => self.steps(names, 1),
                Part::Age => self.line(&format!("{m} += 1")),
                Part::Whole => self.line(&format!("{m}.age += 1")),
                Part::Name => self.line(&format!("print {m}")),
            }
        }

        let end = if matches!(part, Part::Whole) { ".name" } else { "" };
        self.line(&format!("print {m}{end}"));
    }

    fn steps(&mut self, names: &mut Names, count: usize) {
        for _ in 0..count {
            match self.rng.below(24) {
                0..=2 => self.fun(names, 0),
                3 | 4 if !names.changing.is_empty() => self.call_changing(names),
                3..=8 if !names.funs.is_empty() => {
                    let fun = self.rng.pick(&names.funs).clone();
                    let (r, call) = (self.new("r"), self.call(&fun, names));

                    if self.rng.chance(1, 5) {
                        let said = match fun.2 {
                            Lent::List => format!("({call})[1].name"),
                            of => shown(&format!("({call})"), of),
                        };
                        self.line(&format!("print {said}"));
                        continue;
                    }

                    self.line(&format!("let {r} = {call}"));

                    if fun.2 == Lent::Person {
                        names.lent.push(r.clone());
                    }

                    names.results.push((r, fun.2));
                }
                9 | 10 if !names.results.is_empty() => {
                    let (name, of) = self.rng.pick(&names.results).clone();
                    self.line(&format!("print {}", shown(&name, of)));
                }
                11 => {
                    let list = *self.rng.pick(&["people", "others"]);
                    let all = [format!("{list}[0].age += 1"), format!("{list}.push (person \"new\" 5)")];
                    let person = format!("{}.age += 1", names.persons.last().map_or("zed", |p| p));
                    let change = self.rng.pick(&[all[0].clone(), all[1].clone(), person]).clone();
                    self.line(&change);
                }
                12 | 13 if self.indent <= self.deepest => {
                    let (n, w) = (self.new("n"), self.new("w"));
                    self.line(&format!("for {n} in 0usize..2"));
                    self.indent += 1;
                    self.line(&format!("let mut {w} = person \"in\" 9"));
                    let mut inner = names.clone();
                    inner.persons.push(w);
                    inner.numbers.push(n);
                    let steps = 1 + self.rng.below(3);
                    self.steps(&mut inner, steps);
                    self.line("print \".\"");
                    self.indent -= 1;
                }
                14 => {
                    let (k, value) = (self.new("k"), self.person(names, 0));
                    self.line(&format!("let mut {k} = {value}"));
                    names.lent.push(k.clone());
                    names.kept.push(k);
                }
                15 | 16 if !names.kept.is_empty() => {
                    let (kept, value) = (self.rng.pick(&names.kept).clone(), self.person(names, 0));
                    self.line(&format!("{kept} = {value}"));
                }
                17..=19 => self.with_new_name(names),
                _ => self.give(names),
            }
        }
    }
    /// A loop or a pattern, whose name for a `&Person` can get another one.
    fn with_new_name(&mut self, names: &mut Names) {
        let (k, n) = (self.new("k"), self.new("n"));
        let list = self.list(names);
        let mut inner = names.clone();
        let mut end = None;

        let has_loops = self.indent <= self.deepest;

        match self.rng.below(if has_loops { 5 } else { 1 }) {
            0 => {
                let (a, b) = (self.person(names, 0), self.person(names, 0));
                self.line(&format!("let (mut {k}, mut {n}) = ({a}, {b})"));
                names.lent.extend([k.clone(), n.clone()]);
                return names.kept.extend([k, n]);
            }
            1 => self.line(&format!("for mut {k} in &{list}")),
            2 => {
                self.line(&format!("for ({n}, mut {k}) in {list}.iter.enumerate"));
                inner.numbers.push(n);
            }
            3 => {
                let i = self.index(names);
                self.line(&format!("if let Some (mut {k}) = {list}.get {i} then"));
            }
            _ => {
                self.line(&format!("match &{list} with"));
                self.line(&format!("  | [mut {k}, ..] ->"));
                self.indent += 1;
                end = Some("  | [] -> ()");
            }
        }

        inner.lent.push(k.clone());
        inner.kept.push(k.clone());
        self.indent += 1;
        let value = self.person(&inner, 0);

        if self.rng.chance(1, 2) {
            self.line(&format!("{k} = {value}"));
        }

        let steps = 1 + self.rng.below(3);
        self.steps(&mut inner, steps);
        self.line(&format!("print {k}.name"));
        self.indent -= 1;

        if let Some(end) = end {
            self.indent -= 1;
            self.line(end);
        }
    }

    /// Gives a `fun` to a function that calls it.
    fn give(&mut self, names: &mut Names) {
        let Some((f, given, of)) = (!names.funs.is_empty()).then(|| self.rng.pick(&names.funs).clone()) else {
            return self.fun(names, 0);
        };
        let r = self.new("r");
        let list = self.list(names);
        let person = alone(&self.person(names, 1));
        let mut all = Vec::new();

        match given[..] {
            [Given::Person] => {
                all.push((format!("{list}.map {f}"), format!("{r}.len")));
                all.push((format!("{list}.iter.map {f} |> .last"), format!("\"#{{{r}.is_some}}\"")));
                all.push((format!("apply {person} {f}"), shown(&r, of)));

                match of {
                    Lent::Maybe => all.push((format!("{list}.filter_map {f}"), format!("{r}.len"))),
                    Lent::Person => {
                        all.push((format!("with_own {f}"), r.clone()));
                        all.push((format!("Choice {{ one: fun p -> {f} p }}"), format!("({r}.one {person}).name")));
                    }
                    Lent::Age => {
                        let new_line = format!("\n{:1$}", "", self.indent * 2 + 2);
                        let own = format!("let own = person \"own\" 5{new_line}g {person} + g own");
                        let gets = format!("fun (g: &Person -> u32) ->{new_line}{own}");
                        all.push((gets, format!("({r} {f})")));
                        all.push((format!("Look {{ age: fun p -> {f} p }}"), format!("({r}.age {person})")));
                    }
                    _ => {}
                }
            }
            [Given::Number] => {
                all.push((format!("twice {f}"), format!("\"#{{{r}:?}}\"")));
                all.push((format!("(0usize..2).map {f}"), format!("{r}.len")));
            }
            [Given::People] if of == Lent::Person => all.push((format!("pick {list} {f}"), format!("{r}.name"))),
            [Given::Person, Given::Person] if of == Lent::Person => {
                all.push((format!("{list}.iter.fold {person} {f}"), format!("{r}.name")));
                let other = alone(&self.person(names, 1));
                all.push((format!("better {person} {other} {f}"), format!("{r}.name")));
            }
            _ => return,
        }

        let (call, said) = self.rng.pick(&all).clone();
        self.line(&format!("let {r} = {call}"));

        if self.rng.chance(2, 3) {
            self.line(&format!("print {said}"));
        }
    }
}
