//! Every place that takes a pattern, with each kind of pattern, of what is matched, and of what
//! happens to its names. Each case is also written in Rust: `check` refuses what `rustc` does,
//! except where `refusal` says otherwise, and the rest prints the same in `nozomi run`,
//! `nozomi build` and Rust, also when each value ends.
//!
//! The usual run takes some cases. These change that:
//!
//! - `NOZOMI_GIVEN=all`: all cases, a few minutes
//! - `NOZOMI_GIVEN=tuple,let`: the cases with all of these words in their name

#[path = "common/table.rs"]
mod table;

use table::{some, Case, Table};

const START: &str = r#"struct Thing deriving Debug
  name: String

let thing (name: String) = Thing { name }

enum Node<T> deriving Debug
  | Leaf T
  | Pair T T
  | Rec { left: T, right: T }

enum Tree<T> deriving Debug
  | End
  | More T Tree<T>

struct Two<T> deriving Debug
  x: T
  y: T

struct Holder<T> deriving Debug
  v: T

let eat_thing (x: Thing) = print "eat #{x.name}"
let eat_text (x: String) = print "eat #{x}"
let eat_number (x: u32) = print "eat #{x}"
let eat_lent (x: &Thing) = print "eat #{x.name}"
let eat_lent_text (x: &String) = print "eat #{x}"

let test_thing (x: &Thing) (ok: bool) =
  print "test #{x.name}"
  ok
let test_text (x: &String) (ok: bool) =
  print "test #{x}"
  ok
let test_number (x: &u32) (ok: bool) =
  print "test #{x}"
  ok
"#;

const DROP: &str = r#"
impl Drop for Thing
  let drop &mut self = print "drop #{self.name}"
"#;

/// The parts of a value end from last to first in Nozomi, so these are the other way round.
const RUST: &str = r#"struct Thing { name: String }
fn thing(name: &str) -> Thing { Thing { name: name.to_string() } }
enum Node<T> { Leaf(T), Pair { q: T, p: T }, Rec { right: T, left: T } }
enum Tree<T> { End, More { q: Box<Tree<T>>, p: T } }
struct Two<T> { y: T, x: T }
#[derive(Clone, Copy)]
struct Couple<A, B> { q: B, p: A }
struct Holder<T> { v: T }
fn eat_thing(x: Thing) { println!("eat {}", x.name) }
fn eat_text(x: String) { println!("eat {x}") }
fn eat_number(x: u32) { println!("eat {x}") }
fn eat_lent(x: &Thing) { println!("eat {}", x.name) }
fn eat_lent_text(x: &String) { println!("eat {x}") }
fn test_thing(x: &Thing, ok: bool) -> bool { println!("test {}", x.name); ok }
fn test_text(x: &String, ok: bool) -> bool { println!("test {x}"); ok }
fn test_number(x: &u32, ok: bool) -> bool { println!("test {x}"); ok }
"#;

const RUST_DROP: &str = r#"
impl Drop for Thing { fn drop(&mut self) { println!("drop {}", self.name) } }
"#;

