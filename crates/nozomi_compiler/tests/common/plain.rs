//! Random functions with numbers, texts, structs, enums, lists and loops, and borrows of all of
//! these. They stop now and then: at an overflow, an index, or a division by zero.

use super::Rng;
use std::fmt::Write as _;

pub const PRELUDE: &str = r##"struct Point deriving Debug, Clone, Eq, Ord
  x: i32
  y: i64
  name: String

enum Shape deriving Debug, Clone, Eq, Ord
  | Dot
  | Circle u32
  | Box i32 i32
  | Named { text: String, at: Point }

enum Tree deriving Debug
  | Leaf
  | Node Tree i32 Tree

struct Chain deriving Debug
  value: i32
  next: Chain?

struct Board deriving Debug
  hits: Atomic<i32>
  is_open: Atomic<bool>
  counts: Vector<Atomic<u8>>

let bumped (n: &Atomic<i32>) (by: i32) : i32 =
  n.store (n.load .Relaxed +% by) .Relaxed
  n.load .Relaxed

impl Point
  let moved &mut self (by: i32) =
    self.x = self.x +% by
    self.y -= i64.from by
  let size &self = i64.from self.x +% self.y +% i64.truncate_from self.name.len

let longer (a: &String) (b: &String) : &String = if a.len >= b.len then a else b

let largest (all: &Vector<i32>) : &i32? = all.max

let least (a: usize) (b: usize) : usize = a.min b

let maybe (n: i32) : i32? = if n == 0 then None else Some n

let read (text: &String) : i32? = text.parse.ok

let bump (n: &mut i32) (by: i32) =
  n = n +% by

let grow (all: &mut Vector<i32>) (n: i32) =
  all.push n
  all[0] = all[0] +% n

let spot (all: &mut Vector<Point>) (i: usize) : &mut Point = &mut all[i]

// These show in which order an index and a value are worked out.
let at (i: usize) : usize =
  print "at #{i}"
  i

let given (n: i32) : i32 =
  print "given #{n}"
  n

let rename (point: &mut Point) (name: &String) =
  point.name.push_str name
  point.name.push '!'

let shape (n: i32) : Shape =
  match n % 5 with
    | 0 -> .Dot
    | 1 | 2 -> .Circle (u32.truncate_from n)
    | 3 -> .Box n (n -% 1)
    | _ -> .Named { text: "s#{n}", at: Point { x: n, y: 0, name: "p" } }

let area (shape: &Shape) : i64 =
  match shape with
    | .Dot -> 0
    | .Circle r when r > 100 -> -1
    | .Circle r -> i64.from r * 3
    | .Box a b -> i64.from a * i64.from b
    | .Named { text, at } -> i64.truncate_from text.len + at.y

let rec insert (tree: Tree) (value: i32) : Tree =
  match move tree with
    | .Leaf -> .Node .Leaf value .Leaf
    | .Node left x right when value < x -> .Node (insert left value) x right
    | .Node left x right when value > x -> .Node left x (insert right value)
    | same -> same

let rec sum_of (tree: &Tree) : i64 =
  match tree with
    | .Leaf -> 0
    | .Node l x r -> sum_of l + i64.from x + sum_of r

let rec double (tree: &mut Tree) =
  match &mut tree with
    | .Leaf -> ()
    | .Node l x r ->
      x = x *% 2
      double (&mut l)
      double (&mut r)

let rec length (chain: &Chain) : i32 =
  match chain.next with
    | Some next -> 1 + length next
    | None -> 1

let rec cut (chain: &mut Chain) (after: i32) : Chain? =
  return chain.next.take if after <= 0
  match &mut chain.next with
    | Some next -> cut (&mut next) (after - 1)
    | None -> None

let turned (chain: Chain) : Chain =
  let mut rest = chain
  let mut left = rest.next.take
  while true
    let Some found = left.take else break
    let mut first = found
    left = replace &mut first.next (Some rest)
    rest = first
  rest

let rec collatz (n: i64) (steps: i32) : i32 =
  return steps if n <= 1 || steps > 300
  collatz (if n % 2 == 0 then n / 2 else 3 * n + 1) (steps + 1)

let first_word (text: &String) : Result<&String, String> =
  let Some word = text.words.first else return Err "no word in `#{text}`"
  Ok word

let words_of (text: &String) (least: usize) : Result<usize, String> =
  let word = try first_word text
  fail "`#{word}` is short" if word.len < least
  Ok (text.words.count)

trait Looked
  val seen : &self -> i32 -> i64
  val label : &self -> &String -> String
  val part : &self -> i32?
  val inner : &self -> (&String)?
  val near : &self -> &dyn Looked -> i64
  val stir : &mut self -> i32 -> i32
  default val twice : &self -> i32 -> i64
  let twice &self n = self.seen n +% self.seen (n +% 1)

impl Looked for Point
  let seen &self n = self.size -% i64.from n
  let label &self text = "#{text}#{self.name}"
  let part &self = Some self.x
  let inner &self = Some &self.name
  let near &self other = self.size +% other.seen self.x
  let stir &mut self n =
    self.moved (n % 1000)
    self.name.push 'd'
    self.x

impl Looked for Shape
  let seen &self n = area self +% i64.from n
  let label &self text = "#{self:?} #{text}"
  let part &self = if let .Box a _ = self then Some (*a) else None
  let inner &self =
    match self with
      | .Named { text, .. } -> Some text
      | _ -> None
  let near &self other = other.twice 3 ^ area self
  let stir &mut self n =
    *self = shape n
    n +% 1

impl Looked for Tree
  let seen &self n = sum_of self *% i64.from n
  let label &self text = text.clone
  let part &self = if let .Node _ x _ = self then Some (*x) else None
  let inner &self = None
  let near &self _ = sum_of self
  let stir &mut self n =
    double &mut self
    n / 2

let heaviest (all: &[&dyn Looked]) (n: i32) : &dyn Looked =
  let mut best = all[0]
  for one in all
    if one.seen n > best.seen n then
      best = *one
  best

let stirred (one: &mut dyn Looked) (n: i32) : i64 =
  i64.from (one.stir n) +% one.seen n

"##;

/// For programs that keep a `&mut`.
pub const KEEPS_MUT: &str = "\
let stir_all (all: &mut Vector<&mut dyn Looked>) (n: i32) : i32 =
  let mut sum = 0i32
  for mut one in &mut all
    sum = sum +% one.stir n
  sum

";

