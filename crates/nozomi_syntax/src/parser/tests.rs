use crate::ast::{Expr, ExprKind, Stmt};
use crate::parse;
use crate::tree::Tree;

fn dump(tree: &Tree, id: u32, depth: usize) {
    let node = tree.node(id);
    eprintln!("{:indent$}{:?} {:?}", "", node.kind, node.range, indent = depth * 2);

    for child in tree.child_ids(id) {
        dump(tree, *child, depth + 1);
    }
}

/// Print the tree shapes of the constructs the tests cover. A debugging
/// aid, and a lossless/no-error check of its own.
#[test]
fn dump_trees() {
    for source in [
        "let used: usize = slots.map(function\n  | Some page -> page.len()\n  | None -> 0\n).sum()\n",
        "let text = try fs::read (try args::get 1)\n",
        "let packed = (mode << 4) || low\n",
        "let f a = if a then 1 else 2\nval cost : &[u8] -> usize\nlet v: u32 -> u32 = f\n",
        "let label = if count == 1 then \"item\" else \"items\"\n",
        "let nested: Vector<Vector<u32>> = []\n",
        "let main () =\n  let text = try fs::read (try args::get 1)\n  for (n, word) in text.lower().words().enumerate().top(10)\n    print \"#{n}  #{word}\"\n  Ok ()\n",
        "let path = try args::get 1 else \"usage: wc FILE\"\n",
        "// src/order.nzi\n/// An order and everything in it.\nstruct Order\n\nenum Status\n  | Pending\n  | Shipped Time\n  | Cancelled String\n\nenum ShipError\n  | NoCarrier Region\n  | Label LabelError from\n\nimpl Order\n  /// Makes an empty order.\n  val new : u64 -> Self\n  /// Total price of every item in the order.\n  val total : &self -> Money\n  val describe : &self -> String\n  val is_empty : &self -> bool\n\nval ship_all : &mut Vector<Order> -> &Carrier -> ~dry_run:bool = false -> Result<u32, ShipError>\n\n// src/order.nz\nstruct Order\n  id: u64\n  items: Vector<Item>\n  status: Status\n\nimpl Order\n  let new id = Self { id, items: [], status: .Pending }\n\n  let total &self =\n    self.items.map(fun item -> item.price * Money::from item.qty).sum()\n\n  let describe &self =\n    match self.status with\n      | .Pending -> \"waiting\"\n      | .Shipped at -> \"shipped #{at.ago()}\"\n      | .Cancelled why -> \"cancelled: #{why}\"\n\n  let is_empty &self = self.items.is_empty()\n\nlet ship_all orders carrier ~dry_run =\n  let mut shipped = 0\n  for order in &mut orders\n    continue if order.is_empty()\n    let label = try carrier.label_for(order)\n    eprint \"shipping #{order.id} via #{label.service}\"\n    if !dry_run then order.status = .Shipped (Time::now ())\n    shipped += 1\n  Ok shipped",
        "enum Status\n  | Pending\n  | Shipped Time\n  | Cancelled String\n\nstruct Item\n  name: String\n  price: Money\n  qty: u32\n\nstruct Order\n  id: u64\n  items: Vector<Item>\n  status: Status\n\ntype OrderId = distinct u64\n\nimpl Order\n  let new id = Self { id, items: [], status: .Pending }\n\n  let total &self =\n    self.items.map(fun item -> item.price * Money::from item.qty).sum()\n\n  let is_empty &self = self.items.is_empty()\n\nenum Hitbox\n  | Circle f32\n  | Rect { x: f32, y: f32, width: f32, height: f32 }\n\nenum Expr\n  | Num i64\n  | Add Box<Expr> Box<Expr>\n  | Mul Box<Expr> Box<Expr>\n\nlet rec eval expr =\n  match expr with\n    | .Num n -> n\n    | .Add a b -> eval a + eval b\n    | .Mul a b -> eval a * eval b\n\nlet sum = .Add (.Num 1) (.Num 2)        // two boxes, written once in the enum\n\nlet mut cursor = Point { x: 1.0, y: 2.0 }  // Point shows its fields\ncursor.x += 0.5\nlet order = Order::new 42                  // Order is abstract: a constructor\n\nlet shipped = { order with status: .Shipped (Time::now ()) }   // inside `order`
",
        "enum Expr\n  | Num i64\n  | Add Box<Expr> Box<Expr>\n\nlet x = Box::new (.Num 1)\nlet y = Box::new (.Num 1)\n", 
    ] {
        eprintln!("=== {source:?}");
        let parsed = parse(source);
        dump(&parsed.tree, parsed.tree.root, 0);
        assert!(parsed.errors.is_empty(), "errors in {source:?}: {:?}", parsed.errors);
        assert_eq!(parsed.tree.to_text(), source, "not lossless: {source:?}");
        dump(&parsed.tree, parsed.tree.root, 0);
        eprintln!("errors: {:?}", parsed.errors);
    }
}

