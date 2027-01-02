//! Random programs that see when each of their values ends: most of them have a `drop` that prints.
//! A value moves into calls, patterns, lists and closures, or only a part of it does, and blocks end
//! early.

use super::Rng;
use std::fmt::Write;

pub const PRELUDE: &str = r##"use Nozomi.{Block, Mutex, Pool}

struct Loud
  id: i64

impl Drop for Loud
  let drop &mut self = print "end #{self.id}"

let make (id: i64) : Loud = Loud { id }

/// Both ends of it are seen.
struct Two
  a: Loud
  n: i64
  b: Loud

/// Its own end comes before that of its fields.
struct Crate
  first: Loud
  all: Vector<Loud>

impl Drop for Crate
  let drop &mut self = print "crate #{self.first.id} #{self.all.len}"

enum Shape
  | Empty
  | One Loud
  | Pair Loud Loud
  | Named { left: Loud, right: Two }

enum Tree
  | Leaf Loud
  | Node Tree Loud Tree

let two (a: i64) (b: i64) : Two = Two { a: make a, n: a + b, b: make b }

let shape (n: i64) : Shape =
  match n % 4 with
    | 0 -> .Empty
    | 1 -> .One (make n)
    | 2 -> .Pair (make n) (make (n + 100))
    | _ -> .Named { left: make n, right: two (n + 200) (n + 300) }

let tree (n: i64) (depth: i64) : Tree =
  if depth == 0 then .Leaf (make n)
  else .Node (tree (n * 2) (depth - 1)) (make (n + 1000)) (tree (n * 2 + 1) (depth - 1))

let sum (t: &Tree) : i64 =
  match t with
    | .Leaf one -> one.id
    | .Node left own right -> sum left - own.id + sum right

let pass (x: Loud) : Loud =
  print "pass #{x.id}"
  x

let eat (x: Loud) (y: Loud) : i64 =
  print "eat #{x.id} #{y.id}"
  x.id - y.id

let lend (x: &Loud) : i64 = x.id

let first ((a, _): (Loud, Loud)) : Loud = a

let pair (x: Loud) (y: Loud) : (Loud, Loud) = (x, y)

let second (pair: (Loud, Loud)) : Loud =
  let (_, b) = move pair
  b

let chosen (n: i64) (x: Loud) (y: Loud) : Loud =
  return x if n > 6
  let kept = make (n + 500)
  return kept if n == 3
  print "chosen #{kept.id}"
  y

let half (n: i64) (x: Loud) : Result<Loud, Loud> = if n % 2 == 0 then Ok x else Err x

let both (n: i64) (x: Loud) (y: Loud) : Result<Two, Loud> =
  let left = try half n x
  let right = try half (n / 2) y
  print "both #{left.id} #{right.id}"
  Ok (Two { a: left, n, b: right })

let maybe (n: i64) : Loud? = if n % 3 == 0 then None else Some (make n)

let named (n: i64) (x: Loud) : Map<i64, Loud> =
  let mut all: Map<i64, Loud> = Map.new
  all[n] = make n
  all[n % 5] = x
  all

let stock (n: i64) (x: Loud) : Pool<Loud> =
  let mut all: Pool<Loud> = Pool.new
  _ = all.add (make n)
  _ = all.add x
  all

/// Raw memory: every slot below `count` is filled.
struct Stack
  slots: Block<Loud>
  count: usize

impl Stack
  let push &mut self (x: Loud) =
    if self.count == self.slots.len then self.slots.resize (self.count * 2 + 1)
    // SAFETY: there is room, and the slot is empty.
    unsafe self.slots.write self.count x
    self.count += 1

  let pop &mut self : Loud? =
    return None if self.count == 0
    self.count -= 1
    // SAFETY: the slot was filled, and `count` no longer covers it.
    Some (unsafe self.slots.take self.count)

  let top &self : i64 =
    return 0 if self.count == 0
    // SAFETY: as in `pop`, and the borrow ends here.
    (unsafe self.slots.at (self.count - 1)).id

  /// Takes the lowest one out, and moves the others down.
  let lowest &mut self =
    return () if self.count == 0
    self.count -= 1
    // SAFETY: all the slots up to the old `count` were filled, and the last one is empty after it.
    unsafe
      self.slots.drop_at 0
      self.slots.shift 1 0 self.count