#[derive(Clone, PartialEq)]
enum Type {
    Int(&'static str),
    Float,
    Bool,
    Char,
    Text,
    Point,
    Shape,
    Maybe,
    Pair,
    List(Box<Type>),
    Tree,
    Time,
}

const WHOLE: [&str; 12] = ["i32", "u8", "i8", "u16", "i16", "u32", "u64", "i64", "usize", "isize", "i128", "u128"];
const I32: Type = Type::Int("i32");

/// Numbers at the ends of the larger types, and the first ones that don't fit in 64 bits.
fn large(name: &str) -> &'static [&'static str] {
    match name {
        "u64" | "usize" => &["18446744073709551615", "9223372036854775808", "9223372036854775807"],
        "i64" | "isize" => &["9223372036854775807", "-9223372036854775808"],
        "u128" => &[
            "9223372036854775807",
            "9223372036854775808",
            "18446744073709551616",
            "340282366920938463463374607431768211455",
        ],
        "i128" => &[
            "9223372036854775807",
            "9223372036854775808",
            "-9223372036854775808",
            "-9223372036854775809",
            "170141183460469231731687303715884105727",
            "-170141183460469231731687303715884105728",
        ],
        _ => &["100", "127"],
    }
}

impl Type {
    fn name(&self) -> String {
        match self {
            Type::Int(name) => name.to_string(),
            Type::Float => "f64".into(),
            Type::Bool => "bool".into(),
            Type::Char => "char".into(),
            Type::Text => "String".into(),
            Type::Point => "Point".into(),
            Type::Shape => "Shape".into(),
            Type::Maybe => "i32?".into(),
            Type::Pair => "(i32, String)".into(),
            Type::List(of) => format!("Vector<{}>", of.name()),
            Type::Tree => "Tree".into(),
            Type::Time => "Duration".into(),
        }
    }
    fn is_copied(&self) -> bool {
        matches!(self, Type::Int(_) | Type::Float | Type::Bool | Type::Char | Type::Maybe | Type::Time)
    }
}

/// The functions of the program that a value can call, which a constant can't.
const CALLS: [&str; 12] =
    ["shape", "area", "read", "maybe", "insert", "collatz", "sum_of", "longer", "secs", "millis", "nanos", "micros"];

struct Name {
    name: String,
    ty: Type,
    can_change: bool,
}

struct Function<'r> {
    rng: &'r mut Rng,
    out: String,
    depth: usize,
    names: Vec<Name>,
    count: usize,
    in_loop: bool,
    /// What a loop around goes through: it can't change.
    held: Vec<String>,
    keeps_mut: bool,
}

/// `keeps_mut` is for a `&mut` in a variable or a list. The old engine can't run the whole program then.
pub fn function(rng: &mut Rng, name: &str, keeps_mut: bool) -> String {
    let given = Name { name: "n".into(), ty: I32, can_change: false };
    let out = format!("let {name} (n: i32) =\n");
    let names = vec![given];
    let mut f = Function { rng, out, depth: 1, names, count: 0, in_loop: false, held: vec![], keeps_mut };

    let constants = f.constants(name);

    for _ in 0..3 {
        f.new_name();
    }

    for _ in 0..4 + f.rng.below(7) {
        f.statement(2);
    }

    for i in 0..f.names.len() {
        let Name { name, .. } = &f.names[i];
        let text = format!("print \"{name} = #{{{name}:?}}\"");
        f.line(&text);
    }

    f.out.push('\n');
    f.out + &constants
}

/// A program with the constants of a function as variables, which stops if one of them does. There is
/// none for what `check` leaves to the program: `repeat`, `filled`, and a type with an `impl`.
pub fn constants_as_variables(function: &str) -> Option<String> {
    let all = |start: &'static str| function.lines().filter_map(move |line| line.strip_prefix(start));
    // One in a function can use those outside.
    let mut lines: Vec<String> = all("const ").chain(all("  const ")).map(|line| format!("  let {line}\n")).collect();
    let is_left = |line: &String| ["repeat", "filled", "Point", "Shape"].iter().any(|word| line.contains(word));

    if lines.is_empty() || lines.iter().any(is_left) {
        return None;
    }

    let names: Vec<String> = lines.iter().filter_map(|l| Some(l.trim().split([' ', ':']).nth(1)?.into())).collect();

    for line in &mut lines {
        *line = names.iter().fold(line.clone(), |line, name| line.replace(name, &name.to_lowercase()));
    }

    let start = format!("{PRELUDE}\nlet main () =\n{}", lines.concat());
    Some(start + "  print \"fine\"\n")
}