fn check(source: &str) {
    let parsed = parse(source);
    assert!(parsed.errors.is_empty(), "errors in {source:?}: {:?}", parsed.errors);
    assert_eq!(parsed.tree.to_text(), source, "not lossless: {source:?}");
}

#[test]
fn empty_input_keeps_every_byte() {
    check("");
    check("// nothing\n");
    check("\n\n");
}

#[test]
fn juxtaposed_calls_and_suffixes() {
    check("let text = try fs::read (try args::get 1)\n");
    check("let page = try await http::get url\n");
    check("let port = try table.get \"port\" else .Missing \"port\"\n");
    check("let n = if a then try f x else 2\n");
    check("let Ok n = try f x else return\n");
    check("let n = if a then (try f x else .Bad) else 2\n");
    check("let Point { x, .. } = try f x else .Bad\n");
    check("let port = configured.unwrap_or(8080)\n");
    check("let first = xs[0]\n");
    check("let all = sum xs [0]\n");
}

#[test]
fn definitions_and_bindings() {
    check("let main () =\n  Ok ()\n");
    check("let rec is_even n = if n == 0 then true else is_odd (n - 1)\n");
    check("let mut count: u32 = 0\ncount += 1\n");
    check("let .Shipped at = order.status else return None\n");
    check("let (user, orders) = try await try_join (load_user id) (load_orders id)\n");
}

#[test]
fn items_and_interfaces() {
    check("struct Order\n  id: u64\n");
    check("enum Status\n  | Pending\n  | Shipped Time\n");
    check("impl Order\n  let new id = Self { id, items: [], status: .Pending }\n");
    check("val largest<T: Shape> : &[T] -> &T?\n");
    check("trait Shape\n  val area : &self -> f64\n");
}

#[test]
fn types_with_generics() {
    check("let mut totals: Map<CustomerId, Money> = Map::new ()\n");
    check("let nested: Vector<Vector<u32>> = []\n");
    check("type OrderId = distinct u64\n");
    check("val connect : &str -> ~port:u16 = 5432 -> Db\n");
}

#[test]
fn control_flow() {
    check("for order in orders\n  ship order\n");
    check("while queue.has_items()\n  process queue.pop()\n");
    check("if order.is_late() then\n  notify_customer order\n");
    check("let label = if count == 1 then \"item\" else \"items\"\n");
    check("match hitbox with\n  | .Circle r -> std::f32::PI * r * r\n");
    check("while true\n  select\n    | job <- jobs.recv() -> try run job\n");
}

#[test]
fn operators_keep_the_precedence() {
    check("let doubled = area w h * 2\n");
    check("let mixed = hash *% 31\n");
    check("let packed = (mode << 4) || low\n");
    check("let report = path |> try fs::read |> parse_rows |> summarise\n");
    check("let total: u32 = prices.fold(0, (+))\n");
}

#[test]
fn closures_and_blocks() {
    check("let subtotal items = items.map(fun item -> item.price).sum()\n");
    check("let used: usize = slots.map(function\n  | Some page -> page.len()\n  | None -> 0\n).sum()\n");
    check("try db.transaction(fun tx ->\n  try tx.insert(order)\n  Ok ()\n)\n");
    check("let mut guard = stats.lock() in\n  guard.hits += 1\n");
}

#[test]
fn right_programs_are_no_other_language() {
    // The second arm on a line is no closure `|_| Up`, wherever its pattern goes on.
    let arms = "  | Left n when n > 2 -> 1 | Left _ | Box { .. }\n      -> 2\n";
    check(&format!("let f x =\n  match x with\n  {arms}"));
    check("let f x =\n  match x with\n    | Up -> 1 | Left _ | Down\n      (_, 1) -> 2\n");
    check("let f x =\n  match x with\n    | Up -> 1 | Left _ | Down { // both\n      .. } -> 2\n");

    // `elsif` is only the name of a parameter.
    check("let f (elsif: String) (n: u32) = Site { note: if n > 2 then Some elsif.clone else None, seen: n }\n");
    check("let f (elsif: String) (n: u32) = Site { note: if n > 2 then Some elsif else None, seen: n }\n");
}

