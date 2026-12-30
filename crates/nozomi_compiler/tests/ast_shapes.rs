//! The parser builds the right tree for each construct.

use nozomi_compiler::print;
use nozomi_syntax::parser::parse_file;

fn ast(src: &str) -> String {
    let (file, errors) = parse_file(src);
    assert!(errors.is_empty(), "errors in {src:?}: {errors:?}");
    print::file(&file)
}

fn check(src: &str, expected: &str) {
    assert_eq!(ast(src), expected, "source: {src:?}");
}

#[test]
fn dot_binds_tighter_than_application() {
    check("f x.y\n", "(call f (. x y))");
    check("a.m x\n", "(call (. a m) x)");
    check("notify order.id Time.now\n", "(call notify (. order id) (. Time now))");
    check(
        "let words = text.lower.words.sorted.top 10\n",
        "(let words (call (. (. (. (. text lower) words) sorted) top) 10))",
    );
}

#[test]
fn application_binds_tighter_than_operators() {
    check("let doubled = area w h * 2\n", "(let doubled (* (call area w h) 2))");
    check("let bigger = area (w + 1) h\n", "(let bigger (call area (+ w 1) h))");
    check("shift (-1)\n", "(call shift -1)");
    check("let x = a + b * c - d\n", "(let x (- (+ a (* b c)) d))");
}

#[test]
fn try_takes_the_whole_call() {
    check("let order = try load_order 42\n", "(let order (? (call load_order 42)))");
    check("let text = try Fs.read (try path_for user)\n", "(let text (? (call (. Fs read) (? (call path_for user)))))");
    check("let t = try Fs.read path else \"reading\"\n", "(let t (? (call (. Fs read) path) \"reading\"))");
    check(
        "let d = try Fs.read_bytes source else .ReadSource\n",
        "(let d (? (call (. Fs read_bytes) source) .ReadSource))",
    );
    check(
        "let p = try table.get \"port\" else .Missing \"port\"\n",
        "(let p (? (call (. table get) \"port\") .Missing \"port\"))",
    );
    check("let n = try f x else wrong line \"no\"\n", "(let n (? (call f x) (call wrong line \"no\")))");
    check("let n = try f x else self.wrong\n", "(let n (? (call f x) (. self wrong)))");
    check("let n = (try f x else wrong line) + 1\n", "(let n (+ (? (call f x) (call wrong line)) 1))");
}

/// An `else` after `try` names the error, unless an `if` or a `let`
/// with a pattern that can fail is waiting for it.
#[test]
fn try_leaves_the_else_of_an_if_or_let() {
    check("let n = if a then try f x else 2\n", "(let n (if a (? (call f x)) 2))");
    check("let n = if a then (try f x else .Bad) else 2\n", "(let n (if a (? (call f x) .Bad) 2))");
    check("let n = if a then 1 else try f x else .Bad\n", "(let n (if a 1 (? (call f x) .Bad)))");
    check("let n = if a then try f x else wrong n\n", "(let n (if a (? (call f x)) (call wrong n)))");
    check("let page = try await get url\n", "(let page (? (await (call get url))))");
    check("let n = try f x + 1\n", "(let n (+ (? (call f x)) 1))");
    check("let r = p |> try f |> .g\n", "(let r (|> (|> p (? f)) (fun [_it] (. _it g))))");
    // The `let` owns this one.
    let owned = ast("let Ok n = try f x else fail .Bad\n");
    assert!(owned.contains("(? (call f x))") && !owned.contains("(? (call f x) "), "{owned}");
}

/// Rust's `?` gets one error that says what to write.
#[test]
fn a_question_mark_says_to_write_try() {
    for (source, write) in
        [("let a = f x?\n", "write `try` in front of it"), ("let a = f x ? .Bad 1\n", "write `try … else …`")]
    {
        let (_, errors) = nozomi_syntax::parser::parse_file(source);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].message.contains(write), "{}", errors[0].message);
    }
}

#[test]
fn pipes_and_shorthand() {
    check(
        "let t = orders.map .total |> .sum\n",
        "(let t (|> (call (. orders map) (fun [_it] (. _it total))) (fun [_it] (. _it sum))))",
    );
    check("let r = x |> .m a\n", "(let r (|> x (fun [_it] (call (. _it m) a))))");
    check("let ok = p |> f |> g == e\n", "(let ok (== (|> (|> p f) g) e))");
    check("let s = base + fee |> with_tax\n", "(let s (|> (+ base fee) with_tax))");
}

#[test]
fn placeholders_make_closures() {
    check("let s = points.map (scale 2.0 _)\n", "(let s (call (. points map) (fun [_0] (call scale 2.0 _0))))");
    check("let p = prices.map (_ * 1.25)\n", "(let p (call (. prices map) (fun [_0] (* _0 1.25))))");
    check("let t = prices.fold 0 (+)\n", "(let t (call (. prices fold) 0 (+)))");
}

#[test]
fn leading_dot_lines_continue_the_chain() {
    check(
        "let paid =\n  orders\n    .filter .is_paid\n    .map .total\n    .sum\n",
        "(let paid {(. (call (. (call (. orders filter) (fun [_it] (. _it is_paid))) map) (fun [_it] (. _it total))) sum)})",
    );
    check(
        "let used =\n  slots\n    .map function\n      | Some p -> p.len\n      | None -> 0\n    .sum\n",
        "(let used {(. (call (. slots map) (function [(.Some p) -> (. p len)] [(.None) -> 0])) sum)})",
    );
}

#[test]
fn definitions() {
    check("let main () = run Config.load\n", "(fn (main [()] (call run (. Config load))))");
    check(
        "let rec gcd a b = if b == 0 then a else gcd b (a % b)\n",
        "(fn-rec (gcd [a b] (if (== b 0) a (call gcd b (% a b)))))",
    );
    check("let serve addr ~port ~(workers = 4) = 1\n", "(fn (serve [addr ~port ~workers=4] 1))");
    check("impl Cart\n  let len &self = self.items.len\n", "(impl (fn (len [&self] (. (. self items) len))))");
    check("let swap (a, b) = (b, a)\n", "(fn (swap [(tuple a b)] (tuple b a)))");
}

#[test]
fn control_flow() {
    check("continue if order.is_empty\n", "(continue if (. order is_empty))");
    check("fail .TooHeavy w if heavy\n", "(fail (call .TooHeavy w) if heavy)");
    check("let .Shipped at = s else return None\n", "(let (.Shipped at) s else {(return None)})");
    check(
        "if !dry_run then order.status = .Shipped Time.now\n",
        "(if (! dry_run) {(= (. order status) (call .Shipped (. Time now)))})",
    );
    check("for mut item in cart.items\n  item.qty += 1\n", "(for mut item (. cart items) {(+= (. item qty) 1)})");
    check(
        "match x with\n  | (_, []) -> 0\n  | (.Hr | .Si, [only]) when only.ok -> 1\n  | _ -> 2\n",
        "(match x [(tuple _ []) -> 0] [(tuple (| (.Hr) (.Si)) [only]) when (. only ok) -> 1] [_ -> 2])",
    );
}

#[test]
fn strings() {
    check("print \"#{n:>5}  #{word}\"\n", "(call print \"#{n:>5}  #{word}\")");
    check("let q = sql\"select #{id}\"\n", "(let q sql\"select #{id}\")");
}