impl Drop for Stack
  let drop &mut self =
    print "stack #{self.count}"
    while true
      let Some x = self.pop else break
      print "left #{x.id}"

let stack (n: i64) (x: Loud) : Stack =
  let mut all = Stack { slots: Block.new 1, count: 0 }
  all.push (make n)
  all.push x
  all

struct Span
  own: Loud
  all: Range<i64>

let span (n: i64) : Span = Span { own: make n, all: 0..n % 4 }

let below (x: &Loud) : Range<i64> = 0..x.id % 4

let keeper (x: Loud) = move fun (n: i64) -> x.id + n

let turns (n: i64) (x: Loud) (y: Loud) : i64 =
  return x.id if n <= 0
  turns (n - 1) y x

"##;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Loud,
    Two,
    Crate,
    Shape,
    Tree,
    Pair,
    Deep,
    Maybe,
    List,
    Map,
    Stock,
    Locked,
    Stack,
}

use Kind::*;

const ALL: [Kind; 13] = [Loud, Two, Crate, Shape, Tree, Pair, Deep, Maybe, List, Map, Stock, Locked, Stack];

impl Kind {
    fn ty(self) -> &'static str {
        match self {
            Loud => "Loud",
            Two => "Two",
            Crate => "Crate",
            Shape => "Shape",
            Tree => "Tree",
            Pair => "(Loud, Loud)",
            Deep => "((Loud, i64, Loud), Two)",
            Maybe => "Loud?",
            List => "Vector<Loud>",
            Map => "Map<i64, Loud>",
            Stock => "Pool<Loud>",
            Locked => "Mutex<Loud>",
            Stack => "Stack",
        }
    }
}

struct Function<'r> {
    rng: &'r mut Rng,
    out: String,
    depth: usize,
    names: Vec<Name>,
    count: usize,
    /// How many loops are around it.
    loops: usize,
}

#[derive(Clone)]
struct Name {
    name: String,
    kind: Kind,
    depth: usize,
    /// Only the same round of a loop can take its value.
    loops: usize,
    /// A name in a pattern stays as it is.
    is_mut: bool,
}

pub fn function(rng: &mut Rng, name: &str) -> String {
    let out = format!("let {name} (n: i64) =\n");
    let mut f = Function { rng, out, depth: 1, names: vec![], count: 0, loops: 0 };

    for _ in 0..7 + f.rng.below(8) {
        f.statement(3);
    }

    f.out.push('\n');
    f.out
}