impl Function<'_> {
    fn line(&mut self, text: &str) {
        writeln!(self.out, "{:1$}{text}", "", self.depth * 2).unwrap();
    }

    fn block(&mut self, head: &str, body: impl FnOnce(&mut Self)) {
        self.line(head);
        self.depth += 1;
        let names = self.names.len();
        body(self);
        self.names.truncate(names);
        self.depth -= 1;
    }
    fn loop_block(&mut self, head: &str, body: impl FnOnce(&mut Self)) {
        let was_in_loop = std::mem::replace(&mut self.in_loop, true);
        self.block(head, body);
        self.in_loop = was_in_loop;
    }

    fn fresh(&mut self) -> String {
        self.count += 1;
        format!("v{}", self.count)
    }

    fn any_type(&mut self) -> Type {
        match self.rng.below(17) {
            14 => Type::Time,
            0..=3 => Type::Int(self.rng.pick(&WHOLE)),
            4 => Type::Float,
            5 => Type::Bool,
            6 => Type::Char,
            7 | 8 => Type::Text,
            9 => Type::Point,
            10 => Type::Shape,
            11 => Type::Maybe,
            12 => Type::Pair,
            13 => Type::Tree,
            _ => Type::List(Box::new(self.item_type())),
        }
    }
    fn item_type(&mut self) -> Type {
        match self.rng.below(9) {
            7 => Type::Time,
            0..=2 => I32,
            3 => Type::Text,
            4 => Type::Point,
            5 => Type::Int(self.rng.pick(&WHOLE)),
            6 => Type::Shape,
            _ => Type::List(Box::new(I32)),
        }
    }

    fn new_name(&mut self) {
        let ty = self.any_type();
        let value = self.value(&ty, 2);
        self.new_name_of(ty, &value);
    }
    fn new_name_of(&mut self, ty: Type, value: &str) {
        let name = self.fresh();
        let can_change = self.rng.chance(3, 4);
        let word = if can_change { "let mut" } else { "let" };
        self.line(&format!("{word} {name}: {} = {value}", ty.name()));
        self.names.push(Name { name, ty, can_change });
    }

    /// A name of this type.
    fn name_of(&mut self, ty: &Type, to_change: bool) -> Option<String> {
        let fits = |n: &&Name| n.ty == *ty && !(to_change && self.is_fixed(n));
        let all: Vec<&Name> = self.names.iter().filter(fits).collect();
        (!all.is_empty()).then(|| self.rng.pick(&all).name.clone())
    }

    /// Now and then some constants in the function, and gives the text of those outside.
    fn constants(&mut self, function: &str) -> String {
        let mut outside = String::new();

        if !self.rng.chance(1, 3) {
            return outside;
        }

        let others = std::mem::take(&mut self.names);

        for i in 0..1 + self.rng.below(4) {
            let (ty, before) = (self.any_type(), self.out.len());
            let value = self.constant(&ty);
            let calls = value.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '.');
            let is_right =
                !matches!(ty, Type::Tree | Type::Time) && !calls.into_iter().any(|name| CALLS.contains(&name));

            // A text can need a variable before it.
            if !is_right || self.out.len() > before {
                self.out.truncate(before);
                continue;
            }

            // Those outside come first, as they can't use the others.
            let is_outside = i < 2 && outside.is_empty() && self.names.is_empty() && self.rng.chance(1, 2);
            let name = if is_outside { format!("{}_C{i}", function.to_uppercase()) } else { format!("C{i}") };
            let line = format!("const {name}: {} = {value}", ty.name());

            match is_outside {
                true => outside = line + "\n\n",
                false => self.line(&line),
            }

            self.names.push(Name { name, ty, can_change: false });
        }

        self.names.extend(others);
        outside
    }

    /// The value of one, which stops more often than others do.
    fn constant(&mut self, ty: &Type) -> String {
        let value = self.value(ty, 2);

        match (self.rng.below(5), ty) {
            (0 | 1, Type::Int(_)) => {
                format!("({value} {} {})", self.rng.pick(&["+", "-", "*", "/", "%"]), self.value(ty, 1))
            }
            (2, _) => format!("[{value}, {}][{}]", self.small(ty), self.rng.below(3)),
            (3, _) => format!("([{value}].get {} |> .unwrap.clone)", self.rng.below(2)),
            _ => value,
        }
    }

    fn is_fixed(&self, name: &Name) -> bool {
        !name.can_change || self.held.contains(&name.name)
    }

    // ---- values

    fn value(&mut self, ty: &Type, depth: usize) -> String {
        if self.rng.chance(2, 5) {
            // A tree can't be cloned.
            if let Some(name) = self.name_of(ty, false).filter(|_| *ty != Type::Tree) {
                return if ty.is_copied() { name } else { format!("{name}.clone") };
            }
        }

        if depth == 0 {
            return self.small(ty);
        }

        match ty {
            Type::Int(name) => self.whole(name, depth),
            Type::Float => self.float(depth),
            Type::Bool => self.test(depth),
            Type::Char => {
                let text = self.text(depth - 1);
                let i = self.rng.below(3);
                format!("(({text}).chars.get {i} |> .unwrap_or '-')")
            }
            Type::Text => self.new_text(depth),
            Type::Point => {
                let (x, y) = (self.value(&I32, depth - 1), self.value(&Type::Int("i64"), depth - 1));
                let name = self.value(&Type::Text, depth - 1);

                match self.name_of(ty, false) {
                    Some(old) if self.rng.chance(1, 2) => format!("{{ {old}.clone with x: {x}, name: {name} }}"),
                    _ => format!("Point {{ x: {x}, y: {y}, name: {name} }}"),
                }
            }
            Type::Shape => match self.rng.below(3) {
                0 => format!("(shape {})", self.value(&I32, depth - 1)),
                1 => format!("(Shape.Box {} {})", self.value(&I32, 0), self.value(&I32, 0)),
                _ => {
                    let (text, at) = (self.value(&Type::Text, 0), self.value(&Type::Point, depth - 1));
                    format!("(Shape.Named {{ text: {text}, at: {at} }})")
                }
            },
            Type::Maybe => {
                let (a, b) = (self.value(&I32, depth - 1), self.value(&I32, 0));

                match self.rng.below(5) {
                    0 => format!("(({a}).checked_add {b})"),
                    1 => format!("(({a}).checked_mul {b})"),
                    2 => format!("(read {})", self.text(0)),
                    _ => format!("(Some {a})"),
                }
            }
            Type::Pair => format!("({}, {})", self.value(&I32, depth - 1), self.value(&Type::Text, depth - 1)),
            Type::Tree => format!("(insert {} {})", self.value(ty, depth - 1), self.value(&I32, 0)),
            Type::List(of) => self.list(ty, of, depth),
            Type::Time => {
                let (a, b) = (self.value(ty, depth - 1), self.value(ty, 0));
                let n = Type::Int(self.rng.pick(&WHOLE));
                let n = self.value(&n, depth - 1);

                match self.rng.below(7) {
                    0 | 1 => format!("({a} + {b})"),
                    2 => format!("({a} - {b})"),
                    3 => format!("({a} * {n})"),
                    4 => format!("({n} * {a})"),
                    5 => format!("({a} / {n})"),
                    _ => format!("(if {a} < {b} then {b} - {a} else {a} - {b})"),
                }
            }
        }
    }

    /// One without others in it.
    fn small(&mut self, ty: &Type) -> String {
        match ty {
            Type::Int(name) if self.rng.chance(1, 6) => format!("({}{name})", self.rng.pick(large(name))),
            Type::Int(name) => {
                let of_all = ["0", "1", "2", "3", "5", "7", "12", "100", "127"];
                let of_signed = ["(-1", "(-2", "(-7", "(-128"];

                match name.starts_with('i') && self.rng.chance(1, 4) {
                    true => format!("{}{name})", self.rng.pick(&of_signed)),
                    false => format!("{}{name}", self.rng.pick(&of_all)),
                }
            }
            Type::Float if self.rng.chance(1, 5) => {
                self.rng.pick(&["(0.0 / 0.0)", "f64.INFINITY", "(-f64.INFINITY)", "(-0.0)"]).to_string()
            }
            Type::Float => self.rng.pick(&["0.0", "1.5", "(-2.25)", "1e10", "0.1", "3.0"]).to_string(),
            Type::Bool => self.rng.pick(&["true", "false"]).to_string(),
            Type::Char => self.rng.pick(&["'a'", "'Z'", "'é'", "'日'", "'0'", "' '"]).to_string(),
            Type::Text => self
                .rng
                .pick(&["\"\"", "\"a\"", "\"b c\"", "\"žaba\"", "\" 日本 \"", "\"-12\"", "\"x\\ny\""])
                .to_string(),
            Type::Point => "Point { x: 1, y: 2, name: \"p\" }".into(),
            Type::Shape => self.rng.pick(&["Shape.Dot", "(Shape.Circle 7)", "(Shape.Box 2 3)"]).to_string(),
            Type::Maybe => self.rng.pick(&["(maybe 0)", "(Some 4i32)"]).to_string(),
            Type::Pair => "(1, \"one\")".into(),
            Type::Tree => "Tree.Leaf".into(),
            Type::Time => {
                let all = ["(secs 2)", "(millis 1500)", "(micros 999)", "(nanos 1001)", "(nanos 0)", "(nanos u64.MAX)"];
                self.rng.pick(&all).to_string()
            }
            Type::List(of) => match self.rng.below(4) {
                0 => format!("(Vector.filled 0 {})", self.small(of)),
                n => format!("[{}]", (0..n).map(|_| self.small(of)).collect::<Vec<_>>().join(", ")),
            },
        }
    }

    fn whole(&mut self, name: &'static str, depth: usize) -> String {
        let ty = Type::Int(name);
        let (a, b) = (self.value(&ty, depth - 1), self.value(&ty, depth - 1));

        match self.rng.below(32) {
            0..=5 => format!("({a} {} {b})", self.rng.pick(&["+%", "-%", "*%", "^"])),
            6 | 7 => format!("({a} {} {b})", self.rng.pick(&["+", "-", "*"])),
            8 => format!("({a} {} ({b} ^ 1))", self.rng.pick(&["/", "%"])),
            9 => format!("({a} {} {})", self.rng.pick(&["/", "%"]), self.small(&ty)),
            10 => format!("({a} {} {})", self.rng.pick(&["<<", ">>", "<<%"]), self.rng.below(9)),
            11 => format!(
                "(({a}).{} {b})",
                self.rng.pick(&["min", "max", "saturating_add", "saturating_sub", "saturating_mul"])
            ),
            12 => format!(
                "(({a}).{} {b} |> .unwrap_or {})",
                self.rng.pick(&["checked_add", "checked_sub", "checked_mul"]),
                self.small(&ty)
            ),
            13 => format!("(({a}).clamp 1 {})", self.rng.pick(&["9", "100"])),
            14 => format!("(({a} % 7).pow {})", self.rng.below(4)),
            15 => {
                let other = Type::Int(self.rng.pick(&WHOLE));
                format!("({name}.truncate_from {})", self.value(&other, depth - 1))
            }
            16 => {
                let other = Type::Int(self.rng.pick(&WHOLE));
                let (x, or) = (self.value(&other, depth - 1), self.small(&ty));
                format!("({name}.try_from {x} |> .unwrap_or {or})")
            }
            17 => format!("(if {} then {a} else {b})", self.test(depth - 1)),
            18 => format!("({name}.truncate_from {}.len)", self.text(depth - 1)),
            19 => {
                let list = Type::List(Box::new(ty.clone()));
                let list = self.value(&list, depth - 1);
                let how = self.rng.pick(&["sum", "max.unwrap_or 3", "min.unwrap_or 3", "first.unwrap_or 4"]);
                format!("(({list}).{how})")
            }
            20 => format!("({name}.truncate_from ({}).count_ones)", a),
            21 if name == "i32" => format!("(({}).x)", self.value(&Type::Point, depth - 1)),
            21 if name == "i64" => format!("(area {})", self.value(&Type::Shape, depth - 1)),
            22 if name == "i32" => format!("(collatz {} 0)", self.value(&Type::Int("i64"), depth - 1)),
            22 if name == "i64" => format!("(sum_of {})", self.value(&Type::Tree, depth - 1)),
            23 => format!("({a} {} {b})", self.rng.pick(&["&&", "||"])),
            24 => format!("(!{a})"),
            25 => format!("(({a}).{} {})", self.rng.pick(&["rotate_left", "rotate_right"]), self.rng.below(140)),
            26 => format!("({name}.truncate_from ({a}).{})", self.rng.pick(&["leading_zeros", "trailing_zeros"])),
            27 if name.starts_with('u') => format!("(({a}).isqrt)"),
            27 => format!("(({a} % 50).abs)"),
            28 => {
                let (from, to) = (self.rng.pick(&["le", "be"]), self.rng.pick(&["le", "be"]));
                format!("({name}.from_{from}_bytes ({a}).to_{to}_bytes)")
            }
            29 => format!("({name}.truncate_from {})", self.value(&Type::Float, depth - 1)),
            30 => {
                let all = large(self.rng.pick(&WHOLE));
                let (text, or) = (*self.rng.pick(all), self.small(&ty));
                format!("(\"{text}\".parse |> .unwrap_or {or})")
            }
            _ => match self.name_of(&Type::List(Box::new(ty.clone())), false) {
                Some(list) if self.rng.chance(1, 4) => format!("{list}[{}]", self.rng.below(4)),
                Some(list) => format!("(if {list}.is_empty then {a} else {list}[{} % {list}.len])", self.rng.below(9)),
                None => self.small(&ty),
            },
        }
    }

    fn float(&mut self, depth: usize) -> String {
        let (a, b) = (self.value(&Type::Float, depth - 1), self.value(&Type::Float, 0));

        match self.rng.below(7) {
            0..=2 => format!("({a} {} {b})", self.rng.pick(&["+", "-", "*", "/"])),
            3 => format!("(({a}).{})", self.rng.pick(&["abs", "floor", "round", "trunc", "ceil", "fract"])),
            4 => format!("((({a}).abs).sqrt)"),
            5 => {
                let of = Type::Int(self.rng.pick(&WHOLE));
                format!("(f64.from {})", self.value(&of, depth - 1))
            }
            _ => format!("(({a}).{} {b})", self.rng.pick(&["min", "max"])),
        }
    }

    fn test(&mut self, depth: usize) -> String {
        let order = ["==", "!=", "<", "<=", ">", ">="];

        match self.rng.below(10) {
            9 => {
                let (a, b) = (self.value(&Type::Float, depth.saturating_sub(1)), self.value(&Type::Float, 0));
                // A NaN stops the program in the last four.
                let order = if self.rng.chance(1, 2) { &order[..2] } else { &order };
                format!("({a} {} {b})", self.rng.pick(order))
            }
            0 => format!("({} {} {})", self.test_of_one(), self.rng.pick(&["&&", "||"]), self.test_of_one()),
            1 => format!("(!{})", self.test_of_one()),
            2 => format!("({}.is_empty)", self.text(0)),
            3 => format!(
                "({}.{} {})",
                self.text(0),
                self.rng.pick(&["contains", "starts_with", "ends_with"]),
                self.text(0)
            ),
            _ => {
                let any = Type::Int(self.rng.pick(&WHOLE));
                let of = [I32, I32, any, Type::Text, Type::Shape, Type::Point, Type::Maybe, Type::Char, Type::Time];
                let ty = self.rng.pick(&of).clone();
                let (a, b) = (self.value(&ty, depth.saturating_sub(1)), self.value(&ty, 0));
                format!("({a} {} {b})", self.rng.pick(&order))
            }
        }
    }
    fn test_of_one(&mut self) -> String {
        match self.rng.below(2) {
            0 => format!("({} < {})", self.value(&I32, 0), self.value(&I32, 0)),
            _ => self.value(&Type::Bool, 0),
        }
    }

    /// A text that can be borrowed.
    fn text(&mut self, depth: usize) -> String {
        match self.name_of(&Type::Text, false) {
            Some(name) if self.rng.chance(2, 3) => match self.rng.below(4) {
                0 => format!("({name}.trim)"),
                1 => format!("(longer {name} {})", self.small(&Type::Text)),
                _ => name,
            },
            _ if depth > 0 => self.new_text(depth),
            _ => self.small(&Type::Text),
        }
    }
    fn new_text(&mut self, depth: usize) -> String {
        let text = self.text(depth - 1);

        match self.rng.below(9) {
            0 => format!("({text}.{})", self.rng.pick(&["upper", "lower"])),
            // Only a short one, as it grows fast in a loop.
            1 => format!("({}.repeat {})", self.small(&Type::Text), self.rng.below(4)),
            2 => format!("({text}.replace {} {})", self.small(&Type::Text), self.small(&Type::Text)),
            3 => format!("({text}.words.join \"+\")"),
            4 => format!("(longer {text} {}).clone", self.small(&Type::Text)),
            5 => {
                let width = *self.rng.pick(&["", ":4", ":<5", ":^7", ":03", ":045", ":x", ":X", ":?"]);
                let of = Type::Int(self.rng.pick(&WHOLE));
                format!("\"<#{{{}{width}}}>\"", self.value(&of, depth - 1))
            }
            6 => {
                let value = self.fresh();
                let ty = self.any_type();
                let text = self.value(&ty, 0);
                self.line(&format!("let {value}: {} = {text}", ty.name()));
                format!("\"#{{{value}:?}}\"")
            }
            _ => format!("({text}.split \",\" |> .join \";\")"),
        }
    }

    fn list(&mut self, ty: &Type, of: &Type, depth: usize) -> String {
        match self.rng.below(5) {
            0 => format!("(Vector.filled {} {})", self.rng.below(5), self.value(of, depth - 1)),
            1 => format!("(({}).pushed {})", self.value(ty, depth - 1), self.value(of, 0)),
            2 if *of == Type::Int("u8") => format!("({}.bytes.clone)", self.text(0)),
            3 if *of == Type::Text => {
                format!("({}.words.join \",\" |> .split \",\" |> .join \" \" |> fun t -> [t])", self.text(0))
            }
            _ => {
                let items: Vec<String> = (0..1 + self.rng.below(4)).map(|_| self.value(of, depth - 1)).collect();
                format!("[{}]", items.join(", "))
            }
        }
    }

    // ---- statements

    fn statement(&mut self, depth: usize) {
        match self.rng.below(if depth == 0 { 11 } else { 22 }) {
            0 | 1 => self.new_name(),
            2..=4 => self.change(),
            5 | 6 => self.change_list(),
            7 => self.change_text(),
            8 => {
                let ty = self.any_type();
                let value = self.fresh();
                let text = self.value(&ty, 2);
                self.line(&format!("let {value}: {} = {text}", ty.name()));
                self.line(&format!("print \"#{{{value}:?}}\""));
            }
            9 => self.borrow(),
            10 if self.in_loop => {
                let (word, test) = (*self.rng.pick(&["break", "continue"]), self.test(0));
                self.line(&format!("{word} if {test}"));
            }
            10 => {
                let test = self.value(&I32, 1);
                self.line(&format!("return print \"ended\" if {test} == 77"));
            }
            11 | 12 => self.count_loop(depth),
            13 | 14 => self.list_loop(depth),
            15 => self.while_loop(depth),
            16 => {
                let test = self.test(1);
                self.block(&format!("if {test} then"), |f| f.statements(depth));

                if self.rng.chance(1, 2) {
                    self.block("else", |f| f.statements(depth));
                }
            }
            17 | 18 => self.choice(depth),
            19 => self.looks(depth),
            20 => self.stirs(),
            _ => self.parts(depth),
        }
    }
    fn statements(&mut self, depth: usize) {
        // One that is always there.
        self.change_or_print();

        for _ in 0..self.rng.below(3) {
            self.statement(depth - 1);
        }

        self.change_or_print();
    }
    fn change_or_print(&mut self) {
        let value = self.value(&I32, 1);

        match self.name_of(&I32, true) {
            Some(name) => self.line(&format!("{name} = {name} +% {value}")),
            None => self.line(&format!("print ({value})")),
        }
    }

    fn change(&mut self) {
        let of = (self.names.iter()).filter(|n| !self.is_fixed(n)).map(|n| (n.name.clone(), n.ty.clone()));
        let of: Vec<_> = of.collect();

        if of.is_empty() {
            return self.new_name();
        }

        let (name, ty) = self.rng.pick(&of).clone();

        match &ty {
            Type::Int(_) if self.rng.chance(2, 3) => {
                let value = self.value(&ty, 1);
                let op = *self.rng.pick(&["= {name} +%", "= {name} -%", "= {name} *%", "= {name} ^", "+=", "-="]);
                self.line(&format!("{name} {} {value}", op.replace("{name}", &name)));
            }
            Type::Float if self.rng.chance(1, 2) => {
                let value = self.value(&ty, 1);
                let op = *self.rng.pick(&["+=", "-=", "*=", "/="]);
                self.line(&format!("{name} {op} {value}"));
            }
            Type::Time if self.rng.chance(2, 3) => {
                let (time, n) = (self.value(&ty, 1), Type::Int(self.rng.pick(&WHOLE)));
                let n = self.value(&n, 1);
                let line = match self.rng.below(4) {
                    0 => format!("{name} += {time}"),
                    1 => format!("{name} -= {time}"),
                    2 => format!("{name} *= {n}"),
                    _ => format!("{name} /= {n}"),
                };
                self.line(&line);
            }
            Type::Point => {
                let value = self.value(&I32, 1);
                let text = self.small(&Type::Text);
                let line = match self.rng.below(5) {
                    0 => format!("{name}.x = {value}"),
                    1 => format!("{name}.y += {name}.size"),
                    2 => format!("{name}.moved {value}"),
                    3 => format!("rename (&mut {name}) {text}"),
                    _ => format!("bump (&mut {name}.x) {value}"),
                };
                self.line(&line);
            }
            Type::Pair => {
                let value = self.value(&I32, 1);
                let line = match self.rng.below(2) {
                    0 => format!("{name}.0 = {name}.0 +% {value}"),
                    _ => format!("{name}.1.push 'x'"),
                };
                self.line(&line);
            }
            Type::Tree if self.rng.chance(1, 2) => self.line(&format!("double (&mut {name})")),
            Type::Maybe if self.rng.chance(1, 2) => match self.rng.below(3) {
                0 => self.line(&format!("print \"#{{{name}.take:?}}\"")),
                1 => {
                    let value = self.value(&ty, 1);
                    self.line(&format!("print \"#{{replace &mut {name} {value}:?}}\""));
                }
                _ => self.block(&format!("if let Some inner = &mut {name} then"), |f| f.line("inner = inner +% 5")),
            },
            _ => {
                let value = self.value(&ty, 2);
                self.line(&format!("{name} = {value}"));
            }
        }
    }

    fn change_list(&mut self) {
        let item = self.item_type();
        let ty = Type::List(Box::new(item.clone()));
        let Some(name) = self.name_of(&ty, true) else {
            let value = self.value(&ty, 2);
            return self.new_name_of(ty, &value);
        };
        let value = self.value(&item, 1);
        let (i, j) = (self.rng.below(5), self.rng.below(4));
        let inside = format!("{name}[{i} % {name}.len]");

        let line = match self.rng.below(23) {
            0..=3 => format!("{name}.push {value}"),
            4 => format!("print \"#{{{name}.pop:?}}\""),
            5 => format!("{name}.insert (least {i} {name}.len) {value}"),
            6 => format!("if {name}.len > {i} then print \"#{{{name}.remove {i}:?}}\""),
            7 => format!("{name}.reverse"),
            8 => format!("{name}.sort"),
            9 => format!("{name}.truncate {i}"),
            10 => format!("{name}.extend [{value}]"),
            11 => format!("if {name}.len > 1 then {name}.swap 0 ({name}.len - 1)"),
            12 => format!("{name}.dedup"),
            13 => format!("if !{name}.is_empty then {inside} = {value}"),
            14 => format!("{name}[{i}] = {value}"),
            15 => format!("if {name}.len > {} then print \"#{{&{name}[{j}..{}]:?}}\"", i + j, i + j),
            16 => format!("print \"#{{{name}.contains {value}}} #{{{name}.first:?}} #{{{name}.last:?}}\""),
            17 if item == I32 => format!("grow (&mut {name}) {value}"),
            17 if item == Type::Point => format!("(spot (&mut {name}) {j}).moved {i}"),
            18 if item == I32 => format!("if !{name}.is_empty then {inside} = {inside} +% {value}"),
            18 if item == Type::Point => format!("if !{name}.is_empty then {inside}.x = {inside}.x -% {i}"),
            18 if item == Type::Text => format!("if !{name}.is_empty then {inside}.push 'ž'"),
            19 | 20 if item == I32 => {
                let op = *self.rng.pick(&["=", "+=", "-="]);
                format!("{name}[at {i}] {op} given ({value})")
            }
            19 if item == Type::Point => format!("{name}[at {i}].x += given {j}"),
            20 if item == Type::Point => format!("(spot (&mut {name}) (at {i})).x -= given {j}"),
            _ => format!("print \"#{{{name}.sorted:?}} #{{{name}.top 2:?}}\""),
        };
        self.line(&line);
    }

    fn change_text(&mut self) {
        let Some(name) = self.name_of(&Type::Text, true) else { return self.new_name() };
        let text = self.small(&Type::Text);
        let line = match self.rng.below(7) {
            0 => format!("{name}.push 'é'"),
            1 | 2 => format!("{name}.push_str {text}"),
            3 => format!("print \"#{{{name}.pop:?}}\""),
            4 => format!("{name} = {name}.trim.clone"),
            5 => format!("print \"#{{{name}.find {text}:?}} #{{{name}.split_once \" \":?}} #{{words_of {name} 2:?}}\""),
            _ => format!("{name}.clear"),
        };
        self.line(&line);
    }

    /// A borrow in a variable, used once or twice.
    fn borrow(&mut self) {
        let it = self.fresh();

        match self.rng.below(4) {
            0 => {
                let (a, b) = (self.text(0), self.text(0));
                self.line(&format!("let {it} = longer ({a}) ({b})"));
                self.line(&format!("print \"#{{{it}}} #{{{it}.len}}\""));
            }
            1 => {
                let Some(list) = self.name_of(&Type::List(Box::new(I32)), false) else { return self.new_name() };
                self.line(&format!("let {it} = largest {list}"));
                self.line(&format!("print \"#{{{it}:?}} #{{{list}.len}}\""));
            }
            2 => {
                let Some(list) = self.name_of(&Type::List(Box::new(Type::Point)), false) else {
                    return self.new_name();
                };
                self.block(&format!("if let Some {it} = {list}.last then"), |f| {
                    f.line(&format!("print \"#{{{it}.size}} #{{{it}.name}}\""))
                });
            }
            _ => {
                let Some(list) = self.name_of(&Type::List(Box::new(I32)), true) else { return self.new_name() };
                self.block(&format!("if let [first, ..{it}, last] = &mut {list} then"), |f| {
                    f.line("first = first +% last");
                    f.line(&format!("last = i32.truncate_from {it}.len"));
                });
            }
        }
    }

    /// Names of the types with the trait `Looked`, each of them once.
    fn looked(&mut self, to_change: bool) -> Vec<String> {
        let has_trait = |n: &&Name| matches!(n.ty, Type::Point | Type::Shape | Type::Tree);
        let all = self.names.iter().filter(has_trait).filter(|n| !(to_change && self.is_fixed(n)));
        let mut all: Vec<String> = all.map(|n| n.name.clone()).collect();

        while all.len() > 3 {
            all.remove(self.rng.below(all.len()));
        }

        all
    }

    /// Values of several types behind a `dyn`.
    fn looks(&mut self, depth: usize) {
        let of = self.looked(false);

        if of.is_empty() {
            return self.new_name();
        }

        let (all, one, n) = (self.fresh(), self.fresh(), self.value(&I32, 1));
        let values: Vec<String> = of.iter().map(|name| format!("dyn &{name}")).collect();
        self.line(&format!("let {all}: Vector<&dyn Looked> = [{}]", values.join(", ")));
        let held = self.held.len();
        self.held.extend(of);

        for _ in 0..1 + self.rng.below(3) {
            let line = match self.rng.below(9) {
                0 => format!("print \"#{{{all}:?}}\""),
                1 => format!("print (heaviest {all} {n} |> .label \"h\")"),
                2 => format!("print \"#{{{all}.map .part:?}} #{{{all}.map .inner:?}}\""),
                3 => format!("print \"#{{{all}.lazy.map (fun x -> x.twice {n}) |> .sum}}\""),
                4 => format!("print \"#{{{all}.filter (fun x -> x.part.is_some):?}}\""),
                5 => format!("print \"#{{{all}.find (fun x -> x.seen 1 > 5) |> .map (fun x -> x.label \"f\"):?}}\""),
                6 => format!("print \"#{{{all}[0].near {all}[{all}.len - 1]}}\""),
                7 => format!("print \"#{{{all}.lazy.max_by (fun x -> x.seen {n}):?}}\""),
                _ => format!("print \"#{{({all}[0], {n}):?}} #{{{all}.get 1 |> .map .part:?}}\""),
            };
            self.line(&line);
        }

        if self.rng.chance(1, 2) {
            self.loop_block(&format!("for {one} in {all}"), |f| {
                f.line(&format!("print ({one}.label \"l\")"));
                f.statements(depth);
            });
        }

        self.held.truncate(held);
    }

    /// Changes values behind a `dyn`.
    fn stirs(&mut self) {
        let of = self.looked(true);

        if of.is_empty() {
            return self.new_name();
        }

        let (it, n) = (self.fresh(), self.value(&I32, 1));

        if !self.keeps_mut {
            let name = self.rng.pick(&of);
            let line = format!("print \"#{{stirred (dyn &mut {name}) {n}}} #{{{name}:?}}\"");
            self.line(&line);
        } else if self.rng.chance(1, 2) {
            let name = self.rng.pick(&of).clone();
            self.line(&format!("let {it}: &mut dyn Looked = dyn &mut {name}"));
            self.line(&format!("print \"#{{{it}.stir {n}}} #{{{it}:?}} #{{{it}.inner:?}}\""));
        } else {
            let values: Vec<String> = of.iter().map(|name| format!("dyn &mut {name}")).collect();
            self.line(&format!("let mut {it}: Vector<&mut dyn Looked> = [{}]", values.join(", ")));
            self.line(&format!("print \"#{{stir_all (&mut {it}) {n}}} #{{{it}:?}}\""));
        }
    }

    fn count_loop(&mut self, depth: usize) {
        if self.rng.chance(1, 4) {
            return self.large_loop(depth);
        }

        let (i, from) = (self.fresh(), self.rng.below(3));
        let to = match self.rng.below(3) {
            0 => format!("..={}", self.rng.below(7)),
            1 => format!("..{}", self.rng.below(7)),
            _ => format!("..({} % 8)", self.value(&I32, 1)),
        };
        self.loop_block(&format!("for {i} in {from}i32{to}"), |f| {
            f.names.push(Name { name: i, ty: I32, can_change: false });
            f.statements(depth);
        });
    }

    /// A loop that can end at the end of its type. The old engine says that it can't make such a
    /// range of 128-bit numbers, so those go past 64 bits (see `tests/native/wide_ranges.nz`).
    fn large_loop(&mut self, depth: usize) {
        let name = *self.rng.pick(&WHOLE);
        let all = if name.ends_with("128") { &large(name)[..2] } else { large(name) };
        let (i, from) = (self.fresh(), *self.rng.pick(all));
        let (start, end, count) = (self.fresh(), self.fresh(), self.rng.below(5));
        self.line(&format!("let {start}: {name} = {from}"));
        self.line(&format!("let {end} = {start}.saturating_add {count}"));
        let range = match self.rng.below(5) {
            0 | 1 => format!("{start}..{end}"),
            2 | 3 => format!("{start}..={end}"),
            _ => format!("({start}..={end}).reversed"),
        };
        self.loop_block(&format!("for {i} in {range}"), |f| {
            f.line(&format!("print {i}"));
            f.names.push(Name { name: i, ty: Type::Int(name), can_change: false });
            f.statements(depth);
        });
    }

    fn list_loop(&mut self, depth: usize) {
        let item = self.item_type();
        let ty = Type::List(Box::new(item.clone()));
        let it = self.fresh();

        if let Some(list) = self.name_of(&ty, true).filter(|_| self.rng.chance(1, 3)) {
            let line = match &item {
                Type::Int(_) => format!("{it} = {it} +% 3"),
                Type::Text => format!("{it}.push '.'"),
                Type::Point => format!("{it}.moved 1"),
                Type::List(_) => format!("{it}.push 1"),
                Type::Time => format!("{it} /= 2"),
                _ => format!("{it} = .Dot"),
            };
            return self.loop_block(&format!("for mut {it} in {list}"), |f| f.line(&line));
        }

        let list = match self.name_of(&ty, false) {
            Some(list) if self.rng.chance(3, 4) => list,
            _ => self.value(&ty, 1),
        };

        self.held.push(list.clone());
        self.loop_block(&format!("for {it} in {list}"), |f| {
            f.line(&format!("print \"#{{{it}:?}}\""));

            if item.is_copied() {
                f.names.push(Name { name: it, ty: item, can_change: false });
            }

            f.statements(depth);
        });
        self.held.pop();
    }

    fn while_loop(&mut self, depth: usize) {
        let (i, most) = (self.fresh(), 1 + self.rng.below(6));
        self.line(&format!("let mut {i}: i32 = 0"));
        self.loop_block(&format!("while {i} < {most}"), |f| {
            f.line(&format!("{i} += 1"));
            f.names.push(Name { name: i, ty: I32, can_change: false });
            f.statements(depth);
        });
    }

    /// A `match`
    fn choice(&mut self, depth: usize) {
        let arm = |f: &mut Self, pattern: &str, name: Option<(&str, Type)>| {
            f.block(&format!("  | {pattern} ->"), |f| {
                f.depth += 1;

                if let Some((name, ty)) = name {
                    f.names.push(Name { name: name.into(), ty, can_change: false });
                }

                f.statements(depth);
                f.depth -= 1;
            });
        };

        match self.rng.below(5) {
            4 => {
                let ty = Type::Int(self.rng.pick(&WHOLE));
                let Type::Int(name) = ty else { unreachable!() };
                let (value, large) = (self.value(&ty, 2), large(name));
                let (one, other) = (*self.rng.pick(large), *self.rng.pick(large));
                self.line(&format!("match {value} with"));
                arm(self, "0 | 1", None);
                arm(self, one, None);
                arm(self, "2..=90 as x", Some(("x", ty.clone())));
                arm(self, &format!("x when x > {other}"), Some(("x", ty.clone())));
                arm(self, "x", Some(("x", ty)));
            }
            0 => {
                let value = self.value(&Type::Shape, 1);
                self.line(&format!("match {value} with"));
                arm(self, ".Circle r when r > 5", None);
                arm(self, ".Box (-5..=3) b", Some(("b", I32)));
                arm(self, ".Box a b when a < b", Some(("a", I32)));
                arm(self, ".Named { text: \"a\" | \"b c\", .. }", None);
                arm(self, ".Named { at: Point { x, .. }, .. }", Some(("x", I32)));
                arm(self, "_", None);
            }
            1 => {
                let value = self.value(&Type::Maybe, 2);
                self.line(&format!("match {value} with"));
                arm(self, "Some (0 | 1)", None);
                arm(self, "Some x", Some(("x", I32)));
                arm(self, "None", None);
            }
            2 => {
                let value = self.value(&Type::List(Box::new(I32)), 2);
                self.line(&format!("match {value} with"));
                arm(self, "[]", None);
                arm(self, "[one]", Some(("one", I32)));
                arm(self, "[a, 1..=9, ..]", Some(("a", I32)));
                arm(self, "[_, .., z]", Some(("z", I32)));
            }
            _ => {
                let (a, b) = (self.value(&I32, 1), self.value(&Type::Text, 1));
                self.line(&format!("match ({a}, {b}) with"));
                arm(self, "(0, _) | (_, \"\")", None);
                arm(self, "(1..100 as x, _)", Some(("x", I32)));
                arm(self, "(x, _)", Some(("x", I32)));
            }
        }
    }

    /// Atomics in a struct, in a list and alone, which borrows and a `fun` change.
    fn atomics(&mut self, depth: usize) {
        let (board, seen, hit) = (self.fresh(), self.fresh(), self.fresh());
        let [hits, by, other] = [0; 3].map(|_| self.value(&I32, 1));
        let [a, b] = [0; 2].map(|_| self.small(&Type::Int("u8")));
        let (is_open, i, n) = (self.test(0), self.rng.below(3), self.rng.below(4));
        self.line(&format!("let mut {board} = Board {{ hits: Atomic.new {hits}, is_open: Atomic.new {is_open}, counts: [Atomic.new {a}, Atomic.new {b}] }}"));
        self.line(&format!("let {seen} = &{board}.hits"));
        self.line(&format!("let {hit} = fun (x: i32) -> {seen}.swap ({seen}.load .Relaxed ^ x) .Relaxed"));

        for _ in 0..1 + self.rng.below(4) {
            let line = match self.rng.below(9) {
                0 => format!("print \"#{{{hit} {n}}} #{{{hit} 5}}\""),
                1 => format!("print (bumped {board}.hits {by})"),
                2 => format!("print ({board}.counts[{i}].fetch_add {n} .Relaxed)"),
                3 => format!("print ({board}.counts[at 1].fetch_sub (u8.truncate_from (given {n})) .SeqCst)"),
                4 => format!("{board}.is_open.store (!({board}.is_open.load .Relaxed)) .Relaxed"),
                5 => format!("for count in {board}.counts\n  print (count.swap {n} .AcqRel)"),
                6 => format!("{seen}.store {other} .Relaxed"),
                7 => format!("print \"#{{Some (Atomic.new {by}):?}} #{{(bumped (Atomic.new {other}) 1, {n}u8):?}}\""),
                _ => format!("print \"#{{{board}:?}} #{{{seen}:?}}\""),
            };
            line.lines().for_each(|line| self.line(line));
        }

        if depth > 0 && self.rng.chance(1, 2) {
            self.block(&format!("for _ in 0i32..{n}"), |f| {
                f.line(&format!("_ = {seen}.fetch_add 1 .Relaxed"));
                f.change_or_print();
            });
        }

        self.line(&format!("print \"#{{{seen}.load .Relaxed}}\""));
        self.line(&format!("{board}.hits = Atomic.new {other}"));
        self.line(&format!("{board}.counts.push (Atomic.new {n})"));
        self.line(&format!("print \"#{{replace &mut {board}.counts[0] (Atomic.new 9):?}} #{{{board}:?}}\""));
    }

    /// Values that are taken apart, or moved.
    fn parts(&mut self, depth: usize) {
        match self.rng.below(8) {
            6 | 7 => self.atomics(depth),
            5 => {
                let ty = Type::Int(self.rng.pick(&WHOLE));
                let (kept, by, sum) = (self.value(&ty, 1), self.fresh(), self.fresh());
                let (add, name) = (self.fresh(), ty.name());
                let [first, a, b] = [0; 3].map(|_| self.small(&ty));
                self.line(&format!("let ({by}, mut {sum}): ({name}, {name}) = ({kept}, {first})"));
                self.line(&format!("let {add} = fun (x: {name}) ->"));
                self.line(&format!("  {sum} = ({sum} ^ x) +% {by}"));
                self.line(&format!("  Some {sum}"));
                self.line(&format!("print \"#{{{add} {a}:?}} #{{{add} {b}:?}}\""));
                self.names.push(Name { name: sum, ty, can_change: true });
            }
            0 => {
                let value = self.value(&Type::Point, 2);
                let (x, name) = (self.fresh(), self.fresh());
                self.line(&format!("let Point {{ x: {x}, name: {name}, .. }} = {value}"));
                self.names.push(Name { name: x, ty: I32, can_change: false });
                self.names.push(Name { name, ty: Type::Text, can_change: false });
            }
            1 => {
                let value = self.value(&Type::Pair, 2);
                let (n, text) = (self.fresh(), self.fresh());
                self.line(&format!("let (mut {n}, {text}) = {value}"));
                self.names.push(Name { name: n, ty: I32, can_change: true });
                self.names.push(Name { name: text, ty: Type::Text, can_change: false });
            }
            2 => {
                let (chain, value) = (self.fresh(), self.value(&I32, 1));
                self.line(&format!("let mut {chain} = Chain {{ value: {value}, next: None }}"));
                let most = self.rng.below(5);
                self.line(&format!("for i in 0i32..{most}"));
                self.line(&format!("  {chain} = Chain {{ value: i, next: Some {chain} }}"));
                self.line(&format!("if let Some next = &mut {chain}.next then next.value = next.value -% 9"));
                self.line(&format!("print \"#{{length {chain}}} #{{{chain}:?}}\""));

                for _ in 0..self.rng.below(3) {
                    let change = match self.rng.below(5) {
                        0 => format!("print \"#{{{chain}.next.take:?}}\""),
                        1 => format!("print \"#{{replace &mut {chain}.next None:?}}\""),
                        2 => format!("print \"#{{cut (&mut {chain}) {}:?}}\"", self.rng.below(4)),
                        3 => format!("{chain} = turned {chain}"),
                        _ => format!("{chain}.next = Some (Chain {{ value: 5, next: {chain}.next.take }})"),
                    };
                    self.line(&change);
                    self.line(&format!("print \"#{{length {chain}}} #{{{chain}:?}}\""));
                }
            }
            3 => {
                let Some(list) = self.name_of(&Type::List(Box::new(I32)), true) else { return self.statement(depth) };
                let (rest, i) = (self.fresh(), self.rng.below(3));
                self.line(&format!("let {rest} = {list}.split_off (least {i} {list}.len)"));
                self.names.push(Name { name: rest, ty: Type::List(Box::new(I32)), can_change: false });
            }
            _ => {
                let (value, kept) = (self.value(&Type::Maybe, 2), self.fresh());
                let way_out = if self.in_loop { "continue" } else { "return print \"none\"" };
                self.line(&format!("let Some {kept} = {value} else {way_out}"));
                self.names.push(Name { name: kept, ty: I32, can_change: false });
            }
        }
    }
}
