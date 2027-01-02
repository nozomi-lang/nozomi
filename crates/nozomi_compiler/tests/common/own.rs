//! Random functions with types that say themselves how they are compared, cloned, shown, made and
//! gone through, and with the collections that use all of this: Maps, Sets, a `SortedMap`, a
//! `Heap` and a `Deque`.

use super::Rng;
use std::fmt::Write as _;

pub const PRELUDE: &str = r##"
use Nozomi.Deque
use Nozomi.Heap
use Nozomi.SortedMap

/// Equal if both fields are, but the rank alone gives the order.
struct Card deriving Eq, Hash, Copy, Debug
  suit: i64
  rank: i64

impl Ord for Card
  let cmp &self other = self.rank.cmp other.rank

/// The same, and it can't be copied. Each clone says so.
struct Tag deriving Eq, Hash, Debug
  text: String
  copies: i64

impl Ord for Tag
  let cmp &self other = self.text.len.cmp other.text.len

impl Clone for Tag
  let clone &self = Tag { text: self.text.clone, copies: self.copies + 1 }

impl Display for Tag
  let fmt &self = "#{self.text}*#{self.copies}"

impl Default for Tag
  let default () = Tag { text: "none", copies: 40 }

/// Its own `==`, once copied and once not.
struct Last deriving Copy, Debug
  n: i64

impl Eq for Last
  let eq &self other = self.n % 10 == other.n % 10

struct Fold deriving Clone, Debug
  text: String

impl Eq for Fold
  let eq &self other = self.text.lower == other.text.lower

impl Default for Fold
  let default () = Fold { text: "Aa" }

/// The order says what is equal.
struct Late deriving Copy, Debug
  time: i64
  id: i64

impl Ord for Late
  let cmp &self other = other.time.cmp self.time

impl Display for Late
  let fmt &self = "at #{self.time}"

/// It is copied, and its clone is another value.
struct Stamp deriving Copy, Eq, Hash, Ord, Debug
  n: i64

impl Clone for Stamp
  let clone &self = Stamp { n: self.n + 1 }

impl Default for Stamp
  let default () = Stamp { n: 9 }

enum Size deriving Clone, Debug
  | Zero
  | Small i64
  | Big { of: Tag, n: i64 }

impl Size
  let amount &self : i64 =
    match self with
      | .Zero -> 0
      | .Small n -> n
      | .Big { n, .. } -> n * 10

impl Ord for Size
  let cmp &self other = self.amount.cmp other.amount

impl Default for Size
  let default () = .Small 4

type Level = distinct i64

impl Ord for Level
  let cmp &self other = other.value.cmp self.value

impl Display for Level
  let fmt &self = "level #{self.value}"

/// Everything here is derived, from parts that have their own.
struct Box deriving Clone, Eq, Ord, Default, Debug
  size: Size
  tags: Vector<Tag>
  stamp: Stamp?

/// For keys, as their clones have to be equal. They say when they are made.
struct Coin deriving Eq, Hash, Debug
  text: String

impl Clone for Coin
  let clone &self =
    print "clone #{self.text}"
    Coin { text: self.text.clone }

impl Ord for Coin
  let cmp &self other = self.text.len.cmp other.text.len

struct Token deriving Copy, Eq, Hash, Ord, Debug
  n: i64

impl Clone for Token
  let clone &self =
    print "token #{self.n}"
    self

struct Key deriving Clone, Eq, Hash, Ord, Debug
  coin: Coin
  card: Card

struct Pair<T> deriving Clone, Debug
  left: T
  right: T

impl<T: Ord> Ord for Pair<T>
  let cmp &self (other: &Pair<T>) : i32 =
    let order = self.right.cmp other.right
    if order == 0 then self.left.cmp other.left else order

trait Weight
  val weight : &self -> i64
  val unit : () -> String
  default val is_heavy : &self -> bool
  default val label : &self -> String
  default val len : &self -> i64
  let is_heavy &self = self.weight > 5
  let label &self = "#{self.weight} #{Self.unit} #{self.is_heavy}"
  let len &self = self.weight * 2

impl Weight for i64
  let weight &self = self % 100
  let unit () = "i"

impl Weight for Card
  let weight &self = self.rank
  let unit () = "card"
  let is_heavy &self = self.suit > 2

impl Weight for Tag
  let weight &self = i64.truncate_from self.text.len
  let unit () = "tag"
  let label &self = "tag of #{self.len}"