#[test]
fn broken_input_is_kept_not_dropped() {
    // Nonsense still reconstructs byte for byte.
    let source = "= ) ] , ~ ~ =\n";
    let parsed = parse(source);
    assert_eq!(parsed.tree.to_text(), source);
    assert!(!parsed.errors.is_empty());
}

#[test]
fn random_token_soup_never_panics() {
    // A built-in fuzz: every shuffle of a small token vocabulary must
    // parse, keep its bytes, and terminate.
    let words = [
        "let", "rec", "mut", "in", "and", "for", "while", "if", "then", "else", "match", "with", "when", "return",
        "continue", "next", "distinct", "fun", "function", "struct", "enum", "impl", "val", "x", "y", "f", "g",
    ];
    let puncts = [
        "(", ")", "[", "]", "{", "}", ",", ".", "::", "->", "=", "+", "-", "*", "|", "|>", "&&", "||", "<", ">", ":",
        "~", "?", "#", "@", "try", "else",
    ];
    let mut state: u64 = 0x2545_F491_4E6D_6944;
    let mut next = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize
    };

    for round in 0..400 {
        let mut source = String::new();
        let count = 1 + next() % 24;

        for _ in 0..count {
            if next() % 4 == 0 {
                source.push('\n');
            } else if next() % 3 == 0 {
                source.push_str(words[next() % words.len()]);
                source.push(' ');
            } else {
                source.push_str(puncts[next() % puncts.len()]);
                source.push(' ');
            }
        }

        let parsed = parse(&source);
        assert_eq!(parsed.tree.to_text(), source, "round {round}: {source:?}");
    }
}

#[test]
fn a_lone_quote_is_an_error_and_not_a_crash() {
    for source in ["print \"", "print '", "print r\"", "print b\"", "print sql\""] {
        let parsed = parse(source);
        assert!(!parsed.errors.is_empty(), "no error in {source:?}");
        assert_eq!(parsed.tree.to_text(), source);
    }
}

#[test]
fn a_type_goes_on_under_its_arrow() {
    check("val open : u32 ->\n  &str ->\n  Result<u32, ReadError>\nval close : u32 -> ()\n");
    let (file, _) = crate::parser::parse_file("val open : u32 ->\n  &str -> bool\nlet x = 1\n");
    let crate::ast::Stmt::Val(open) = &file.items[0] else { panic!("{:?}", file.items[0]) };
    assert_eq!(open.params.len(), 2);
    assert_eq!(file.items.len(), 2);
}

/// One mistake is one error, and the lines after it are read as usual.
#[test]
fn the_line_after_a_mistake_is_read() {
    let (file, errors) = crate::parser::parse_file("let a = 1 = 2\nlet b = 3\n");
    assert_eq!((file.items.len(), errors.len()), (2, 1), "{errors:?}");
}

/// `n` lines, each two spaces further in than the one above it.
fn staircase(n: usize, line: &str, last: &str) -> String {
    let step = |(i, line): (usize, &str)| format!("{}{line}\n", "  ".repeat(i));
    std::iter::repeat_n(line, n).chain([last]).enumerate().map(step).collect()
}

