//! Random programs that try to break what `ranges.rs` knows: indexes, lengths and steps that go
//! between functions, through fields, closures, traits and loops, and change on the way.
//!
//! Each case has only some of the ways to change something. With all of them at once, nothing
//! would be known, and there would be nothing to break. A case may be wrong: who asks for it
//! leaves out what the compiler refuses.

use super::Rng;

/// What a value is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Of {
    /// A `usize`
    Index,
    /// An item of the lists of this case
    Item,
    /// An `i8`
    Step,
    /// A `usize?`
    Maybe,
    /// A `(usize, usize)`
    Pair,
    List,
    /// A `Vector<usize>`, whose items are indexes
    Spots,
    /// A `Vector<S>`
    Outers,
    Outer,
    Inner,
    Kind,
}

/// The ways to use and to change something. A case has about a third of them.
#[derive(Clone, Copy)]
enum Way {
    Assign,
    Lend,
    Shrink,
    Grow,
    Replace,
    With,
    Pattern,
    Closure,
    Change,
    Trait,
    Dyn,
    Recurse,
    Loop,
    While,
    Early,
    Try,
    Par,
    Const,
    Enum,
    Wide,
    Convert,
    Bits,
    Function,
    Steps,
    Shadow,
    Part,
    Generic,
    Method,
    Chain,
    Inline,
    Items,
    Slice,
    /// Numbers that can be anything
    Wild,
}
const WAYS: usize = Way::Wild as usize + 1;

#[derive(Clone)]
struct Var {
    name: String,
    of: Of,
    changes: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Given {
    Value(Of),
    Lent(Of),
    Changed(Of),
    /// How often it may call itself.
    Fuel,
    /// A `usize -> usize`
    Function,
}

#[derive(Clone)]
struct Fun {
    name: String,
    given: Vec<Given>,
    gives: Option<Of>,
    /// The first one is `self`.
    is_method: bool,
    /// About how many steps a call takes.
    cost: u64,
}

pub struct Case<'r> {
    rng: &'r mut Rng,
    i: usize,
    item: &'static str,
    /// How many items most lists have.
    len: usize,
    ways: Vec<bool>,
    text: String,
    indent: usize,
    vars: Vec<Var>,
    closures: Vec<String>,
    funs: Vec<Fun>,
    now: Option<Fun>,
    count: usize,
    in_loop: bool,
    in_closure: bool,
    /// How many rounds all loops around here have, and the steps until here.
    rounds: u64,
    cost: u64,
    calls_itself: bool,
    /// How many values around this one are being written.
    nested: usize,
    /// A call that changes something can be written before this line.
    has_line: bool,
}

const ITEMS: [&str; 7] = ["u8", "i8", "u16", "i32", "i64", "u64", "usize"];
/// No case takes more steps than about this.
const MOST: u64 = 3000;

/// The types and functions of case `i`, whose main function is `case7 (a: i64) (b: i64)`.
pub fn case(rng: &mut Rng, i: usize) -> String {
    let item = *rng.pick(&ITEMS);
    let len = 1 + rng.below(6);
    let ways = (0..WAYS).map(|_| rng.chance(1, 3)).collect();
    let mut c = Case {
        rng,
        i,
        item,
        len,
        ways,
        text: String::new(),
        indent: 0,
        vars: vec![],
        closures: vec![],
        funs: vec![],
        now: None,
        count: 0,
        in_loop: false,
        in_closure: false,
        rounds: 1,
        cost: 0,
        calls_itself: false,
        nested: 0,
        has_line: false,
    };
    let mut parts = vec![c.types()];

    for n in 0..1 + c.rng.below(3) {
        parts.push(c.fun(n));
    }

    parts.push(c.main());

    // The order says which function is read first.
    for at in (1..parts.len()).rev() {
        let other = c.rng.below(at + 1);
        parts.swap(at, other);
    }

    parts.join("\n")
}

