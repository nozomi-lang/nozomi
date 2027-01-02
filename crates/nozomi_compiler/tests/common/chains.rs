//! Random functions with chains of steps, which often stop before the last item, and with a `fun`
//! that changes what is around it or what it has itself. What they do is printed when they do it,
//! so the output shows the order.

use super::Rng;
use std::fmt::Write as _;

pub const PRELUDE: &str = r##"struct Countdown
  left: i32

impl Iterator for Countdown
  type Item = i32

  let next &mut self =
    print "next of #{self.left}"
    return None if self.left <= 0
    self.left -= 1
    Some self.left

let down (left: i32) = Countdown { left }

struct Holder
  list: &Vector<i32>
  by: i32

let say (n: i32) : i32 =
  print "say #{n}"
  n

let maybe (n: i32) : i32? = if n % 3 == 0 then None else Some n

let checked (n: i32) : Result<i32, String> = if n < 0 then Err "#{n} is negative" else Ok n

let apply (f: i32 -> i32) (n: i32) : i32 = f n

let twice (f: i32 -> i32) (n: i32) : i32 = f (f n)

let each (all: &Vector<i32>) (f: i32 -> ()) =
  for x in all
    f x

let adder (by: i32) : i32 -> i32 = move fun x -> x +% by

let evens (all: &Vector<i32>) : Lazy<i32> = all.lazy.filter fun x -> x % 2 == 0

let raised (all: Lazy<i32>) (by: i32) : Lazy<i32> = all.map move fun x -> x +% by

"##;

/// What a chain gives.
#[derive(Clone, Copy, PartialEq)]
enum Item {
    Number,
    Text,
    /// A borrowed one.
    Word,
}

/// What a `fun` gives.
enum Gives {
    Number,
    Test,
    Other,
}

struct Gen<'r> {
    rng: &'r mut Rng,
    out: String,
    depth: usize,
    count: usize,
    /// Names with a number, and with a function from a number to a number.
    numbers: Vec<String>,
    funs: Vec<String>,
    /// May a `fun` change `count` and `log` here? Two of them in one chain can't.
    can_change: bool,
}

pub fn function(rng: &mut Rng, name: &str) -> String {
    let out = format!("let {name} (n: i32) =\n");
    let mut g = Gen { rng, out, depth: 1, count: 0, numbers: vec!["n".into()], funs: vec![], can_change: true };
    g.values();

    for _ in 0..3 + g.rng.below(6) {
        g.statement();
    }

    g.line("print \"#{count} #{log:?} #{xs:?}\"");
    g.out.push('\n');
    g.out
}