/// Every way in which a part of a program can hold another of its kind.
fn nested(n: usize) -> Vec<(&'static str, String)> {
    let around = |before: &str, open: &str, middle: &str, close: &str, after: &str| {
        format!("{before}{}{middle}{}{after}\n", open.repeat(n), close.repeat(n))
    };
    vec![
        ("parentheses", around("let x = ", "(", "1", ")", "")),
        ("calls", around("let x = ", "(f ", "1", ")", "")),
        ("arrays", around("let x = ", "[", "1", "]", "")),
        ("indexes", around("let x = ", "a[", "1", "]", "")),
        ("moves", around("let x = ", "move ", "y", "", "")),
        ("moved arguments", around("f ", "move ", "y", "", "")),
        ("closures", around("let x = ", "fun y -> ", "1", "", "")),
        ("holes", around("let x = ", "\"#{", "1", "}\"", "")),
        ("matches", around("let x = ", "match y with | _ -> ", "1", "", "")),
        ("else if", around("let x = if a then 1", " else if a then 1", "", "", " else 1")),
        ("generics", around("let x: ", "Vector<", "u32", ">", " = y")),
        ("reference types", around("let x: ", "& ", "u32", "", " = y")),
        ("async types", around("let x: ", "async ", "u32", "", " = y")),
        ("tuple patterns", around("let ", "(", "x", ")", " = y")),
        ("record patterns", around("match y with | ", ".A { a: ", "x", " }", " -> 1")),
        ("if blocks", staircase(n, "if a then", "f x")),
        ("for blocks", staircase(n, "for x in xs", "f x")),
        ("impl blocks", staircase(n, "impl A", "let x = 1")),
        ("selects", {
            let arm = |i: usize| format!("{0}select\n{0}  | x <- y ->\n", "    ".repeat(i));
            (0..n).map(arm).chain(["    ".repeat(n) + "f x\n"]).collect()
        }),
    ]
}

#[test]
fn nesting_that_people_write_is_fine() {
    let wrong: Vec<_> = nested(60).into_iter().filter(|(_, source)| !parse(source).errors.is_empty()).collect();
    assert_eq!(wrong, []);
}

#[test]
fn many_borrows_before_a_name_are_one_error() {
    for n in [1, 2, 1000] {
        let source = format!("match y with | {}x -> 1\n", "& ".repeat(n));
        let parsed = parse(&source);
        let messages: Vec<&str> = parsed.errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, ["`&` does nothing in a pattern"], "{n}");
        assert!(parsed.tree.to_text() == source, "not lossless: {n}");
    }
}

#[test]
fn nesting_too_deep_is_one_error() {
    for (what, source) in nested(1000) {
        let parsed = parse(&source);
        let messages: Vec<&str> = parsed.errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, ["this is nested too deeply"], "{what}");
        assert!(parsed.tree.to_text() == source, "not lossless: {what}");
    }
}

#[test]
fn the_parser_goes_on_after_nesting_too_deep() {
    for (what, source) in nested(1000) {
        let parsed = parse(&(source + "let y = )\n"));
        assert_eq!(parsed.errors.len(), 2, "{what}");
    }
}

/// Chains, whose start is inside `n` other expressions.
fn chains(n: usize) -> Vec<(&'static str, String)> {
    let steps = |before: &str, step: &str, after: &str| format!("{before}{}{after}\n", step.repeat(n));
    vec![
        ("fields", steps("let x = a", ".b", "")),
        ("indexes", steps("let x = a", "[0]", "")),
        ("steps", steps("let x = a", " |> f", "")),
        ("steps in a text", steps("let x = \"#{a", " |> f", "}\"")),
        ("steps on lines", steps("let x =\n  a", "\n    |> f", "")),
        ("methods on lines", steps("let x =\n  a", "\n    .b", "")),
        ("steps in the last step", format!("let x = a{} |> f (b{})\n", " |> f".repeat(n / 2), " |> f".repeat(n))),
        ("steps of steps", format!("let x = (a{}){}\n", " |> f".repeat(n / 2), ".b".repeat(n - n / 2))),
    ]
}

/// Chains on their own, next to each other.
#[test]
fn a_chain_can_be_long() {
    let sum = |n: usize| ("sum", format!("let x = a{}\n", " + b * c".repeat(n)));
    let many = ("many", format!("let x = [{}]\nlet y = f{}\n", "a.b.c |> f, ".repeat(3000), " a.b.c".repeat(3000)));
    let all = chains(400).into_iter().chain([sum(1900), many]);
    let wrong: Vec<_> = all.filter(|(_, source)| !parse(source).errors.is_empty()).map(|(what, _)| what).collect();
    assert_eq!(wrong, [""; 0]);
}

#[test]
fn a_chain_that_is_too_long_is_one_error() {
    let sum = |n: usize| ("sum", format!("let x = a{}\n", " + b * c".repeat(n)));
    let maybe = |n: usize| ("options", format!("let x: u8{} = y\n", "?".repeat(n)));

    for (what, source) in chains(1000).into_iter().chain([sum(2100), maybe(1000)]) {
        let parsed = parse(&source);
        let messages: Vec<&str> = parsed.errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, ["this is nested too deeply"], "{what}");
        assert!(parsed.tree.to_text() == source, "not lossless: {what}");
        assert_eq!(parse(&(source + "let y = )\n")).errors.len(), 2, "{what}");
    }
}