/// Code in Nozomi, and the same in Rust.
type Both = [&'static str; 2];

/// What the names of a pattern are for.
struct Leaf {
    name: &'static str,
    ty: Both,
    /// Two values, and what they need first.
    make: [Both; 2],
    before: Both,
    /// With `X` for the name. A copy of what is behind a borrow is `COPY` in Rust.
    see: Both,
    eat: Both,
    test: Both,
    change: Option<Both>,
    is_copy: bool,
    /// What a function gives of it: a copy or a borrow.
    lent: Both,
}

const LEAVES: &[Leaf] = &[
    Leaf {
        name: "number",
        ty: ["u32", "u32"],
        make: [["1u32", "1u32"], ["2u32", "2u32"]],
        before: ["", ""],
        see: ["print \"see #{X}\"", "println!(\"see {}\", X);"],
        eat: ["eat_number X", "eat_number(COPY);"],
        test: ["test_number X", "test_number(&X"],
        change: Some(["X += 1", "COPY += 1;"]),
        is_copy: true,
        lent: ["u32", "u32"],
    },
    Leaf {
        name: "thing",
        ty: ["Thing", "Thing"],
        make: [["(thing \"a\")", "thing(\"a\")"], ["(thing \"b\")", "thing(\"b\")"]],
        before: ["", ""],
        see: ["print \"see #{X.name}\"", "println!(\"see {}\", X.name);"],
        eat: ["eat_thing X", "eat_thing(X);"],
        test: ["test_thing X", "test_thing(&X"],
        change: Some(["X.name.push '!'", "X.name.push('!');"]),
        is_copy: false,
        lent: ["&Thing", "&'a Thing"],
    },
    Leaf {
        name: "text",
        ty: ["String", "String"],
        make: [["\"a\"", "\"a\".to_string()"], ["\"b\"", "\"b\".to_string()"]],
        before: ["", ""],
        see: ["print \"see #{X}\"", "println!(\"see {}\", X);"],
        eat: ["eat_text X", "eat_text(X);"],
        test: ["test_text X", "test_text(&X"],
        change: Some(["X.push '!'", "X.push('!');"]),
        is_copy: false,
        lent: ["&String", "&'a String"],
    },
    Leaf {
        name: "lent",
        ty: ["&Thing", "&'b Thing"],
        make: [["&first", "&first"], ["&second", "&second"]],
        before: [
            "let first = thing \"a\"\nlet second = thing \"b\"\n",
            "let first = thing(\"a\");\nlet second = thing(\"b\");\n",
        ],
        see: ["print \"see #{X.name}\"", "println!(\"see {}\", X.name);"],
        eat: ["eat_lent X", "eat_lent(COPY);"],
        test: ["test_thing X", "test_thing(&X"],
        change: None,
        is_copy: true,
        lent: ["&Thing", "&'b Thing"],
    },
    Leaf {
        name: "lent text",
        ty: ["&String", "&'b String"],
        make: [["&first", "&first"], ["&second", "&second"]],
        before: [
            "let first = \"a\"\nlet second = \"b\"\n",
            "let first = \"a\".to_string();\nlet second = \"b\".to_string();\n",
        ],
        see: ["print \"see #{X}\"", "println!(\"see {}\", X);"],
        eat: ["eat_lent_text X", "eat_lent_text(COPY);"],
        test: ["test_text X", "test_text(&X"],
        change: None,
        is_copy: true,
        lent: ["&String", "&'b String"],
    },
];

struct Pattern {
    name: &'static str,
    /// With `T` for the type of a leaf, and `A` and `B` for its values.
    ty: Both,
    value: Both,
    /// `a` is the name that something happens to. `b` is only read.
    pat: Both,
    can_fail: bool,
    /// With `TEST ok` for a function that looks at `a`.
    guard: &'static str,
}

const fn pattern(name: &'static str, ty: Both, value: Both, pat: Both) -> Pattern {
    Pattern { name, ty, value, pat, can_fail: true, guard: "" }
}

const fn always(name: &'static str, ty: Both, value: Both, pat: Both) -> Pattern {
    Pattern { can_fail: false, ..pattern(name, ty, value, pat) }
}

const fn guarded(name: &'static str, ty: Both, value: Both, pat: Both, guard: &'static str) -> Pattern {
    Pattern { guard, ..pattern(name, ty, value, pat) }
}

const OPTION: Both = ["T?", "Option<T>"];
const NODE: Both = ["Node<T>", "Node<T>"];
const PAIR: Both = ["(Node.Pair A B)", "Node::Pair { p: A, q: B }"];
const REC: Both = ["(Node.Rec { left: A, right: B })", "Node::Rec { left: A, right: B }"];
const TWO: Both = ["(Two { x: A, y: B })", "Two { x: A, y: B }"];
const LIST: Both = ["Vector<T>", "[T; 2]"];
const ITEMS: Both = ["[A, B]", "[A, B]"];
const MARKED: Both = ["(u32, T)", "(u32, T)"];
const THREE: Both = ["(3u32, A)", "(3, A)"];

const PATTERNS: &[Pattern] = &[
    pattern("option", OPTION, ["(Some A)", "Some(A)"], ["Some a", "Some(a)"]),
    pattern(
        "nested",
        ["Node<T>?", "Option<Node<T>>"],
        ["(Some (Node.Pair A B))", "Some(Node::Pair { p: A, q: B })"],
        ["Some (.Pair a b)", "Some(Node::Pair { p: a, q: b })"],
    ),
    pattern(
        "nested part",
        ["Node<T>?", "Option<Node<T>>"],
        ["(Some (Node.Pair A B))", "Some(Node::Pair { p: A, q: B })"],
        ["Some (.Pair a _)", "Some(Node::Pair { p: a, .. })"],
    ),
    pattern("record", NODE, REC, [".Rec { left: a, .. }", "Node::Rec { left: a, .. }"]),
    pattern("result", ["Result<T, u32>", "Result<T, u32>"], ["(Ok A)", "Ok::<T, u32>(A)"], ["Ok a", "Ok(a)"]),
    pattern(
        "tree",
        ["Tree<T>", "Tree<T>"],
        [
            "(Tree.More A (.More B .End))",
            "Tree::More { p: A, q: Box::new(Tree::More { p: B, q: Box::new(Tree::End) }) }",
        ],
        [".More a _", "Tree::More { p: a, .. }"],
    ),
    always("struct", ["Two<T>", "Two<T>"], TWO, ["Two { x: a, .. }", "Two { x: a, .. }"]),
    always("whole struct", ["Two<T>", "Two<T>"], TWO, ["Two { x: a, y: b }", "Two { x: a, y: b }"]),
    always("tuple", ["(T, T)", "Couple<T, T>"], ["(A, B)", "Couple { p: A, q: B }"], ["(a, _)", "Couple { p: a, .. }"]),
    always(
        "nested tuple",
        ["((u32, T), T)", "Couple<(u32, T), T>"],
        ["((7u32, A), B)", "Couple { p: (7, A), q: B }"],
        ["((_, a), b)", "Couple { p: (_, a), q: b }"],
    ),
    pattern("first", LIST, ITEMS, ["[a, ..]", "[a, ..]"]),
    pattern("rest", LIST, ITEMS, ["[a, ..rest]", "[a, rest @ ..]"]),
    pattern("last", LIST, ITEMS, ["[.., a]", "[.., a]"]),
    pattern(
        "some items",
        ["Vector<T?>", "[Option<T>; 3]"],
        ["[Some A, None, Some B]", "[Some(A), None, Some(B)]"],
        ["[Some a, .., Some b]", "[Some(a), .., Some(b)]"],
    ),
    always(
        "or",
        NODE,
        REC,
        [
            "(.Leaf a | .Rec { left: a, .. } | .Pair _ a)",
            "(Node::Leaf(a) | Node::Rec { left: a, .. } | Node::Pair { q: a, .. })",
        ],
    ),
    pattern(
        "or inside",
        ["(u32, Node<T>)", "(u32, Node<T>)"],
        ["(3u32, Node.Leaf A)", "(3, Node::Leaf(A))"],
        ["(3, .Leaf a | .Pair a _)", "(3, Node::Leaf(a) | Node::Pair { p: a, .. })"],
    ),
    pattern("as", OPTION, ["(Some A)", "Some(A)"], ["Some a as whole", "whole @ Some(a)"]),
    pattern("as part", MARKED, THREE, ["(3, _ as a)", "(3, a @ _)"]),
    pattern("range", MARKED, THREE, ["(1..=5, a)", "(1..=5, a)"]),
    pattern(
        "words",
        ["(String, T)", "(&'static str, T)"],
        ["(\"x\", A)", "(\"x\", A)"],
        ["(\"x\" | \"y\", a)", "(\"x\" | \"y\", a)"],
    ),
    guarded("guard", NODE, PAIR, [".Pair a b", "Node::Pair { p: a, q: b }"], "TEST true"),
    guarded("guard that fails", NODE, PAIR, [".Pair a b", "Node::Pair { p: a, q: b }"], "TEST false"),
    guarded(
        "guard of or",
        NODE,
        PAIR,
        ["(.Leaf a | .Pair _ a)", "(Node::Leaf(a) | Node::Pair { q: a, .. })"],
        "TEST true",
    ),
    guarded("guard with a number", MARKED, THREE, ["(n, a)", "(n, a)"], "n > 2"),
];

/// How the names are bound.
#[derive(Clone, Copy, PartialEq)]
enum How {
    Look,
    Own,
    Change,
}

use How::{Change, Look, Own};

struct Place {
    name: &'static str,
    /// Outside of the function, and in it, with `VALUE` and `TYPE`.
    outside: Both,
    before: Both,
    of: Both,
    /// The code stands in a function with this parameter, which gets this.
    param: Option<[Both; 2]>,
    how: How,
    /// What is still there.
    left: &'static str,
    forms: &'static [&'static str],
}