impl Function<'_> {
    fn line(&mut self, text: &str) {
        for line in text.lines() {
            writeln!(self.out, "{:1$}{line}", "", self.depth * 2).unwrap();
        }
    }
    fn block(&mut self, head: &str, body: impl FnOnce(&mut Self)) {
        self.line(head);
        self.depth += 1;
        body(self);
        self.depth -= 1;
        let depth = self.depth;
        self.names.retain(|n| n.depth <= depth);
    }
    fn round(&mut self, head: &str, body: impl FnOnce(&mut Self)) {
        self.loops += 1;
        self.block(head, body);
        self.loops -= 1;
    }
    fn add(&mut self, name: &str, kind: Kind) {
        let (depth, loops) = (self.depth, self.loops);
        self.names.push(Name { name: name.into(), kind, depth, loops, is_mut: true });
    }
    fn add_fixed(&mut self, name: &str) {
        self.add(name, Loud);
        self.names.last_mut().expect("just added").is_mut = false;
    }
    fn fresh(&mut self) -> String {
        self.count += 1;
        format!("v{}", self.count)
    }
    fn number(&mut self) -> String {
        self.count += 1;
        let n = self.count * 10 + self.rng.below(7);
        if self.rng.chance(1, 4) {
            format!("(n + {n})")
        } else {
            n.to_string()
        }
    }

    // ---- values

    /// A name with such a value, which can change there.
    fn seen(&mut self, kind: Kind) -> Option<String> {
        let all: Vec<&Name> = self.names.iter().filter(|n| n.kind == kind && n.is_mut).collect();
        (!all.is_empty()).then(|| self.rng.pick(&all).name.clone())
    }
    /// A name whose value goes away.
    fn taken(&mut self, kind: Kind) -> Option<String> {
        let fits = |i: &usize| self.names[*i].kind == kind && self.names[*i].loops == self.loops;
        let all: Vec<usize> = (0..self.names.len()).filter(fits).collect();

        if all.is_empty() {
            return None;
        }

        Some(self.names.remove(*self.rng.pick(&all)).name)
    }

    fn loud(&mut self, depth: usize) -> String {
        if depth == 0 || self.rng.chance(1, 4) {
            return match self.taken(Loud) {
                Some(name) if self.rng.chance(2, 3) => name,
                Some(name) => format!("(pass {name})"),
                None => format!("(make {})", self.number()),
            };
        }

        let d = depth - 1;
        let n = self.number();

        match self.rng.below(14) {
            0 => format!("(pass {})", self.loud(d)),
            1 => format!("(first ({}, {}))", self.loud(d), self.loud(d)),
            2 => format!("(second ({}, {}))", self.loud(d), self.loud(d)),
            3 => format!("(chosen {} {} {})", self.rng.below(9), self.loud(d), self.loud(d)),
            4 => format!("(maybe {n} |> .unwrap_or {})", self.loud(d)),
            5 => format!("(maybe {n} |> .unwrap_or_else fun () -> make {})", self.number()),
            6 => format!("(half {n} {} |> .unwrap_or {})", self.loud(d), self.loud(d)),
            7 => format!("(match half {n} {} with | .Ok a -> a | .Err b -> pass b)", self.loud(d)),
            8 => match self.seen(List) {
                Some(list) => format!("({list}.pop.unwrap_or {})", self.loud(d)),
                None => format!("(make {n})"),
            },
            9 => match self.seen(Maybe) {
                Some(it) => format!("({it}.take |> .unwrap_or {})", self.loud(d)),
                None => format!("(make {n})"),
            },
            10 => match self.seen(Loud) {
                Some(it) => format!("(replace &mut {it} (make {n}))"),
                None => format!("(make {n})"),
            },
            11 => format!("(if lend &(make {n}) % 2 == 0 then {} else make 7)", self.loud(d)),
            12 => format!("(Loud {{ id: eat {} {} }})", self.loud(d), self.loud(d)),
            _ => format!("(make {n})"),
        }
    }

    fn value(&mut self, kind: Kind, depth: usize) -> String {
        if kind == Loud {
            return self.loud(depth);
        }
        if self.rng.chance(1, 4) {
            if let Some(name) = self.taken(kind) {
                return format!("(move {name})");
            }
        }

        let (a, b, n) = (self.number(), self.number(), self.rng.below(5));

        match kind {
            Loud => unreachable!("just seen"),
            Two if n < 2 => format!("(Two {{ b: {}, n: {a}, a: {} }})", self.loud(1), self.loud(1)),
            Two => format!("(two {a} {b})"),
            Crate => {
                let all = self.value(List, 0);
                format!("(Crate {{ first: {}, all: {all} }})", self.loud(1))
            }
            Shape if n == 0 => format!("(Shape.Pair {} {})", self.loud(1), self.loud(1)),
            Shape if n == 1 => format!("(Shape.Named {{ left: {}, right: two {a} {b} }})", self.loud(1)),
            Shape => format!("(shape {a})"),
            Tree if n == 0 => format!("(Tree.Node (tree {a} 1) {} (.Leaf (make {b})))", self.loud(1)),
            Tree => format!("(tree {a} {})", n % 3),
            Pair => format!("({}, {})", self.loud(1), self.loud(1)),
            Deep => format!("(({}, {n}i64, make {b}), {})", self.loud(1), self.value(Two, 0)),
            Maybe if n < 2 => format!("(maybe {a})"),
            Maybe => format!("(Some {})", self.loud(1)),
            List if n == 0 => format!("([{a}, {b}].map fun id -> make id)"),
            List => {
                let all: Vec<String> = (0..n).map(|_| self.loud(1)).collect();
                format!("[{}]", all.join(", "))
            }
            Map => format!("(named {a} {})", self.loud(1)),
            Stock => format!("(stock {a} {})", self.loud(1)),
            Locked => format!("(Mutex.new {})", self.loud(1)),
            Stack => format!("(stack {a} {})", self.loud(1)),
        }
    }

    // ---- statements

    fn statements(&mut self, depth: usize) {
        for _ in 0..1 + self.rng.below(3) {
            self.statement(depth - 1);
        }
    }
    fn mark(&mut self) {
        self.count += 1;
        let count = self.count;
        self.line(&format!("print \"at {count}\""));
    }

    fn statement(&mut self, depth: usize) {
        if self.rng.chance(1, 3) {
            self.mark();
        }

        match self.rng.below(if depth == 0 { 20 } else { 30 }) {
            0..=4 => self.new_name(),
            5 | 6 => self.take_apart(),
            7 | 8 => self.change(),
            9 | 10 => self.look(),
            11 => {
                let kind = *self.rng.pick(&ALL);
                let value = self.value(kind, 2);
                let is_call = value.starts_with('(') && value.contains(' ') && !value.starts_with("(move");
                let how = if is_call && self.rng.chance(1, 2) { "_ =" } else { "drop" };
                self.line(&format!("{how} {value}"));
            }
            12 => {
                let (x, y, i) = (self.loud(1), self.loud(1), self.rng.below(4));
                let call = if self.rng.chance(1, 2) { "eat".into() } else { format!("turns {i}") };
                self.line(&format!("print ({call} {x} {y})"));
            }
            13 | 14 => self.change_list(),
            15 => self.closure(),
            16 if self.loops > 0 => {
                let (how, n) = (*self.rng.pick(&["break", "continue"]), self.rng.below(5));
                self.line(&format!("{how} if n % 5 == {n}"));
            }
            16 => {
                let n = self.rng.below(7);
                self.line(&format!("return () if n % 7 == {n}"));
            }
            17 | 18 => self.pairs(),
            19 => self.items(),
            20 | 21 => {
                let n = self.number();
                let (x, y) = (self.loud(1), self.rng.below(40));
                let test = match self.rng.below(4) {
                    0 => format!("lend &{x} % 2 == 0 && lend &(pass (make {n})) > {y}"),
                    1 => format!("lend &{x} % 2 == 0 || lend &(pass (make {n})) > {y}"),
                    2 => format!("maybe {n} |> .is_some"),
                    _ => format!("n % 3 == {}", y % 3),
                };
                self.branches(&test, depth);
            }
            22 | 23 => {
                let (times, n, it) = (self.rng.below(4), self.number(), self.fresh());
                let range = match self.rng.below(6) {
                    0 => format!("(span {n}).all"),
                    1 => format!("below &(make {n})"),
                    2 => format!("0i64..(make {n}).id % 4"),
                    3 => format!("(make {times}).id..=(make {n}).id % 5"),
                    _ => format!("0i64..{times}"),
                };
                self.round(&format!("for {it} in {range}"), |f| f.statements(depth));
            }
            24 | 25 => self.loop_over(depth),
            26 => {
                let it = self.fresh();
                let times = self.rng.below(4);
                self.line(&format!("let mut {it} = 0i64"));
                self.round(&format!("while lend &(make {it}) < {times}"), |f| {
                    f.line(&format!("{it} += 1"));
                    f.statements(depth);
                });
            }
            _ => self.choice(depth),
        }
    }

    /// Both sides can take a value, which is gone after that.
    fn branches(&mut self, test: &str, depth: usize) {
        let before = self.names.clone();
        self.block(&format!("if {test} then"), |f| f.statements(depth));
        let after: Vec<String> = std::mem::replace(&mut self.names, before).into_iter().map(|n| n.name).collect();
        self.block("else", |f| f.statements(depth));
        self.names.retain(|n| after.contains(&n.name));
    }

    fn new_name(&mut self) {
        let kind = *self.rng.pick(&ALL);
        let value = self.value(kind, 2);
        let name = self.fresh();
        self.line(&format!("let mut {name}: {} = {value}", kind.ty()));
        self.add(&name, kind);
    }

    /// A pattern that takes only some parts.
    fn take_apart(&mut self) {
        let (a, b) = (self.fresh(), self.fresh());
        let kind = *self.rng.pick(&[Two, Pair, Pair, Deep, Deep, Shape]);
        let value = self.value(kind, 1);
        let (pattern, names): (String, Vec<&String>) = match (kind, self.rng.below(5)) {
            (Two, 0) => (format!("Two {{ a: {a}, .. }}"), vec![&a]),
            (Two, 1) => (format!("Two {{ b: {b}, .. }}"), vec![&b]),
            (Two, 2) => (format!("Two {{ n: {a}, .. }}"), vec![]),
            (Two, _) => (format!("Two {{ b: {b}, n: _, a: {a} }}"), vec![&a, &b]),
            (Pair, 0) => (format!("({a}, _)"), vec![&a]),
            (Pair, 1) => (format!("(_, {b})"), vec![&b]),
            (Pair, 2) => ("(_, _)".into(), vec![]),
            (Pair, _) => (format!("({a}, {b})"), vec![&a, &b]),
            (Deep, 0) => (format!("(({a}, _, _), _)"), vec![&a]),
            (Deep, 1) => (format!("((_, _, {a}), Two {{ a: {b}, .. }})"), vec![&a, &b]),
            (Deep, 2) => (format!("(_, Two {{ b: {b}, .. }})"), vec![&b]),
            (Deep, 3) => (format!("(({a}, _, _), Two {{ b: {b}, .. }})"), vec![&a, &b]),
            (Deep, _) => (format!("(_, {a})"), vec![]),
            (_, n) => {
                let pattern = if n < 3 {
                    format!(".Pair {a} _")
                } else {
                    format!(".Named {{ right: Two {{ a: {a}, .. }}, .. }}")
                };
                self.line(&format!("let {pattern} = {value} else return ()"));
                self.add_fixed(&a);
                return;
            }
        };
        self.line(&format!("let {pattern} = {value}"));

        for name in names {
            self.add_fixed(name);
        }
    }

    /// Something in a name gets a new value.
    fn change(&mut self) {
        let all: Vec<usize> = (0..self.names.len()).filter(|i| self.names[*i].is_mut).collect();

        if all.is_empty() {
            return self.new_name();
        }

        let held = *self.rng.pick(&all);
        let Name { name, kind, .. } = self.names[held].clone();
        let n = self.number();

        match (kind, self.rng.below(4)) {
            (Two, 0) => {
                let value = self.loud(1);
                self.line(&format!("{name}.a = {value}"));
            }
            (Two, 1) => self.line(&format!("{name} = {{ {name} with b: make {n} }}")),
            (Two, 2) => self.line(&format!("{name} = {{ {name} with a: {name}.b, b: pass {name}.a }}")),
            (Crate, 0) => self.line(&format!("{name}.first = make {n}")),
            (Crate, 1) => self.line(&format!("{name}.all.clear")),
            (Crate, 2) => self.line(&format!("{name} = {{ {name} with first: make {n} }}")),
            (Maybe, 0) => self.line(&format!("{name} = None")),
            (Maybe, 1) => self.line(&format!("if let Some x = &mut {name} then x = make {n}")),
            (Pair, 0) => self.line(&format!("{name}.1 = make {n}")),
            (Deep, 0) => self.line(&format!("{name}.0.2 = make {n}")),
            (Deep, 1) => self.line(&format!("{name}.1.a = make {n}")),
            (Map, 0 | 1) => self.line(&format!("{name}[{}] = make {n}", self.count % 5)),
            (Map, 2) => self.line(&format!("drop ({name}.remove {})", self.count % 5)),
            (Stock, 0 | 1) => {
                let it = self.fresh();
                let change = format!("{name}[{it}] = pass (make {})", self.number());
                self.line(&format!("let {it} = {name}.add (make {n})\n{change}\nprint {name}[{it}].id"));
            }
            (Stock, 2) => {
                let it = self.fresh();
                self.line(&format!(
                    "for {it} in {name}.ids\n  if {name}[{it}].id % 3 == 0 then {name}[{it}] = make {n}"
                ));
            }
            (Locked, 0 | 1) => self.line(&format!("*{name}.lock.value = make {n}")),
            (Locked, 2) => {
                let it = self.fresh();
                self.line(&format!("let mut {it} = {name}.lock\ndrop (replace &mut {it}.value (make {n}))\ndrop {it}"));
            }
            (Stack, 0) => self.line(&format!("{name}.push (make {n})")),
            (Stack, 1) => self.line(&format!("drop {name}.pop")),
            (Stack, 2) => self.line(&format!("{name}.lowest")),
            (Shape, 0) => {
                self.line(&format!("match &mut {name} with\n  | .One x | .Pair x _ -> x = make {n}\n  | _ -> ()"))
            }
            _ => {
                let was = self.names.remove(held);
                let value = self.value(kind, 2);
                self.line(&format!("{name} = {value}"));
                self.names.push(was);
            }
        }
    }

    fn look(&mut self) {
        let (a, b) = (self.loud(1), self.number());
        let all = self.names.clone();

        match self.rng.below(6) {
            0 => self.line(&format!("print \"#{{lend &{a}}} #{{lend &(make {b})}}\"")),
            1 => self.line(&format!("let kept = lend &(pass (make {b})) + lend &{a}\nprint kept")),
            2 => {
                let it = self.fresh();
                self.line(&format!("let {it} = &{a}\nprint \"lent #{{{it}.id}}\""));
            }
            3 => {
                let it = self.fresh();
                self.line(&format!("let {it} = Some &(make {b})\nprint \"lent #{{{it}.unwrap.id}}\""));
            }
            _ if all.is_empty() => self.new_name(),
            _ => {
                let Name { name, kind, .. } = self.rng.pick(&all).clone();
                let text = match kind {
                    Loud => format!("#{{{name}.id}}"),
                    Two => format!("#{{{name}.a.id}} #{{{name}.b.id}}"),
                    Crate => format!("#{{{name}.first.id}} #{{{name}.all.len}}"),
                    Shape => format!("#{{match &{name} with | .One x | .Pair _ x -> x.id | _ -> 0}}"),
                    Tree => format!("#{{sum &{name}}}"),
                    Pair => format!("#{{{name}.1.id}}"),
                    Deep => format!("#{{{name}.0.0.id}} #{{{name}.1.b.id}}"),
                    Maybe => format!("#{{{name}.is_some}}"),
                    List | Map => format!("#{{{name}.len}}"),
                    Stock => format!("#{{{name}.len}} #{{{name}.iter.map (fun x -> x.id) |> .sum}}"),
                    Locked => format!("#{{{name}.lock.value.id}}"),
                    Stack => format!("#{{{name}.count}} #{{{name}.top}}"),
                };
                self.line(&format!("print \"{name}: {text}\""));
            }
        }
    }

    fn change_list(&mut self) {
        let Some(name) = self.seen(List) else { return self.new_name() };
        let (i, b) = (self.rng.below(4), self.number());

        match self.rng.below(15) {
            0 | 1 => {
                let value = self.loud(1);
                self.line(&format!("{name}.push {value}"));
            }
            2 => self.line(&format!("drop {name}.pop")),
            3 => self.line(&format!("{name}.truncate {i}")),
            4 => self.line(&format!("{name}.clear")),
            5 => self.line(&format!("{name}.retain fun x -> lend x % 3 != {}", i % 3)),
            6 => self.line(&format!("if {name}.len > {i} then {name}[{i}] = make {b}")),
            7 => self.line(&format!("if {name}.len > {i} then print \"out #{{({name}.remove {i}).id}}\"")),
            8 => self.line(&format!("{name}.insert ({i}usize.min {name}.len) (make {b})")),
            9 => self.line(&format!("{name}.extend ([{b}, {i}].map fun id -> make id)")),
            10 => self.line(&format!("{name}.reverse")),
            11 => {
                self.line(&format!("print \"#{{{name}.map lend:?}} #{{({name}.map fun x -> make (x.id + 1)).len}}\""))
            }
            12 => self.line(&format!("print \"#{{{name}.find (fun x -> lend x > {b}) |> .is_some}}\"")),
            _ => {
                let Some(name) = self.taken(List) else { return self.mark() };
                let it = self.fresh();
                let chain = match self.rng.below(6) {
                    0 => format!("(move {name}).filter fun x -> lend x % 2 == 0"),
                    1 => format!("(move {name}).map fun x -> pass x"),
                    2 => format!("(move {name}).take {i}"),
                    3 => format!("(move {name}).skip {i}"),
                    4 => format!("(move {name}).filter_map fun x -> if x.id % 2 == 0 then Some x else None"),
                    _ => format!("(move {name}).pushed (make {b})"),
                };
                self.line(&format!("let mut {it}: Vector<Loud> = {chain}"));
                self.add(&it, List);
            }
        }
    }

    fn closure(&mut self) {
        let (f, n) = (self.fresh(), self.number());

        match (self.rng.below(7), self.taken(Loud)) {
            (0, Some(x)) => {
                self.line(&format!("let {f} = move fun (k: i64) -> lend &{x} + k\nprint ({f} 1)"));
                self.mark();
                self.line(&format!("print ({f} 2)"));
            }
            (1, Some(x)) => {
                self.line(&format!("let {f} = fun () -> lend &{x} + lend &(make {n})\nprint ({f} ())"));
                self.mark();
            }
            (2, Some(x)) => {
                self.line(&format!("let {f} = maybe {n} |> .map fun y -> eat y {x}\nprint ({f}.unwrap_or 0)"));
            }
            (3, Some(x)) => {
                self.line(&format!("let {f} = keeper {x}\nprint ({f} 1)"));
                self.mark();
                let end = if self.rng.chance(1, 2) { format!("drop {f}") } else { format!("print ({f} 2)") };
                self.line(&end);
            }
            (4, Some(x)) => {
                self.line(&format!("print ([1i64, 2].map (move fun k -> lend &{x} + k) |> .sum)"));
            }
            (5, Some(x)) => {
                self.line(&format!("let {f} = maybe {n} |> .unwrap_or_else fun () -> pass {x}"));
                self.add_fixed(&f);
            }
            _ => {
                self.line(&format!("let {f} = fun (y: Loud) -> lend &(pass y) + 1\nprint ({f} (make {n}))"));
            }
        }
    }

    /// Lists of pairs, and pairs of lists.
    fn pairs(&mut self) {
        let (a, b, it) = (self.value(List, 1), self.value(List, 1), self.fresh());
        let other = self.fresh();

        match self.rng.below(7) {
            0 => self.line(&format!("let {it} = ({a}).zip ({b}) |> .collect\nprint {it}.len")),
            1 => self.line(&format!("drop (({a}).zip ({b}) |> .collect)")),
            2 => self.line(&format!("for ({it}, _) in ({a}).zip ({b})\n  print \"zip #{{{it}.id}}\"")),
            3 => self.line(&format!("let {it} = ({a}).zip ({b}) |> .unzip\nprint {it}.0.len")),
            4 => {
                self.line(&format!("let ({it}, {other}) = ({a}).partition fun x -> x.id % 2 == 0"));
            }
            5 => self.line(&format!("let (_, {it}) = ({a}).partition fun x -> x.id % 2 == 0\nprint {it}.len")),
            _ => {
                self.line(&format!("let ({it}, {other}) = [(make 1, make 2), (make 3, make 4)].unzip\nprint {it}.len"));
                self.line(&format!("drop {other}"));
            }
        }
    }

    /// One item of a list that goes away, or some of them.
    fn items(&mut self) {
        let (list, it, n) = (self.value(List, 1), self.fresh(), self.rng.below(4));

        match self.rng.below(12) {
            0 => self.line(&format!("let {it} = ({list}).find fun x -> x.id % 3 == {n}\nprint {it}.is_some")),
            1 => self.line(&format!("print (({list}).any fun x -> x.id % 3 == {n})")),
            2 => self.line(&format!("print (({list}).all fun x -> lend &(pass x) % 3 == {n})")),
            3 => self.line(&format!("let {it} = ({list}).max_by fun x -> x.id % 5\nprint {it}.is_some")),
            4 => self.line(&format!("print (({list}).take_while (fun x -> x.id % 3 != {n}) |> .collect |> .len)")),
            5 => self.line(&format!("print (({list}).skip_while (fun x -> x.id % 3 != {n}) |> .collect |> .len)")),
            6 => self.line(&format!("for {it} in ({list}).chunks 2\n  print \"chunk #{{{it}.len}}\"")),
            7 => {
                let chain = format!("({list}).flat_map fun x -> [make (x.id + 1), x]");
                self.line(&format!(
                    "for {it} in {chain}\n  break if {it}.id % 3 == {n}\n  print \"flat #{{{it}.id}}\""
                ));
            }
            8 => self.line(&format!("let {it} = ({list}).first\nprint {it}.is_some")),
            9 => self.line(&format!(
                "let {it} = ({list}).reduce fun a b -> if a.id % 5 > b.id % 5 then a else b\nprint {it}.is_some"
            )),
            10 => {
                self.line(&format!("match move {list} with\n  | [{it}, _, ..] -> print \"in #{{{it}.id}}\"\n  | [{it}] -> print \"one #{{{it}.id}}\"\n  | _ -> ()"));
            }
            _ => {
                let shape = self.value(Shape, 1);
                self.line(&format!(
                    "match {shape} with\n  | .One {it} | .Pair _ {it} -> print \"in #{{{it}.id}}\"\n  | _ -> ()"
                ));
            }
        }
    }

    fn loop_over(&mut self, depth: usize) {
        let it = self.fresh();

        match (self.rng.below(5), self.seen(List)) {
            (0, Some(list)) => {
                let at = self.names.iter().position(|n| n.name == list).expect("it is there");
                let held = self.names.remove(at);
                self.round(&format!("for {it} in {list}"), |f| {
                    f.line(&format!("print \"see #{{{it}.id}}\""));
                    f.statements(depth);
                });
                self.names.push(held);
            }
            (1, _) => {
                let value = self.value(List, 1);
                self.round(&format!("for _ in {value}"), |f| f.statements(depth));
            }
            (2, _) => {
                let (a, b) = (self.number(), self.number());
                self.round(&format!("for ({it}, _) in [(make {a}, make {b}), (make 1, make 2)]"), |f| {
                    f.add_fixed(&it);
                    f.statements(depth);
                });
            }
            _ => {
                let value = self.value(List, 1);
                self.round(&format!("for {it} in {value}"), |f| {
                    f.add_fixed(&it);
                    f.statements(depth);
                });
            }
        }
    }

    fn choice(&mut self, depth: usize) {
        let (a, b) = (self.fresh(), self.fresh());
        let kind = *self.rng.pick(&[Shape, Shape, Tree, Maybe, Pair]);
        let value = match kind {
            // Of two names, a pattern only borrows.
            Pair => format!("(pair {} {})", self.loud(1), self.loud(1)),
            kind => self.value(kind, 1),
        };
        let n = self.rng.below(3);
        let before = self.names.clone();
        let arms: &[(String, Vec<&String>)] = &match kind {
            Shape => vec![
                (format!(".One {a} when {a}.id % 3 == {n}"), vec![&a]),
                (format!(".Pair {a} _ when {a}.id % 2 == 0"), vec![&a]),
                (format!(".Pair _ {b}"), vec![&b]),
                (format!(".Named {{ right: Two {{ b: {b}, .. }}, .. }}"), vec![&b]),
                ("_".into(), vec![]),
            ],
            Tree => vec![
                (format!(".Node (.Leaf {a}) {b} _"), vec![&a, &b]),
                (format!(".Node _ {b} _"), vec![&b]),
                (format!(".Leaf {a}"), vec![&a]),
            ],
            Maybe => vec![(format!("Some {a}"), vec![&a]), ("None".into(), vec![])],
            _ => vec![(format!("({a}, _) when lend &{a} % 3 == {n}"), vec![&a]), (format!("(_, {b})"), vec![&b])],
        };
        let mut left = before.clone();
        self.line(&format!("match {value} with"));
        self.depth += 1;

        for (pattern, names) in arms {
            self.names = before.clone();
            self.block(&format!("| {pattern} ->"), |f| {
                names.iter().for_each(|name| f.add_fixed(name));
                f.mark();
                f.statements(depth);
            });
            left.retain(|n| self.names.iter().any(|other| other.name == n.name));
        }

        self.depth -= 1;
        self.names = left;
    }
}