impl Gen<'_> {
    fn line(&mut self, text: &str) {
        writeln!(self.out, "{:1$}{text}", "", self.depth * 2).unwrap();
    }
    fn new(&mut self, letter: &str) -> String {
        self.count += 1;
        format!("{letter}{}", self.count)
    }

    fn values(&mut self) {
        let count = self.rng.below(8);
        let xs: Vec<String> = (0..count).map(|_| self.small()).collect();
        self.line(&format!("let mut xs: Vector<i32> = [{}]", xs.join(", ")));
        let count = self.rng.below(5);
        let words: Vec<_> =
            (0..count).map(|_| *self.rng.pick(&["\"tea\"", "\"a\"", "\"\"", "\"milk\"", "\"jam\""])).collect();
        self.line(&format!("let words: Vector<String> = [{}]", words.join(", ")));
        self.line("let mut count = 0i32");
        self.line("let mut log: Vector<i32> = []");
        let limit = self.small();
        self.line(&format!("let limit: i32 = {limit}"));
        self.numbers.push("limit".into());
    }
    fn small(&mut self) -> String {
        match self.rng.below(12) {
            0 => "n".into(),
            1 => "2147483647".into(),
            n => (n as i32 - 4).to_string(),
        }
    }

    // ---- numbers and tests

    fn number(&mut self, depth: usize) -> String {
        if depth == 0 || self.rng.chance(1, 4) {
            return if self.rng.chance(1, 4) {
                format!("{}i32", self.rng.below(6))
            } else {
                self.rng.pick(&self.numbers).clone()
            };
        }

        let (a, b) = (self.number(depth - 1), self.number(depth - 1));

        match self.rng.below(18) {
            0 => format!("({a} + {b})"),
            1 => format!("({a} * {b})"),
            2 => format!("({a} / {b})"),
            3..=5 => format!("({a} +% {b})"),
            6 => format!("({a} -% {b})"),
            7 => format!("({a} % 5)"),
            8 | 9 => format!("(say {a})"),
            10 => format!("(if {} then {a} else {b})", self.test(depth - 1)),
            11 => format!("(maybe {a} |> .map (fun v -> v -% {b}) |> .unwrap_or_else (fun () -> {b}))"),
            12 => {
                format!("(checked {a} |> .map (fun v -> v +% 1) |> .unwrap_or_else (fun e -> i32.truncate_from e.len))")
            }
            13 => format!("(checked {a} |> .map_err (fun e -> e.len) |> .unwrap_or {b})"),
            14 if !self.funs.is_empty() => format!("({} {a})", self.rng.pick(&self.funs)),
            15 if !self.funs.is_empty() => {
                let to = *self.rng.pick(&["apply", "twice"]);
                format!("({to} {} {a})", self.rng.pick(&self.funs))
            }
            16 => format!("(twice (fun v -> v +% {b}) {a})"),
            _ => a,
        }
    }
    fn test(&mut self, depth: usize) -> String {
        let (a, b) = (self.number(depth), self.number(0));
        let sign = *self.rng.pick(&["<", "<=", ">", ">=", "==", "!="]);

        match self.rng.below(5) {
            0 => format!("{a} % 2 == 0"),
            1 => format!("({a} {sign} {b} && {b} != 2)"),
            _ => format!("{a} {sign} {b}"),
        }
    }

    // ---- functions

    /// A `fun` with these names for numbers, whose result `last` makes.
    fn fun(&mut self, params: &[&str], gives: Gives, last: impl FnOnce(&mut Self) -> String) -> String {
        let names = self.numbers.len();
        let mut all = Vec::new();

        for letter in params {
            let name = if letter.len() == 1 { self.new(letter) } else { letter.to_string() };

            if letter.len() == 1 && *letter != "w" {
                self.numbers.push(name.clone());
            }

            all.push(name);
        }

        let moves = if self.rng.chance(1, 8) { "move " } else { "" };
        let head = format!("{moves}fun {} ->", all.join(" "));
        let text = if self.rng.chance(2, 3) {
            format!("({head} {})", last(self))
        } else {
            self.depth += 1;
            let mut text = format!("({head}");

            if self.can_change && moves.is_empty() && self.rng.chance(2, 3) {
                self.can_change = false;
                let by = self.number(0);
                self.add(&mut text, &format!("count = count +% {by}"));
                self.add(&mut text, "log.push count");

                if self.rng.chance(1, 3) {
                    self.numbers.push("count".into());
                }
            }
            if self.rng.chance(1, 2) {
                let n = self.rng.pick(&self.numbers).clone();
                self.add(&mut text, &format!("print \"in #{{{n}}}\""));
            }
            if self.rng.chance(1, 4) {
                let early = match gives {
                    Gives::Number => self.number(0),
                    Gives::Test => self.rng.pick(&["true", "false"]).to_string(),
                    Gives::Other => String::new(),
                };

                if !early.is_empty() {
                    let test = self.test(0);
                    self.add(&mut text, &format!("return {early} if {test}"));
                }
            }

            let last = last(self);
            self.add(&mut text, &last);
            self.depth -= 1;
            write!(text, "\n{:1$})", "", self.depth * 2).unwrap();
            text
        };
        self.numbers.truncate(names);
        text
    }
    fn add(&self, text: &mut String, line: &str) {
        write!(text, "\n{:1$}{line}", "", self.depth * 2).unwrap();
    }
    fn to_number(&mut self) -> String {
        match self.rng.below(12) {
            0 if !self.funs.is_empty() => self.rng.pick(&self.funs).clone(),
            1 => "say".into(),
            2 => format!("(adder {})", self.number(0)),
            _ => self.fun(&["x"], Gives::Number, |g| g.number(2)),
        }
    }
    fn to_test(&mut self, item: Item) -> String {
        match item {
            Item::Number => self.fun(&["x"], Gives::Test, |g| g.test(1)),
            _ => {
                let w = self.new("w");
                let length = self.rng.below(4);
                self.fun(&[&w], Gives::Test, |_| format!("{w}.len > {length}"))
            }
        }
    }

    // ---- chains

    /// Where a chain starts.
    fn start(&mut self) -> (String, Item) {
        let lazy = if self.rng.chance(1, 4) { ".lazy" } else { "" };

        match self.rng.below(13) {
            0..=3 => (format!("xs{lazy}"), Item::Number),
            4 | 5 => (format!("words{lazy}"), Item::Word),
            6 => (format!("(0i32..{}){lazy}", self.rng.below(9)), Item::Number),
            7 => (format!("({}i32..={}){lazy}", self.rng.below(3), self.rng.below(7)), Item::Number),
            8 | 9 => (format!("(down {}).lazy", self.rng.below(7)), Item::Number),
            10 => ("(evens &xs)".into(), Item::Number),
            11 => (format!("(raised (evens &xs) {})", self.number(0)), Item::Number),
            _ => (format!("[{}, {}, {}]{lazy}", self.small(), self.small(), self.number(1)), Item::Number),
        }
    }

    fn chain(&mut self, steps: usize) -> (String, Item) {
        let (mut chain, mut item) = self.start();

        for _ in 0..steps {
            let (step, gives) = self.step(item);
            write!(chain, " |> {step}").unwrap();
            item = gives;
        }

        (chain, item)
    }

    fn step(&mut self, item: Item) -> (String, Item) {
        let few = self.rng.below(5);

        let step = match self.rng.below(20) {
            0 | 1 => format!(".filter {}", self.to_test(item)),
            2 | 3 => format!(".take {few}"),
            4 => format!(".skip {few}"),
            5 => format!(".step_by {}", if self.rng.chance(1, 12) { 0 } else { 1 + few }),
            6 | 7 => format!(".take_while {}", self.to_test(item)),
            8 => format!(".skip_while {}", self.to_test(item)),
            9 => ".reversed".into(),
            10 if item == Item::Number => format!(
                ".inspect {}",
                self.fun(&["x"], Gives::Other, |g| {
                    format!("print \"see #{{{}}}\"", g.numbers[g.numbers.len() - 1])
                })
            ),
            _ if item == Item::Number => return self.step_of_numbers(),
            10..=13 if item == Item::Word => return (".map .clone".into(), Item::Text),
            _ => {
                let w = self.new("w");

                return match self.rng.below(4) {
                    0 => (format!(".map (fun {w} -> \"<#{{{w}}}>\")"), Item::Text),
                    1 => (".enumerate |> .map (fun (i, w) -> i32.truncate_from (w.len * 2 + i))".into(), Item::Number),
                    _ => (
                        format!(".map {}", self.fun(&[&w], Gives::Number, |_| format!("i32.truncate_from {w}.len"))),
                        Item::Number,
                    ),
                };
            }
        };
        (step, item)
    }
    fn step_of_numbers(&mut self) -> (String, Item) {
        let few = self.rng.below(4);

        let step = match self.rng.below(17) {
            0..=3 => format!(".map {}", self.to_number()),
            4 => {
                let x = self.new("x");
                return (format!(".map (fun {x} -> \"#{{{x}}}\")"), Item::Text);
            }
            5 => ".enumerate |> .map (fun (i, x) -> x +% i32.truncate_from i)".into(),
            6 => ".enumerate |> .filter (fun (i, x) -> i % 2 == 0 || x > 2) |> .map (fun (_, x) -> x)".into(),
            7 | 8 => {
                let other = self.other();
                format!(".zip {other} |> .map (fun (a, b) -> a -% b)")
            }
            9 => format!(".chain {}", self.other()),
            10 => {
                let (start, all) = (self.number(0), self.new("s"));
                let fun = self.fun(&["x"], Gives::Other, |g| {
                    let x = g.numbers[g.numbers.len() - 1].clone();
                    format!("({all} +% {x}, {all} -% {x})")
                });
                format!(".scan {start} {}", fun.replacen("fun ", &format!("fun {all} "), 1))
            }
            11 => format!(".filter_map {}", self.fun(&["x"], Gives::Other, |g| format!("maybe {}", g.number(1)))),
            12 => {
                let fun = self.fun(&["x"], Gives::Other, |g| match g.rng.below(3) {
                    0 => format!("(0..({} % 3)).collect", g.numbers[g.numbers.len() - 1]),
                    1 => format!("(down ({} % 3)).lazy.collect", g.numbers[g.numbers.len() - 1]),
                    _ => format!("[{}, {}]", g.number(1), g.number(0)),
                });
                format!(".flat_map {fun}")
            }
            13 => format!(".chunks {} |> .map (fun c -> c.fold 0 (fun a b -> a +% b))", self.size()),
            14 => format!(".windows {} |> .map (fun c -> c[0] -% c[c.len - 1])", self.size()),
            15 => ".chunk_by (fun a b -> a <= b) |> .map (fun c -> i32.truncate_from c.len)".into(),
            _ => format!(".flat_map (fun x -> xs.clone) |> .take {}", few * 3),
        };
        (step, Item::Number)
    }
    fn size(&mut self) -> usize {
        if self.rng.chance(1, 12) {
            0
        } else {
            1 + self.rng.below(3)
        }
    }
    fn other(&mut self) -> String {
        match self.rng.below(4) {
            0 => "xs.clone".into(),
            1 => format!("(down {}).lazy", self.rng.below(5)),
            2 => format!("(xs.lazy.map {})", self.fun(&["x"], Gives::Number, |g| g.number(1))),
            _ => format!("(0i32..{})", self.rng.below(6)),
        }
    }

    /// What is asked of a chain.
    fn end(&mut self, item: Item) -> String {
        let few = self.rng.below(4);

        if item != Item::Number {
            let w = self.new("w");
            return match self.rng.below(10) {
                0 => ".join \"+\"".into(),
                1 => ".max_by .len".into(),
                2 => format!(".find (fun {w} -> {w}.len > {few})"),
                3 => format!(".fold \"\" (fun all {w} -> \"#{{all}}#{{{w}}}\")"),
                4 => format!(".top_by 2 (fun {w} -> {w}.len)"),
                5 => format!(".partition (fun {w} -> {w}.len > {few})"),
                6 => ".min".into(),
                7 => ".count".into(),
                8 => ".first".into(),
                _ => ".collect".into(),
            };
        }

        match self.rng.below(28) {
            0 => ".sum".into(),
            1 => ".max".into(),
            2 => ".count".into(),
            3 => ".first".into(),
            4 => ".last".into(),
            5 => format!(".skip {few} |> .first"),
            6 | 7 => format!(".any {}", self.to_test(item)),
            8 | 9 => format!(".all {}", self.to_test(item)),
            10 | 11 => format!(".find {}", self.to_test(item)),
            12 | 13 => format!(".position {}", self.to_test(item)),
            14 | 15 => format!(".fold {} {}", self.number(0), self.fun(&["a", "x"], Gives::Number, |g| g.number(2))),
            16 => format!(".reduce {}", self.fun(&["a", "b"], Gives::Number, |g| g.number(2))),
            17 => format!(".partition {}", self.to_test(item)),
            18 => format!(".max_by {}", self.to_number()),
            19 => format!(".min_by {}", self.to_number()),
            20 => format!(".top_by {few} {}", self.to_number()),
            21 => format!(
                ".max_with {}",
                self.fun(&["a", "b"], Gives::Other, |g| format!("{}.cmp {}", g.number(1), g.number(0)))
            ),
            22 => format!(".contains {}", self.number(0)),
            23 => ".sorted".into(),
            24 => ".is_empty".into(),
            25 => ".map (fun x -> maybe x) |> .all_some".into(),
            26 => ".map (fun x -> checked x) |> .all_ok".into(),
            _ => ".collect".into(),
        }
    }

    // ---- statements

    fn statement(&mut self) {
        self.can_change = true;
        let steps = self.rng.below(5);

        match self.rng.below(15) {
            0..=6 => {
                let (chain, item) = self.chain(steps);
                let (r, end) = (self.new("r"), self.end(item));
                self.line(&format!("let {r} = {chain} |> {end}"));
                self.line(&format!("print \"{r} #{{{r}:?}}\""));
            }
            7 | 8 => self.for_loop(steps),
            9 => self.sort(),
            10 => {
                let (f, fun) = (self.new("f"), self.fun(&["x"], Gives::Number, |g| g.number(2)));

                // Only one that changes nothing can be used everywhere after it.
                if fun.contains('\n') {
                    let fun = self.fun(&["x"], Gives::Other, |g| format!("print \"each #{{{}}}\"", g.number(1)));
                    self.line(&format!("each &xs {fun}"));
                } else {
                    self.line(&format!("let {f}: i32 -> i32 = {}", &fun[1..fun.len() - 1]));
                    self.funs.push(f);
                }
            }
            11 => self.with_state(),
            13 => self.with_new_borrow(),
            12 => self.with_own_state(),
            _ => {
                // One that changes something couldn't be copied.
                self.can_change = false;
                let (c, chain) = (self.new("c"), self.fun(&["x"], Gives::Number, |g| g.number(1)));
                let (test, count) = (self.to_test(Item::Number), self.rng.below(5));
                self.line(&format!("let {c} = xs.lazy.map {chain} |> .filter {test}"));
                self.line(&format!("print \"made {c}\""));
                self.line(&format!("print \"#{{{c}.clone.take {count} |> .collect:?}} #{{{c}.count}}\""));
            }
        }
    }
    fn for_loop(&mut self, steps: usize) {
        let (chain, item) = self.chain(steps);
        let x = self.new("x");

        if chain.contains('\n') {
            let c = self.new("c");
            self.line(&format!("let {c} = {chain}"));
            self.line(&format!("for {x} in {c}"));
        } else {
            self.line(&format!("for {x} in {chain}"));
        }

        self.depth += 1;
        self.line(&format!("print \"got #{{{x}}}\""));

        if item == Item::Number {
            self.numbers.push(x);
            let test = self.test(1);
            self.line(&format!("break if {test}"));
            self.numbers.pop();
        }

        self.depth -= 1;
    }
    fn sort(&mut self) {
        let sort = match self.rng.below(4) {
            0 | 1 => format!("sort_by {}", self.to_number()),
            2 => "sort_with (fun a b -> b.cmp a)".into(),
            _ => format!("sort_by (fun x -> ({} % 3, x))", self.rng.pick(&["x", "-x / 2"])),
        };
        self.line(&format!("xs.{sort}"));
        self.line("print \"#{xs:?}\"");
    }
    /// A function that took a list or an iterator with it, and changes that at each call.
    fn with_own_state(&mut self) {
        let (f, own, start) = (self.new("f"), self.new("own"), self.number(0));

        if self.rng.chance(1, 2) {
            self.line(&format!("let mut {own}: Vector<i32> = [{start}]"));
            self.line(&format!("let mut {f} = move fun (x: i32) ->"));
            self.line(&format!("  {own}.push x"));
            self.line(&format!("  {own}.fold 0 (fun a b -> a +% b)"));
        } else {
            self.line(&format!("let mut {own} = down ({start} % 7)"));
            self.line(&format!("let mut {f} = move fun (x: i32) -> {own}.next |> .map (fun y -> y +% x)"));
        }

        let (a, b) = (self.number(1), self.number(0));
        self.line(&format!("print \"#{{{f} {a}:?}} #{{{f} {b}:?}}\""));

        if self.rng.chance(1, 2) {
            let few = self.rng.below(5);
            self.line(&format!("print \"#{{xs.lazy.map {f} |> .take {few} |> .collect:?}}\""));
        }
    }
    /// A variable gets another borrow while something that used the earlier one is still there.
    fn with_new_borrow(&mut self) {
        let (b, more, c) = (self.new("b"), self.new("more"), self.new("c"));
        let (first, second, by) = (self.number(0), self.number(0), self.number(0));
        self.line(&format!("let {more}: Vector<i32> = [{second}, 1]"));
        self.line(&format!("let first{more}: Vector<i32> = [{first}, 4, 2]"));
        let is_field = self.rng.chance(1, 2);

        let way = if is_field {
            self.line(&format!("let mut {b} = Holder {{ list: &first{more}, by: {by} }}"));
            format!("{b}.list")
        } else {
            self.line(&format!("let mut {b} = &first{more}"));
            b.clone()
        };
        let and_by = if is_field && self.rng.chance(1, 2) { format!(" +% {b}.by") } else { String::new() };
        let change = format!("{way} = &{more}");
        let adds = format!("fun x -> x +% {way}[0]{and_by}");

        match self.rng.below(6) {
            0 => {
                self.line(&format!("for x in xs.lazy.map ({adds})"));
                self.line(&format!("  {change}"));
                self.line("  print \"#{x}\"");
            }
            1 => {
                self.line(&format!("let {c} = xs.lazy.map ({adds}) |> .map (fun y ->"));
                self.line(&format!("  {change}"));
                self.line("  y");
                self.line(&format!(") |> .collect\nprint \"#{{{c}:?}}\"").replace('\n', "\n  "));
            }
            2 => {
                self.line(&format!("let {c} = fun (x: i32) -> x +% {way}[0]{and_by}"));
                self.line(&change);
                self.line(&format!("print \"#{{{c} 3}}\""));
            }
            3 => {
                self.line(&format!("let {c} = {way}.lazy.filter (fun x -> x != {by})"));
                self.line(&change);
                self.line(&format!("print \"#{{{c}.collect:?}}\""));
            }
            _ => {
                let few = self.rng.below(4);
                self.line(&format!("let {c} = xs.lazy.map ({adds}) |> .take {few}"));
                self.line(&change);
                self.line(&format!("print \"#{{{c}.clone.count}} #{{{c}.collect:?}}\""));
            }
        }

        self.line(&format!("print \"#{{{way}:?}}\""));
    }
    /// A function with a name that changes what is around it, and its calls.
    fn with_state(&mut self) {
        let (f, by) = (self.new("f"), self.number(0));
        self.line(&format!("let {f} = fun (x: i32) ->"));
        self.line(&format!("  count = count +% x +% {by}"));

        if self.rng.chance(1, 2) {
            self.line("  log.push x");
        }
        if self.rng.chance(1, 3) {
            self.line("  return 0 if count > 20");
        }

        self.line("  count");

        for _ in 0..1 + self.rng.below(3) {
            let r = self.new("r");
            let a = self.number(1);
            let call = match self.rng.below(5) {
                0 => format!("xs.map {f} |> .collect"),
                1 => format!("(0i32..9).map {f} |> .take_while (fun x -> x < {a})"),
                2 => format!("twice {f} {a}"),
                _ => format!("{f} {a}"),
            };
            self.line(&format!("let {r} = {call}"));
            self.line(&format!("print \"{r} #{{{r}:?}}\""));
        }
    }
}