impl Place {
    /// Is this a value without a name? A `match` sees the `move` in a tuple.
    fn is_new(&self, form: &str) -> bool {
        matches!(self.name, "call" | "new value" | "two names in a let")
            || self.name == "two moved" && matches!(form, "let" | "loop")
    }
}

const BRANCHES: &[&str] = &["match", "if let", "let", "loop"];
const HERE: Place = Place {
    name: "",
    outside: ["", ""],
    before: ["", ""],
    of: ["", ""],
    param: None,
    how: Look,
    left: "",
    forms: BRANCHES,
};
const LET: Both = ["let v: TYPE = VALUE\n", "let v: TYPE = VALUE;\n"];
const LET_MUT: Both = ["let mut v: TYPE = VALUE\n", "let mut v: TYPE = VALUE;\n"];
const FIELD: Both = ["let h = Holder { v: VALUE }\n", "let h = Holder { v: VALUE };\n"];
const FIELD_MUT: Both = ["let mut h = Holder { v: VALUE }\n", "let mut h = Holder { v: VALUE };\n"];
const XS: Both = ["let xs = [VALUE]\n", "let xs = vec![VALUE];\n"];
const XS_MUT: Both = ["let mut xs = [VALUE]\n", "let mut xs = vec![VALUE];\n"];
const TWO_NAMES: Both = ["let v: TYPE = VALUE\nlet w = 7u32\n", "let v: TYPE = VALUE;\nlet w = 7u32;\n"];