impl<T: Weight> Weight for Vector<T>
  let weight &self = self.fold 0 fun sum x -> sum + x.weight
  let unit () = "all #{T.unit}"

let label_of<T: Weight> (x: &T) : String = "#{x.label} #{x.len}"

/// It starts again with each copy.
struct Up deriving Copy, Debug
  at: i64
  end: i64

impl Iterator for Up
  type Item = i64
  let next &mut self =
    return None if self.at >= self.end
    self.at += 1
    Some (self.at - 1)

/// It gives more after its end.
struct Blink deriving Debug
  n: i64

impl Iterator for Blink
  type Item = Tag
  let next &mut self =
    self.n += 1
    print "next #{self.n}"
    if self.n % 4 == 0 then None else Some (Tag { text: "b#{self.n}", copies: 0 })

struct Each<T>
  items: &Vector<T>
  at: usize

impl Iterator for Each<T>
  type Item = &T
  let next &mut self =
    self.at += 2
    self.items.get (self.at - 2)

/// A loop goes over what `iter` gives.
struct Shelf<T>
  items: Vector<T>

impl Shelf<T>
  let iter &self : Each<T> = Each { items: &self.items, at: 0 }

let up (end: i64) : Up = Up { at: 0, end: end % 9 }

let best<T: Ord> (items: &Vector<T>) : &T? = items.max

let is_same<T: Eq> (a: &T) (b: &T) : bool = a == b

let order_of<T: Ord> (a: &T) (b: &T) : String = "#{a < b} #{a <= b} #{a > b} #{a >= b} #{a.cmp b}"

let twice<T: Clone> (x: &T) : (T, T) = (x.clone, x.clone)

let start<T: Default> () : T = T.default

let told<T: Display> (x: &T) : String = "<#{x}> #{x:>12}|"

let drained<T: Ord> (heap: &mut Heap<T>) : Vector<T> =
  let mut all = []
  while true
    let Some first = heap.pop else break
    all.push first
  all

let heavy (n: i64) : Result<i64, Tag> = if n > 3 then Err (Tag { text: "heavy", copies: n }) else Ok n

let lifted (n: i64) : Result<i64, Fold> =
  let n = try (heavy n) else Fold { text: "L#{n}" }
  Ok (n + 1)

"##;

/// A type, what it can do, and how one is made: `#` is a number in it, and `$` a text.
///
/// `e` is `Eq`, `o` is `Ord`, `h` is `Hash`, `c` is `Copy`, `d` is `Default`, `s` is `Display`,
/// and `w` is the trait `Weight`.
struct Item {
    name: &'static str,
    can: &'static str,
    made: &'static [&'static str],
}

const fn item(name: &'static str, can: &'static str, made: &'static [&'static str]) -> Item {
    Item { name, can, made }
}

static ITEMS: [Item; 19] = [
    item("Coin", "eoh", &["(Coin { text: $ })"]),
    item("Token", "eohc", &["(Token { n: # })"]),
    item("i64", "eohcdsw", &["#i64"]),
    item("u128", "eohcds", &["#u128", "(u128.MAX - #)", "(9223372036854775808u128 + #)"]),
    item(
        "i128",
        "eohcds",
        &["#i128", "(i128.MIN + #)", "(9223372036854775800i128 + #)", "(-9223372036854775815i128 + #)"],
    ),
    item("Duration", "eohcds", &["(secs #)", "(millis #)", "(nanos 100#)", "(nanos (u64.MAX / 2))"]),
    item("String", "eohds", &["$"]),
    item("Card", "eohcw", &["(Card { suit: #, rank: # })"]),
    item("Tag", "eodsw", &["(Tag { text: $, copies: # })"]),
    item("Last", "ec", &["(Last { n: # })", "(Last { n: 1# })"]),
    item("Fold", "ed", &["(Fold { text: $ })", "(Fold { text: $.upper })"]),
    item("Late", "eocs", &["(Late { time: #, id: # })"]),
    item("Stamp", "eocd", &["(Stamp { n: # })"]),
    item("Size", "eod", &["Size.Zero", "(Size.Small #)", "(Size.Big { of: Tag { text: $, copies: 0 }, n: # })"]),
    item("Level", "eocs", &["(Level.from #)"]),
    item("Box", "eod", &["(Box { size: .Small #, tags: [Tag { text: $, copies: # }], stamp: Some (Stamp { n: # }) })"]),
    item("Key", "eoh", &["(Key { coin: Coin { text: $ }, card: Card { suit: 1, rank: # } })"]),
    item("Pair<Late>", "eo", &["(Pair { left: Late { time: #, id: # }, right: Late { time: #, id: 0 } })"]),
    item("Pair<Tag>", "eo", &["(Pair { left: Tag { text: $, copies: # }, right: Tag { text: $, copies: 1 } })"]),
];