/// `then` and `continue` stay reserved.
#[test]
fn a_reserved_word_is_not_a_name() {
    for (source, message) in [
        ("let then = 1\n", "`then` is a word of the language, so it can't be a name"),
        ("let continue = 1\n", "`continue` is a word of the language, so it can't be a name"),
        ("let f x =\n  x + then\n", "expected an expression, found `then`, which is reserved and can't be a name"),
        ("let f x =\n  then = x\n", "expected an expression, found `then`, which is reserved and can't be a name"),
        ("let f type = 1\n", "`type` is a word of the language, so it can't be a name"),
        (
            "let f x =\n  match x with\n    | Some val -> val\n",
            "`val` is a word of the language, so it can't be a name",
        ),
        ("use Rust.syn.token.move\n", "`move` is a word of the language, so it can't be a name"),
        ("use Rust.syn.token.{Dot, move}\n", "`move` is a word of the language, so it can't be a name"),
    ] {
        let (_, errors) = crate::parser::parse_file(source);
        assert_eq!(errors[0].message, message, "{source:?}");
    }
}

/// After a dot it is one: of a function or a module of a crate, for example.
#[test]
fn a_reserved_word_is_a_name_after_a_dot() {
    for source in [
        "let f a b = a.then b\n",
        "let f a b = a |> .then b |> .match\n",
        "let f a b =\n  a.x\n    .then b\n    |> .with\n  a\n",
        "let f a b = if a |> .then b then 1 else 2\n",
        "let f xs = xs.map .type\n",
        "let f a =\n  g a |> .if\n  h a.match\n  if a.then then\n    1\n  else\n    2\n",
        "use Rust.syn.type.Path\nuse Rust.syn.match.{Arm, arm}\nuse Rust.syn.type.*\nlet f (a: Rust.syn.type.Path) = a\n",
    ] {
        let (_, errors) = crate::parser::parse_file(source);
        assert!(errors.is_empty(), "{source:?}: {errors:?}");
        assert_eq!(crate::format::format(source), source);
    }
}

/// What was meant decides about the help, not only the word where the parser stops.
#[test]
fn a_mistake_gets_the_help_that_fits() {
    for (source, message, help, edits) in [
        ("let f a b = if a < 0 and b then 1 else 2\n", "`and` is `&&` here", "write `&&`", 1),
        ("let f x = g (x..)\n", "this range has no end", "`1..xs.len`", 0),
        ("let f xs = xs[..].len\n", "this range has no start and no end", "leave out the brackets", 1),
        ("let xs = [P { x: 1 }, { x: 2 }]\n", "a struct needs its name before the `{`", "`Point { x: 1 }`", 0),
        ("let f a b = a.cmp **b\n", "Nozomi has no `**`", "write `a.cmp (*(*b))` for a call", 0),
        ("let f a b = a ** b\n", "Nozomi has no `**`: write `x.pow n`", "write `a.pow b`", 1),
        ("let f x = later (fun -> x + 1)\n", "this `fun` has no parameters", "write `fun () -> …`", 1),
        ("let f x = later move fun ->\n  x + 1\n", "this `fun` has no parameters", "write `fun () -> …`", 1),
    ] {
        let (_, errors) = crate::parser::parse_file(source);
        let error = &errors[0];
        assert_eq!(error.message, message, "{source:?}");
        assert!(error.help.as_deref().is_some_and(|h| h.contains(help)), "{source:?}: {:?}", error.help);
        assert_eq!(error.edits.len(), edits, "{source:?}");
    }
}

/// Other languages have them there.
#[test]
fn functions_in_a_struct_go_in_an_impl() {
    for (source, message, edit) in [
        (
            "struct Box<T>\n  x: T\n\n  /// How much.\n  let len &self =\n    let n = 1\n    n\n\n  let one = 1\n\nlet a = 1\n",
            "the functions of `Box<T>` go in an `impl`",
            vec![(22..22, "impl Box<T>\n".to_string())],
        ),
        (
            "enum Way\n  | Left\n  let turn &self = 1\n",
            "the functions of `Way` go in an `impl`",
            vec![(18..18, "impl Way\n".to_string())],
        ),
        // The fields below would be in the `impl` too.
        ("struct P\n  let one = 1\n  x: u32\n", "the functions of `P` go in an `impl`", vec![]),
    ] {
        let (_, errors) = crate::parser::parse_file(source);
        assert_eq!(errors.len(), 1, "{source:?}: {errors:?}");
        assert_eq!((errors[0].message.as_str(), &errors[0].edits), (message, &edit), "{source:?}");
    }
}