const PLACES: &[Place] = &[
    Place { name: "name", before: LET, of: ["v", "&v"], left: "v", ..HERE },
    Place { name: "&name", before: LET, of: ["&v", "&v"], left: "v", ..HERE },
    Place { name: "move name", before: LET, of: ["move v", "{v}"], how: Own, ..HERE },
    Place { name: "&mut name", before: LET_MUT, of: ["&mut v", "&mut v"], how: Change, left: "v", ..HERE },
    Place { name: "field", before: FIELD, of: ["h.v", "&h.v"], left: "h", ..HERE },
    Place { name: "move field", before: FIELD, of: ["move h.v", "{h.v}"], how: Own, ..HERE },
    Place { name: "&mut field", before: FIELD_MUT, of: ["&mut h.v", "&mut h.v"], how: Change, left: "h", ..HERE },
    Place { name: "item", before: XS, of: ["xs[0]", "&xs[0]"], left: "xs", ..HERE },
    Place { name: "move item", before: XS, of: ["move xs[0]", "{xs[0]}"], how: Own, ..HERE },
    Place { name: "&mut item", before: XS_MUT, of: ["&mut xs[0]", "&mut xs[0]"], how: Change, left: "xs", ..HERE },
    Place {
        name: "call",
        outside: ["let give_N () : TYPE = VALUE\n", "fn give_N() -> TYPE { VALUE }\n"],
        of: ["give_N", "give_N()"],
        how: Own,
        ..HERE
    },
    Place { name: "new value", of: ["VALUE", "(VALUE)"], how: Own, ..HERE },
    Place {
        name: "borrow",
        before: ["let v: TYPE = VALUE\nlet r = &v\n", "let v: TYPE = VALUE;\nlet r = &v;\n"],
        of: ["r", "r"],
        left: "v",
        ..HERE
    },
    Place {
        name: "& parameter",
        before: LET,
        of: ["v", "v"],
        param: Some([["(v: &(TYPE))", "v: &'a TYPE"], ["v", "&v"]]),
        left: "v",
        ..HERE
    },
    Place {
        name: "&mut parameter",
        before: LET_MUT,
        of: ["&mut v", "&mut *v"],
        param: Some([["(v: &mut (TYPE))", "v: &'a mut TYPE"], ["&mut v", "&mut v"]]),
        how: Change,
        left: "v",
        ..HERE
    },
    Place {
        name: "&mut parameter by name",
        before: LET_MUT,
        of: ["v", "&*v"],
        param: Some([["(v: &mut (TYPE))", "v: &'a mut TYPE"], ["&mut v", "&mut v"]]),
        left: "v",
        ..HERE
    },
    Place {
        name: "move &mut parameter",
        before: LET_MUT,
        of: ["move v", "{*v}"],
        param: Some([["(v: &mut (TYPE))", "v: &'a mut TYPE"], ["&mut v", "&mut v"]]),
        how: Own,
        left: "v",
        ..HERE
    },
    Place {
        name: "own parameter",
        before: LET,
        of: ["v", "&v"],
        param: Some([["(v: TYPE)", "v: TYPE"], ["v", "v"]]),
        ..HERE
    },
    Place {
        name: "move parameter",
        before: LET,
        of: ["move v", "{v}"],
        param: Some([["(v: TYPE)", "v: TYPE"], ["v", "v"]]),
        how: Own,
        ..HERE
    },
    Place {
        name: "two names",
        before: TWO_NAMES,
        of: ["(v, w)", "(&v, w)"],
        left: "v",
        forms: &["match", "if let"],
        ..HERE
    },
    Place {
        name: "two names in a let",
        before: TWO_NAMES,
        of: ["(v, w)", "(v, w)"],
        how: Own,
        forms: &["let", "loop"],
        ..HERE
    },
    Place { name: "two borrows", before: TWO_NAMES, of: ["(&v, w)", "(&v, w)"], left: "v", ..HERE },
    Place { name: "two moved", before: TWO_NAMES, of: ["(move v, w)", "(v, w)"], how: Own, ..HERE },
    Place { name: "items", before: XS, of: ["xs", "&xs"], left: "xs", forms: &["for"], ..HERE },
    Place { name: "&items", before: XS, of: ["&xs", "&xs"], left: "xs", forms: &["for"], ..HERE },
    Place { name: "move items", before: XS, of: ["move xs", "xs"], how: Own, forms: &["for"], ..HERE },
    Place { name: "new items", of: ["[VALUE]", "vec![VALUE]"], how: Own, forms: &["for"], ..HERE },
    Place {
        name: "&mut items",
        before: XS_MUT,
        of: ["&mut xs", "&mut xs"],
        how: Change,
        left: "xs",
        forms: &["for"],
        ..HERE
    },
    Place { name: "given", before: LET, of: ["v", "v"], how: Own, forms: &["(TYPE)", "TYPE"], ..HERE },
    Place { name: "lent", before: LET, of: ["v", "&v"], left: "v", forms: &["&(TYPE)", "&TYPE"], ..HERE },
    Place {
        name: "lent to change",
        before: LET_MUT,
        of: ["&mut v", "&mut v"],
        how: Change,
        left: "v",
        forms: &["&mut (TYPE)", "&mut TYPE"],
        ..HERE
    },
];