impl Item {
    fn can(&self, what: &str) -> bool {
        what.chars().all(|c| self.can.contains(c))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    One,
    List,
    Maybe,
    Map,
    Lists,
    Set,
    Sorted,
    Heap,
    Deque,
}

use Kind::*;

/// A variable: its item, or its key and its value.
#[derive(Clone)]
struct Name {
    name: String,
    kind: Kind,
    of: &'static Item,
    to: &'static Item,
}

struct Function<'r> {
    rng: &'r mut Rng,
    out: String,
    depth: usize,
    names: Vec<Name>,
    count: usize,
    /// What a loop around goes through: it can't change.
    held: Vec<String>,
}

pub fn function(rng: &mut Rng, name: &str) -> String {
    let out = format!("let {name} (n: i64) =\n");
    let mut f = Function { rng, out, depth: 1, names: vec![], count: 0, held: vec![] };

    for _ in 0..3 + f.rng.below(3) {
        f.new_name();
    }

    for _ in 0..8 + f.rng.below(8) {
        f.statement(2);
    }

    for Name { name, kind, .. } in f.names.clone() {
        match kind {
            Heap => f.line(&format!("print \"{name} = #{{drained (&mut {name}):?}}\"")),
            _ => f.line(&format!("print \"{name} = #{{{name}:?}}\"")),
        }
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
        let names = self.names.len();
        body(self);
        self.names.truncate(names);
        self.depth -= 1;
    }

    fn fresh(&mut self) -> String {
        self.count += 1;
        format!("v{}", self.count)
    }

    fn item(&mut self, can: &str) -> &'static Item {
        let all: Vec<&'static Item> = ITEMS.iter().filter(|item| item.can(can)).collect();
        *self.rng.pick(&all)
    }

    fn new_name(&mut self) {
        let kind = *self.rng.pick(&[One, List, List, Maybe, Map, Map, Map, Lists, Set, Sorted, Heap, Deque]);
        let of = self.item(match kind {
            Map | Lists | Set => "eh",
            Sorted | Heap => "o",
            _ => "",
        });
        let to = self.item("");
        self.new_name_of(kind, of, to);
    }
    fn new_name_of(&mut self, kind: Kind, of: &'static Item, to: &'static Item) -> Name {
        let name = self.fresh();
        let (of_name, to_name) = (of.name, to.name);
        let (ty, value) = match kind {
            One => (of_name.to_string(), self.value(of)),
            List => (format!("Vector<{of_name}>"), self.list(of)),
            Maybe => (format!("{of_name}?"), self.maybe(of)),
            Map => (format!("Map<{of_name}, {to_name}>"), "Map.new".into()),
            Lists => (format!("Map<{of_name}, Vector<{to_name}>>"), "Map.new".into()),
            Set => (format!("Set<{of_name}>"), format!("Set.from {}", self.list(of))),
            Sorted => (format!("SortedMap<{of_name}, {to_name}>"), "SortedMap.new".into()),
            Heap => (format!("Heap<{of_name}>"), "Heap.new".into()),
            Deque => (format!("Deque<{of_name}>"), "Deque.new".into()),
        };
        self.line(&format!("let mut {name}: {ty} = {value}"));

        // More than eight, so that some Maps have a table.
        for _ in 0..[0, 2, 4, 12][self.rng.below(4)] {
            let (key, value) = (self.made(of), self.made(to));
            match kind {
                Map | Sorted => self.line(&format!("{name}[{key}] = {value}")),
                Lists => self.line(&format!("{name}[{key}].push {value}")),
                Heap => self.line(&format!("{name}.push {key}")),
                Deque if self.rng.chance(1, 2) => self.line(&format!("{name}.push_back {key}")),
                Deque => self.line(&format!("{name}.push_front {key}")),
                _ => break,
            }
        }

        let name = Name { name, kind, of, to };
        self.names.push(name.clone());
        name
    }

    fn all_of(&self, fits: impl Fn(&Name) -> bool, to_change: bool) -> Vec<Name> {
        let is_free = |n: &&Name| !to_change || !self.held.contains(&n.name);
        self.names.iter().filter(|n| fits(n)).filter(is_free).cloned().collect()
    }

    // ---- values

    /// One that is written out.
    fn made(&mut self, of: &Item) -> String {
        let form = *self.rng.pick(of.made);
        let mut text = String::new();

        for c in form.chars() {
            match c {
                '#' => text.push_str(&self.rng.below(13).to_string()),
                '$' => {
                    text.push_str(self.rng.pick(&["\"\"", "\"a\"", "\"A\"", "\"b\"", "\"ab\"", "\"aB\"", "\"žab\""]))
                }
                _ => text.push(c),
            }
        }

        text
    }

    fn value(&mut self, of: &'static Item) -> String {
        if self.rng.chance(1, 2) {
            return self.made(of);
        }

        let all = self.all_of(|n| n.of.name == of.name || (n.kind == Map && n.to.name == of.name), false);

        if all.is_empty() {
            return if of.can("d") { format!("{}.default", of.name) } else { self.made(of) };
        }

        let Name { name, kind, of: key, .. } = self.rng.pick(&all).clone();
        let or = self.made(of);

        match kind {
            One if of.can("c") && self.rng.chance(1, 2) => name,
            One => format!("{name}.clone"),
            List if self.rng.chance(1, 2) => {
                format!("(if {name}.is_empty then {or} else {name}[{} % {name}.len].clone)", self.rng.below(5))
            }
            List => format!("({name}.last |> .map (fun x -> x.clone) |> .unwrap_or {or})"),
            Maybe => format!("({name}.clone.unwrap_or {or})"),
            Map if key.name != of.name => {
                let key = self.made(key);
                format!("({name}.get {key} |> .map (fun x -> x.clone) |> .unwrap_or {or})")
            }
            Map | Lists | Sorted => format!("({name}.keys.first |> .map (fun x -> x.clone) |> .unwrap_or {or})"),
            Set | Deque => format!("({name}.find (fun _ -> true) |> .map (fun x -> x.clone) |> .unwrap_or {or})"),
            Heap => or,
        }
    }

    fn list(&mut self, of: &'static Item) -> String {
        match self.rng.below(5) {
            0 => format!("(Vector.filled {} {})", self.rng.below(4), self.value(of)),
            _ => {
                let items: Vec<String> = (0..1 + self.rng.below(5)).map(|_| self.value(of)).collect();
                format!("[{}]", items.join(", "))
            }
        }
    }
    fn maybe(&mut self, of: &'static Item) -> String {
        if self.rng.chance(1, 4) {
            "None".into()
        } else {
            format!("(Some {})", self.value(of))
        }
    }

    // ---- statements

    fn statement(&mut self, depth: usize) {
        match self.rng.below(if depth == 0 { 16 } else { 20 }) {
            0 => self.new_name(),
            1 | 2 => self.ask_one(),
            3 => self.own_loop(),
            16 | 17 => {
                let times = self.rng.below(4);
                self.block(&format!("for _ in 0i64..{times}"), |f| f.statements(depth));
            }
            18 | 19 => self.loop_over(depth),
            _ => {
                let all = self.all_of(|n| n.kind != One, true);

                if all.is_empty() {
                    return self.new_name();
                }

                let name = self.rng.pick(&all).clone();
                match name.kind {
                    List => self.change_list(&name),
                    Maybe => self.change_maybe(&name),
                    Map => self.change_map(&name),
                    Lists => self.change_lists(&name),
                    Set => self.change_set(&name),
                    Sorted => self.change_sorted(&name),
                    _ => self.change_queue(&name),
                }
            }
        }
    }
    fn statements(&mut self, depth: usize) {
        for _ in 0..1 + self.rng.below(3) {
            self.statement(depth - 1);
        }
    }
    fn show(&mut self, values: &[&str]) {
        let values: Vec<String> = values.iter().map(|v| format!("#{{{v}:?}}")).collect();
        self.line(&format!("print \"{}\"", values.join(" ")));
    }

    /// What one value, or two, can do by themselves.
    fn ask_one(&mut self) {
        let of = self.item("");
        let a = self.new_name_of(One, of, of).name;
        let b = self.new_name_of(One, of, of).name;
        let (i, j) = (self.rng.below(7), self.rng.below(7));

        match self.rng.below(8) {
            0 | 1 if of.can("o") => {
                self.line(&format!("print \"#{{order_of {a} {b}}} #{{({a}.clone, 1u8) < ({b}.clone, 2)}}\""))
            }
            0 | 1 if of.can("e") => self.show(&[&format!("is_same {a} {b}"), &format!("Some &{a} != Some &{b}")]),
            2 if of.can("o") => self.show(&[&format!("{a} < {b}"), &format!("{a} >= {b}"), &format!("{a}.cmp {b}")]),
            3 if of.can("s") => self.line(&format!("print \"#{{{a}}} #{{told {b}}} #{{{a}:<9}}|\"")),
            4 if of.can("w") => {
                self.line(&format!("print \"#{{label_of {a}}} #{{{b}.is_heavy}} #{{Weight.len {b}}}\""))
            }
            5 if of.can("d") => {
                let it = self.fresh();
                self.line(&format!("let {it}: {} = start", of.name));
                self.show(&[&it, &format!("{}.default", of.name)]);
            }
            6 => self.show(&[&format!("lifted {i}"), &format!("heavy {j}")]),
            _ if of.can("e") => {
                self.show(&[&format!("twice {a}"), &format!("{a} == {b}"), &format!("{a} == {a}.clone")])
            }
            _ => self.show(&[&format!("twice {a}"), &format!("({b}.clone, [{a}.clone]).clone")]),
        }
    }

    /// A loop or a chain over something that says itself what comes next.
    fn own_loop(&mut self) {
        let (n, few, it) = (self.rng.below(12), self.rng.below(5), self.fresh());

        match self.rng.below(7) {
            0 => {
                self.line(&format!("let {it} = up {n}"));
                self.line(&format!("for i in {it}\n  print i"));
                self.show(&[&format!("{it}.sum"), &format!("{it}.map (fun i -> i * 2)"), &format!("{it}.count")]);
            }
            1 => self.line(&format!("for b in Blink {{ n: {n} }}\n  print b")),
            2 => self.show(&[&format!("(Blink {{ n: {n} }}).take {few}"), &format!("(up {n}).max")]),
            3 => {
                let chain =
                    format!("(up {n}).lazy.filter (fun i -> i % 2 == 0) |> .zip (Blink {{ n: 0 }}) |> .collect");
                self.show(&[&chain]);
            }
            4 => self.show(&[&format!("(Blink {{ n: {n} }}).find (fun b -> b.copies == 1)")]),
            _ => {
                let of = self.item("");
                let list = self.list(of);
                self.line(&format!("let {it} = Shelf {{ items: {list} }}"));
                self.line(&format!("for x in {it}\n  print \"#{{x:?}}\""));
                self.show(&[&format!("{it}.map (fun x -> x.clone)"), &format!("{it}.count")]);
            }
        }
    }

    fn change_list(&mut self, list: &Name) {
        let (name, of) = (&list.name, list.of);
        let (value, i) = (self.value(of), self.rng.below(5));

        match self.rng.below(19) {
            0 | 1 => self.line(&format!("{name}.push {value}")),
            2 | 3 if of.can("o") => self.line(&format!("{name}.sort")),
            4 if of.can("o") => self.show(&[&format!("{name}.sorted"), &format!("{name}.top {i}")]),
            5 if of.can("o") => self.show(&[&format!("best {name}"), &format!("{name}.min"), &format!("{name}.max")]),
            6 if of.can("e") => self.line(&format!("{name}.dedup")),
            7 | 8 if of.can("e") => {
                let all = [
                    format!("{name}.contains {value}"),
                    format!("{name}.position (fun x -> x == {value})"),
                    format!("{name} == {name}.clone"),
                ];
                self.show(&all.each_ref().map(|s| s.as_str()));
            }
            9 if of.can("e") => {
                self.show(&[&format!("{name}.first == Some &{value}"), &format!("{name} != [{value}]")])
            }
            10 if of.can("o") => self.show(&[&format!("{name} < [{value}]"), &format!("{name}.cmp {name}.clone")]),
            11 if of.can("h") => {
                self.show(&[&format!("{name}.clone.to_set"), &format!("Set.from {name}.clone |> .len")])
            }
            12 if of.can("w") => self.line(&format!("print \"#{{label_of {name}}} #{{{name}.is_heavy}}\"")),
            13 => self.line(&format!("{name}.extend {name}.clone\n{name}.truncate 9")),
            14 => self.line(&format!("if {name}.len > {i} then {name}[{i}] = {value}")),
            15 => self.line(&format!("{name} = {name}.clone.pushed {value}")),
            16 => self.show(&[&format!("{name}.pop"), &format!("{name}.map (fun x -> x.clone)")]),
            17 => self.show(&[&format!("{name}.zip (up {i}) |> .map (fun (x, i) -> (i, x.clone))")]),
            _ => self.line(&format!("{name}.insert ({i}usize.min {name}.len) {value}")),
        }
    }

    fn change_maybe(&mut self, maybe: &Name) {
        let (name, of) = (&maybe.name, maybe.of);
        let (value, made) = (self.value(of), self.made(of));

        match self.rng.below(7) {
            0 => self.show(&[&format!("{name}.take")]),
            1 => self.show(&[&format!("replace &mut {name} (Some {value})")]),
            2 if of.can("e") => self.show(&[&format!("{name} == Some {value}"), &format!("{name} != None")]),
            3 if of.can("o") => self.show(&[&format!("{name} < Some {value}"), &format!("{name}.cmp None")]),
            4 if of.can("d") => self.show(&[&format!("{name}.clone.unwrap_or {}.default", of.name)]),
            5 => self.line(&format!("if let Some x = &mut {name} then x = {made}")),
            _ => self.line(&format!("{name} = Some {value}")),
        }
    }

    fn change_map(&mut self, map: &Name) {
        let (name, to) = (&map.name, map.to);
        let (key, value, n) = (self.value(map.of), self.value(to), self.rng.below(4));
        // For a place where the Map can't be read.
        let (made_key, made) = (self.made(map.of), self.made(to));

        match self.rng.below(21) {
            0..=2 => self.line(&format!("{name}[{key}] = {value}")),
            3 => self.show(&[&format!("{name}.insert {key} {value}")]),
            4 | 5 => self.show(&[&format!("{name}.remove {key}"), &format!("{name}.len")]),
            6 => self.show(&[&format!("{name}.get {key}"), &format!("{name}.contains_key {key}")]),
            7 => self.line(&format!("if let Some x = {name}.get_mut {key} then x = {made}")),
            8 if ["i64", "i128", "u128", "Duration"].contains(&to.name) => {
                self.line(&format!("{name}[{key}] += {value}"))
            }
            8 | 9 if to.can("d") => {
                let change = format!("fun old -> old.unwrap_or {}.default |> .clone", to.name);
                self.line(&format!("{name} = {name}.clone.updated {key} ({change})"));
            }
            10 if to.can("e") => self.show(&[&format!("{name} == {name}.clone")]),
            11 if to.can("e") => {
                let other = self.new_name_of(Map, map.of, to).name;
                self.line(&format!("for (k, v) in {name}\n  {other}[k.clone] = v.clone"));
                self.show(&[&format!("{name} == {other}"), &format!("{other}.len")]);
            }
            12 if to.can("o") => self.show(&[&format!("{name}.top {n}")]),
            13 => self.show(&[&format!("{name}.clone"), &format!("{name}.is_empty")]),
            14 => self.show(&[&format!("{name}.keys"), &format!("{name}.values")]),
            15 => self.show(&[&format!("{name}.to_vector"), &format!("{name}.clone.get {key}")]),
            16 if to.can("e") => self.line(&format!("{name}.retain fun _ x -> x != {made}")),
            17 if map.of.can("o") => self.line(&format!("{name}.retain fun k _ -> k < {made_key}")),
            18 => self.line(&format!("{name} = {name}.clone.inserted {key} {value} |> .removed {made_key}")),
            19 => self.line(&format!("for mut (_, x) in {name}\n  x = {made}")),
            20 if n == 0 => self.line(&format!("{name}.clear")),
            _ => {
                self.line(&format!("for (k, x) in move {name}\n  print \"#{{k:?}} #{{x:?}}\""));
                self.line(&format!("{name} = Map.new"));
            }
        }
    }

    fn change_lists(&mut self, map: &Name) {
        let (name, to) = (&map.name, map.to);
        let (key, value, made) = (self.value(map.of), self.value(to), self.made(to));

        match self.rng.below(8) {
            0..=2 => self.line(&format!("{name}[{key}].push {value}")),
            3 if to.can("o") => self.line(&format!("for mut (_, all) in {name}\n  all.sort")),
            4 if to.can("e") => self.show(&[&format!("{name} == {name}.clone")]),
            5 => self.line(&format!("for (k, all) in {name}\n  for x in all\n    print \"#{{k:?}} #{{x:?}}\"")),
            6 => self.show(&[&format!("{name}.remove {key}"), &format!("{name}.values.map .len")]),
            _ => self.line(&format!("if let Some all = {name}.get_mut {key} then all.push {made}")),
        }
    }

    fn change_set(&mut self, set: &Name) {
        let name = &set.name;
        let (value, list) = (self.value(set.of), self.list(set.of));
        let (other, made) = (self.made(set.of), self.made(set.of));

        match self.rng.below(9) {
            0 | 1 => self.show(&[&format!("{name}.insert {value}"), &format!("{name}.len")]),
            2 | 3 => self.show(&[&format!("{name}.remove {value}"), &format!("{name}.contains {value}")]),
            4 => {
                self.show(&[&format!("{name}.union (Set.from {list})"), &format!("{name}.is_subset (Set.from {list})")])
            }
            5 => self.show(&[&format!("{name}.intersection (Set.from {list})"), &format!("{name}.is_empty")]),
            6 => self.show(&[&format!("{name}.difference (Set.from {list})"), &format!("{name} == Set.from {list}")]),
            7 => self.line(&format!("{name} = {name}.inserted {other} |> .removed {made}")),
            _ => self.show(&[&format!("{name}.to_vector"), &format!("{name}.map (fun x -> x.clone)")]),
        }
    }

    fn change_sorted(&mut self, map: &Name) {
        let name = &map.name;
        let (key, value) = (self.value(map.of), self.value(map.to));
        let (other, made) = (self.made(map.of), self.made(map.to));

        match self.rng.below(12) {
            0 | 1 => self.show(&[&format!("{name}.insert {key} {value}"), &format!("{name}.len")]),
            2 | 3 => self.show(&[&format!("{name}.remove {key}"), &format!("{name}.get {other}")]),
            4 => self.show(&[&format!("{name}.first"), &format!("{name}.last")]),
            5 => self.show(&[&format!("{name}.before {key}"), &format!("{name}.after {key}")]),
            6 => self.show(&[&format!("{name}.pop_first"), &format!("{name}.pop_last")]),
            7 => self.show(&[&format!("{name}.keys"), &format!("{name}.clone.values")]),
            8 => self.line(&format!("for (k, x) in {name}.starting {key}\n  print \"#{{k:?}} #{{x:?}}\"")),
            9 => self.line(&format!("for (k, _) in {name}.between {key} {other}\n  print \"#{{k:?}}\"")),
            10 => self.line(&format!("if let Some x = {name}.get_mut {key} then x = {made}")),
            _ => self.line(&format!("{name}[{key}] = {value}")),
        }
    }

    /// A `Heap` or a `Deque`.
    fn change_queue(&mut self, queue: &Name) {
        let name = &queue.name;
        let value = self.value(queue.of);

        match (queue.kind, self.rng.below(5)) {
            (Heap, 0..=2) => self.line(&format!("{name}.push {value}")),
            (Heap, _) => self.show(&[&format!("{name}.pop"), &format!("{name}.len")]),
            (_, 0 | 1) => self.line(&format!("{name}.push_back {value}")),
            (_, 2) => self.line(&format!("{name}.push_front {value}")),
            (_, 3) => self.show(&[&format!("{name}.pop_front"), &format!("{name}.len")]),
            _ => self.show(&[&format!("{name}.pop_back"), &format!("{name}.map (fun x -> x.clone)")]),
        }
    }

    fn loop_over(&mut self, depth: usize) {
        let all = self.all_of(|n| !matches!(n.kind, One | Maybe | Heap), false);

        if all.is_empty() {
            return self.new_name();
        }

        let of = self.rng.pick(&all).clone();
        let it = self.fresh();
        let (head, shown) = match of.kind {
            Map | Lists | Sorted => (format!("({it}, _)"), format!("print \"#{{{it}:?}}\"")),
            _ => (it.clone(), format!("print \"#{{{it}:?}}\"")),
        };

        self.held.push(of.name.clone());
        self.block(&format!("for {head} in {}", of.name), |f| {
            f.line(&shown);
            f.statements(depth);
        });
        self.held.pop();
    }
}