/// `distinct` is a word only right after `type Name =`.
#[test]
fn distinct_is_contextual() {
    let (file, errors) =
        crate::parser::parse_file("type Id = distinct u32\ntype Row = Vector<u32>\nlet distinct = 1\n");
    assert!(errors.is_empty(), "{errors:?}");
    let is_distinct: Vec<bool> = file
        .items
        .iter()
        .filter_map(|s| match s {
            crate::ast::Stmt::Type(t) => Some(t.is_distinct),
            _ => None,
        })
        .collect();
    assert_eq!(is_distinct, [true, false]);
}

/// What follows `assert` is one expression.
#[test]
fn assert_takes_a_whole_expression() {
    let asserted = |source: &str| {
        let (file, errors) = super::parse_file(source);
        assert!(errors.is_empty(), "errors in {source:?}: {errors:?}");
        let [Stmt::Expr(Expr { kind: ExprKind::Call(_, args), .. })] = &file.items[..] else {
            panic!("not one call: {source:?}")
        };
        let [arg] = &args[..] else { panic!("not one argument: {source:?}") };
        source[arg.value.span.clone()].to_string()
    };

    for whole in [
        "a == b",
        "xs.len > 2 && ok",
        "!done",
        "f x == y",
        "-a < 0",
        "xs |> sorted",
        "a\n    + 1 == 2",
        "(a == b) && (c == d)",
        "a..b",
    ] {
        let source = format!("assert {whole}\n");
        assert_eq!(asserted(&source), whole);
        check(&source);
    }

    check("let all = xs.map assert\nlet f = assert\n");
}

#[test]
fn exponents_octal_and_character_numbers() {
    check("let a = [1e-5, 1e5, 1E5, 1e+5, 1_000e3, 1e-5_f32]\n");
    check("let a = [0o17, 0o7_7, 0o17_u8, 0x1e-5, 0b1_0]\n");
    check("let a = ['\\u{41}', '\\u{10FFFF}', '\\'', '\\\\']\n");
    check("let a = (2.e, 2.max 7, 1.5e-5)\n");
}

#[test]
fn wrong_numbers_and_escapes_are_errors() {
    let one = |literal: &str| {
        let errors = parse(&format!("let a = {literal}\n")).errors;
        assert_eq!(errors.len(), 1, "{literal}: {errors:?}");
        errors[0].message.clone()
    };

    for literal in ["0o8", "0o19", "0o"] {
        assert!(one(literal).starts_with(&format!("`{literal}` is not a number")), "{literal}");
    }

    for literal in ["0b12", "0b", "0B1", "12ab", "1e", "1e+"] {
        assert!(one(literal).contains("is not a number"), "{literal}");
    }

    for literal in ["'\\u{110000}'", "'\\u{d800}'", "\"\\u{110000}\""] {
        assert!(one(literal).starts_with("no character has the number"), "{literal}");
    }

    for literal in ["'\\u{}'", "'\\u{41'", "'\\u41'", "'\\u{+41}'", "'\\u{4g}'", "\"\\u{}\"", "\"\\u{41\"", "\"\\u41\""]
    {
        assert!(one(literal).contains("`\\u{41}`"), "{literal}");
    }

    assert!(one("'\\q'").starts_with("unknown escape"));
    assert!(one("\"\\x1b[1m\"").contains("`\\u{1b}`"));
    assert!(one("'\\nab'").contains("one character"));
    assert!(one("'\\n").contains("closing `'`"));
    assert!(one("''").contains("no character"));
}

#[test]
fn a_text_without_its_end_is_one_error() {
    for start in ["\"", "r\"", "b\"", "sql\"", "\"#{f \"", "'\\"] {
        for text in ["", "a", "é", "😀"] {
            let source = format!("let a = {start}{text}");
            assert!(!parse(&source).errors.is_empty(), "{source}");
        }
    }
}