const FORMS: &[&str] = &["match", "if let", "let", "loop", "for", "parameter", "fun"];

const ACTIONS: &[&str] = &["see", "eat", "change", "change mut", "give", "keep", "closure", "move closure", "return"];

fn indented(code: &str) -> String {
    code.lines().map(|l| format!("  {l}\n")).collect()
}

/// The names of a pattern, with `mut a`.
fn with_mut(pat: &str) -> String {
    let is_part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut out = String::new();

    for (i, c) in pat.char_indices() {
        if c == 'a' && !is_part(pat[..i].chars().next_back()) && !is_part(pat[i + 1..].chars().next()) {
            out += "mut ";
        }

        out.push(c);
    }

    out
}

/// One of the two languages.
struct In {
    is_rust: bool,
}

impl In {
    fn pick(&self, both: Both) -> &'static str {
        both[usize::from(self.is_rust)]
    }

    fn either(&self, nozomi: impl Into<String>, rust: impl Into<String>) -> String {
        if self.is_rust {
            rust.into()
        } else {
            nozomi.into()
        }
    }

    fn block(&self, start: &str, body: &str) -> String {
        if self.is_rust {
            format!("{start} {{\n{}}}\n", indented(body))
        } else {
            format!("{start}\n{}", indented(body))
        }
    }

    /// The code outside of the function, and in it.
    fn case(&self, leaf: &Leaf, p: &Pattern, place: &Place, form: &str, action: &str) -> Option<(String, String)> {
        // `rest` is a borrow, so a pattern with one looks at a new value.
        let looks = p.name == "rest" && place.is_new(form);
        let place = &Place { how: if looks { Look } else { place.how }, ..*place };
        // `mut a` makes a copy, also of what is behind a borrow.
        let is_borrow = place.how != Own && action != "change mut";
        let copy = if is_borrow { "*X" } else { "X" };
        let use_of = |code: Both, x: &str| self.pick(code).replace("COPY", copy).replace('X', x) + "\n";
        let see = |x: &str| use_of(leaf.see, x);
        // A borrow is a copy of what is behind it, also in an Option.
        let some = |x: &str| {
            let star = if leaf.is_copy && place.how != Own { "*" } else { "" };
            self.either(format!("Some {x}"), format!("Some({star}{x})"))
        };
        let shown = |of: &str| {
            let of = self.either(format!("if let Some k = {of} then"), format!("if let Some(k) = &{of}"));
            self.block(&of, &see("k"))
        };
        let (mut around, mut after) = (String::new(), String::new());
        let mut result = None;

        let mut body = match action {
            "see" => see("a"),
            "eat" => use_of(leaf.eat, "a"),
            "change" | "change mut" => use_of(leaf.change?, "a") + &see("a"),
            "give" | "return" => {
                result = Some(some("a"));
                String::new()
            }
            "keep" => {
                around = self.either("let mut kept = None\n", "let mut kept = None;\n");
                after = shown("kept");
                self.either("kept = ", "kept = ") + &some("a") + &self.either("\n", ";\n")
            }
            "closure" | "move closure" => {
                let is_move = action == "move closure";
                let line = if is_move {
                    ["let f = move fun () ->", "let f = move ||"]
                } else {
                    ["let f = fun () ->", "let f = ||"]
                };
                let made = self.block(self.pick(line), &see("a"));
                let made = if self.is_rust { made.trim_end().to_string() + ";\n" } else { made };
                made + &self.either("f ()\n", "f();\n")
            }
            _ => unreachable!("{action}"),
        };

        let mut pat = self.pick(p.pat).to_string();

        if pat.contains("b)") || pat.contains("b }") || pat.contains(" b") {
            body = see("b") + &body;
        }

        if pat.contains("rest") {
            body = self.either("print \"rest #{rest.len}\"\n", "println!(\"rest {}\", rest.len());\n") + &body;
        }

        if pat.contains("whole") {
            body =
                self.either("print \"whole #{whole.is_some}\"\n", "println!(\"whole {}\", whole.is_some());\n") + &body;
        }

        // Through a `&mut`, it is the place itself, and `mut` says nothing new.
        if action == "change mut" && pat.contains("_ as a") {
            return None;
        }

        if action == "change mut" && !(self.is_rust && place.how == Change && !leaf.is_copy) {
            pat = with_mut(&pat);
        }

        if place.name.starts_with("two") {
            pat = format!("({pat}, _)");
        }

        let guard = match p.guard.strip_prefix("TEST ") {
            Some(ok) => {
                self.either(use_of(leaf.test, "a").trim_end(), use_of(leaf.test, "a").trim_end().to_string() + ",")
                    + " "
                    + ok
                    + &self.either("", ")")
            }
            None => p.guard.replace("n >", &self.either("n >", if place.how == Own { "n >" } else { "*n >" })),
        };
        let mut outside = self.pick(place.outside).to_string();
        let of = self.pick(place.of);
        let of = if looks && self.is_rust { &format!("&{of}") } else { of };
        let code = self.form(form, p, place, &pat, &guard, of, &body, result.as_deref())?;
        let mut main = self.pick(leaf.before).to_string() + self.pick(place.before);

        if leaf.name.starts_with("lent") && place.name == "call" {
            return None;
        }

        if action == "return" {
            let [param, given] = place.param.filter(|_| form == "match")?.map(|both| self.pick(both));
            let lent = self.pick(leaf.lent);
            let head = self.either(
                format!("let get_N {param} : ({lent})? ="),
                format!("fn get_N<'a, 'b: 'a>({param}) -> Option<{lent}>"),
            );
            outside += &self.block(&head, &code);
            main += &shown(&self.either(format!("get_N {given}"), format!("get_N({given})")));
        } else {
            let end = if result.is_some() { shown("got") } else { String::new() };
            let end = if self.is_rust && result.is_some() { ";\n".to_string() + &end } else { end };
            let start = if result.is_some() { "let got = " } else { "" };
            let code = format!("{around}{start}{}{end}{after}", code);

            match (place.param, form) {
                (Some(both), _) => {
                    let [param, given] = both.map(|both| self.pick(both));
                    let head = self.either(format!("let see_N {param} ="), format!("fn see_N<'a, 'b: 'a>({param})"));
                    outside += &self.block(&head, &code);
                    main += &self.either(format!("see_N {given}\n"), format!("see_N({given});\n"));
                }
                (None, "parameter") => {
                    let ty = place.forms[usize::from(self.is_rust)];
                    let head = self.either(format!("let see_N ({pat}: {ty}) ="), format!("fn see_N<'b>({pat}: {ty})"));
                    outside += &self.block(&head, &format!("{around}{body}{after}"));
                    main += &self.either(format!("see_N {of}\n"), format!("see_N({of});\n"));
                }
                _ => main += &code,
            }
        }

        if !place.left.is_empty() && !self.is_rust {
            main += &format!("print \"left #{{{}:?}}\"\n", place.left);
        }

        main += &self.either("print \"end\"\n", "println!(\"end\");\n");
        let [a, b] = leaf.make.map(|both| self.pick(both));
        let ty = self.pick(p.ty).replace("Tree", "tree").replace("Two", "two").replace('T', self.pick(leaf.ty));
        let ty = ty.replace("tree", "Tree").replace("two", "Two");
        // Only a function has a name for how long it lasts.
        let here_leaf = self.pick(leaf.ty).replace("&'b ", "&");
        let here = ty.replace("&'b ", "&");
        let value = self.pick(p.value).replace("<T,", &format!("<{},", here_leaf)).replace('A', a).replace('B', b);
        let value = value.replace(&format!("{b}ox"), "Box");
        outside = outside.replace("TYPE", &ty).replace("VALUE", &value);
        main = main.replace("TYPE", &here).replace("VALUE", &value);
        Some((outside, main))
    }

    /// The code that takes `of` apart.
    #[allow(clippy::too_many_arguments)]
    fn form(
        &self,
        form: &str,
        p: &Pattern,
        place: &Place,
        pat: &str,
        guard: &str,
        of: &str,
        body: &str,
        result: Option<&str>,
    ) -> Option<String> {
        let is_type = place.forms[0].contains("TYPE");

        if !(place.forms.contains(&form) || is_type && matches!(form, "parameter" | "fun")) {
            return None;
        }

        if !guard.is_empty() && form != "match" || result.is_some() && !matches!(form, "match" | "if let") {
            return None;
        }

        let none = match result {
            Some(_) => "None".to_string(),
            None => self.either("print \"none\"", "println!(\"none\");"),
        };
        let all = match result {
            Some(result) => format!("{body}{result}\n"),
            None => body.to_string(),
        };

        Some(match form {
            "match" => {
                let guard = if guard.is_empty() { String::new() } else { self.either(" when ", " if ") + guard };
                let mut arms = self.block(&self.either(format!("| {pat}{guard} ->"), format!("{pat}{guard} =>")), &all);

                if p.can_fail {
                    arms += &self.block(&self.either("| _ ->", "_ =>"), &none);
                }

                self.block(&self.either(format!("match {of} with"), format!("match {of}")), &arms)
            }
            "if let" if p.can_fail => {
                self.block(&self.either(format!("if let {pat} = {of} then"), format!("if let {pat} = {of}")), &all)
                    + &self.block("else", &none)
            }
            "let" | "loop" => {
                let leave = if form == "let" { self.either("return ()", "return") } else { "break".into() };
                let other = match (p.can_fail, self.is_rust) {
                    (false, false) => String::new(),
                    (false, true) => ";".into(),
                    (true, false) => format!(" else {leave}"),
                    (true, true) => format!(" else {{ {leave} }};"),
                };
                // What the pattern leaves out is there as long as its names.
                let is_whole = self.is_rust && place.how == Own;
                let code = if is_whole {
                    format!("let all = {of};\nlet {pat} = all{other}\n{body}")
                } else {
                    format!("let {pat} = {of}{other}\n{body}")
                };

                if form == "let" {
                    code
                } else {
                    let code = code + &self.either("break\n", "break;\n");
                    self.block(&self.either("while true", "loop"), &code)
                }
            }
            _ if p.can_fail => return None,
            "for" => self.block(&format!("for {pat} in {of}"), body),
            "parameter" => String::new(),
            // Rust knows too little about such a closure.
            "fun" if body.contains("kept = ") => return None,
            "fun" => {
                let ty = place.forms[usize::from(self.is_rust)];
                let made = self.block(
                    &self.either(format!("let f = fun ({pat}: {ty}) ->"), format!("let mut f = |{pat}: {ty}|")),
                    body,
                );
                let made = if self.is_rust { made.trim_end().to_string() + ";\n" } else { made };
                made + &self.either(format!("f {of}\n"), format!("f({of});\n"))
            }
            _ => return None,
        })
    }
}