impl Case<'_> {
    fn on(&self, way: Way) -> bool {
        self.ways[way as usize]
    }
    fn line(&mut self, text: &str) {
        for part in text.lines() {
            self.text += &" ".repeat(self.indent * 2);
            self.text += part;
            self.text.push('\n');
        }
    }
    fn fresh(&mut self, of: Of) -> String {
        // With another `fuel` a function would call itself without an end.
        let can_hide = |v: &&Var| v.of == of && v.name != "fuel" && !v.name.starts_with("self");
        let old = self.vars.iter().rfind(can_hide).map(|v| v.name.clone());

        if let Some(old) = old.filter(|_| self.on(Way::Shadow) && self.rng.chance(1, 4)) {
            return old;
        }

        self.count += 1;
        format!("x{}", self.count)
    }
    fn know(&mut self, name: &str, of: Of, changes: bool) {
        self.vars.push(Var { name: name.into(), of, changes });
    }

    // ---- Types

    fn ty(&self, of: Of) -> String {
        let i = self.i;

        match of {
            Of::Index => "usize".into(),
            Of::Item => self.item.into(),
            Of::Step => "i8".into(),
            Of::Maybe => "usize?".into(),
            Of::Pair => "(usize, usize)".into(),
            Of::List => format!("Vector<{}>", self.item),
            Of::Spots => "Vector<usize>".into(),
            Of::Outers => format!("Vector<S{i}>"),
            Of::Outer => format!("S{i}"),
            Of::Inner => format!("In{i}"),
            Of::Kind => format!("E{i}"),
        }
    }

    fn types(&mut self) -> String {
        let (i, item) = (self.i, self.item);
        let more = *self.rng.pick(&["", "", ", Eq", ", Debug"]);
        let mut text = format!(
            "struct S{i} deriving Clone{more}
  row: Vector<{item}>
  at: usize
  step: i8
  near: (usize, usize)
  may: usize?
  spots: Vector<usize>
  inner: In{i}

struct In{i} deriving Clone{more}
  list: Vector<{item}>
  to: usize

enum E{i} deriving Clone, Copy
  | At usize
  | Two usize usize
  | Off

"
        );
        let steps: Vec<String> =
            (0..2 + self.rng.below(3)).map(|_| format!("({}, {})", self.small(), self.small())).collect();
        let places: Vec<String> = (0..self.len).map(|_| self.near()).collect();
        text += &format!("const STEPS{i}: Vector<(i8, i8)> = [{}]\n", steps.join(", "));
        text += &format!("const PLACES{i}: Vector<usize> = [{}]\n", places.join(", "));
        text += &format!("const BASE{i}: In{i} = In{i} {{ list: {}, to: {} }}\n\n", self.items(), self.near());
        text +=
            &format!("trait Pick{i}\n  val pick : &self -> usize -> usize\n  val bump : &mut self -> usize -> ()\n\n");

        for (of, list, at) in [(Of::Outer, "self.row", "self.at"), (Of::Inner, "self.list", "self.to")] {
            self.vars = vec![Var { name: "self".into(), of, changes: false }];
            self.know("n", Of::Index, false);
            let picks = self.index(2);
            text += &format!("impl Pick{i} for {}\n  let pick &self n = {picks} +% (n *% 0)\n", self.ty(of));
            let (n, value) = (self.near(), self.item(1));
            let change = match self.rng.below(5) {
                0 if self.on(Way::Shrink) => format!("_ = {list}.pop"),
                1 if self.on(Way::Grow) => format!("{list}.push {value}"),
                2 if self.on(Way::Assign) => format!("{at} = n"),
                3 => format!("if n < {list}.len then {list}[n] = {value}"),
                _ => format!("{at} = n.min {n}"),
            };
            text += &format!("  let bump &mut self n =\n    {change}\n\n");
        }

        if self.on(Way::Generic) {
            text += &format!("let through{i}<X: Pick{i}> (x: &X) (n: usize) = x.pick n\n");
        }

        {
            let list = self.ty(Of::List);
            text += &format!("let more{i} (xs: &mut {list}) (n: usize) : usize =\n  xs.push 1\n  n\n\n");
            text += &format!("let less{i} (xs: &mut {list}) : usize =\n  _ = xs.pop\n  1\n\n");
            text += &format!("let empty{i} (xs: &mut {list}) : bool =\n  xs.clear\n  true\n\n");
            text += &format!("let raise{i} (n: &mut usize) : usize =\n  n += 1\n  2\n\n");
        }

        text += &format!("let echo{i} (n: usize) : usize = n +% 0\nlet most{i} (a: usize) (b: usize) : usize = if a > b then a else b\n\n");
        // It reads all that is known about the fields, far from where they change.
        text += &format!(
            "let see{i} (s: &S{i}) =
  print (s.at +% 0)
  print (s.step +% 0)
  print \"#{{s.near.0 +% 0}} #{{s.near.1 +% 0}} #{{s.inner.to +% 0}}\"
  if let Some k = s.may then print (k +% 0)
  print \"#{{s.row.len +% 0}} #{{s.spots.len +% 0}} #{{s.inner.list.len +% 0}}\"
  for k in s.spots
    print (k +% 0)

let look{i} (xs: &{}) (n: usize) =
  print (n +% 0)
  print (xs.len +% 0)
  for x in xs
    print (x +% 0)

",
            self.ty(Of::List)
        );

        if self.on(Way::Dyn) {
            text += &format!("let asked{i} (x: &dyn Pick{i}) (n: usize) = x.pick n\n");
        }

        self.vars.clear();
        text
    }

    // ---- Functions

    fn start(&mut self) {
        self.text.clear();
        self.vars.clear();
        self.closures.clear();
        (self.in_loop, self.in_closure, self.calls_itself) = (false, false, false);
        (self.rounds, self.cost, self.indent, self.has_line) = (1, 1, 1, true);
    }

    fn fun(&mut self, n: usize) -> String {
        self.start();
        let i = self.i;
        let any =
            [Of::Index, Of::Index, Of::Index, Of::Item, Of::Step, Of::Maybe, Of::Pair, Of::List, Of::Outer, Of::Spots];
        let of_self = *self.rng.pick(&[Of::Outer, Of::Inner]);
        let is_method = self.on(Way::Method) && self.rng.chance(1, 2);
        let mut given = Vec::new();

        if is_method {
            let changes = self.rng.chance(1, 3);
            given.push(if changes { Given::Changed(of_self) } else { Given::Lent(of_self) });
        }

        if self.on(Way::Recurse) && self.rng.chance(1, 2) {
            given.push(Given::Fuel);
        }

        for _ in 0..1 + self.rng.below(3) {
            let of = *self.rng.pick(&any);
            given.push(match self.rng.below(8) {
                0 if self.on(Way::Function) => Given::Function,
                1 | 2 if matches!(of, Of::List | Of::Outer | Of::Spots) || self.on(Way::Lend) => Given::Changed(of),
                _ if matches!(of, Of::List | Of::Outer | Of::Spots) && self.rng.chance(3, 4) => Given::Lent(of),
                _ => Given::Value(of),
            });
        }

        let gives = match self.rng.below(13) {
            0 => None,
            8 => Some(Of::Spots),
            1 => Some(Of::Item),
            2 => Some(Of::Maybe),
            3 => Some(Of::Pair),
            4 => Some(Of::List),
            5 => Some(Of::Outer),
            6 => Some(Of::Step),
            7 => Some(Of::Inner),
            _ => Some(Of::Index),
        };
        let mut head = format!("let g{i}_{n}");

        for (k, given) in given.iter().enumerate() {
            let name = if is_method && k == 0 { "self".to_string() } else { format!("p{k}") };
            let mutable = matches!(given, Given::Value(_)) && self.rng.chance(1, 3);

            head += &match given {
                Given::Lent(_) if name == "self" => " &self".to_string(),
                Given::Changed(_) if name == "self" => " &mut self".to_string(),
                Given::Value(of) => format!(" ({}{name}: {})", if mutable { "mut " } else { "" }, self.ty(*of)),
                Given::Lent(of) => format!(" ({name}: &{})", self.ty(*of)),
                Given::Changed(of) => format!(" ({name}: &mut ({}))", self.ty(*of)),
                Given::Fuel => " (fuel: usize)".into(),
                Given::Function => format!(" ({name}: usize -> usize)"),
            };

            match given {
                Given::Value(of) => self.know(&name, *of, mutable),
                Given::Lent(of) => self.know(&name, *of, false),
                Given::Changed(of) => self.know(&name, *of, true),
                Given::Fuel => self.know("fuel", Of::Index, false),
                Given::Function => self.closures.push(name),
            }
        }

        let result = gives.map(|of| format!(" : {}", self.ty(of))).unwrap_or_default();
        self.now = Some(Fun { name: format!("g{i}_{n}"), given, gives, is_method, cost: 0 });

        if self.now.as_ref().is_some_and(|f| f.given.contains(&Given::Fuel)) {
            let ends = self.result();
            self.line(&format!("return{ends} if fuel == 0"));
        }

        for _ in 0..1 + self.rng.below(4) {
            self.statement(2);
        }

        let ends = self.result();
        self.line(if ends.is_empty() { "()" } else { ends.trim() });
        let mut f = self.now.take().expect("this function");
        f.cost = if self.calls_itself { self.cost * 5 } else { self.cost };
        self.funs.push(f);
        let body = std::mem::take(&mut self.text);

        if is_method {
            let body: String = body.lines().map(|l| format!("  {l}\n")).collect();
            return format!("impl {}\n  {head}{result} =\n{body}", self.ty(of_self));
        }

        format!("{head}{result} =\n{body}")
    }

    fn main(&mut self) -> String {
        self.start();
        let i = self.i;
        let end = |w: &mut Self| if w.on(Way::Wild) { String::new() } else { format!(" % {}", 1 + w.rng.below(8)) };
        let (first, second) = (end(self), end(self));
        self.line(&format!("let p = usize.truncate_from a{first}"));
        self.line(&format!("let q = usize.truncate_from b{second}"));
        self.know("p", Of::Index, false);
        self.know("q", Of::Index, false);
        let outer = self.new_outer();
        self.line(&format!("let mut s = {outer}"));
        self.know("s", Of::Outer, true);
        let list = self.new_list();
        self.line(&format!("let mut xs: {} = {list}", self.ty(Of::List)));
        self.know("xs", Of::List, true);

        for _ in 0..2 + self.rng.below(5) {
            self.statement(2);
        }

        for of in [Of::Index, Of::Item, Of::Step] {
            if let Some(x) = self.place(of) {
                self.line(&format!("print {x}"));
            }
        }

        self.line(&format!("see{i} &s"));
        let (list, at) = (self.list(), self.index(1));
        self.line(&format!("print {list}[{at}]"));
        format!("let case{i} (a: i64) (b: i64) =\n{}", std::mem::take(&mut self.text))
    }

    /// What this function gives, with a space before it.
    fn result(&mut self) -> String {
        match self.now.as_ref().and_then(|f| f.gives) {
            Some(of) => format!(" {}", self.value(of, 2)),
            None => String::new(),
        }
    }

    // ---- Values

    /// A place with such a value, also in a struct or a pair.
    fn places(&self, of: Of, to_change: bool) -> Vec<String> {
        let mut found = Vec::new();

        for (n, v) in self.vars.iter().enumerate() {
            let is_hidden = self.vars[n + 1..].iter().any(|later| later.name == v.name);

            if is_hidden || to_change && !v.changes {
                continue;
            }

            let v_name = &v.name;

            if v.of == of && v_name != "self" {
                found.push(v_name.clone());
            }

            let fields: &[(&str, Of)] = match v.of {
                Of::Outer => &[
                    ("row", Of::List),
                    ("at", Of::Index),
                    ("step", Of::Step),
                    ("near", Of::Pair),
                    ("near.0", Of::Index),
                    ("near.1", Of::Index),
                    ("may", Of::Maybe),
                    ("spots", Of::Spots),
                    ("inner", Of::Inner),
                    ("inner.list", Of::List),
                    ("inner.to", Of::Index),
                ],
                Of::Inner => &[("list", Of::List), ("to", Of::Index)],
                Of::Pair => &[("0", Of::Index), ("1", Of::Index)],
                _ => &[],
            };
            found.extend(fields.iter().filter(|f| f.1 == of).map(|f| format!("{v_name}.{}", f.0)));
        }

        found
    }
    fn place(&mut self, of: Of) -> Option<String> {
        let all = self.places(of, false);
        (!all.is_empty()).then(|| self.rng.pick(&all).clone())
    }
    fn place_to_change(&mut self, of: Of) -> Option<String> {
        let all = self.places(of, true);
        (!all.is_empty()).then(|| self.rng.pick(&all).clone())
    }

    /// A value in a value in a value ends somewhere.
    fn within(&mut self, depth: usize, write: fn(&mut Self, usize) -> String) -> String {
        self.nested += 1;
        let text = write(self, if self.nested > 4 { 0 } else { depth });
        self.nested -= 1;
        text
    }

    /// A number that is mostly just inside of a list, or just outside.
    fn near(&mut self) -> String {
        let len = self.len;

        match self.rng.below(16) {
            0 => format!("{len}usize"),
            1..=4 => format!("{}usize", len - 1),
            5 if self.on(Way::Wide) => "usize.MAX".into(),
            _ => format!("{}usize", self.rng.below(len)),
        }
    }
    fn small(&mut self) -> String {
        let edge = self.on(Way::Wide) && self.rng.chance(1, 6);

        match self.rng.below(if edge { 9 } else { 7 }) {
            n @ 0..=3 => format!("{n}i8"),
            n @ 4..=6 => format!("(-{}i8)", n - 3),
            7 => "127i8".into(),
            _ => "(-128i8)".into(),
        }
    }

    fn index(&mut self, depth: usize) -> String {
        self.within(depth, Self::some_index)
    }
    fn some_index(&mut self, depth: usize) -> String {
        let Some(x) = self.place(Of::Index) else { return self.near() };

        if depth == 0 {
            return if self.rng.chance(1, 4) { self.near() } else { x };
        }

        let (y, n) = (self.index(depth - 1), self.near());

        if self.on(Way::Function) && self.rng.chance(1, 5) {
            return format!("(echo{} {})", self.i, self.rng.below(self.len));
        }

        if self.on(Way::Chain) && self.rng.chance(1, 5) {
            let chain = self.chain(depth - 1);
            let last = *self.rng.pick(&["max", "min", "last"]);
            return format!("({chain} |> .{last} |> .unwrap_or {n})");
        }

        if self.on(Way::Inline) && self.has_line && self.rng.chance(1, 6) {
            if let Some(call) = self.changing_call() {
                return call;
            }
        }

        if self.rng.chance(1, 8) {
            if let Some(spots) = self.place(Of::Spots) {
                return format!("{spots}[{y} % {}]", self.len);
            }
        }

        // Most programs should come to their end.
        if self.rng.chance(3, 4) {
            let known: Vec<_> = self.places(Of::Index, false).into_iter().filter(|x| x != "p" && x != "q").collect();

            return match self.rng.below(8) {
                0 => format!("({y}.min {})", self.len - 1),
                1 => format!("(({y} +% {x}) % {})", self.len),
                2 => format!("{}usize", self.rng.below(self.len)),
                3..=5 if !known.is_empty() => self.rng.pick(&known).clone(),
                _ => format!("({y} % {})", self.len),
            };
        }

        match self.rng.below(26) {
            0..=2 => x,
            3 => n,
            4..=6 => format!("({y} % {})", self.len),
            7 => format!("({y} % {})", 1 + self.rng.below(9)),
            8 | 9 => format!("({y}.min {n})"),
            10 => format!("({x} / {})", 1 + self.rng.below(9)),
            11 => format!("({x} + {y})"),
            12 => format!("({x} - {y})"),
            13 => format!("({x} {} {y})", self.rng.pick(&["+%", "-%", "*%", "*"])),
            14 if self.on(Way::Bits) => {
                let k = self.rng.below(9);
                format!("({x} {})", self.rng.pick(&[&format!("&& {k}"), &format!(">> {k}"), &format!("^ {k}")]))
            }
            15 if self.on(Way::Bits) => format!("(1 << ({y} && {}))", self.rng.pick(&[1, 3, 7])),
            16 => {
                let list = self.list();
                format!("({list}.len - {})", *self.rng.pick(&["1", "1", &x, "2"]))
            }
            17 => format!("{}.len", self.list()),
            18 if self.on(Way::Convert) => {
                let step = self.step(1);
                format!("(usize.truncate_from {step})")
            }
            19 if self.on(Way::Convert) => {
                let item = self.item(1);
                format!("(usize.truncate_from {item})")
            }
            20 if self.on(Way::Const) => format!("PLACES{}[{y}]", self.i),
            21 => {
                let maybe = self.maybe(1);
                format!("({maybe} |> .unwrap_or {n})")
            }
            22 => {
                let test = self.test(1);
                format!("(if {test} then {x} else {y})")
            }
            23 if !self.closures.is_empty() => {
                let f = self.rng.pick(&self.closures).clone();
                format!("({f} {y})")
            }
            24 if self.on(Way::Trait) => self.picked(&y),
            _ => self.call(Of::Index, depth - 1).unwrap_or(x),
        }
    }
    /// A call that changes a list or a number in the middle of a line, and gives a small number.
    fn changing_call(&mut self) -> Option<String> {
        let i = self.i;

        if self.rng.chance(1, 4) {
            return self.place_to_change(Of::Index).map(|x| format!("(raise{i} &mut {x})"));
        }

        let list = self.place_to_change(Of::List)?;
        Some(match self.rng.below(3) {
            0 => format!("(less{i} &mut {list})"),
            _ => format!("(more{i} &mut {list} {})", self.rng.below(self.len)),
        })
    }

    /// The steps of a chain of numbers.
    fn chain(&mut self, depth: usize) -> String {
        let source = |w: &mut Self| match w.rng.below(4) {
            0 => format!("PLACES{}", w.i),
            1 | 2 => w.place(Of::Spots).unwrap_or_else(|| format!("PLACES{}", w.i)),
            _ => format!("({}usize..{})", w.rng.below(3), 1 + w.rng.below(7)),
        };
        let has_line = std::mem::replace(&mut self.has_line, false);
        let rounds = self.rounds;
        self.rounds *= 7;
        let mut chain = source(self);
        self.count += 1;
        let k = format!("k{}", self.count);

        for step in 0..1 + self.rng.below(2) {
            self.know(&k, Of::Index, false);
            let (value, test) = (self.index(depth.min(1)), self.test(0));
            self.vars.pop();
            let n = self.rng.below(5);
            let other = source(self);
            let open = if step == 0 { "." } else { " |> ." };
            chain += open;
            if self.on(Way::Function) && self.rng.chance(1, 4) {
                chain += &format!("map echo{}", self.i);
                continue;
            }

            chain += &match self.rng.below(12) {
                0..=2 => format!("map (fun {k} -> {value})"),
                3 => format!("filter (fun {k} -> {test})"),
                5 => format!("take {n}"),
                4 | 6 => format!("skip {n}"),
                7 => "reversed".into(),
                8 => format!("enumerate |> .map (fun ({k}, _) -> {value})"),
                9 => format!("zip {other} |> .map (fun (_, {k}) -> {value})"),
                10 => format!("filter_map (fun {k} -> if {test} then Some {value} else None)"),
                _ => format!("take_while (fun {k} -> {test})"),
            };
        }

        (self.has_line, self.rounds) = (has_line, rounds);
        chain
    }
    fn new_spots(&mut self) -> String {
        if self.on(Way::Chain) && self.rng.chance(1, 3) {
            let chain = self.chain(1);
            return format!("({chain} |> .collect)");
        }

        match self.rng.below(6) {
            0 => format!("PLACES{}.clone", self.i),
            1 => {
                let n = self.near();
                format!("(Vector.filled {} {n})", self.len)
            }
            2 => self.call(Of::Spots, 0).unwrap_or_else(|| format!("PLACES{}.clone", self.i)),
            3 if self.place(Of::Spots).is_some() => format!("{}.clone", self.place(Of::Spots).expect("one")),
            _ => {
                let items: Vec<_> = (0..self.len).map(|_| self.index(1)).collect();
                format!("[{}]", items.join(", "))
            }
        }
    }
    fn picked(&mut self, n: &str) -> String {
        let of = *self.rng.pick(&[Of::Outer, Of::Inner]);
        let Some(on) = self.place(of).or_else(|| {
            // `pick` itself would never end.
            let is_method = self.now.is_some() && self.vars.iter().any(|v| v.name == "self");
            is_method.then(|| "self".into())
        }) else {
            return n.to_string();
        };

        match self.rng.below(3) {
            0 if self.on(Way::Generic) => format!("(through{} &{on} {n})", self.i),
            1 if self.on(Way::Dyn) => format!("(asked{} (dyn &{on}) {n})", self.i),
            _ => format!("({on}.pick {n})"),
        }
    }

    fn item(&mut self, depth: usize) -> String {
        self.within(depth, Self::some_item)
    }
    fn some_item(&mut self, depth: usize) -> String {
        let n = match (self.item.starts_with('i'), self.rng.below(12)) {
            (_, 0) if self.on(Way::Wide) => format!("{}.MAX", self.item),
            (_, 1) if self.on(Way::Wide) => format!("{}.MIN", self.item),
            (true, 2) => format!("(-1{})", self.item),
            _ => format!("{}{}", self.rng.below(9), self.item),
        };

        if depth == 0 {
            return self.place(Of::Item).unwrap_or(n);
        }

        let ty = self.item;

        match self.rng.below(9) {
            0 | 1 => n,
            2 | 3 => {
                let (list, at) = (self.list(), self.index(depth - 1));
                format!("{list}[{at}]")
            }
            4 => {
                let (a, b) = (self.item(depth - 1), self.item(depth - 1));
                format!("({a} {} {b})", self.rng.pick(&["+", "-", "+%", "*%"]))
            }
            5 => {
                let at = self.index(depth - 1);
                format!("({ty}.truncate_from {at})")
            }
            6 if self.on(Way::Part) => {
                let (list, a, b) = (self.list(), self.index(depth - 1), self.index(depth - 1));
                format!("({list}[{a}..{b}].fold 0 (+%))")
            }
            _ => self.place(Of::Item).or_else(|| self.call(Of::Item, depth - 1)).unwrap_or(n),
        }
    }

    fn step(&mut self, depth: usize) -> String {
        self.within(depth, Self::some_step)
    }
    fn some_step(&mut self, depth: usize) -> String {
        let Some(x) = self.place(Of::Step).filter(|_| self.rng.chance(4, 5)) else { return self.small() };

        if depth == 0 {
            return x;
        }

        let y = self.step(depth - 1);

        match self.rng.below(9) {
            0 | 1 => x,
            2 => format!("({x} + {y})"),
            3 => format!("({x} - {y})"),
            4 => format!("({x} * {y})"),
            5 => format!("({x} % {})", 1 + self.rng.below(5)),
            6 if self.on(Way::Convert) => {
                let at = self.index(1);
                format!("(i8.truncate_from {at})")
            }
            7 => format!("{x}.abs"),
            _ => self.call(Of::Step, depth - 1).unwrap_or(x),
        }
    }

    fn maybe(&mut self, depth: usize) -> String {
        let at = self.index(depth.min(1));

        match self.rng.below(6) {
            0 | 1 if self.place(Of::Maybe).is_some() => self.place(Of::Maybe).expect("one"),
            2 => {
                let test = self.test(0);
                format!("(if {test} then Some {at} else None)")
            }
            3 => {
                let (list, item) = (self.list(), self.item(0));
                format!("({list}.position fun v -> v == {item})")
            }
            4 => self.call(Of::Maybe, 0).unwrap_or_else(|| "None".into()),
            _ => format!("(Some {at})"),
        }
    }

    fn pair(&mut self, depth: usize) -> String {
        if let Some(p) = self.place(Of::Pair).filter(|_| self.rng.chance(1, 3)) {
            return p;
        }

        if let Some(call) = self.call(Of::Pair, 0).filter(|_| self.rng.chance(1, 2)) {
            return call;
        }

        let (a, b) = (self.index(depth), self.index(depth));
        format!("({a}, {b})")
    }

    fn list(&mut self) -> String {
        match self.place(Of::List) {
            Some(_) if self.on(Way::Const) && self.rng.chance(1, 8) => format!("BASE{}.list", self.i),
            Some(list) => list,
            None => format!("BASE{}.list", self.i),
        }
    }
    fn items(&mut self) -> String {
        let len = if self.rng.chance(1, 12) { self.rng.below(7) } else { self.len };
        format!("[{}]", (0..len).map(|_| self.rng.below(9).to_string()).collect::<Vec<_>>().join(", "))
    }
    fn new_list(&mut self) -> String {
        let n = self.near();

        match self.rng.below(16) {
            0..=6 => self.items(),
            7..=10 => format!("(Vector.filled {} {})", self.len, self.rng.below(9)),
            11 if n != "usize.MAX" => {
                let at = self.index(1);
                format!("(Vector.filled ({at} % 7) 3)")
            }
            12 | 13 => self.call(Of::List, 0).unwrap_or_else(|| self.items()),
            _ => match self.place(Of::List) {
                Some(list) => format!("{list}.clone"),
                None => self.items(),
            },
        }
    }
    fn new_inner(&mut self) -> String {
        if self.on(Way::Const) && self.rng.chance(1, 4) {
            return format!("BASE{}.clone", self.i);
        }

        if let Some(call) = self.call(Of::Inner, 0).filter(|_| self.rng.chance(1, 3)) {
            return call;
        }

        let (list, to) = (self.new_list(), self.index(1));
        format!("In{} {{ list: {list}, to: {to} }}", self.i)
    }
    fn new_outer(&mut self) -> String {
        let old = self.place(Of::Outer);

        if let Some(call) = self.call(Of::Outer, 0).filter(|_| self.rng.chance(1, 4)) {
            return call;
        }

        if let Some(old) = old.clone().filter(|_| self.on(Way::With) && self.rng.chance(1, 2)) {
            let (field, value) = match self.rng.below(6) {
                5 => ("spots", self.new_spots()),
                0 => ("at", self.index(2)),
                1 => ("row", self.new_list()),
                2 => ("near", self.pair(1)),
                3 => ("may", self.maybe(1)),
                _ => ("inner", self.new_inner()),
            };
            return format!("{{ {old}.clone with {field}: {value} }}");
        }

        if let Some(old) = old.filter(|_| self.rng.chance(1, 4)) {
            return format!("{old}.clone");
        }

        let (row, at, step) = (self.new_list(), self.index(1), self.step(1));
        let (near, may, inner) = (self.pair(0), self.maybe(0), self.new_inner());
        let spots = self.new_spots();
        let i = self.i;
        format!(
            "S{i} {{ row: {row}, at: {at}, step: {step}, near: {near}, may: {may}, spots: {spots}, inner: {inner} }}"
        )
    }
    fn new_kind(&mut self) -> String {
        match self.rng.below(4) {
            0 => format!("E{}.Off", self.i),
            1 => {
                let (a, b) = (self.index(1), self.index(1));
                format!("(E{}.Two {a} {b})", self.i)
            }
            _ => {
                let at = self.index(1);
                format!("(E{}.At {at})", self.i)
            }
        }
    }
    fn value(&mut self, of: Of, depth: usize) -> String {
        match of {
            Of::Index => self.index(depth),
            Of::Item => self.item(depth),
            Of::Step => self.step(depth),
            Of::Maybe => self.maybe(depth),
            Of::Pair => self.pair(depth.min(1)),
            Of::List => self.new_list(),
            Of::Spots => self.new_spots(),
            Of::Outers => {
                let (a, b) = (self.new_outer(), self.new_outer());
                format!("[{a}, {b}]")
            }
            Of::Outer => self.new_outer(),
            Of::Inner => self.new_inner(),
            Of::Kind => self.new_kind(),
        }
    }

    fn test(&mut self, depth: usize) -> String {
        if depth > 0 && self.rng.chance(1, 4) {
            let (a, b) = (self.test(depth - 1), self.test(depth - 1));
            return match self.rng.below(3) {
                0 => format!("({a} && {b})"),
                1 => format!("({a} || {b})"),
                _ => format!("!({a})"),
            };
        }

        let op = *self.rng.pick(&["<", "<", "<", "<=", ">", ">=", "==", "!="]);

        if self.on(Way::Inline) && self.has_line && self.rng.chance(1, 4) {
            if let (Some(list), Some(x)) = (self.place_to_change(Of::List), self.place(Of::Index)) {
                let (i, n) = (self.i, self.rng.below(self.len));
                let change = match self.rng.below(3) {
                    0 => format!("less{i} &mut {list} == 1"),
                    1 => format!("more{i} &mut {list} 1 == 1"),
                    _ => format!("empty{i} &mut {list}"),
                };
                return match self.rng.below(3) {
                    0 => format!("({x} {op} {list}.len + (more{i} &mut {list} 0))"),
                    _ => format!("({list}.len {op} {n} && {change} && {x} >= {list}.len)"),
                };
            }
        }

        match self.rng.below(8) {
            0..=2 => {
                let (a, list) = (self.index(depth), self.list());
                format!("{a} {op} {list}.len")
            }
            3 | 4 => format!("{} {op} {}", self.index(depth), self.near()),
            5 => format!("{} {op} {}", self.step(depth), self.small()),
            6 if self.on(Way::Inline) && self.has_line && self.rng.chance(1, 2) => {
                match self.place_to_change(Of::List) {
                    Some(list) => format!("empty{} &mut {list}", self.i),
                    None => format!("{}.is_empty", self.list()),
                }
            }
            6 => format!("{}.is_empty", self.list()),
            _ => format!("{} {op} {}", self.index(0), self.index(0)),
        }
    }

    /// A call of a function that gives this. `None`: of one that gives nothing.
    fn call_giving(&mut self, gives: Option<Of>, depth: usize) -> Option<String> {
        if self.nested > 4 {
            return None;
        }

        let can_again = |f: &Fun| self.rounds == 1 && !self.in_closure && !self.calls_itself && f.gives == gives;
        let mut all: Vec<Fun> =
            self.funs.iter().filter(|f| f.gives == gives && self.cost + self.rounds * f.cost < MOST).cloned().collect();
        let again = self.now.clone().filter(|f| f.given.contains(&Given::Fuel) && can_again(f));
        let is_again = again.is_some() && self.rng.chance(1, 2);

        if is_again {
            all = again.into_iter().collect();
        }

        if all.is_empty() {
            return None;
        }

        let f = self.rng.pick(&all).clone();
        self.nested += 1;
        let call = self.call_of(&f, is_again, depth);
        self.nested -= 1;
        let call = call?;

        // What it borrows is often in the rest of the line too.
        let changes = |g: &Given| matches!(g, Given::Changed(_));
        let Some(of) = gives.filter(|_| f.given.iter().any(changes)) else { return Some(call) };

        if !self.has_line {
            return None;
        }

        self.count += 1;
        let (name, changes) = (format!("x{}", self.count), self.rng.chance(1, 3));
        self.line(&format!("let {}{name} = {call}", if changes { "mut " } else { "" }));
        self.know(&name, of, changes);
        Some(name)
    }
    fn call_of(&mut self, f: &Fun, is_again: bool, depth: usize) -> Option<String> {
        let mut words = Vec::new();
        let mut on = String::new();
        let mut lent = Vec::new();

        for (k, given) in f.given.iter().enumerate() {
            let is_self = f.is_method && k == 0;
            let word = match given {
                Given::Value(of) => self.value(*of, depth),
                Given::Lent(Of::List) => match self.rng.below(5) {
                    0 => format!("&{}", self.new_list()),
                    _ => format!("&{}", self.list()),
                },
                Given::Lent(of) => {
                    let known = self.place(*of);
                    let own = self.vars.iter().any(|v| v.name == "self" && v.of == *of);

                    match known {
                        Some(x) if is_self => x,
                        Some(x) => format!("&{x}"),
                        None if own => "self".into(),
                        None if is_self => return None,
                        None => format!("&({})", self.value(*of, 0)),
                    }
                }
                Given::Changed(of) => {
                    let known = self.place_to_change(*of);
                    let own = self.vars.iter().any(|v| v.name == "self" && v.of == *of && v.changes);

                    match known {
                        Some(x) if is_self => x,
                        Some(x) => format!("&mut {x}"),
                        None if own => "self".into(),
                        None => return None,
                    }
                }
                Given::Fuel if is_again => "(fuel - 1)".into(),
                Given::Fuel => self.rng.below(5).to_string(),
                Given::Function => {
                    let is_plain = |f: &&Fun| !f.is_method && f.given == [Given::Value(Of::Index)];
                    let known = self.funs.iter().filter(|f| f.gives == Some(Of::Index)).find(is_plain);

                    match known.map(|f| f.name.clone()) {
                        Some(name) if self.rng.chance(1, 2) => name,
                        _ => match self.closures.last().cloned() {
                            Some(name) if self.rng.chance(1, 2) => name,
                            _ => {
                                let n = self.near();
                                format!("(fun k -> k {} {n})", self.rng.pick(&["%", "+%", "-%"]))
                                    .replace("% 0)", "% 1)")
                            }
                        },
                    }
                }
            };

            // It would be lent twice.
            let root = |word: &str| {
                let name = word.trim_start_matches("&mut ").trim_start_matches('&');
                name.split(['.', '[']).next().unwrap_or_default().to_string()
            };
            let uses = |word: &str, root: &str| word.split(|c: char| !c.is_alphanumeric()).any(|name| name == root);
            let changed = matches!(given, Given::Changed(_)).then(|| root(&word));

            if changed.as_ref().is_some_and(|r| words.iter().chain([&on]).any(|w| uses(w, r)))
                || lent.iter().any(|r: &String| uses(&word, r))
            {
                return None;
            }

            lent.extend(changed);

            if is_self {
                on = format!("{word}.");
                continue;
            }

            let is_one = !word.contains(' ') || word.starts_with(['(', '[']) || word.starts_with('&');
            words.push(if is_one { word } else { format!("({word})") });
        }

        self.cost += self.rounds * f.cost.max(1);
        self.calls_itself |= is_again;
        Some(format!("({on}{} {})", f.name, words.join(" ")).replace(" )", ")"))
    }
    fn call(&mut self, gives: Of, depth: usize) -> Option<String> {
        self.call_giving(Some(gives), depth)
    }

    // ---- Statements

    fn block(&mut self, depth: usize, start: impl FnOnce(&mut Self)) {
        let known = (self.vars.len(), self.closures.len());
        self.indent += 1;
        start(self);

        for _ in 0..1 + self.rng.below(2) {
            self.statement(depth.saturating_sub(1));
        }

        self.indent -= 1;
        self.vars.truncate(known.0);
        self.closures.truncate(known.1);
    }
    fn rounds(&mut self, count: usize, depth: usize, start: impl FnOnce(&mut Self)) {
        let outside = (self.rounds, std::mem::replace(&mut self.in_loop, true));
        self.rounds *= count.max(1) as u64;
        self.block(depth, start);
        (self.rounds, self.in_loop) = outside;
    }

    /// Uses what is known.
    fn look(&mut self) {
        if self.rng.chance(1, 3) {
            let list = self.list();

            match self.place(Of::Outer) {
                Some(s) if self.rng.chance(2, 3) => self.line(&format!("see{} &{s}", self.i)),
                _ => {
                    let at = self.index(1);
                    self.line(&format!("look{} &{list} {at}", self.i));
                }
            }

            return;
        }

        let (list, at) = (self.list(), self.index(2));

        match self.rng.below(5) {
            0 if self.on(Way::Part) => {
                let to = self.index(1);
                let end = self.rng.pick(&[&format!("{at} + {to}"), &format!("{at} + {}", self.len), &to]).to_string();
                self.line(&format!("print {list}[{at}..{end}].len"));
            }
            1 => {
                let item = self.item(2);
                self.line(&format!("print ({item})"));
            }
            2 => self.line(&format!("print {list}[{at}]")),
            _ => self.line(&format!("if {at} < {list}.len then print {list}[{at}]")),
        }
    }

    fn change_spots(&mut self) {
        let Some(spots) = self.place_to_change(Of::Spots) else { return self.look() };
        let (at, value) = (self.rng.below(self.len), self.index(2));

        match self.rng.below(6) {
            0 if self.on(Way::Grow) => self.line(&format!("{spots}.push {value}")),
            1 if self.on(Way::Lend) => {
                self.count += 1;
                let name = format!("x{}", self.count);
                self.line(&format!("let {name} = &mut {spots}[{at}]"));
                self.line(&format!("{name} = {value}"));
            }
            2 if self.on(Way::Assign) => {
                let new = self.new_spots();
                self.line(&format!("{spots} = {new}"));
            }
            3 if self.on(Way::Replace) => self.line(&format!("{spots}.fill {at}")),
            _ => self.line(&format!("{spots}[{at}] = {value}")),
        }
    }

    /// Something with the first structs of a list.
    fn change_items(&mut self, depth: usize) {
        let Some(all) = self.place(Of::Outers) else {
            let (value, name) = (self.value(Of::Outers, 0), self.fresh(Of::Outers));
            self.line(&format!("let mut {name}: {} = {value}", self.ty(Of::Outers)));
            return self.know(&name, Of::Outers, true);
        };
        let (list, value, n) = (self.list(), self.index(1), self.rng.below(2));
        self.count += 1;
        let one = format!("x{}", self.count);

        match self.rng.below(5) {
            0 => self.line(&format!("{all}[{n}].at = {value}")),
            1 => self.line(&format!("print {list}[{all}[{n}].at]")),
            2 => {
                self.line(&format!("for {one} in {all}"));
                self.rounds(2, depth.min(1), |w| w.know(&one, Of::Outer, false));
            }
            3 => {
                self.line(&format!("for mut {one} in {all}"));
                self.rounds(2, depth.min(1), |w| w.know(&one, Of::Outer, true));
            }
            _ => {
                let new = self.new_outer();
                self.line(&format!("{all}[{n}] = {new}"));
            }
        }
    }

    fn slices(&mut self, depth: usize) {
        let list = self.list();
        let spots = self.place(Of::Spots).unwrap_or_else(|| format!("PLACES{}", self.i));
        self.count += 2;
        let (a, b) = (format!("x{}", self.count - 1), format!("x{}", self.count));

        if self.rng.chance(1, 2) {
            self.line(&format!("match {spots} with"));
            self.indent += 1;
            self.line(&format!("| [{a}, {b}] ->"));
            self.block(depth, |w| [&a, &b].iter().for_each(|x| w.know(x, Of::Index, false)));
            self.line(&format!("| [{a}, .., {b}] ->"));
            self.block(depth, |w| [&a, &b].iter().for_each(|x| w.know(x, Of::Index, false)));
        } else {
            self.line(&format!("match {list} with"));
            self.indent += 1;
            let shape = *self.rng.pick(&["[_, _]", "[_, _, ..]", "[_, .., _]", "[]", "[_]"]);
            self.line(&format!("| {shape} ->"));
            self.block(depth, |_| {});
            let at = self.rng.below(4);
            self.line(&format!("| [_, _, _, ..] -> print {list}[{at}]"));
        }

        self.line("| _ ->");
        self.block(depth, |_| {});
        self.indent -= 1;
    }

    fn change_list(&mut self) {
        let Some(list) = self.place_to_change(Of::List) else { return self.look() };
        let (value, at) = (self.item(1), self.index(1));
        let new = self.new_list();

        match self.rng.below(20) {
            13 | 14 if self.on(Way::Shrink) => {
                self.line(&format!("_ = {list}.pop"));
                self.line(&format!("{list}.push {value}"));
            }
            15 | 16 => {
                let to = self.index(1);
                self.line(&format!("{list}.swap {at} {to}"));
            }
            17 if self.on(Way::Shrink) => {
                self.line(&format!("_ = {list}.swap_remove {at}"));
                self.line(&format!("{list}.insert {} {value}", self.len - 1));
            }
            0 if self.on(Way::Shrink) => self.line(&format!("_ = {list}.pop")),
            1 if self.on(Way::Shrink) => self.line(&format!("{list}.truncate {at}")),
            2 if self.on(Way::Shrink) => self.line(&format!("_ = {list}.remove {at}")),
            3 if self.on(Way::Shrink) => self.line(&format!("{list}.retain fun v -> v != {value}")),
            4 if self.on(Way::Shrink) => self.line(&format!("_ = {list}.split_off {at}")),
            5 if self.on(Way::Shrink) => {
                self.line(&format!("{list}.clear"));

                if self.rng.chance(3, 4) {
                    let rounds = self.len;
                    self.line(&format!("for _ in 0usize..{rounds}"));
                    self.line(&format!("  {list}.push {value}"));
                }
            }
            6 | 7 if self.on(Way::Grow) => self.line(&format!("{list}.push {value}")),
            8 if self.on(Way::Grow) => self.line(&format!("{list}.insert {at} {value}")),
            9 if self.on(Way::Grow) => self.line(&format!("{list}.extend [1, 2]")),
            10 if self.on(Way::Replace) => self.line(&format!("_ = replace &mut {list} {new}")),
            11 if self.on(Way::Assign) => self.line(&format!("{list} = {new}")),
            12 if self.on(Way::Replace) => self.swap(Of::List),
            _ => self.line(&format!("{list}[{at}] = {value}")),
        }
    }
    fn swap(&mut self, of: Of) {
        let (Some(a), Some(b)) = (self.place_to_change(of), self.place_to_change(of)) else { return self.look() };

        if a == b {
            return self.look();
        }

        let name = self.fresh(of);
        let copy = if matches!(of, Of::List | Of::Inner | Of::Outer | Of::Spots) { ".clone" } else { "" };
        self.line(&format!("let {name} = replace &mut {a} {b}{copy}"));
        self.line(&format!("{b} = {name}"));
    }

    fn change(&mut self) {
        let of =
            *self.rng.pick(&[Of::Index, Of::Index, Of::Index, Of::Step, Of::Maybe, Of::Pair, Of::Inner, Of::Outer]);

        match self.rng.below(7) {
            0 if self.on(Way::Replace) => return self.swap(of),
            1 if self.on(Way::Replace) && of == Of::Maybe => {
                if let Some(x) = self.place_to_change(of) {
                    let name = self.fresh(of);
                    self.line(&format!("let {name} = {x}.take"));
                    return self.know(&name, of, false);
                }
            }
            2 if self.on(Way::Lend) => {
                if let Some(x) = self.place_to_change(Of::Index) {
                    let (name, n) = (self.fresh(Of::Index), self.index(1));
                    self.line(&format!("let {name} = &mut {x}"));
                    let text = format!("{name} {} {n}", self.rng.pick(&["=", "+=", "-="]));
                    return self.line(&text);
                }
            }
            3 if self.on(Way::Trait) => {
                let of = *self.rng.pick(&[Of::Outer, Of::Inner]);
                let on = self.place_to_change(of);

                if let Some(on) = on {
                    let n = self.index(1);
                    return self.line(&format!("{on}.bump {n}"));
                }
            }
            4 => {
                if let Some(call) = self.call_giving(None, 1) {
                    return self.line(&call[1..call.len() - 1]);
                }
            }
            _ => {}
        }

        let Some(x) = self.place_to_change(of).filter(|x| self.on(Way::Assign) || !x.contains('.')) else {
            return self.look();
        };
        let value = self.value(of, 2);
        let is_number = matches!(of, Of::Index | Of::Step);
        let op = if is_number { *self.rng.pick(&["=", "=", "=", "+=", "-="]) } else { "=" };
        self.line(&format!("{x} {op} {value}"));
    }

    fn name(&mut self) {
        let of = *self.rng.pick(&[
            Of::Index,
            Of::Index,
            Of::Index,
            Of::Item,
            Of::Step,
            Of::Maybe,
            Of::Pair,
            Of::List,
            Of::Inner,
            Of::Outer,
            Of::Kind,
            Of::Spots,
        ]);
        let of = if of == Of::Kind && !self.on(Way::Enum) { Of::Index } else { of };
        let value = self.value(of, 3);

        if of == Of::Pair && self.on(Way::Pattern) {
            let (a, b) = (self.fresh(Of::Index), self.fresh(Of::Index));
            let changes = self.rng.chance(1, 2);
            self.line(&format!("let ({}{a}, {b}) = {value}", if changes { "mut " } else { "" }));
            self.know(&a, Of::Index, changes);
            return self.know(&b, Of::Index, false);
        }

        if of == Of::Outer && self.on(Way::Pattern) && self.rng.chance(1, 2) {
            let (row, at) = (self.fresh(Of::List), self.fresh(Of::Index));
            self.line(&format!("let S{} {{ row: {row}, at: {at}, .. }} = {value}", self.i));
            self.know(&row, Of::List, false);
            return self.know(&at, Of::Index, false);
        }

        let (name, changes) = (self.fresh(of), self.rng.chance(1, 2));
        self.line(&format!("let {}{name}: {} = {value}", if changes { "mut " } else { "" }, self.ty(of)));
        self.know(&name, of, changes);
    }

    fn closure(&mut self) {
        let (name, k) = (self.fresh(Of::Kind), self.fresh(Of::Kind));
        let outside = (self.in_loop, self.in_closure, self.vars.len(), self.rounds);
        (self.in_loop, self.in_closure, self.rounds) = (false, true, self.rounds * 4);

        // What it changes can't be used until its last call, so that comes at once.
        if self.on(Way::Change) && self.rng.chance(1, 2) {
            self.line(&format!("let mut {name} = fun ({k}: usize) ->"));
            self.know(&k, Of::Index, false);
            self.indent += 1;

            self.probe();

            match self.rng.below(3) {
                0 => self.change_list(),
                _ => self.change(),
            }

            self.probe();
            self.indent -= 1;
            self.vars.truncate(outside.2);

            for _ in 0..1 + self.rng.below(3) {
                let n = self.near();
                self.line(&format!("{name} {n}"));
            }
        } else {
            let is_move = if self.rng.chance(1, 4) { "move " } else { "" };
            self.know(&k, Of::Index, false);
            self.has_line = false;
            let value = self.index(2);
            self.has_line = true;
            self.vars.pop();
            self.line(&format!("let {name} = {is_move}fun ({k}: usize) -> {value}"));
            self.closures.push(name);
            self.look();
            self.look();

            if self.rng.chance(2, 3) {
                self.closures.pop();
            }
        }

        (self.in_loop, self.in_closure, self.rounds) = (outside.0, outside.1, outside.3);
    }

    fn choice(&mut self, depth: usize) {
        if self.on(Way::Enum) && self.rng.chance(1, 2) {
            let kind = self.value(Of::Kind, 1);
            self.line(&format!("match {kind} with"));
            let (a, b) = (self.fresh(Of::Index), self.fresh(Of::Index));
            let list = self.list();
            self.line(&format!("  | .At {a} when {a} < {list}.len ->"));
            self.indent += 1;
            self.block(depth, |w| w.know(&a, Of::Index, false));
            self.line(&format!("| .At {b} | .Two {b} _ ->"));
            self.block(depth, |w| w.know(&b, Of::Index, false));
            self.line("| .Off -> ()");
            self.indent -= 1;
            return;
        }

        if self.rng.chance(1, 2) {
            let (maybe, name) = (self.maybe(1), self.fresh(Of::Index));
            // Then nothing says what type the number has.
            let maybe = if maybe == "None" { "(Some 1usize)".into() } else { maybe };
            let can_change = self.on(Way::Pattern) && self.place_to_change(Of::Maybe).is_some();

            if can_change && self.rng.chance(1, 2) {
                let x = self.place_to_change(Of::Maybe).expect("one");
                let n = self.index(1);
                let text = format!("if let Some {name} = &mut {x} then {name} {} {n}", self.rng.pick(&["=", "+="]));
                self.line(&text);
                return;
            }

            self.line(&format!("if let Some {name} = {maybe} then"));
            return self.block(depth, |w| w.know(&name, Of::Index, false));
        }

        let (on, name) = (self.index(1), self.fresh(Of::Index));
        self.line(&format!("match {on} with"));
        self.indent += 1;
        let (from, to) = (self.rng.below(3), 2 + self.rng.below(5));
        let text = format!("| {} ->", self.rng.pick(&["0".to_string(), format!("{from}..={to}"), "0 | 2".into()]));
        self.line(&text);
        self.block(depth, |_| {});
        let test = self.near();
        let text = format!("| {name} when {name} {} {test} ->", self.rng.pick(&["<", "<=", ">", "!="]));
        self.line(&text);
        self.block(depth, |w| w.know(&name, Of::Index, false));
        self.line("| _ ->");
        self.block(depth, |_| {});
        self.indent -= 1;
    }

    fn walk(&mut self, depth: usize) {
        let i = self.i;

        match self.rng.below(10) {
            0 | 1 if self.on(Way::Steps) => {
                let (dx, dy) = (self.fresh(Of::Step), self.fresh(Of::Step));
                self.line(&format!("for ({dx}, {dy}) in STEPS{i}"));
                self.rounds(4, depth, |w| {
                    w.know(&dx, Of::Step, false);
                    w.know(&dy, Of::Step, false);
                });
            }
            2 => {
                let (k, list) = (self.fresh(Of::Index), self.list());
                let chain = *self.rng.pick(&["", "", ".reversed"]);
                let range = if chain.is_empty() { format!("0..{list}.len") } else { format!("(0..{list}.len){chain}") };
                self.line(&format!("for {k} in {range}"));
                self.rounds(6, depth, |w| w.know(&k, Of::Index, false));
            }
            3 if self.on(Way::Chain) => {
                let (k, chain) = (self.fresh(Of::Index), self.chain(1));
                self.line(&format!("for {k} in {chain}"));
                self.rounds(6, depth, |w| w.know(&k, Of::Index, false));
            }
            8 => {
                let spots = self.place(Of::Spots).unwrap_or_else(|| format!("PLACES{i}"));
                let k = self.fresh(Of::Index);
                self.line(&format!("for {k} in {spots}"));
                self.rounds(6, depth, |w| w.know(&k, Of::Index, false));
            }
            4 => {
                let (k, v, list) = (self.fresh(Of::Index), self.fresh(Of::Item), self.list());
                self.line(&format!("for ({k}, {v}) in {list}.enumerate"));
                self.rounds(6, depth, |w| {
                    w.know(&k, Of::Index, false);
                    w.know(&v, Of::Item, false);
                });
            }
            5 if self.place_to_change(Of::List).is_some() => {
                let (v, list) = (self.fresh(Of::Item), self.place_to_change(Of::List).expect("one"));
                self.line(&format!("for mut {v} in {list}"));
                self.rounds(6, depth, |w| w.know(&v, Of::Item, true));
            }
            6 if self.on(Way::While) => {
                let (n, most) = (self.fresh(Of::Kind), 1 + self.rng.below(5));
                let test = self.test(1);
                self.line(&format!("let mut {n}: usize = 0"));
                self.line(&format!("while {n} < {most} && {test}"));
                self.indent += 1;
                self.line(&format!("{n} += 1"));
                self.indent -= 1;
                self.rounds(most, depth, |w| w.know(&n, Of::Index, false));
                self.know(&n, Of::Index, false);
            }
            7 if self.on(Way::Par) && !self.in_closure && self.now.is_none() && !self.in_loop => {
                let (k, list) = (self.fresh(Of::Index), self.list());
                let text = format!("par for {k} in 0usize..{}", 1 + self.rng.below(self.len + 1));
                self.line(&text);
                self.know(&k, Of::Index, false);
                let at = self.index(1);
                self.vars.pop();
                self.line(&format!("  if {list}[{at}] == 3 then print \"three\""));
            }
            _ => {
                let k = self.fresh(Of::Index);
                let (from, to) = (self.rng.below(3), self.rng.below(7));
                let end = match self.rng.below(4) {
                    0 => format!("({} % 6)", self.index(1)),
                    _ => to.to_string(),
                };
                let changes = self.rng.chance(1, 4);
                let dots = *self.rng.pick(&["..", "..", "..="]);
                self.line(&format!("for {}{k} in {from}usize{dots}{end}", if changes { "mut " } else { "" }));
                self.rounds(6, depth, |w| w.know(&k, Of::Index, changes));
            }
        }
    }

    fn early(&mut self) {
        let test = self.test(1);

        if self.in_loop && self.rng.chance(1, 2) {
            let jump = *self.rng.pick(&["break", "continue"]);
            return self.line(&format!("{jump} if {test}"));
        }

        if self.in_closure || self.now.is_none() {
            return self.look();
        }

        if self.on(Way::Try) && self.now.as_ref().is_some_and(|f| f.gives == Some(Of::Maybe)) {
            let (name, maybe) = (self.fresh(Of::Index), self.maybe(1));
            self.line(&format!("let {name} = try {maybe}"));
            return self.know(&name, Of::Index, false);
        }

        let ends = self.result();
        self.line(&format!("return{ends} if {test}"));
    }

    fn statement(&mut self, depth: usize) {
        self.cost += self.rounds;

        match self.rng.below(if depth == 0 { 18 } else { 34 }) {
            0..=3 => self.name(),
            4..=6 => self.look(),
            7 if self.on(Way::Chain) || self.rng.chance(1, 3) => self.change_spots(),
            7 | 8 => self.change_list(),
            13 if self.on(Way::Items) && !self.in_closure => self.change_items(depth),
            9..=11 => self.change(),
            12 if self.on(Way::Early) => self.early(),
            13 if self.on(Way::Closure) && !self.in_closure => self.closure(),
            15 => self.look(),
            14 => self.story_of_number(),
            16 | 17 => self.story_of_list(),
            32 | 33 => self.story_of_number(),
            18 => {
                let test = self.test(1);
                self.line(&format!("if {test} then"));
                self.block(depth, |_| {});

                if self.rng.chance(1, 2) {
                    self.line("else");
                    self.block(depth, |_| {});
                }
            }
            19 if self.on(Way::Slice) => self.slices(depth),
            19..=21 => self.choice(depth),
            22..=25 if self.on(Way::Loop) && self.rounds < 30 => self.walk(depth),
            26 | 27 if self.rounds < 30 => self.counting(depth),
            28 | 29 if self.rounds < 30 => self.filling(depth),
            31 => self.story_of_list(),
            30 if self.on(Way::Pattern) => self.parts(depth),
            _ => self.look(),
        }

        if self.rng.chance(1, 2) {
            self.probe();
        }
    }

    /// Reads some numbers and lengths right where they changed. What a claim says about a number
    /// is only checked where something calculates with it.
    fn probe(&mut self) {
        let mut all = Vec::new();

        for of in [Of::Index, Of::Index, Of::Item, Of::Step] {
            all.extend(self.place(of));
        }

        for of in [Of::List, Of::List, Of::Spots] {
            all.extend(self.place(of).map(|list| format!("{list}.len")));
        }

        all.dedup();
        let shown: Vec<_> = all.iter().map(|x| format!("#{{{x} +% 0}}")).collect();
        self.line(&format!("print \"{}\"", shown.join(" ")));
    }

    /// A number is set and read, changes in some way, and is read again.
    fn story_of_number(&mut self) {
        let of = *self.rng.pick(&[Of::Outer, Of::Inner, Of::Index]);
        let Some(root) = self.place_to_change(of).filter(|x| of != Of::Index || !x.contains(['.', '['])) else {
            return self.look();
        };
        let field = match of {
            Of::Outer => *self.rng.pick(&[".at", ".near.0", ".near.1", ".inner.to"]),
            Of::Inner => ".to",
            _ => "",
        };
        let (x, i, list) = (format!("{root}{field}"), self.i, self.list());
        let (start, by) = (self.rng.below(self.len), 1 + self.rng.below(2));

        match self.rng.below(4) {
            0 => {}
            1 => {
                let value = self.index(1);
                self.line(&format!("{x} = {value}"));
            }
            _ => self.line(&format!("{x} = {start}")),
        }

        let is_guarded = self.rng.chance(1, 3);

        if is_guarded {
            let most = if self.rng.chance(1, 2) { format!("{list}.len") } else { self.len.to_string() };
            self.line(&format!("if {x} < {most} then"));
            self.indent += 1;
        }

        let read = match self.rng.below(3) {
            0 => format!("print {list}[{x}]"),
            _ => format!("print ({x} +% 0)"),
        };
        self.line(&read);
        self.count += 1;
        let name = format!("x{}", self.count);

        match self.rng.below(10) {
            0 => self.line(&format!("_ = raise{i} &mut {x}")),
            1 => self.line(&format!("let {name} = &mut {x}\n{name} += {by}")),
            2 => {
                let new = self.value(of, 1);
                self.line(&format!("let {name} = replace &mut {root} {new}"));
            }
            3 => self.line(&format!("let mut {name} = fun () ->\n  {read}\n  {x} += {by}\n{name} ()\n{name} ()")),
            4 => self.line(&format!("for _ in 0..{}\n  {read}\n  {x} += {by}", by + 1)),
            5 => self.line(&format!("for _ in 0..{}\n  {read}\n  _ = raise{i} &mut {x}", by + 1)),
            6 if of != Of::Index => self.line(&format!("{root}.bump {start}")),
            7 => {
                let test = self.test(0);
                self.line(&format!("if {test} then {x} += {by}"));
            }
            8 => {
                let test = self.test(0);
                self.line(&format!(
                    "for {name} in 0..4\n  {x} = {name}\n  break if {test}\n  break if {name} > {by}\n  {x} = 0"
                ));
            }
            9 => {
                let test = self.test(0);
                self.line(&format!(
                    "for {name} in 0..4\n  {x} = {name}\n  continue if {test}\n  continue if {name} > {by}\n  {x} = 0"
                ));
            }
            _ => self.line(&format!("{x} += {by}")),
        }

        self.line(&read);
        self.line(&format!("print ({x} +% 0)"));
        self.indent -= is_guarded as usize;

        if of == Of::Outer {
            self.line(&format!("see{i} &{root}"));
        }
    }

    /// The same for how many items a list has.
    fn story_of_list(&mut self) {
        let Some(xs) = self.place_to_change(Of::List) else { return self.look() };
        let (i, len) = (self.i, self.len);

        if self.rng.chance(2, 3) {
            let new = self.items();
            self.line(&format!("{xs} = {new}"));
        }

        let is_guarded = self.rng.chance(1, 3);

        if is_guarded {
            let least = self.rng.below(len);
            self.line(&format!("if {xs}.len > {least} then"));
            self.indent += 1;
        }

        let read = match self.rng.below(3) {
            0 => format!("print {xs}[{}]", len - 1),
            1 => format!("print {xs}[{xs}.len - 1]"),
            _ => format!("print ({xs}.len +% 0)"),
        };
        self.line(&read);
        self.count += 1;
        let name = format!("x{}", self.count);
        let change = match self.rng.below(7) {
            0 => format!("_ = less{i} &mut {xs}"),
            1 => format!("_ = more{i} &mut {xs} 0"),
            2 => format!("{xs}.push 1"),
            3 => format!("{xs}.truncate 1"),
            4 => format!("{xs} = [1]"),
            _ => format!("_ = {xs}.pop"),
        };

        match self.rng.below(9) {
            6 => {
                let (x, least) = (self.index(1), self.rng.below(len));
                let change = *self.rng.pick(&["empty", "less"]);
                let ends = if change == "less" { " == 1" } else { "" };
                self.line(&format!("let {name} = {x}"));
                self.line(&format!(
                    "if {xs}.len > {least} && {change}{i} &mut {xs}{ends} && {name} >= {xs}.len then print ({name} +% 0)"
                ));
            }
            7 => {
                let other = *self.rng.pick(&["more", "less"]);
                let zero = if other == "more" { " 0" } else { "" };
                self.line(&format!("let {name} = most{i} {xs}.len ({other}{i} &mut {xs}{zero})"));
                self.line(&format!("print ({name} +% 0)"));
            }
            8 => {
                let spots = self.place(Of::Spots).unwrap_or_else(|| format!("PLACES{i}"));
                let (from, gives) = (self.rng.below(len), self.near());
                self.line(&format!("let {name} = {spots}.map fun k ->\n  return {gives} if k > {from}\n  k"));
                self.line(&format!("for k in {name}\n  print (k +% 0)"));
            }
            0 => self.line(&format!("let mut {name} = fun () ->\n  {read}\n  {change}\n{name} ()\n{name} ()")),
            1 => self.line(&format!("for _ in 0..2\n  {read}\n  {change}")),
            2 => {
                let test = self.test(0);
                self.line(&format!("if {test} then {change}"));
            }
            3 => self.line(&format!("print \"#{{{xs}.len +% 0}} #{{less{i} &mut {xs}}} #{{{xs}.len +% 0}}\"")),
            4 => self.line(&format!("for {name} in 0..{xs}.len\n  {change}\n  break if {name} > 2\n  {read}")),
            _ => self.line(&change),
        }

        self.line(&read);
        self.line(&format!("print ({xs}.len +% 0)"));
        self.indent -= is_guarded as usize;
    }

    fn jump(&mut self) {
        if self.on(Way::Early) || self.rng.chance(1, 4) {
            let (jump, test) = (*self.rng.pick(&["break", "continue"]), self.test(1));
            self.line(&format!("{jump} if {test}"));
        }
    }

    /// The start of a loop with a known number of rounds, and how many these are.
    fn loop_head(&mut self) -> (String, usize) {
        let n = 1 + self.rng.below(6);

        match self.rng.below(5) {
            0 => (format!("for _ in PLACES{}", self.i), self.len),
            1 => (format!("for _ in 1usize..={n}"), n),
            2 => (format!("for _ in (0usize..{n}).reversed"), n),
            _ => (format!("for _ in 0usize..{n}"), n),
        }
    }

    /// A number that each round changes: `i += 1`
    fn counting(&mut self, depth: usize) {
        self.count += 1;
        let (name, list, start) = (format!("x{}", self.count), self.list(), self.index(1));
        let is_step = self.rng.chance(1, 4);
        let (of, start) = if is_step { (Of::Step, self.step(1)) } else { (Of::Index, start) };
        self.line(&format!("let mut {name}: {} = {start}", self.ty(of)));
        let is_guarded = !is_step && self.rng.chance(1, 2);

        if is_guarded {
            self.line(&format!("if {name} < {list}.len then"));
            self.indent += 1;
        }

        let (head, rounds) = self.loop_head();
        self.line(&head);
        let outside = (self.rounds, std::mem::replace(&mut self.in_loop, true), self.vars.len());
        self.rounds *= rounds as u64;
        self.indent += 1;
        self.jump();

        if !is_step && self.rng.chance(1, 2) {
            self.line(&format!("print {list}[{name}]"));
        }

        let (op, by) = (*self.rng.pick(&["+=", "+=", "-="]), 1 + self.rng.below(2));
        let test = if self.rng.chance(1, 3) { format!("if {} then ", self.test(1)) } else { String::new() };
        self.line(&format!("{test}{name} {op} {by}"));
        self.jump();

        if self.rng.chance(1, 3) {
            self.statement(depth.saturating_sub(1));
        }

        self.vars.truncate(outside.2);
        self.indent -= 1;
        (self.rounds, self.in_loop) = (outside.0, outside.1);

        if is_guarded {
            self.line(&format!("print ({name} +% 0)"));
            self.indent -= 1;
        }

        self.line(&format!("print ({name} +% 0)"));
        self.know(&name, of, true);
    }

    /// A list that each round adds to.
    fn filling(&mut self, depth: usize) {
        self.count += 1;
        let name = format!("x{}", self.count);
        let start = if self.rng.chance(1, 2) { "[]".into() } else { self.new_list() };
        self.line(&format!("let mut {name}: {} = {start}", self.ty(Of::List)));
        let (head, rounds) = self.loop_head();
        self.line(&head);
        let outside = (self.rounds, std::mem::replace(&mut self.in_loop, true), self.vars.len());
        self.rounds *= rounds as u64;
        self.indent += 1;
        self.jump();
        let value = self.item(1);
        self.line(&format!("{name}.push {value}"));
        self.jump();

        if self.rng.chance(1, 3) {
            self.know(&name, Of::List, true);
            self.statement(depth.saturating_sub(1));
        }

        self.vars.truncate(outside.2);
        self.indent -= 1;
        (self.rounds, self.in_loop) = (outside.0, outside.1);
        self.line(&format!("print ({name}.len +% 0)"));
        self.know(&name, Of::List, true);
    }

    /// Patterns that change what they match, and those with two ways.
    fn parts(&mut self, depth: usize) {
        self.count += 1;
        let (name, value) = (format!("x{}", self.count), self.index(1));
        let of = *self.rng.pick(&[Of::Outer, Of::Inner]);

        match self.place_to_change(of) {
            Some(x) if self.rng.chance(1, 2) => {
                let (ty, field) = if of == Of::Outer { ("S", "at") } else { ("In", "to") };
                self.line(&format!("match &mut {x} with"));
                self.line(&format!("  | {ty}{} {{ {field}: {name}, .. }} -> {name} = {value}", self.i));
            }
            _ => {
                let (a, b) = (self.index(1), self.index(1));
                let (n, first, second) = (self.rng.below(3), 1 + self.rng.below(6), 1 + self.rng.below(6));
                let pair = format!("({a} % {first}, {b} % {second})");

                if self.rng.chance(1, 2) {
                    self.line(&format!("let (({name}, {n}) | (_, {name})) = {pair}"));
                    self.line(&format!("print ({name} +% 0)"));
                    return self.know(&name, Of::Index, false);
                }

                self.line(&format!("match {pair} with"));
                self.indent += 1;
                self.line(&format!("| ({name}, {n}) | ({n}, {name}) ->"));
                self.block(depth, |w| {
                    w.line(&format!("print ({name} +% 0)"));
                    w.know(&name, Of::Index, false);
                });
                self.line("| _ -> ()");
                self.indent -= 1;
            }
        }
    }
}