#[test]
fn windows_line_ends_in_texts_match_unix() {
    use crate::ast::StrPart;

    let expr_of = |source: &str| {
        let (file, errors) = crate::parser::parse_file(source);
        assert!(errors.is_empty(), "errors in {source:?}: {errors:?}");
        assert_eq!(parse(source).tree.to_text(), source, "not lossless: {source:?}");
        let [Stmt::Let { value, .. }] = &file.items[..] else { panic!("expected one let: {source:?}") };
        value.kind.clone()
    };

    let cases = [
        "let s = \"one\ntwo\"\n",
        "let s = \"\n  one\n\n  two\n  \"\n",
        "let s = \"\n\"\n",
        "let s = \"\n  \"\n",
        "let s = \"one\n#{x}\ntwo\"\n",
        "let s = \"\n  #{x}\n  #{y}\n  \"\n",
        "let s = r\"one\ntwo\"\n",
        "let s = b\"one\ntwo\"\n",
        "let s = b\"\n  one\n  two\n  \"\n",
        "let s = sql\"\n  select 1\n  from t\n  \"\n",
        "let s = \"a\\r\nb\\r\"\n",
        "let s = b\"a\\r\nb\\r\"\n",
    ];

    for lf in cases {
        let crlf = lf.replace('\n', "\r\n");
        let lf_kind = expr_of(lf);
        let crlf_kind = expr_of(&crlf);
        match (lf_kind, crlf_kind) {
            (ExprKind::Str(a), ExprKind::Str(b)) => {
                assert_eq!(a.len(), b.len(), "{lf:?}");
                for (pa, pb) in a.iter().zip(b.iter()) {
                    match (pa, pb) {
                        (StrPart::Text(ta), StrPart::Text(tb)) => assert_eq!(ta, tb, "{lf:?}"),
                        (StrPart::Hole { spec: sa, .. }, StrPart::Hole { spec: sb, .. }) => {
                            assert_eq!(sa, sb, "{lf:?}");
                        }
                        _ => panic!("mismatched parts for {lf:?}: {pa:?} vs {pb:?}"),
                    }
                }
            }
            (ExprKind::Bytes(a), ExprKind::Bytes(b)) => assert_eq!(a, b, "{lf:?}"),
            (ExprKind::Call(_, a), ExprKind::Call(_, b)) => {
                assert_eq!(a.len(), b.len(), "{lf:?}");
                for (aa, ab) in a.iter().zip(b.iter()) {
                    assert!(
                        matches!(
                            (&aa.value.kind, &ab.value.kind),
                            (ExprKind::Str(pa), ExprKind::Str(pb))
                                if pa.len() == pb.len()
                                    && pa.iter().zip(pb.iter()).all(|pair| matches!(
                                        pair,
                                        (StrPart::Text(ta), StrPart::Text(tb)) if ta == tb
                                    ))
                        ),
                        "{lf:?}"
                    );
                }
            }
            (ExprKind::Tagged { tag: ta, parts: a }, ExprKind::Tagged { tag: tb, parts: b }) => {
                assert_eq!(ta, tb, "{lf:?}");
                assert_eq!(a.len(), b.len(), "{lf:?}");
                for (pa, pb) in a.iter().zip(b.iter()) {
                    if let (StrPart::Text(sa), StrPart::Text(sb)) = (pa, pb) {
                        assert_eq!(sa, sb, "{lf:?}");
                    }
                }
            }
            (a, b) => panic!("mismatched kinds for {lf:?}: {a:?} vs {b:?}"),
        }
    }

    // An escaped `\r` stays `\r` in both texts and byte literals.
    assert!(
        matches!(expr_of("let s = \"\\r\"\r\n"), ExprKind::Str(p) if matches!(&p[..], [StrPart::Text(t)] if t == "\r"))
    );
    assert!(matches!(expr_of("let s = b\"\\r\"\r\n"), ExprKind::Bytes(b) if b == b"\r"));

    // Error spans inside a hole and after a multiline string stay aligned with byte offsets.
    let broken = "let s = \"one\r\n#{1 +}\r\ntwo\"\r\nlet x = )\r\n";
    let (_, errors) = crate::parser::parse_file(broken);
    assert_eq!(errors.len(), 2, "{errors:?}");
    let close = broken.find('}').unwrap();
    assert_eq!(errors[0].range, close..close);
    assert_eq!(&broken[errors[1].range.clone()], ")");
}