/// Where Nozomi has its own rule: the error of a case that Rust allows.
fn refusal(leaf: &Leaf, p: &Pattern, place: &Place, form: &str, action: &str) -> Option<&'static str> {
    // `rest` is always a borrow, so nobody can take the Vector apart or change it.
    if p.name == "rest" && place.how != Look && !place.is_new(form) {
        return Some("move-out-of-borrow");
    }

    if form == "fun" && place.how == Change && leaf.name.starts_with("lent") {
        return Some("unsupported");
    }

    // A list is `Copy` in Rust here, and so is a text.
    let owns = matches!(p.name, "first" | "last" | "some items" | "words");

    if owns && matches!(place.name, "move item" | "move &mut parameter") {
        return Some("move-out-of-borrow");
    }

    // A name that is bound through a `&mut` is the place itself. `Some &mut a` lends it.
    // With `mut`, a number in Rust is a copy there.
    let keeps = match action {
        "give" | "keep" => place.how == Change && !leaf.is_copy,
        _ => place.how == Change && p.name == "as" && action == "change mut" && leaf.is_copy,
    };
    keeps.then_some(if p.name == "as" { "unsupported" } else { "move-out-of-borrow" })
}

fn cases() -> Vec<Case> {
    let asked = std::env::var("NOZOMI_GIVEN").unwrap_or_default();
    let mut all = Vec::new();

    for leaf in LEAVES {
        for p in PATTERNS {
            for place in PLACES {
                for form in FORMS {
                    for action in ACTIONS {
                        let nozomi = In { is_rust: false }.case(leaf, p, place, form, action);
                        let rust = In { is_rust: true }.case(leaf, p, place, form, action);
                        let Some((outside, body)) = nozomi else { continue };

                        let number = format!("_{}", all.len());
                        let named = |code: String| code.replace("_N", &number);
                        all.push(Case {
                            name: format!("{} | {} | {} | {form} | {action}", leaf.name, p.name, place.name),
                            group: format!("{} {}", p.name, place.name),
                            outside: named(outside),
                            body: named(body),
                            refusal: refusal(leaf, p, place, form, action),
                            rust: rust.map(|(outside, body)| (named(outside), named(body))),
                        });
                    }
                }
            }
        }
    }

    match &*asked {
        "" => some(all),
        "all" => all,
        words => all.into_iter().filter(|c| words.split(',').all(|w| c.name.split(" | ").any(|n| n == w))).collect(),
    }
}

/// `NOZOMI_GIVEN_CODE="thing | option | name | match | see"` prints that case.
fn show(name: &str) {
    let cases = cases();
    let case = cases.iter().find(|c| c.name == name).expect("a case with this name");
    println!("{START}\n{}let main () =\n{}", case.outside, indented(&case.body));
    let (outside, body) = case.rust.as_ref().unwrap();
    println!("----\n{RUST}\n{outside}fn main() {{\n{body}}}");
}

#[test]
fn patterns_are_the_same_in_every_place() {
    if let Ok(name) = std::env::var("NOZOMI_GIVEN_CODE") {
        return show(&name);
    }

    let table = Table { start: START.into(), rust: RUST.into(), folder: "patterns-given", has_drop: false };
    table.check(&cases());
}

/// Each `Thing` says when it ends.
#[test]
fn values_in_patterns_end_as_in_rust() {
    let cases: Vec<Case> = cases().into_iter().filter(|c| c.name.starts_with("thing")).collect();
    let (start, rust) = (START.to_string() + DROP, RUST.to_string() + RUST_DROP);
    Table { start, rust, folder: "patterns-end", has_drop: true }.check(&cases);
}
