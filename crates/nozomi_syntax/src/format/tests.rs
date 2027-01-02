use super::*;

/// Every fixture must format to itself: they are written as Nozomi should be.
/// Examples that aren't meant to format to themselves. The test fails if
/// one of them starts to.
/// `cargo run --example fixture_status` shows the current state.
const KNOWN_FAILING: &[&str] = &[
    "calls.nz",                  // shows non-canonical calls
    "modules-and-interfaces.nz", // an error line was left out above a `...`
    "operators-and-equality.nz", // shows a non-canonical closure
];

#[test]
fn fixtures_format_to_themselves() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir))
        .filter_map(|entry| {
            let path = entry.expect("bad dir entry").path();
            path.extension().is_some_and(|ext| ext == "nz").then_some(path)
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no .nz fixtures found in {}", dir);

    for path in &paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let source = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {name}: {e}"));

        if KNOWN_FAILING.contains(&name.as_str()) {
            assert_ne!(format(&source), source, "{name} now formats to itself: remove it from KNOWN_FAILING");
            continue;
        }

        assert_eq!(format(&source), source, "{name}: does not format to itself");
    }
}

/// `format_report` names the pass that rewrote each region and maps
/// the region back to the original source (for `nozomi check
/// --canonical`). Each `start` points at the first differing byte —
/// the `.iter()` of the `for` line and the ` =` of the literal's line.
#[test]
fn format_report_names_the_pass_that_rewrote() {
    let source = "for x in xs.iter()\nlet count = 0_u32\n";
    let (formatted, changes) = format_report(source);
    assert_eq!(formatted, "for x in xs\nlet count = 0u32\n");
    assert_eq!(changes.len(), 2, "unexpected: {changes:?}");
    assert_eq!(changes[0].pass, "iter_removal");
    // "for x in xs" is 11 bytes; the `.iter()` starts there.
    assert_eq!(changes[0].start, 11, "unexpected: {changes:?}");
    assert_eq!(changes[1].pass, "number_suffixes");
    // Line 1 is 19 bytes, and `let count = 0` is 13 more.
    assert_eq!(changes[1].start, 32, "unexpected: {changes:?}");
    // The formatted output is what `format` returns.
    assert_eq!(format(source), formatted);
}

/// A statement-level `if` with no `else` and a single-statement body is
/// one line whenever the joined line fits in 80 columns;
/// `if let` conditions get the same spelling.
#[test]
fn single_statement_ifs_are_one_line_when_they_fit() {
    let split = "if verbose then\n  log \"tick\"\n";
    let one_line = "if verbose then log \"tick\"\n";
    assert_eq!(format(split), one_line);
    // Formatting is stable: the joined line stays joined.
    assert_eq!(format(one_line), one_line);

    let split_let = "if let .Shipped at = order.status then\n  notify order.id at\n";
    let one_let = "if let .Shipped at = order.status then notify order.id at\n";
    assert_eq!(format(split_let), one_let);

    // A multi-statement body never joins (only one statement does).
    let multi = "if c then\n  a\n  b\n";
    assert_eq!(format(multi), multi);
    // An `if` with `else` keeps its two-line spelling (the one-line
    // spelling has no `else`).
    let with_else = "if c then\n  a\nelse\n  b\n";
    assert_eq!(format(with_else), with_else);
}

/// A one-line statement `if` wider than 80 columns breaks after its
/// `then`, one indent deeper (the formatter decides, so there is
/// still one spelling).
#[test]
fn wide_statement_ifs_break_after_then() {
    let wide = "if order.is_express_and_urgent(customer) then carrier.express_fee_with_insurance(order.weight ())\n";
    let canonical =
        "if order.is_express_and_urgent customer then\n  carrier.express_fee_with_insurance (order.weight ())\n";
    assert_eq!(format(wide), canonical);
    // Stable: the split line no longer fits joined, so it stays split.
    assert_eq!(format(canonical), canonical);
}

/// A run of consecutive blank lines collapses to one. Blank lines
/// are the formatter's to decide; every fixture uses at most one blank
/// line, so they all format to themselves under it.
#[test]
fn blank_line_runs_collapse_to_one() {
    let bad = "let a = 1\n\n\n\nlet b = 2\n";
    let canonical = "let a = 1\n\nlet b = 2\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);
    // A file without a trailing newline keeps that.
    assert_eq!(format("let a = 1\n\n\nlet b = 2"), "let a = 1\n\nlet b = 2");
}

/// `.iter()` is removed before iterator methods and before a
/// `for` collection; a bare `xs.iter()` as a value keeps its
/// spelling.
#[test]
fn iter_calls_are_removed() {
    // Before an iterator method (collections offer the methods
    // directly).
    let bad = "let total = orders.iter().map(fun o -> o.price).sum()\n";
    let canonical = "let total = (orders.map (fun o -> o.price)).sum\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // Before a `for` collection (`for … in` borrows the place).
    let bad = "for order in orders.iter()\n  notify order\n";
    let canonical = "for order in orders\n  notify order\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A chain line stays a chain after the removal.
    let bad = "let total = orders.iter()\n  .map(fun o -> o.price)\n  .sum()\n";
    let canonical = "let total = orders\n  .map (fun o -> o.price)\n  .sum\n";
    assert_eq!(format(bad), canonical);

    // A bare `xs.iter()` bound to a name is not one of the two
    // spellings that are removed, so it stays.
    let bare = "let it = xs.iter\n  drop it\n";
    assert_eq!(format(bare), bare);
}

/// `.iter_mut()` before a `for` collection becomes `&mut place`;
/// the chain spelling and a bare `xs.iter_mut()` as a value keep theirs,
/// because only the `for` spelling is rewritten.
#[test]
fn iter_mut_before_for_becomes_mut_place() {
    // The `for` collection (`&mut place` borrows it mutably).
    let bad = "for item in items.iter_mut()\n  item.qty += 1\n";
    let canonical = "for mut item in items\n  item.qty += 1\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // A chain place keeps its dots (`&mut cart.items`).
    let bad = "for item in cart.items.iter_mut()\n  item.qty += 1\n";
    let canonical = "for mut item in cart.items\n  item.qty += 1\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // Before an iterator method: `.iter_mut()` is not removed there (only
    // `.iter()` has the chain case, `.iter_mut()` only
    // the `for` case), so the whole line stays.
    let chain = "let xs = items.iter_mut.map (fun i -> i.qty)\n  drop xs\n";
    assert_eq!(format(chain), chain);

    // A bare `xs.iter_mut()` used as a value stays.
    let bare = "let it = items.iter_mut\n  drop it\n";
    assert_eq!(format(bare), bare);
}

/// `.into_iter()` before a `for` collection becomes `move place`.
#[test]
fn into_iter_before_for_becomes_move_place() {
    // The `for` collection (`move place` consumes it).
    let bad = "for item in orders.into_iter()\n  total += item\n";
    let canonical = "for item in move orders\n  total += item\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // A chain place keeps its dots (`move cart.orders`).
    let bad = "for item in cart.orders.into_iter()\n  total += item\n";
    let canonical = "for item in move cart.orders\n  total += item\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // Before an iterator method: not removed there (`.into_iter()`
    // has only the `for` case), so the line stays.
    let chain = "let xs = orders.into_iter.map (fun o -> o.id)\n  drop xs\n";
    assert_eq!(format(chain), chain);

    // A bare `xs.into_iter()` used as a value stays.
    let bare = "let it = orders.into_iter\n  drop it\n";
    assert_eq!(format(bare), bare);
}

/// `*score = 0` on a binding becomes `score = 0` (a name bound
/// through `&mut` stands for the place itself).
#[test]
fn deref_assign_becomes_plain() {
    // Plain assignment.
    let bad = "let mut score = 0\n*score = 1\n";
    let canonical = "let mut score = 0\nscore = 1\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // Compound assignment (`count += 1`, not `*count += 1`).
    let bad = "let mut count = 0\n*count += 1\n";
    let canonical = "let mut count = 0\ncount += 1\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A spaced spelling collapses too (`* score` → `score`).
    let bad = "* score = 0\n";
    let canonical = "score = 0\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // Inside a block, the `*` goes and the indentation stays.
    let bad = "let reset score =\n  *score = 0\n";
    let canonical = "let reset score =\n  score = 0\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A field target keeps its `*` (an explicit dereference of a
    // reference value).
    let field = "*self.score = 0\n";
    assert_eq!(format(field), field);

    // A `*` that prefixes an expression is untouched: `*` remains for
    // reads.
    let read = "let y = *x\n";
    assert_eq!(format(read), read);

    // The formatter cannot see types, so outside `unsafe` a raw pointer looks
    // like any binding.
    let ptr = "*ptr = 0\n";
    let canonical = "ptr = 0\n";
    assert_eq!(format(ptr), canonical);
}

/// `0_u32` is `0u32`, and the `_` of `1_000` stays.
#[test]
fn a_number_touches_its_type() {
    for (written, formatted) in [
        ("let a = 0_u32\n", "let a = 0u32\n"),
        ("log 1.5_f64 1e3_f32\n", "log 1.5f64 1e3f32\n"),
        ("let a = 0xff__u8\n", "let a = 0xffu8\n"),
        ("let a = 1_000_u64\n", "let a = 1_000u64\n"),
    ] {
        assert_eq!(format(written), formatted);
        assert_eq!(format(formatted), formatted);
    }

    let same = "let a = 1_000\nlet b = 0b0000_1111\nlet c = 0xdead_beef\nlet d = 1f32\n";
    assert_eq!(format(same), same);
}

/// `unless c` becomes `if !c` (`unless` is removed).
#[test]
fn a_discarded_result_has_no_let() {
    let bad = "let main () =\n  let _ = names.pop\n  let _ = 1 in print 2\n  let _x = 3\n";
    let good = "let main () =\n  _ = names.pop\n  let _ = 1 in print 2\n  let _x = 3\n";
    assert_eq!(format(bad), good);
    assert_eq!(format(good), good);
}

#[test]
fn unless_becomes_if_not() {
    // Inline form.
    let bad = "unless open then greet \"x\" else greet \"y\"\n";
    let canonical = "if !open then greet \"x\" else greet \"y\"\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // A single-line negated condition statement.
    let bad = "unless done
  report \"still open\"
";
    let out = format(bad);
    assert!(out.contains("if !done"), "got: {out}");

    // A `.unless` member access is a name, not the construct (every
    // meaning has one spelling, and `unless` as a field name is
    // that field's only spelling).
    let member = "let it = order.unless\n  log it\n";
    assert_eq!(format(member), member);
}

/// A block comment stays where it is, and code beside it is formatted.
#[test]
fn block_comments_stay() {
    let source =
        "/* one\n   two */\nlet f (x: u32 /* why */) =\n  /* before */ g x /* between */ 1\n  h x /* after */\n";
    assert_eq!(format(source), source);
    assert_eq!(format("let x=1 /* a */+2\n"), "let x = 1 /* a */+ 2\n");
}

/// Nothing is at the end of a line, and a text over several lines has the same spaces beside it.
#[test]
fn no_space_at_the_end_of_a_line() {
    let bad = "let main () =  \n  print   \"x\"\n  let   a =  1u32\t\n  print\ta  \n   \n  print  (  1,  a  )   ";
    assert_eq!(format(bad), "let main () =\n  print \"x\"\n  let a = 1u32\n  print a\n\n  print (1, a)");

    assert_eq!(format("let a = f\t(fun x y ->  x + y)\n"), "let a = f (+)\n");

    assert_eq!(format("let a =  1  \r\n  \r\nlet b = f  1\r\n"), "let a = 1\r\n\r\nlet b = f 1\r\n");
    assert_eq!(format("let a = f  \"\n  x\"   2\n"), "let a = f \"\n  x\" 2\n");
    assert_eq!(format("#[test]   let   f () = 1\n"), "#[test] let f () = 1\n");

    // What a text, a comment or an attribute holds is as it was.
    let kept =
        "/* a   b */\n#[cmd(name  =  \"x\")]\nstruct A\n  /// one   two\n  b: u32\n\nlet f () = \"a   #{b + 1}   c\"\n";
    assert_eq!(format(kept), kept);
}

/// Comments that stand below each other stay there, up to an empty line. Any other has one space.
#[test]
fn comments_that_line_up_stay() {
    let table = "\
let small = 1       // one
let much_larger = 2 // two
let none = 0
let last = 5        // five
                    // and more about it

let alone = 3 // three
let other = 4 // four
";
    assert_eq!(format(table), table);
    let bad = table.replace("= 3 //", "= 3     //").replace("other = 4", "other  =   4").replace("much", "  much");
    assert_eq!(format(&bad), table);
    assert_eq!(format("let a = f   1   /* b */   2   /* c */\n"), "let a = f 1 /* b */ 2 /* c */\n");
}

/// `match &x` becomes `match x` (a place after `match` is
/// borrowed, so the shared borrow is redundant).
#[test]
fn match_borrow_is_removed() {
    // The redundant `&` goes; the one space stays.
    let bad =
        "let describe order =\n  match &order.status with\n    | .Pending -> \"waiting\"\n    | _ -> \"shipped\"\n";
    let canonical =
        "let describe order =\n  match order.status with\n    | .Pending -> \"waiting\"\n    | _ -> \"shipped\"\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // `&mut place` borrows the place mutably: that `&mut` is canonical.
    let mut_place =
        "let retry order =\n  match &mut order.status with\n    | .Failed attempts -> attempts += 1\n    | _ -> ()\n";
    assert_eq!(format(mut_place), mut_place);

    // The space after the `&` goes with it.
    assert_eq!(format("match & x with\n  | _ -> ()\n"), "match x with\n  | _ -> ()\n");
    assert_eq!(format("match & /* a */ x with\n  | _ -> ()\n"), "match /* a */ x with\n  | _ -> ()\n");

    // A non-borrow prefix scrutinee is untouched.
    let prefix = "match -x with\n  | 0 -> ()\n  | _ -> ()\n";
    assert_eq!(format(prefix), prefix);
}

#[test]
fn a_call_after_try_else() {
    let canonical = "let x = try maybe else self.wrong line \"no\"\n";
    assert_eq!(format("let x = try   maybe   else self.wrong(line, \"no\")\n"), canonical);
    assert_eq!(format(canonical), canonical);
}

/// `try x.map_err(E::V)` and `try x.ok_or(E::V)` become
/// `try x else .V`.
#[test]
fn map_err_and_ok_or_become_labelled_try() {
    let bad = "let x = try carrier.label_for(order).map_err(ShipError::Label)\n";
    let canonical = "let x = try carrier.label_for order else .Label\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    let bad = "let y = try maybe.ok_or(EchoError::Io)\n";
    let canonical = "let y = try maybe else .Io\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A bare-ident argument is a value, not a variant constructor: it
    // keeps its spelling.
    let bare = "let z = try res.map_err handler\n";
    assert_eq!(format(bare), bare);

    // No `try`: not the non-canonical spelling, so it stays.
    let no_try = "let w = res.map_err E.Io\n";
    assert_eq!(format(no_try), no_try);

    // The `else` here is the `if`'s.
    let taken = "let v = if a then try res.map_err E.Io else 0\n";
    assert_eq!(format(taken), taken);
}

/// Only the checker knows if a `wrapping_add` is of an integer, so `nozomi fix`
/// rewrites it and the formatter doesn't.
#[test]
fn a_wrapping_method_stays() {
    for source in ["let x = 2 * a.wrapping_add b\n", "let h = h.wrapping_mul 31\n", "let n = n.wrapping_sub 1\n"] {
        assert_eq!(format(source), source);
    }
}

/// A file that gives one of these names to something of its own keeps the calls.
#[test]
fn a_files_own_names_are_not_old_spellings() {
    for source in [
        "impl X\n  let map_err &self f = f\n\nlet v = try x.map_err E::A\n",
        "impl X\n  let into &self (u: ()) = 1\n\nlet s: String = x.into ()\n",
        "impl X\n  let iter &self (u: ()) = 1\n\nlet main () = print x.iter ().len\n",
        "impl X\n  let iter_mut &self (u: ()) = 1\n\nlet main () =\n  for v in x.iter_mut ()\n    print v\n",
        "impl X\n  let into_iter &self (u: ()) = 1\n\nlet main () =\n  for v in x.into_iter ()\n    print v\n",
        "impl X\n  let clone &self (u: ()) = 1\n\nlet a = Arc.new 1\nlet b = a.clone ()\n",
        "struct Box\n  n: i64\n\nenum T\n  | Node Box<T>\n\nlet b = Box.new 5\n",
        "struct Option<T>\n  v: T\n\nlet f (o: Option<i64>) = o.v\n",
    ] {
        let formatted = format(source);
        let kept = source.replace("::", ".");
        assert_eq!(formatted.replace(" ()", "()"), kept.replace(" ()", "()"), "{source}");
    }
}

#[test]
fn ranges_are_left_alone() {
    let source = "for n in 1..=15\n  print n\nfor n in 0..xs.len\n  print n\n";
    assert_eq!(format(source), source);
}

/// The `=` of a range isn't the one of its `let`.
#[test]
fn a_range_with_its_end_has_no_spaces() {
    for line in [
        "let whole = 1..=five",
        "let part: Range<usize> = 2..=4",
        "let down = 1..=-five",
        "const ALL = 0..=9",
        "let held (r = 1..=5) = r.len",
        "let small n = (0..=n).count",
    ] {
        let source = format!("{line}\n");
        assert_eq!(format(&source), source);
        assert_eq!(format(&source.replace("..=", "..= ")), source);
    }
}

/// Nested calls and pipes are the writer's choice.
#[test]
fn pipes_are_left_alone() {
    for source in [
        "let nested = render (summarise (parse_rows text))\n",
        "let single = text |> parse_rows\n",
        "let long = text |> parse_rows |> summarise |> render limit\n",
        "let mixed = orders.map .total |> .fold 0 (+)\n",
    ] {
        assert_eq!(format(source), source);
    }
}

/// `in` stays only where it ends a name early.
#[test]
fn let_in_is_canonical() {
    let same = |source: &str| assert_eq!(format(source), source);
    let becomes = |bad: &str, canonical: &str| {
        assert_eq!(format(bad), canonical);
        assert_eq!(format(canonical), canonical);
    };

    // The body is just the lines below: plain `let`, whatever they are.
    becomes("let f x =\n  let a = x in\n  Ok a\n", "let f x =\n  let a = x\n  Ok a\n");
    becomes("let f x =\n  let a = x in\n  g a\n  h a\n", "let f x =\n  let a = x\n  g a\n  h a\n");
    becomes(
        "let cost s =\n  let rec find p = if fits s p then p else find (p + 1) in\n  find 1\n",
        "let cost s =\n  let rec find p = if fits s p then p else find (p + 1)\n  find 1\n",
    );
    becomes("let f x =\n  let a = x in // why\n  Ok a\n", "let f x =\n  let a = x // why\n  Ok a\n");

    // A value of several lines, with `in` on its own line or attached.
    let canonical = "let f x =\n  let a =\n    g x\n    h x\n  Ok a\n";
    becomes("let f x =\n  let a =\n    g x\n    h x\n  in\n  Ok a\n", canonical);
    becomes("let f x =\n  let a =\n    g x\n    h x in\n  Ok a\n", canonical);

    // A deeper block ends the name early: the lock is released before
    // the last line.
    same("let record_hit stats now =\n  let mut guard = stats.lock in\n    guard.hits += 1\n  Log.info \"hit recorded\"\n");
    // The rest of the line.
    same("let g x =\n  let a = x in a + a\n");
    same("let tracking_url order carrier =\n  let .Shipped at = order.status else return None\n  Some (carrier.track order.id at)\n");
    // A word that ends in `in`.
    same("let f x =\n  let a = within\n  Ok a\n");
}

/// A closure whose whole body matches on its one parameter becomes
/// `function` (the one way to write such a closure, one arm per
/// line).
#[test]
fn match_only_closures_become_function() {
    // `fun slot -> match slot with …` is non-canonical and
    // the formatter writes it as `function`.
    let bad =
        "let sizes = slots.map(fun slot -> match slot with\n  | Some page -> page.len()\n  | None -> 0\n).sum()\n";
    let canonical = "let sizes = (slots.map (function\n  | Some page -> page.len\n  | None -> 0)).sum\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // Deeper nesting: the arms keep their depth (the formatter
    // owns the width, not the nesting).
    let bad = "let f x =\n  orders.map(fun o -> match o with\n    | .Shipped -> 1\n    | .Pending -> 0\n  ).sum()\n";
    let canonical = "let f x =\n  (orders.map (function\n    | .Shipped -> 1\n    | .Pending -> 0)).sum\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A tuple parameter matches its tuple scrutinee (a closure
    // parameter can be any pattern that always matches).
    let bad = "let x = pairs.map(fun (a, b) -> match (a, b) with\n  | (p, q) -> p + q\n)\n";
    let canonical = "let x = pairs.map function\n  | (p, q) -> p + q\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // `move fun` keeps its `move`; the closure itself still
    // rewrites.
    let bad = "button.on_click(move fun event -> match event with\n  | .Click -> 1\n)\n";
    let canonical = "button.on_click (move function\n  | .Click -> 1)\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A scrutinee that is not the parameter stays (the body
    // matches on its one parameter).
    let stays = "xs.map fun slot -> match other with\n  | .A -> 1\n";
    assert_eq!(format(stays), stays);

    // Arms on the same line as `with` stay: `function` opens its block
    // on the break, and the canonical spelling is one arm per line.
    let inline = "xs.map (fun slot -> match slot with | .A -> 1 | .B -> 2)\n";
    assert_eq!(format(inline), inline);

    // A body that is not only a match stays.
    let body = "xs.map (fun o -> o.len)\n";
    assert_eq!(format(body), body);
}

/// A closure that only applies an operator becomes the operator
/// reference (`fun a b -> a + b` → `(+)`).
#[test]
fn operator_only_closures_become_operator_refs() {
    let bad = "xs.map(fun a b -> a + b)\n";
    let canonical = "xs.map (+)\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // A common shape, `fold(0, (+))`; `.iter()` comes
    // off first.
    let bad = "prices.iter().fold(0, fun a b -> a * b)\n";
    assert_eq!(format("xs.fold 0 (fun a b -> a + b)\n"), "xs.fold 0 (+)\n");
    let canonical = "prices.fold 0 (*)\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // Equality is an operator too.
    let bad = "xs.map(fun a b -> a == b)\n";
    let canonical = "xs.map (==)\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // Swapped operands keep their spelling: `(−)` takes its arguments
    // in order, and there is no currying to flip them.
    let swapped = "xs.map (fun a b -> b - a)\n";
    assert_eq!(format(swapped), swapped);

    // One operand is not a single operator application.
    let one = "xs.map (fun x -> x + 1)\n";
    assert_eq!(format(one), one);

    // A non-identifier operand stays.
    let operand = "xs.map (fun a b -> a + total)\n";
    assert_eq!(format(operand), operand);
}

/// Bad indentation width (four spaces per level) becomes two spaces per
/// level; the nesting is unchanged, so the structure the
/// layout pass computes decides the width.
#[test]
fn four_space_indents_become_two_spaces_per_level() {
    let bad = "\
struct Point
    x: i32
    y: i32

let origin =
    Point { x: 0, y: 0 }

if origin.x == 0 then
    true
else
    false
";
    let canonical = "\
struct Point
  x: i32
  y: i32

let origin =
  Point { x: 0, y: 0 }

if origin.x == 0 then
  true
else
  false
";
    assert_eq!(format(bad), canonical);
    // Formatting is stable: canonical code formats to itself.
    assert_eq!(format(canonical), canonical);
}

/// Tabs in indentation are errors; the formatter fixes them by
/// emitting two spaces per level. The depth is what layout computes from
/// the tab columns, so a consistently tab-indented file re-indents
/// correctly.
#[test]
fn tabs_become_two_spaces_per_level() {
    let bad = "\
let rec sum n =
\tif n == 0 then
\t\t0
\telse
\t\tn
";
    let canonical = "\
let rec sum n =
  if n == 0 then
    0
  else
    n
";
    assert_eq!(format(bad), canonical);
}

/// A comment goes with the code in its column, below it or above it.
#[test]
fn comments_move_with_the_code() {
    let bad = "\
let main () =
    // first
    if a then
        /* two
           lines */

        // deep
        print a
        print 2 // here
        // the end of it
    // back
    print 3
      // deeper than the code
    match a with
        // one
        | 1 -> 2
// at the left
    print 4
    // last
";
    let canonical = "\
let main () =
  // first
  if a then
    /* two
       lines */

    // deep
    print a
    print 2 // here
    // the end of it
  // back
  print 3
    // deeper than the code
  match a with
    // one
    | 1 -> 2
// at the left
  print 4
  // last
";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);
    assert_eq!(format("let main () =\n\t// first\n\tprint 1\n"), "let main () =\n  // first\n  print 1\n");
}

/// Continuation lines keep their indent: where a call or a chain breaks
/// is layout the formatter does not own yet, and a nested block inside
/// brackets is re-indented only when it is a boundary line.
#[test]
fn continuation_lines_keep_their_indent() {
    let source = "\
let total = orders
      .filter f
      .sum
while a &&
        b
  c
";
    // `.filter`/`.sum` attach as chain lines and `b` continues the
    // `while` header; only `c` is a boundary line (the body block), and
    // it is already at its depth × 2.
    assert_eq!(format(source), source);
}

/// What is in a bracket at the end of a line is two spaces deeper than the line, and the closing
/// one is below its start. Items that are further right than the first stay so.
#[test]
fn the_lines_in_a_bracket_are_two_spaces_deeper() {
    let bad = "\
let main () =
    let all = [
     Item { name: \"tea\" },
     // the second
     Item {
          name: \"cup\",
            price: 2,
         },
       ]
    show (
1,
  2,
)
    let more = f [
      1,
        2,
      3
        ]
";
    let canonical = "\
let main () =
  let all = [
    Item { name: \"tea\" },
    // the second
    Item {
      name: \"cup\",
        price: 2,
    },
  ]
  show (
    1,
      2,
  )
  let more = f [
    1,
      2,
    3
  ]
";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    let source = "enum Shape\n  | Circle {\n      size: i64,\n    }\n  | Dot\n";
    assert_eq!(format(source), source);
}

/// What comes after a block and goes on with the line above the block stays deeper than that line.
#[test]
fn a_line_goes_on_after_a_block() {
    for (old, new) in [
        (
            "let f x =\n  match x with| 1 ->\n\n      2\n    | 3\n    -> 4\n",
            "let f x =\n  match x with | 1 ->\n\n    2\n  | 3\n    -> 4\n",
        ),
        (
            "let a =\n  xs |> .map fun n ->\n    n\n   |> .take 3\n",
            "let a =\n  xs |> .map fun n ->\n    n\n   |> .take 3\n",
        ),
        (
            "let a =\n    xs.map fun n ->\n        n\n    .sum\nlet b = 1\n",
            "let a =\n  xs.map fun n ->\n    n\n  .sum\nlet b = 1\n",
        ),
        // Lines of a block in a bracket are no items of the bracket.
        (
            "let a = [\n                fun f ->\n    f 1\n    f\n        2]\n",
            "let a = [\n  fun f ->\n    f 1\n    f\n        2]\n",
        ),
        // What isn't deeper than the line with `->` is no block, and stays none.
        (
            "let main () =\n  g (\n      fun () ->\n  S { a: 1 })\n",
            "let main () =\n  g (\n    fun () ->\n  S { a: 1 })\n",
        ),
    ] {
        assert!(crate::parse(old).errors.is_empty() && crate::parse(new).errors.is_empty(), "{old}{new}");
        assert_eq!(format(old), new);
        assert_eq!(format(new), new);
    }
}

/// The block after `then` is two spaces deeper than the line with its `if`, and arms than
/// the one with their `match`.
#[test]
fn a_long_condition_does_not_move_the_block() {
    for source in [
        "if a &&\n    b then\n  print 1\n  print 2\nelse\n  print 3\n",
        "if a.any (fun x -> x\n    .abs > 5) then\n  print 1\n  print 2\n",
        "if a then\n  1\nelse if b\n    || c then\n  print 2\n  print 3\n",
        "let main () =\n  let y = if a &&\n      b then\n    1\n  else\n    2\n",
        "if a (if b &&\n    c then 1 else 2) then\n  print 1\n  print 2\n",
        "if a\n    && b\nthen\n  print 1\n  print 2\n",
        "match f a\n    b with\n  | 1 -> 2\n  | _ -> 3\n",
        "let main () =\n  let y = match f a\n      b with\n    | 1 -> 2\n    | _ -> 3\n",
    ] {
        assert_eq!(format(source), source);
    }
}

/// A binary operator gets one space on both sides, and an
/// assignment operator too: touching and mis-spelled operators are
/// rewritten, and the run of spaces before a trailing comment keeps its
/// alignment (the comment is not part of the operator's spacing).
#[test]
fn operators_get_one_space_on_both_sides() {
    let bad = "\
let sum = a+b
let diff = a -b
let wrong = a  *  b
let bumped = count  +=1
let piped = xs|>map f
let kept = a   +   b    // trailing comment
";
    let canonical = "\
let sum = a + b
let diff = a - b
let wrong = a * b
let bumped = count += 1
let piped = xs |> map f
let kept = a + b // trailing comment
";
    assert_eq!(format(bad), canonical);
    // Formatting is stable: canonical code formats to itself.
    assert_eq!(format(canonical), canonical);
}

/// Prefix operators (`-x`, `!flag`, `&mut place`) are not binary
/// operators, so the formatter leaves their spacing alone; the tree's
/// `Prefix` nodes never reach the operator-spacing pass.
#[test]
fn prefix_operators_keep_their_spacing() {
    let source = "\
let y = -x
let z = !flag
shift (-1)
let w = &mut cart.items
";
    assert_eq!(format(source), source);
}

/// An operator that ends a line keeps its line break: the operand starts
/// the next line, and the formatter does not own where lines break yet.
#[test]
fn operators_at_end_of_line_keep_the_break() {
    let source = "\
let total = sum xs
      + length ys
";
    assert_eq!(format(source), source);
}

/// A call has no parentheses, and neither has an atom it is given.
/// `now ()` stays, since `now` could be a closure here.
#[test]
fn call_spacing_is_canonical() {
    let bad = "\
log(\"hi\")
f(a, b)
now()
serve (pool.share())
carrier.track (order.id)
";
    let canonical = "\
log \"hi\"
f a b
now ()
serve pool.share
carrier.track order.id
";
    assert_eq!(format(bad), canonical);
    // Formatting is stable: canonical code formats to itself.
    assert_eq!(format(canonical), canonical);
}

/// Parentheses that carry meaning stay: around a non-atom argument
/// (`(-1)`, `(w + 1)`, a nested juxtaposed call) and around a
/// parenthesised-expression callee.
#[test]
/// Parentheses around an atom are removed (non-canonical).
/// Keepers: a non-atom (`(-1)`, `(w + 1)`), a juxtaposed call inside
/// the parens (`(foo x)`), empty `()` and
/// the callee position (`(self.on_click) event`).
fn atom_parens_are_removed() {
    let bad = "\
let n = (42)
let t = (a.b)
let u = ( pool.share() )
let s = ('c')
let v = (-1)
let w = (w + 1)
let p = (foo x)
let q = (Time::now ())
let e = ()
(self.on_click) event
let r = (0, 1)
";
    let canonical = "\
let n = 42
let t = a.b
let u = pool.share
let s = 'c'
let v = (-1)
let w = (w + 1)
let p = (foo x)
let q = Time.now
let e = ()
(self.on_click) event
let r = (0, 1)
";
    assert_eq!(format(bad), canonical);
    // Formatting is stable: canonical code formats to itself.
    assert_eq!(format(canonical), canonical);
}

#[test]
fn parens_that_carry_meaning_are_kept() {
    let source = "\
shift (-1)
let bigger = area (w + 1) h
notify order.id Time.now
let text = try Fs.read (try path_for user)
(self.on_click) event
let host = (Env.get \"HOST\").expect \"HOST must be set\"
let total = order.total
let started = Time.now
";
    assert_eq!(format(source), source);
}

/// `same(own) "ab"` calls what `same own` gives, and `same own "ab"` calls `same` with two arguments.
#[test]
fn a_call_that_is_called_keeps_its_parens() {
    let bad = "\
let n = same(own) \"ab\"
print (same(own)(\"ab\"))
let m = table.find(name) 1 2
let k = (pick first) own
";
    let canonical = "\
let n = (same own) \"ab\"
print ((same own) \"ab\")
let m = (table.find name) 1 2
let k = (pick first) own
";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);
}

/// Match arm heads get canonical spacing: one space after the `|`, one
/// space on both sides of `when` and `->`, and a touching `<-`.
/// An `->` that ends a line keeps its break (the body starts the next
/// line), and the or-pattern `|` inside a `Pattern` node is not owned.
#[test]
fn match_arm_heads_get_canonical_spacing() {
    let bad = "\
match order.status with
  | .Pending->\"waiting\"
  |.Cancelled->\"x\"
  | _ when flag->\"y\"
  | () <- rx->1
  | .Shipped at ->
    log \"hi\"
    \"shipped\"
";
    let canonical = "\
match order.status with
  | .Pending -> \"waiting\"
  | .Cancelled -> \"x\"
  | _ when flag -> \"y\"
  | () <- rx -> 1
  | .Shipped at ->
    log \"hi\"
    \"shipped\"
";
    assert_eq!(format(bad), canonical);
    // Formatting is stable: canonical code formats to itself.
    assert_eq!(format(canonical), canonical);
}

/// Commas get canonical spacing: no space before a comma and
/// exactly one space after it — in method calls, struct literals,
/// tuples, parameter lists and turbofish generic lists alike. A comma
/// at the end of a line keeps its break, and a trailing comment keeps
/// its bytes. The commas inside a juxtaposed free-function call are
/// gone before this pass runs (`call_parens` owns them), so
/// `f(a, b)` is a rewrite to `f a b`, not a spacing fix. Field values
/// (`x: 0`) are owned by `colon_spacing`, not here.
#[test]
fn commas_get_canonical_spacing() {
    let bad = "\
let total = carrier.track(order.id,weight)
let point = Point { x:0 ,y:0 }
let pair = (1,2)
let swap (a,b) = a
let q = query::<(&mut Transform,&Velocity)>()
let broken = carrier.track(a,b,
  c)
let kept = carrier.track(a,b)   // trailing comment
let rewritten = f(a, b)
";
    let canonical = "\
let total = carrier.track order.id weight
let point = Point { x: 0, y: 0 }
let pair = (1, 2)
let swap (a, b) = a
let q = query<(&mut Transform, &Velocity)> ()
let broken = carrier.track a b c
let kept = carrier.track a b // trailing comment
let rewritten = f a b
";
    assert_eq!(format(bad), canonical);
    // Formatting is stable: canonical code formats to itself.
    assert_eq!(format(canonical), canonical);
}

/// Colons get canonical spacing: a `val` line's
/// colon and a definition's result annotation get one space on both
/// sides (`val cost :&[u8]` → `val cost : &[u8]`), a label's colon
/// touches on both sides (`~port :u16` → `~port:u16`, `~port : 6543`
/// → `~port:6543`), and every other colon gets no space before it and
/// exactly one space after it (`x :i32` → `x: i32`). `::` is its own
/// token and is never touched.
#[test]
fn colons_get_canonical_spacing() {
    let bad = "\
val cost :&[u8] -> usize
val new  :  u64 -> Self
let limit:u32 = 10
struct Point
  x :i32
  y:u32
let point = Point { x:0, y:1 }
let subtotal (items:&[Item]) :Money = items
let ship (host, ~port :u16) = host
let sized = connect \"db\" ~port : 6543
let v = query::<&mut Transform, &Velocity>()
";
    let canonical = "\
val cost : &[u8] -> usize
val new : u64 -> Self
let limit: u32 = 10
struct Point
  x: i32
  y: u32
let point = Point { x: 0, y: 1 }
let subtotal (items: &[Item]) : Money = items
let ship (host, ~port:u16) = host
let sized = connect \"db\" ~port:6543
let v = query<&mut Transform, &Velocity> ()
";
    assert_eq!(format(bad), canonical);
    // Formatting is stable: canonical code formats to itself.
    assert_eq!(format(canonical), canonical);
}

/// An or-pattern's `|` (an `OrPattern` node inside a tuple pattern)
/// gets one space on both sides — the same canonical spelling as
/// an arm's opening `|`. A top-level `| .A | .B` is two arms (no
/// brackets), so it needs no fix-up beyond the arm heads.
#[test]
fn or_pattern_pipes_get_canonical_spacing() {
    let bad = "\
let fee rate =
  match rate with
    | (.Hr|.Si|.At, [only]) when only.is_light() -> 3
    | (.Hr|.Si, _) -> 7
    | _ -> 0
";
    let canonical = "\
let fee rate =
  match rate with
    | (.Hr | .Si | .At, [only]) when only.is_light () -> 3
    | (.Hr | .Si, _) -> 7
    | _ -> 0
";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);
}

/// Every `=` whose role the tree names (a binding's value, a
/// definition's body, a `const` item, a type alias and a labelled
/// parameter's default) gets exactly one space on both sides.
/// An `=` at the end of a line keeps its break: the line
/// ends in `=` opens a block, and the body may sit on the next
/// line.
#[test]
fn equals_signs_get_canonical_spacing() {
    let bad = "\
let n=5
const MAX:u32 =3
type Alias=u64
let f ~p:u16=5 = p
let g x=2
let h=
  3
";
    let canonical = "\
let n = 5
const MAX: u32 = 3
type Alias = u64
let f ~p:u16 = 5 = p
let g x = 2
let h =
  3
";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);
}

/// Braces get canonical spacing: one space after a `{` and
/// before a `}` in every named-field group — struct literals, record
/// updates, record patterns, field views and closure pattern
/// parameters — and one space before a `{` that is not at the start of
/// a line. Empty braces get one space too (no doc example spells them);
/// a `}` before a comma or a closer keeps the other pass's spelling
/// (`[Point { x: 1 }, Point { y: 2 }]`, `Ok (Db { handle })`). A brace
/// at the end of a line keeps its break, and a gap holding a comment
/// keeps its bytes. The closure's `->` is owned by `arm_spacing` (a
/// `Closure`'s direct token child).
#[test]
fn braces_get_canonical_spacing() {
    let bad = "\
let point = Point{x:0,y:1}
let update = { order with status: .Pending }
match shape with
  | .Rect{ width, height } -> width
let click = button.on_click(fun{ x, .. }->x)
let s = Vec{ }
let kept = Point { x: 1 }   // trailing comment
let array = [Point { x: 1 },Point { y: 2 }]
let ok = Ok (Db {handle})
";
    let canonical = "\
let point = Point { x: 0, y: 1 }
let update = { order with status: .Pending }
match shape with
  | .Rect { width, height } -> width
let click = button.on_click (fun { x, .. } -> x)
let s = Vec { }
let kept = Point { x: 1 } // trailing comment
let array = [Point { x: 1 }, Point { y: 2 }]
let ok = Ok (Db { handle })
";
    assert_eq!(format(bad), canonical);
    // Formatting is stable: canonical code formats to itself.
    assert_eq!(format(canonical), canonical);
}

/// A path is written with dots, and a dot touches what follows;
/// a dot's left side keeps the author's spelling, because
/// the space before a dot is meaningful (a variant) versus a touching
/// dot (a continued chain).
#[test]
fn paths_and_dots_get_canonical_spacing() {
    let bad = "\
use std::io :: Read
let n = items . len ()
let ok = try table.get(\"port\") else .Missing \"port\"
let label = if count == 1 then \"item\" else \"items\"
";
    let canonical = "\
use std.io.Read
let n = items .len ()
let ok = try table.get \"port\" else .Missing \"port\"
let label = if count == 1 then \"item\" else \"items\"
";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);
}

/// `in` and `else` keywords get exactly one space on both sides; an
/// `in` at the end of a line (it opens a block) keeps its break.
#[test]
fn in_and_else_keywords_get_one_space() {
    let bad = "\
let label = if count == 1 then \"item\" else\"items\"
for i in  xs
let body = compute x in
  body * 2
";
    let canonical = "\
let label = if count == 1 then \"item\" else \"items\"
for i in xs
let body = compute x in
  body * 2
";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);
}

/// Two words of a line have one space between them, and so does a comment
/// at its end. Indentation keeps its own rule.
#[test]
fn extra_spaces_between_words_collapse_to_one() {
    let bad = "\
let main () =
  print   \"x\"
  let   a =  1u32
  print a
";
    let canonical = "\
let main () =
  print \"x\"
  let a = 1u32
  print a
";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    let kept = "\
let x = 1    // trailing comment
print\t\"x\"
";
    let kept_canonical = "\
let x = 1 // trailing comment
print \"x\"
";
    assert_eq!(format(kept), kept_canonical);
    assert_eq!(format(kept_canonical), kept_canonical);
}

/// The `then` keyword gets exactly one space on both sides (`then`
/// is one of the block-opening words), and a type
/// arrow's `->` gets one space on both sides too (a `val`
/// line, a definition's result annotation and a binding's type
/// annotation all carry `TypeArrow`s). A `then` or `->` at the end of
/// a line keeps its break, as in every other keyword pass.
#[test]
fn then_keywords_and_type_arrows_get_canonical_spacing() {
    let bad = "\
let rec gcd a b = if b == 0 then  a else gcd b (a % b)
let label = if count == 1 then\"item\" else \"items\"
val cost :&[u8]->usize
let subtotal (items: &[Item]) :Money->usize = items
let v: u32 -> u32 = f
val open : u32->
  Result<u32, ReadError>
";
    let canonical = "\
let rec gcd a b = if b == 0 then a else gcd b (a % b)
let label = if count == 1 then \"item\" else \"items\"
val cost : &[u8] -> usize
let subtotal (items: &[Item]) : Money -> usize = items
let v: u32 -> u32 = f
val open : u32 ->
  Result<u32, ReadError>
";
    assert_eq!(format(bad), canonical);
    // Formatting is stable: canonical code formats to itself.
    assert_eq!(format(canonical), canonical);
}

/// The first line of a file is a boundary even when no NEWLINE precedes
/// it: layout's `open_first` emits only an INDENT for an indented first
/// line, and the formatter re-indents that line like any other boundary.
#[test]
fn indented_first_line_is_reindented() {
    // No `\`-newline here: the first line's indent is the point.
    let bad = "    let x = 1\n    if x then\n      true\n";
    let canonical = "  let x = 1\n  if x then\n    true\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);
}

/// `Option<T>` becomes `T?` in a type (`T?` is the one spelling
/// of `Option<T>`). Declaration names, expression paths and path
/// segments keep their spelling; a reference to an option is `&(User?)`;
/// nested `Option`s reach their fixed point in one `format`
/// call.
#[test]
fn optional_types_become_question_marks() {
    // A binding annotation (as in `fn find(id: u64): User?`).
    let bad = "let x: Option<User> = None\n";
    let canonical = "let x: User? = None\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // A `val` line's return type.
    let bad = "val find : u64 -> Option<User>\n";
    let canonical = "val find : u64 -> User?\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A struct field.
    let bad = "struct S\n  x: Option<User>\n";
    let canonical = "struct S\n  x: User?\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A parameter annotation (the `Params` group is flat tokens).
    let bad = "let f (x: Option<User>) = x\n";
    let canonical = "let f (x: User?) = x\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A labelled parameter's type (`~port:u16?`).
    let bad = "let f (~port:Option<u16>) = f\n";
    let canonical = "let f (~port:u16?) = f\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A `const` item's type.
    let bad = "const MAX: Option<u8> = None\n";
    let canonical = "const MAX: u8? = None\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A `type` alias's right-hand side.
    let bad = "type Friends = Option<User>\n";
    let canonical = "type Friends = User?\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // An array element type.
    let bad = "let xs: [Option<u8>] = []\n";
    let canonical = "let xs: [u8?] = []\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A tuple argument: its comma sits inside `(`, so the list has one
    // argument — the `Option<T>` shape.
    let bad = "let t: Option<(A, B)> = x\n";
    let canonical = "let t: (A, B)? = x\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // Nested generics: the inner `Option` is a flat `<`…`>` inside the
    // outer `Generics` list.
    let bad = "let v: Vector<Option<u32>> = []\n";
    let canonical = "let v: Vector<u32?> = []\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // The borrow or pointer stays outside the option.
    let bad = "let a:&Option<User> = x\n";
    let canonical = "let a: &Option<User> = x\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    let bad = "let b:&mut Option<u8> = x\n";
    let canonical = "let b: &mut Option<u8> = x\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    let bad = "let c: *mut Option<u8> = x\n";
    let canonical = "let c: *mut (u8?) = x\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // Nested `Option`s reach their fixed point `u32??` in one call: one
    // round rewrites the outermost `Option`, the next round the inner
    // one (the first round's edit overlaps the inner one and skips it).
    let bad = "let e: Option<Option<u32>> = None\n";
    let canonical = "let e: u32?? = None\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A comment after the list is outside the rewritten span, so it does
    // not keep the author's spelling.
    let bad = "let w: Option<User> // keep\n = None\n";
    let canonical = "let w: User? // keep\n = None\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // Kept: a top-level comma (`Option<A, B>`) is not the `Option<T>`
    // shape.
    let two = "let g: Option<A, B> = x\n";
    assert_eq!(format(two), two);

    // Kept: an expression path is not a type (only types are
    // rewritten).
    let expr = "let y = Option<User>\n";
    assert_eq!(format(expr), expr);

    // Kept: a declaration name (the rewrite is for the type, not the name).
    let name = "struct Option<T>\n  x: T\n";
    assert_eq!(format(name), name);
    let alias = "type Option<T> = T\n";
    assert_eq!(format(alias), alias);

    // Kept: `::` before `Option` is a path segment (`std::Option<User>`
    // keeps its path).
    let path = "let j: std.Option<User> = None\n";
    assert_eq!(format(path), path);

    // Kept: a line comment inside the span keeps the author's spelling
    // (the rewrite would eat it).
    let comment = "let x: Option<User // why\n> = None\n";
    assert_eq!(format(comment), comment);
}

/// Trait bounds are inline `<T: Bound>` after the name, so a
/// `where` clause is the non-canonical spelling and moves into the angle
/// brackets.
#[test]
fn where_clauses_move_into_angle_brackets() {
    // A definition without existing generics: the clause moves into
    // angle brackets after the name, and the spacing is normalised by
    // the later passes.
    let bad = "let largest shapes where T : Shape =\n  shapes[0]\n";
    let canonical = "let largest<T: Shape> shapes =\n  shapes[0]\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // A definition with existing generics: a bound whose name matches an
    // entry replaces it.
    let bad = "let largest<T> shapes where T : Shape =\n  shapes[0]\n";
    let canonical = "let largest<T: Shape> shapes =\n  shapes[0]\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A bound that matches nothing is appended.
    let bad = "let pair<T> a b where U : Ord =\n  a\n";
    let canonical = "let pair<T, U: Ord> a b =\n  a\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // Several bounds at once.
    let bad = "let f x where T : Shape, U : Ord =\n  x\n";
    let canonical = "let f<T: Shape, U: Ord> x =\n  x\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A `val` line's clause (the line ends there — no `=`).
    let bad = "val largest : &[T] -> &T? where T : Shape\n";
    let canonical = "val largest<T: Shape> : &[T] -> &T?\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // An item header's clause opens its indented body.
    let bad = "struct Wrapper where T : Shape\n  inner: T\n";
    let canonical = "struct Wrapper<T: Shape>\n  inner: T\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // Kept: a field with that name.
    let field = "struct Meeting\n  where: (i64, String)\n\nlet near = Meeting { where: (1, \"here\") }\n";
    assert_eq!(format(field), field);

    // Kept: `.where` is a member access, `where::foo` a path segment,
    // and a `where` in the name position is the declaration's name.
    let member = "let n = foo.where\n";
    assert_eq!(format(member), member);
    let path = "let n = Where.foo\n";
    assert_eq!(format(path), path);
    let name = "let where x =\n  x\n";
    assert_eq!(format(name), name);

    // Kept: a bare `where` with no bound stays.
    let bare = "let f x where =\n  x\n";
    assert_eq!(format(bare), bare);

    // A comment after the `=` is outside the rewritten region, so the
    // rewrite applies and the comment stays.
    let comment = "let f x where T : Shape = // why\n  x\n";
    assert_eq!(format(comment), "let f<T: Shape> x = // why\n  x\n");
    assert_eq!(format("let f<T: Shape> x = // why\n  x\n"), "let f<T: Shape> x = // why\n  x\n");
}

/// What a variant stores is written as it is: `Some &x` holds a borrow.
#[test]
fn a_borrow_in_a_variant_stays() {
    for source in
        ["let f x = Some &x\n", "let f x = Ok &x.name\n", "let f x = g (Some &x)\n", "let f x = Job.Queued &x\n"]
    {
        assert_eq!(format(source), source);
    }

    let other = "let g (n: &String) = n.len\n\nlet f x = Some (g &x)\n";
    assert_eq!(format(other), other.replace("g &x", "g x"));
}

/// A borrow inside a value is written: the value holds it.
#[test]
fn a_borrow_in_a_value_stays() {
    for source in [
        "let f x = join [&x, &y]\n",
        "let f x = show (&x, 1)\n",
        "let f x = x.map fun p -> &p.name\n",
        "let f x = x.fold &x[0] longer\n",
        "let pick<T> (n: u32) (x: T) = x\n\nlet f x = pick 1 &x\n",
        "impl Held<T>\n  let of (item: T) : Held<T> = Held { item }\n\nlet f x = Held.of &x\n",
        "struct A\n\nimpl Held<K, V>\n  let next self (item: V) = item\n\nlet f x = x.next &x\n",
    ] {
        assert_eq!(format(source), source);
    }

    let other = "let show<T: Display> (x: &T) = print x\n\nlet f x = show &x\n";
    assert_eq!(format(other), other.replace("show &x", "show x"));
}

/// The formatter sees one file and no types, so an `&` for anything else stays: without it
/// the value could be moved.
#[test]
fn a_borrow_for_an_unknown_parameter_stays() {
    for source in [
        "let f x = other &x\n",
        "let f x = Tools.other &x\n",
        "let f x = x.add &x\n",
        "impl Held\n  let add &self (n: &u32) = n\n\nlet f x = x.add &x\n",
        // It takes a value, so this is an error that the formatter doesn't hide.
        "let take (s: String) = s\n\nlet f x = take &x\n",
        "let take (n: &u32) (s: String) = s\n\nlet f x = x |> take &x\n",
        "let take (s: String) ~by = s\n\nlet f x = take ~by:x &x\n",
        // `show` is a parameter or a variable here, and not the function.
        "let show (n: &u32) = n\n\nlet f show x = show &x\n",
        "let show (n: &u32) = n\n\nlet f x =\n  let show = Tools.show\n  show &x\n",
        "let show (n: &u32) = n\n\nlet f x =\n  let show (n: u32) = n\n  show &x\n",
    ] {
        assert_eq!(format(source), source);
    }

    for source in [
        "let show (n: &u32) (m: u32) = n\n\nlet f x = show &x x\n",
        "let show n = n.len\n\nlet f x = show &x\n",
        "let show (n: u32) (m: &u32) = n\n\nlet f x = x |> show &x\n",
        "let show<T: Display> (s: &T) ~by = s\n\nlet f x = show ~by:x &x\n",
    ] {
        let without = source.replace("show &x", "show x").replace("~by:x &x", "~by:x x");
        assert_eq!(format(source), without);
        assert_eq!(format(&without), without);
    }
}

/// A read-only borrow is not written at the call of a function of this file:
/// a written `&` on an argument is removed, `&mut` is always written, and a
/// `&` that is not an argument keeps its spelling.
#[test]
fn read_only_argument_borrows_are_removed() {
    let becomes = |bad: &str, canonical: &str| {
        let own = "let f a b = a\nlet report a b = a\nlet serve (a: &Order) = a\n\n";
        assert_eq!(format(&format!("{own}{bad}")), format!("{own}{canonical}"));
        assert_eq!(format(&format!("{own}{canonical}")), format!("{own}{canonical}"));
    };

    becomes("report &order carrier\n", "report order carrier\n");
    // The gap is consumed, never a double space.
    becomes("report & order carrier\n", "report order carrier\n");

    // `&mut` is always written — at the call and in any position.
    becomes("report &mut order 10\n", "report &mut order 10\n");
    becomes("report(&mut order, 10)\n", "report &mut order 10\n");

    // A parenthesised call: call_spacing juxtaposes first, then the `&`
    // goes.
    becomes("f(&x, y)\n", "f x y\n");
    becomes("f(a, &b)\n", "f a b\n");

    // A parenthesised argument: the `&` goes, then the parentheses
    // around the atom go — `serve order`.
    becomes("serve (&order)\n", "serve order\n");

    // A comment in the gap between `&` and the operand keeps its bytes
    // (the rewrite would eat it); only the `&` token goes. The gap holds
    // a line break too, which also keeps its bytes.
    becomes("serve & // why\n  order\n", "serve // why\n  order\n");

    // A method keeps its `&`: only the types say whose method it is.
    becomes("carrier.label_for(&order)\n", "carrier.label_for &order\n");

    // Kept: a `&` that is not an argument — a binding's value, a
    // `&self` receiver and a `for` collection — keeps its spelling.
    let value = "let y = &x\n";
    assert_eq!(format(value), value);
    let receiver = "let total &self =\n  x\n";
    assert_eq!(format(receiver), receiver);
    let for_place = "for mut item in orders\n  log item\n";
    assert_eq!(format(for_place), for_place);

    // A `match` scrutinee inside an argument loses its `&` the same way
    // as the bare `match &x` case (match_borrow_removal owns that one);
    // call_spacing juxtaposes the call first, parens included.
    let match_arg = "f(match &x with\n  .A -> 1\n)\n";
    assert_eq!(format(match_arg), "f (match x with\n  .A -> 1)\n");
    assert_eq!(format("f (match x with\n  .A -> 1)\n"), "f (match x with\n  .A -> 1)\n");
}

/// `Status::Pending` becomes `.Pending` wherever
/// that resolves. The guard is file-local: the enum must be
/// declared in the same file, carry the variant, and be the only enum
/// in the file carrying it.
#[test]
fn variant_paths_become_dot_variants() {
    let decl = "enum Status\n  | Pending\n  | Shipped Time\n";

    // The plain case: `.Pending` resolves to the one enum in scope.
    let bad = format!("{decl}\nlet fallback = Status::Pending\n");
    let canonical = format!("{decl}\nlet fallback = .Pending\n");
    assert_eq!(format(&bad), canonical);
    assert_eq!(format(&canonical), canonical); // stable

    // The spaced `::` spelling: the gap is consumed, never a double
    // space before the dot.
    let spaced = format!("{decl}\nlet fallback = Status :: Pending\n");
    assert_eq!(format(&spaced), canonical);

    // A field assignment keeps the canonical `.Pending` (the
    // field's type decides, and there is no need to write the enum).
    let assign = format!("{decl}\norder.status = Status::Pending\n");
    assert_eq!(format(&assign), format!("{decl}\norder.status = .Pending\n"));

    // Kept: two enums in the file declare the variant — `.Queued`
    // would error naming both, so the path picks one (the
    // matching.nz shape).
    let two = "enum Job\n  | Queued\nenum Ticket\n  | Queued\nlet state = Job.Queued\n";
    assert_eq!(format(two), two);

    // Kept: no enum in the file declares the variant — `.V` would not
    // resolve, and the path is the only spelling.
    let undeclared = "let state = Job.Queued\n";
    assert_eq!(format(undeclared), undeclared);

    // Kept: a qualified path and a member chain keep their spelling
    // (the guard wants exactly the three tokens `E`, `::`, `V`).
    let qualified = format!("{decl}\nlet x = order.Status.Pending\n");
    assert_eq!(format(&qualified), qualified);
    let chained = format!("{decl}\nlet n = Status.Pending.len\n");
    assert_eq!(format(&chained), chained);

    // Kept: `Self::Pending` — `Self` names the impl's type, not a
    // declared enum.
    let self_path = format!("{decl}\nimpl Status\n  let go &self = Self.Pending\n");
    assert_eq!(format(&self_path), self_path);

    // Kept: a comment in the gap keeps its bytes (the rewrite would
    // eat it). A block comment cannot show this — `/* … */` splits
    // under `format` — so this uses a
    // line comment: the parser's `::` loop runs over tokens, so the
    // path stays whole across the comment and the newline.
    let commented = format!("{decl}\nlet fallback = Status // why\n  :: Pending\n");
    // The rewrite keeps its bytes, and `dot_colon_spacing` still
    // touches the `::` to what follows.
    let commented_canonical = format!("{decl}\nlet fallback = Status // why\n  .Pending\n");
    assert_eq!(format(&commented), commented_canonical);
    assert_eq!(format(&commented_canonical), commented_canonical);

    // Kept: a `use`-imported enum — the file cannot see its variants,
    // so uniqueness is unknown.
    let imported = "use crate.order.Status\nlet fallback = Status.Pending\n";
    assert_eq!(format(imported), imported);

    // Kept: a type parameter's constant (`T::IS_COPY`) is not a
    // variant of any declared enum. The `if` joins to one line
    // too — that is `statement_if_lines`, not this pass.
    let tconst = "if T::IS_COPY then\n  x\n";
    assert_eq!(format(tconst), "if T.IS_COPY then x\n");
    assert_eq!(format("if T.IS_COPY then x\n"), "if T.IS_COPY then x\n");
}

/// `Box::new` around a recursive enum's payload is removed —
/// the allocation is written once, in the enum.
#[test]
fn box_new_around_recursive_payload_is_removed() {
    let decl = "enum Expr\n  | Num i64\n  | Add Box<Expr> Box<Expr>\n";

    // A payload value in parens: the `Box::new` goes and the parens
    // stay — `.Num 1` is a call (Variant + Arg), not an atom.
    let bad = format!("{decl}\nlet x = Box::new (.Num 1)\n");
    let canonical = format!("{decl}\nlet x = (.Num 1)\n");
    assert_eq!(format(&bad), canonical);
    assert_eq!(format(&canonical), canonical); // stable

    // A juxtaposed payload: the whole `Box::new` goes away.
    let bad = format!("{decl}\nlet y = Box::new build\n");
    let canonical = format!("{decl}\nlet y = build\n");
    assert_eq!(format(&bad), canonical);
    assert_eq!(format(&canonical), canonical); // stable

    // A touching call is juxtaposed by `call_spacing` first, then the
    // `Box::new` is removed.
    let touching = format!("{decl}\nlet z = Box::new(5)\n");
    assert_eq!(format(&touching), format!("{decl}\nlet z = 5\n"));

    // Parens around an atom go afterwards: `Box::new (5)` →
    // `(5)` → `5`.
    let atom = format!("{decl}\nlet w = Box::new (5)\n");
    assert_eq!(format(&atom), format!("{decl}\nlet w = 5\n"));

    // Kept: the file declares no recursive enum — `Box::new` is a std
    // allocation there (only enum payloads lose it).
    let plain = "let n = Box.new 5\n";
    assert_eq!(format(plain), plain);

    // Kept: an enum whose payload is `Box` of *another* type is not
    // recursive (the guard wants the enum's own name inside the
    // `Box<…>`).
    let other = "enum Tree\n  | Leaf\n  | Node Vector<Box<Expr>>\nlet t = Box.new 5\n";
    assert_eq!(format(other), other);

    // A comment in the gap stays.
    let block_comment = format!("{decl}\nlet c = Box::new /* keep */ (.Num 1)\n");
    let block_canonical = format!("{decl}\nlet c = /* keep */ (.Num 1)\n");
    assert_eq!(format(&block_comment), block_canonical);
    assert_eq!(format(&block_canonical), block_canonical); // stable
                                                           // A line comment in the gap: the deeper line is still the argument,
                                                           // and the comment stays.
    let line_commented = format!("{decl}\nlet c = Box::new // why\n  (.Num 1)\n");
    let line_canonical = format!("{decl}\nlet c = // why\n  (.Num 1)\n");
    assert_eq!(format(&line_commented), line_canonical);
    assert_eq!(format(&line_canonical), line_canonical); // stable
}

/// A `.into()` on a binding whose annotation names the target becomes
/// `Target::from x` (conversions name their target, and the type
/// goes on the binding — the annotation is the only place the formatter
/// can see it).
#[test]
fn into_calls_become_target_from() {
    // A statement binding: the annotation is the target.
    let bad = "let x: String = y.into()\n";
    let canonical = "let x: String = String.from y\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // A lower-case primitive target (`u32::from initial`: the
    // conversion names its target).
    let bad = "let code: u32 = initial.into()\n";
    let canonical = "let code: u32 = u32.from initial\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // `mut` bindings and an operand chain (the insert goes before the
    // operand's first token).
    let bad = "let mut name: String = self.raw.into()\n";
    let canonical = "let mut name: String = String.from self.raw\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A definition's return annotation and a `const` item carry the
    // target the same way. The definition's result annotation keeps its
    // ` : ` spacing.
    let bad = "let f x: String = y.into()\nconst X: String = z.into()\n";
    let canonical = "let f x : String = String.from y\nconst X: String = String.from z\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // An impl binding.
    let impl_bad = "impl Order\n  let name &self: String = self.raw.into()\n";
    let impl_canonical = "impl Order\n  let name &self : String = String.from self.raw\n";
    assert_eq!(format(impl_bad), impl_canonical);
    assert_eq!(format(impl_canonical), impl_canonical);

    // The juxtaposed spaced form (`y.into ()` is `y.into` plus an
    // empty `Arg` sibling; `call_spacing` leaves it alone). A spaced
    // dot is not a member any more: `f .into` passes `.into`.
    let spaced = "let x: String = y.into ()\n";
    assert_eq!(format(spaced), "let x: String = String.from y\n");

    // The rewrite composes with the other canonicalisation passes: the
    // result stays the binding's value in a binop.
    let binop = "let x: String = y.into() + 1\n";
    assert_eq!(format(binop), "let x: String = String.from y + 1\n");
    let block = "let f x =\n  let a: String = y.into()\n  Ok a\n";
    assert_eq!(format(block), "let f x =\n  let a: String = String.from y\n  Ok a\n");

    // Kept: no annotation (the target comes from inference, which the
    // formatter cannot see), a generics annotation (a `Generics` node
    // is not one token), an optional annotation (`String?` — two
    // tokens) and a call argument (the parameter type is in the
    // `.nzi`).
    let stays = "let x = y.into()\nlet a: Vector<u32> = b.into()\nlet c: Option<String> = d.into()\npush (e.into ())\n";
    let kept = "let x = y.into\nlet a: Vector<u32> = b.into\nlet c: String? = d.into\npush (e.into ())\n";
    assert_eq!(format(stays), kept);
    assert_eq!(format(kept), kept); // stable

    // A multi-line value (a Block) keeps its spelling.
    let multiline = "let x: String =\n  y.into\n";
    assert_eq!(format(multiline), multiline);

    // A comment keeps the author's spelling: inside the `()` or in the
    // operand→dot gap (the rewrite would eat it).
    let comment = "let x: String = y.into( # keep )\n";
    assert_eq!(format(comment), comment);
    let gap = "let x: String = y # keep\n.into\n";
    assert_eq!(format(gap), gap);

    // `.try_from()` has no non-canonical form, so it keeps its
    // spelling.
    let try_from = "let x: String = y.try_from\n";
    assert_eq!(format(try_from), try_from);
}

#[test]
fn rc_clones_become_shares() {
    // An annotation-bound name (`Rc`/`Arc` don't implement
    // `Clone`, so `.clone()` on one is the reference-count `.share()`).
    let bad = "let texture: Arc<Texture> = load ()\nlet r = texture.clone()\n";
    let canonical = "let texture: Arc<Texture> = load ()\nlet r = texture.share\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical); // stable

    // An `Rc::new` value (`let clicks = Rc::new (…)`).
    let bad = "let clicks = Rc::new (Cell::new 0)\nlet c = clicks.clone()\n";
    let canonical = "let clicks = Rc.new (Cell.new 0)\nlet c = clicks.share\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // A `mut` binding and an `Rc` annotation.
    let bad = "let mut tc: Rc<Cell> = make ()\nlet d = tc.clone()\n";
    let canonical = "let mut tc: Rc<Cell> = make ()\nlet d = tc.share\n";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);

    // The juxtaposed spaced form (`tc.clone ()` is `tc.clone`
    // plus an empty `Arg` sibling; `call_spacing` leaves it alone).
    let spaced = "let texture: Arc<Texture> = load ()\nlet r = texture.clone ()\n";
    let spaced_canonical = "let texture: Arc<Texture> = load ()\nlet r = texture.share ()\n";
    assert_eq!(format(spaced), spaced_canonical);
    assert_eq!(format(spaced_canonical), spaced_canonical);

    // Kept: a deep copy on another name (`pixels.clone()`), a
    // name the file does not bind to an `Rc`/`Arc`, and a file without
    // one at all — the fixtures' spellings.
    let stays = "let pixels_copy = pixels.clone()     // deep copy\nlet r = texture.clone()\n";
    let kept = "let pixels_copy = pixels.clone // deep copy\nlet r = texture.clone\n";
    assert_eq!(format(stays), kept);
    assert_eq!(format(kept), kept); // stable

    // Kept: a receiver chain or field — the formatter cannot see the
    // field's type.
    let chain = "let texture: Arc<Texture> = load ()\nlet r = self.texture.clone\n";
    assert_eq!(format(chain), chain);

    // Kept: a `.clone()` with an argument, and a comment inside the
    // `()` (the rewrite would eat it).
    let with_arg = "let texture: Arc<Texture> = load ()\nlet r = texture.clone 1\n";
    assert_eq!(format(with_arg), with_arg);
    let comment = "let texture: Arc<Texture> = load ()\nlet r = texture.clone( # keep )\n";
    assert_eq!(format(comment), comment);
}

/// A pass can make work for an earlier one: one call does all of it.
#[test]
fn formatting_twice_changes_nothing() {
    for source in ["( then f [ % else \n     val . \n", "f (&(&x))\n", "match && x with\n  | _ -> ()\n"] {
        let once = format(source);
        assert_eq!(format(&once), once);
    }
}

/// Each old spelling becomes the new one, which stays as it is.
fn assert_becomes(cases: &[(&str, &str)]) {
    for (old, new) in cases {
        assert_eq!(format(old), *new);
        assert_eq!(format(new), *new);
    }
}

/// Without it, they are functions that nothing calls.
#[test]
fn what_needs_its_parens_keeps_them() {
    assert_becomes(&[
        ("let a = text.split()\n", "let a = text.split ()\n"),
        ("let a = f(ages.get()).b\n", "let a = (f (ages.get ())).b\n"),
        ("let a = .Text()\n", "let a = .Text ()\n"),
        (
            "struct Clock\n  now: () -> u32\n\nlet a = clock.now()\n",
            "struct Clock\n  now: () -> u32\n\nlet a = clock.now ()\n",
        ),
        (
            "impl A\n  let add &self (a: u32) (b: u32) = a\n\nlet a = one.add()\n",
            "impl A\n  let add &self (a: u32) (b: u32) = a\n\nlet a = one.add ()\n",
        ),
        (
            "impl A\n  let add &self (a: u32) (b: u32) = a\n\nprint \"#{one.add()} #{ages.len()}\"\n",
            "impl A\n  let add &self (a: u32) (b: u32) = a\n\nprint \"#{one.add ()} #{ages.len}\"\n",
        ),
        // Another `get` of the library takes one.
        ("impl A\n  let get &self = 1\n\nlet a = one.get()\n", "impl A\n  let get &self = 1\n\nlet a = one.get ()\n"),
        // What they are isn't known here.
        ("let a = one.is_light()\n", "let a = one.is_light ()\n"),
        ("let a = Lamp.new()\n", "let a = Lamp.new ()\n"),
        ("let a = u32.isqrt()\n", "let a = u32.isqrt ()\n"),
        ("let a = xs.max()\n", "let a = xs.max ()\n"),
        ("xs.sort()\n", "xs.sort ()\n"),
        ("let a = one.at().b\n", "let a = (one.at ()).b\n"),
    ]);
}

/// The file says that they take none.
#[test]
fn own_functions_without_arguments_lose_their_parens() {
    let own = "struct Lamp\n  watts: u32\n  on: Switch\n\nimpl Lamp\n  let new () = Lamp { watts: 1 }\n  \
               let is_light &self = true\n  let moved self = self\n\n";

    for (old, new) in [
        ("one.is_light()", "one.is_light"),
        ("one.moved()", "one.moved"),
        ("one.watts()", "one.watts"),
        ("one.on()", "one.on ()"),
        ("Lamp.new()", "Lamp.new"),
        ("Other.new()", "Other.new ()"),
        // It lacks its Lamp.
        ("Lamp.is_light()", "Lamp.is_light ()"),
        ("\"#{one.is_light()}\"", "\"#{one.is_light}\""),
    ] {
        assert_becomes(&[(&format!("{own}let a = {old}\n"), &format!("{own}let a = {new}\n"))]);
    }
}

/// What a function gives can be a function, which the `()` calls.
#[test]
fn a_function_that_is_given_back_can_be_called() {
    let own = "struct Button\n  press: () -> u32\n\nimpl Button\n  let action &self = self.press\n  \
               let size &self : u32 = 3\n\nlet local () = fun () -> 1u32\n\n\
               let twice () = fun x -> x * 2\n\n";

    for (old, new) in [
        ("one.action()", "one.action ()"),
        ("one.size()", "one.size"),
        ("local()", "local ()"),
        ("twice()", "twice ()"),
        ("all.first.unwrap()", "all.first.unwrap ()"),
        ("all.len()", "all.len"),
    ] {
        assert_becomes(&[(&format!("{own}let a = {old}\n"), &format!("{own}let a = {new}\n"))]);
    }
}

#[test]
fn old_calls_keep_their_meaning() {
    assert_becomes(&[
        ("let a = g(a + b, h(2), -1)\n", "let a = g (a + b) (h 2) (-1)\n"),
        ("let a = g(~n: 3, ~m: a + 1)\n", "let a = g ~n:3 ~m:(a + 1)\n"),
        ("let a = g(P { x: h(1) }, [f(1)], (1, 2), &mut *q)\n", "let a = g P { x: h 1 } [f 1] (1, 2) &mut *q\n"),
        ("let a = g(move x.y(1), await z)\n", "let a = g (move x.y 1) (await z)\n"),
        ("let a = xs.get(0).unwrap_or(1)\n", "let a = (xs.get 0).unwrap_or 1\n"),
        ("let a = f(x)(y).z\n", "let a = ((f x) y).z\n"),
        ("let a = xs.first() + ys.get(1) * 2\n", "let a = xs.first + ys.get 1 * 2\n"),
        ("g x.y(1) z.len()\n", "g (x.y 1) z.len\n"),
        ("f(\n  a,\n  b.c(1),\n)\n", "f a (b.c 1)\n"),
        ("f(a /* why */, b)\n", "f(a /* why */, b)\n"),
        ("xs.each(fun x ->\n  print(x)\n)\n", "xs.each fun x ->\n  print x\n"),
        ("xs.each(fun x -> x) if yes\n", "xs.each (fun x -> x) if yes\n"),
        ("let a = xs\n  .iter()\n  .map(g).sum()\n  .max()\n", "let a = xs\n  .map g\n  .sum\n  .max ()\n"),
    ]);
}

/// Without its parentheses, the closure would take the block below as its own.
#[test]
fn a_closure_before_a_block_keeps_its_parentheses() {
    for head in ["for x in", "for x in y +", "while", "while let Some(x) ="] {
        let old = format!("{head} p.find(fun p -> p.\n    city)\n  print 1\n");
        let new = format!("{head} p.find (fun p -> p.\n    city)\n  print 1\n");
        assert_becomes(&[(&old, &new)]);
    }
}

/// Naming a function without arguments calls it.
#[test]
fn calls_without_arguments_have_no_parentheses() {
    assert_becomes(&[
        ("let a = Time::now()\n", "let a = Time.now\n"),
        ("let a = Time::now ()\n", "let a = Time.now\n"),
        ("let now () = 1\nlet a = now() + now ()\n", "let now () = 1\nlet a = now + now\n"),
        ("let a = callback()\n", "let a = callback ()\n"),
        ("let a = xs.collect::<Vector<_>>()\n", "let a = xs.collect<Vector<_>>\n"),
    ]);
}

/// A module starts with a capital letter; a number type doesn't.
#[test]
fn paths_have_dots() {
    assert_becomes(&[
        ("let a = fs::read path\n", "let a = Fs.read path\n"),
        ("mod MyModule\n\nlet a = my_module::go 1\n", "mod MyModule\n\nlet a = MyModule.go 1\n"),
        // A module in small letters and a crate keep their names.
        ("mod geometry\n\nlet a = geometry::area 2\n", "mod geometry\n\nlet a = geometry.area 2\n"),
        ("let a = Rust.serde_json::to_string x\n", "let a = Rust.serde_json.to_string x\n"),
        ("let a = serde_json::to_string x\n", "let a = serde_json.to_string x\n"),
        ("let a = u32::from x\n", "let a = u32.from x\n"),
        ("use std::io::Read\n", "use std.io.Read\n"),
    ]);
}

#[test]
fn mutable_loops_have_mut_on_the_name() {
    assert_becomes(&[
        ("for x in &mut xs\n  x += 1\n", "for mut x in xs\n  x += 1\n"),
        ("for x in xs.iter_mut()\n  *x += 1\n", "for mut x in xs\n  x += 1\n"),
        ("for (a, b) in &mut xs\n  a += b\n", "for (a, b) in &mut xs\n  a += b\n"),
    ]);
}

#[test]
fn returned_errors_become_fail() {
    assert_becomes(&[
        ("let f x =\n  return Err(.Bad x) if x == 1\n  Ok x\n", "let f x =\n  fail (.Bad x) if x == 1\n  Ok x\n"),
        ("let f x =\n  return Err x\n", "let f x =\n  fail x\n"),
        ("let f x =\n  return Error x\n", "let f x =\n  return Error x\n"),
    ]);
}

#[test]
fn derive_attributes_become_deriving() {
    assert_becomes(&[
        ("/// A.\n#[derive(Copy, Eq)]\nstruct A<T>\n  x: T\n", "/// A.\nstruct A<T> deriving Copy, Eq\n  x: T\n"),
        ("#[derive(Copy)]\n#[derive(Eq,)]\nenum A\n  | B\n", "enum A deriving Copy, Eq\n  | B\n"),
        ("#[repr(C)]\nstruct A\n  x: i32\n", "#[repr(C)]\nstruct A\n  x: i32\n"),
        // That's no list for `deriving`.
        ("#[derive((Eq))]\nstruct A\n  x: i32\n", "#[derive((Eq))]\nstruct A\n  x: i32\n"),
    ]);
}

/// What is in an attribute for a Rust derive is Rust, and `fmt` doesn't know that.
#[test]
fn attributes_stay_as_they_are() {
    let attribute =
        "#[arg(short='n', value_parser=clap::value_parser!(u16).range(1..), default_value_t={a::b(&1,2)+3})]";
    assert_eq!(
        format(&format!("struct A\n    {attribute}\n    x:u32\n")),
        format!("struct A\n  {attribute}\n  x: u32\n")
    );

    // The parser keeps nothing but tokens of a variant.
    let variant = format!("enum A\n  | B {{\n      {attribute}\n      x: u32,\n    }}\n");
    assert_eq!(format(&variant), variant);
}

/// After a call `Ok ()` stays: the call could have a result itself.
#[test]
fn a_needless_last_ok_goes() {
    let body = |last: &str| format!("let f xs : Result<(), E> =\n  for x in xs\n    try g x\n{last}");
    assert_eq!(format(&body("  Ok(())\n")), body(""));
    assert_eq!(format(&body("")), body(""));
    let cannot_fail = "let f xs : Result<(), E> =\n  for x in xs\n    x += 1\n  Ok ()\n";
    assert_eq!(format(cannot_fail), cannot_fail);
    let calls = "let f x : Result<(), E> =\n  g x\n  Ok ()\n";
    assert_eq!(format(calls), calls);
    let other = "let f xs : Result<i32, E> =\n  x = 1\n  Ok ()\n";
    assert_eq!(format(other), other);
}

/// A `dyn` is made from a borrow, so its `&` stays.
#[test]
fn a_dyn_keeps_its_borrow() {
    let source = "show (dyn &rect)\nlet shapes = [dyn &square, dyn &mut rect]\nshow (dyn &cart.items) (area rect)\n";
    assert_eq!(format(source), source);
    let own = "let area (r: &Rect) = r.w\nlet show (a: &dyn Shape) = a\n\n";
    let bad = format!("{own}show(dyn &rect)\nshow (dyn &cart.items) (area &rect)\n");
    assert_eq!(format(&bad), format!("{own}show (dyn &rect)\nshow (dyn &cart.items) (area rect)\n"));
}

/// A text over several lines moves with its block, and keeps what it says.
#[test]
fn texts_keep_their_lines() {
    let source =
        "\n\nlet main () =\n    let t = \"\n        one\n\n\n          two\n        \" |> .upper\n    print t\n\n\n";
    let canonical = "let main () =\n  let t = \"\n      one\n\n\n        two\n      \" |> .upper\n  print t\n";
    assert_eq!(format(source), canonical);
    assert_eq!(format(canonical), canonical);

    // Its lines can't move further left than the first column.
    let left = "let main () =\n    print \"a\n b\n  c\"\n";
    let canonical = "let main () =\n  print \"a\nb\n c\"\n";
    assert_eq!(format(left), canonical);
    assert_eq!(format(canonical), canonical);
}

/// `*` stays for a write through a raw pointer, which needs `unsafe`.
#[test]
fn a_write_through_a_pointer_keeps_its_star() {
    let source = "let f (p: *mut u32) =\n  // SAFETY: a test.\n  unsafe\n    *p = 0\n    *p += 1\n";
    assert_eq!(format(source), source);
}

/// Only a plain closure can become an operator.
#[test]
fn a_move_closure_stays_a_closure() {
    let source = "let f x = g (move fun a b -> a + b)\n";
    assert_eq!(format(source), source);
    assert_eq!(format("let f x = g (fun a b -> a + b)\n"), "let f x = g (+)\n");
}

/// `assert` takes a whole expression.
#[test]
fn assert_loses_the_parentheses_around_all_of_it() {
    assert_becomes(&[
        ("assert (a == b)\n", "assert a == b\n"),
        ("assert(a == b)\n", "assert a == b\n"),
        ("assert(a) == b\n", "assert a == b\n"),
        ("assert(a, b) == c\n", "assert (a, b) == c\n"),
        ("assert ((a == b)) // why\n", "assert a == b // why\n"),
        ("assert (!done)\n", "assert !done\n"),
        ("assert (f(x) == 1)\n", "assert f x == 1\n"),
        ("assert f(x) == 1\n", "assert f x == 1\n"),
        ("assert (xs |> sorted)\n", "assert xs |> sorted\n"),
        ("assert (xs.all (_ > 0))\n", "assert xs.all (_ > 0)\n"),
        ("g (fun x -> assert (x > 0))\n", "g (fun x -> assert x > 0)\n"),
    ]);
}

#[test]
fn assert_keeps_the_parentheses_that_it_needs() {
    for source in [
        "assert (a + b) * c == d\n",
        "assert (a == b) && (c == d)\n",
        "assert (a, b) == (c, d)\n",
        "assert ()\n",
        "assert (_ > 0)\n",
        "assert (- a < 0)\n",
        "assert (f x).is_some\n",
        "assert (a\n  == b)\n",
        "assert (a == // why\n  b)\n",
        "if c then assert (try ok x) else skip\n",
    ] {
        assert_eq!(format(source), source);
    }
}

#[test]
fn the_first_line_of_a_script_stays_as_it_is() {
    for first in ["#!/usr/bin/env -S nozomi run", "#!  /opt/my tools/nozomi  run,-x=a::b  ", "#!", "#!/bin/x // y"] {
        assert_eq!(format(first), first);

        for rest in ["let a = 1\n", "\nlet a = 1\n", "/// A doc.\nlet a = 1\n", "// A comment.\nlet a = 1\n"] {
            let source = format!("{first}\n{rest}");
            assert_eq!(format(&source), source);
        }

        assert_eq!(format(&format!("{first}\n\n\n\nlet a=1")), format!("{first}\n\nlet a = 1"));
    }
}

/// `function` has no name for its value, so an arm can't use one.
#[test]
fn a_closure_whose_arms_use_its_parameter_stays() {
    for arms in [
        "x -> match x with\n    | _ -> x.len\n",
        "x -> match x with\n    | 1 when x > 0 -> 2\n    | _ -> 3\n",
        "x -> match x with\n    | _ -> \"#{x}\"\n",
        "x -> match x with\n    | _ -> 0..x\n",
        "x -> match x with\n    | \"x\" -> x\n    | _ -> \"\"\n",
        "x -> match x with\n    | Some x -> x\n    | None -> f x\n",
        "x -> match x with\n    | P { x: y } -> x.y\n",
        "(a, b) -> match (a, b) with\n    | (c, _) -> b + c\n",
    ] {
        let source = format!("let f xs =\n  xs.map fun {arms}");
        assert_eq!(format(&source), source);
    }

    for arms in [
        "    | Some x -> x + 1\n    | None -> 0\n",
        "    | P { x: x } -> x\n",
        "    | P -> p.x + max\n",
        "    | y when y > 1 -> \"max\"\n",
    ] {
        let source = format!("let f xs =\n  xs.map fun x -> match x with\n{arms}");
        assert_eq!(format(&source), format!("let f xs =\n  xs.map function\n{arms}"));
    }
}

/// What the formatter writes for an operator has to be a value.
#[test]
fn every_operator_can_be_a_value() {
    let all = "|| && == != < <= > >= ^ |> << <<% >> + - +% -% * / % *%";

    for op in all.split(' ') {
        let formatted = format(&format!("let f = fun a b -> a {op} b\n"));
        assert_eq!(formatted, format!("let f = ({op})\n"));
        assert!(crate::parser::parse_file(&formatted).1.is_empty(), "{formatted}");
        assert_eq!(format(&formatted), formatted);
    }
}

/// `_.len` alone is no closure.
#[test]
fn the_parentheses_around_a_hole_stay() {
    for source in ["let f xs = xs.map (_.len)\n", "let f xs = xs.map (_[0])\n", "let f xs = xs.map (g[_])\n"] {
        assert_eq!(format(source), source);
    }

    assert_eq!(format("let f xs = xs.map(_.len)\n"), "let f xs = xs.map (_.len)\n");
}

/// Words that were spelled differently before are names too.
#[test]
fn names_like_old_spellings_stay() {
    for source in [
        "let unless c = !c\nlet main () =\n  print (unless true)\n",
        "let f x unless = if unless then x else 0\n",
        "let main () =\n  let unless = 3\n  print (unless + 1)\n",
        "let f where y: u8 = where + y\n",
        "let main () =\n  let total = f where x\n",
        "let go () = 1\nlet call (go: () -> u8) = go ()\n",
        "let go () = 1\nlet main () =\n  let go = fun () -> 2\n  print (go ())\n",
    ] {
        assert_eq!(format(source), source.replace("y: u8", "y : u8"));
    }
}

#[test]
fn digits_after_an_underscore_stay() {
    let source = "let a = 0xdead_beef\nlet b = 0x_ff\nlet c = 0b1010_1010\n";
    assert_eq!(format(source), source);
}

/// In `A -> B?`, the `?` is only for the `B`.
#[test]
fn an_optional_function_has_parentheses() {
    assert_becomes(&[
        ("type F = Option<u8 -> u8>\n", "type F = (u8 -> u8)?\n"),
        ("type F = Vector<Option<() -> u8>>\n", "type F = Vector<(() -> u8)?>\n"),
        ("type F = Option<Vector<u8 -> u8>>\n", "type F = Vector<u8 -> u8>?\n"),
        ("type F = &Option<u8 -> u8>\n", "type F = &Option<u8 -> u8>\n"),
    ]);
}

#[test]
fn new_literals_and_labels_in_holes_stay() {
    let source = "let a = [1e-5, 1e+5, 1_000e3]\nlet b = [0o17]\nlet c = ['\\u{41}', '\\u{10FFFF}']\nlet d = \"#{f ~a:b:>5} #{f ~a:x}\"\n";
    assert_eq!(format(source), source);
}

/// The code in a text has the same form as elsewhere.
#[test]
fn the_code_in_a_text_has_one_form() {
    let text = |code: &str| format!("let a = \"é #{{{code}}} b\"\n");

    for (old, new) in [
        ("total(items)", "total items"),
        ("f(1,2):>5", "f 1 2:>5"),
        (" a+b ", "a + b"),
        ("f (&mut n)", "f &mut n"),
        ("xs.map(fun x->x+1):?", "xs.map (fun x -> x + 1):?"),
        ("f \"#{g(1)}\"", "f \"#{g 1}\""),
        ("f ~a:b:>5", "f ~a:b:>5"),
        ("{ p with x: 1 }.x", "{ p with x: 1 }.x"),
        ("a +", "a +"),
    ] {
        assert_eq!(format(&text(old)), text(new));
        assert_eq!(format(&text(new)), text(new));
    }

    assert_becomes(&[
        ("let a = \"\n  #{f(1)}\n    and \\#{f(1)}\n\"\n", "let a = \"\n  #{f 1}\n    and \\#{f(1)}\n\"\n"),
        ("let a = sql\"id = #{f(1)}\"\n", "let a = sql\"id = #{f 1}\"\n"),
        ("let a = r\"#{f(1)}\"\n", "let a = r\"#{f(1)}\"\n"),
        ("#[doc = \"#{f(1)}\"]\nstruct A\n  x: i64\n", "#[doc = \"#{f(1)}\"]\nstruct A\n  x: i64\n"),
    ]);
}

/// A `{` touches the parenthesis around its pattern, and what touches a `}`
/// stays: `{ … } .a` is another program.
#[test]
fn braces_beside_parentheses_and_fields() {
    for source in [
        "let g ({ a }: P) = a\n",
        "let j (({ a }, b): (P, u8)) = a\n",
        "let k = fun ({ a }: P) -> a\n",
        "let n = { p with a: 1 }.a\n",
        "let m = { p with a: v }[0]\n",
    ] {
        assert_eq!(format(source), source);
    }

    assert_eq!(format("let g ( { a } : P) = a\n"), "let g ({ a }: P) = a\n");
}

/// Without the space, `fail"x"` is a text with a tag, as `sql"x"` is.
#[test]
fn a_text_doesnt_touch_the_word_before_it() {
    assert_becomes(&[
        ("let f x =\n  let Some y = x else fail(\"no\")\n  y\n", "let f x =\n  let Some y = x else fail \"no\"\n  y\n"),
        ("let f x =\n  if x then return(\"a\")\n  \"b\"\n", "let f x =\n  if x then return \"a\"\n  \"b\"\n"),
        ("let f x =\n  fail( 'c' )\n", "let f x =\n  fail 'c'\n"),
    ]);
}

#[test]
fn a_use_line_has_one_form() {
    assert_becomes(&[
        ("use   Crate.Shapes . { a,b , c }\n", "use Crate.Shapes.{a, b, c}\n"),
        ("use Crate.Shapes.{ a, b, }\n", "use Crate.Shapes.{a, b}\n"),
        ("use Crate.Shapes.{\n    a,\n  b\n}\n", "use Crate.Shapes.{a, b}\n"),
        ("use Crate.Shapes.{ a, }\n", "use Crate.Shapes.a\n"),
        ("use Crate.Shapes. *\n", "use Crate.Shapes.*\n"),
        (
            "use Crate.Shapes.{first_long_name, second_long_name, third_long_name, fourth_long_name}\n",
            "use Crate.Shapes.{\n  first_long_name,\n  second_long_name,\n  third_long_name,\n  fourth_long_name,\n}\n",
        ),
    ]);

    let source = "use Crate.Shapes.{\n  a, // the first\n  b,\n}\n";
    assert_eq!(format(source), source);
}

#[test]
fn formatting_preserves_optional_types() {
    use crate::ast::{Stmt, Type};

    // The parser keeps the two spellings of Option apart.
    fn normalize(t: &mut Type) {
        match t {
            Type::Path { segments, args } if segments == &["Option"] => {
                let mut inner = args.pop().unwrap();
                normalize(&mut inner);
                *t = Type::Option(Box::new(inner));
            }
            Type::Path { args, .. } | Type::Tuple(args) => args.iter_mut().for_each(normalize),
            Type::Ref { inner, .. } | Type::Ptr { inner, .. } | Type::Slice(inner) | Type::Option(inner) => {
                normalize(inner)
            }
            Type::Fn { params, ret } => {
                params.iter_mut().for_each(normalize);
                normalize(ret);
            }
            _ => {}
        }
    }

    fn parameter(source: &str) -> String {
        let (mut file, errors) = crate::parser::parse_file(source);
        assert!(errors.is_empty(), "{source}: {errors:?}");
        let ty = match &mut file.items[0] {
            Stmt::Fns { fns, .. } => fns[0].params[0].ty.as_mut().unwrap(),
            Stmt::Val(val) => &mut val.params[0].ty,
            _ => unreachable!(),
        };
        normalize(ty);
        format!("{ty:?}")
    }

    for ty in [
        "&mut Option<u32>",
        "&'a mut Option<u32>",
        "&Option<u32>",
        "Option<&mut u32>",
        "Option<async u32>",
        "Option<u8 -> Option<u32>>",
        "Option<Option<async u32>>",
        "&Option<Option<u8>>",
        "(Option<u8>, &mut Option<u32>)",
        "Vector<&Option<u32>>",
        "[Option<&Option<u8>>]",
        "Vector<*const Option<u8>>",
        "*mut Option<u32>",
        "Option<(u8, u32)>",
    ] {
        for source in [format!("let f (x: {ty}) = x\n"), format!("val f : {ty} -> ()\n")] {
            let after = format(&source);
            assert_eq!(parameter(&source), parameter(&after), "{source} became {after}");
            assert_eq!(format(&after), after);
        }
    }
}

/// `f (&x)` and `f &x` are the same call, so there is one way to write it.
#[test]
fn a_borrow_is_an_argument_without_parentheses() {
    let bad = "\
let main () =
  swap (&mut left) (&mut names[0])
  fill (&mut both.left) 1
  let some = Some (&words[2])
  let all = [Some (&left), Some &right]
  draw page (&mut [1, 2]) ~on:(&mut pixels)
  xs.push_all (&(rest xs))
  print (&left).len
  print (&mut left)[0]
  print ((&left), 1)
  keep (-left) (!done) (*right)
  left |> each (&mut right)
";
    let canonical = "\
let main () =
  swap &mut left &mut names[0]
  fill &mut both.left 1
  let some = Some &words[2]
  let all = [Some &left, Some &right]
  draw page &mut [1, 2] ~on:&mut pixels
  xs.push_all &(rest xs)
  print (&left).len
  print (&mut left)[0]
  print ((&left), 1)
  keep (-left) (!done) (*right)
  left |> each &mut right
";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);
}

/// `&*x` is one argument, like `&x`, and only the types say if it needs its `&*`.
#[test]
fn a_borrow_of_what_a_value_leads_to_is_one_argument() {
    let bad = "\
let width (text: &String) (more: usize) = text.len + more

let main () =
  width (&*title) 1
  fill (&mut *lines) (&*book.title)
  width &*title 1
  width (*title) 1
  width (&*(title_of 3)) 1
  print (&*title).len
";
    let canonical = "\
let width (text: &String) (more: usize) = text.len + more

let main () =
  width &*title 1
  fill &mut *lines &*book.title
  width &*title 1
  width (*title) 1
  width &*(title_of 3) 1
  print (&*title).len
";
    assert_eq!(format(bad), canonical);
    assert_eq!(format(canonical), canonical);
}

#[test]
fn the_rest_of_a_list_pattern() {
    let source =
        "let f xs =\n  match xs with\n    | [x,..rest ,y]->rest\n    | [..start , _] -> start\n    | _ -> xs\n";
    let after =
        "let f xs =\n  match xs with\n    | [x, ..rest, y] -> rest\n    | [..start, _] -> start\n    | _ -> xs\n";
    assert_eq!(format(source), after);
    assert_eq!(format(after), after);
}

/// Each program, and what `fmt` makes of it.
fn becomes(all: &[(&str, &str)]) {
    for (source, after) in all {
        assert_eq!(format(source), *after, "{source}");
        assert_eq!(format(after), *after, "again");
    }
}

#[test]
fn what_is_taken_out_leaves_its_comments_and_a_space() {
    let kept = [
        "let /* a */ _ = queue.pop\n",
        "for x in &mut /* a */ xs\n  x += 1\n",
        "use Crate.Shop.{/* a */ open}\n",
        "let f (x: &mut u32) =\n  * /* a */ x += 1\n",
        "for x in xs.iter(/* a */)\n  print x\n",
        "for x in xs.into_iter(/* a */)\n  print x\n",
        "let n = xs.iter(/* a */).count\n",
    ];
    becomes(&kept.map(|source| (source, source)));
    becomes(&[("let f () =\n  await(x)\n  fail(why)\n", "let f () =\n  await x\n  fail why\n")]);
}

/// What takes one value can take a tuple, and `f a b` would be two values.
#[test]
fn a_tuple_for_one_parameter_stays_a_tuple() {
    becomes(&[
        (
            "let pair (p: (u32, u32)) = p.0\nlet n = pair(1, 2)\n",
            "let pair (p: (u32, u32)) = p.0\nlet n = pair (1, 2)\n",
        ),
        ("let g = fun (_, y) -> y\nlet n = g(1, 2)\n", "let g = fun (_, y) -> y\nlet n = g (1, 2)\n"),
        ("let f (g: (u32, u32) -> u32) = g(1, 2)\n", "let f (g: (u32, u32) -> u32) = g (1, 2)\n"),
        ("enum A\n  | Two (u32, u32)\n\nlet a = A.Two(1, 2)\n", "enum A\n  | Two (u32, u32)\n\nlet a = A.Two (1, 2)\n"),
        (
            "let f () =\n  pairs.push(1, 2)\n  print Some(1, 2)\n",
            "let f () =\n  pairs.push (1, 2)\n  print (Some (1, 2))\n",
        ),
        ("let a = Arc.new(1, 2)\nlet p = Point.new(1, 2)\n", "let a = Arc.new (1, 2)\nlet p = Point.new 1 2\n"),
        (
            "let two (a: u32) (b: u32) = a + b\nlet n = two(1, 2)\n",
            "let two (a: u32) (b: u32) = a + b\nlet n = two 1 2\n",
        ),
    ]);
}

#[test]
fn a_call_with_brackets_stays_one_argument() {
    becomes(&[
        ("let main () =\n  print (twice answer(0))\n", "let main () =\n  print (twice (answer 0))\n"),
        (
            "let g = Gauge.default\n  .label \"a\"\n  .style(1, 2)\n",
            "let g = Gauge.default\n  .label \"a\"\n  .style 1 2\n",
        ),
        (
            "let a = longest(fun own -> if own.\nis_empty then 1 else 2)\n",
            "let a = longest (fun own -> if own.\nis_empty then 1 else 2)\n",
        ),
        ("let f () =\n  add(&\n  mut x)\n", "let f () =\n  add (&\n  mut x)\n"),
    ]);
}

/// They hold it together, or keep a comment.
#[test]
fn brackets_over_several_lines_stay() {
    let kept = [
        "let f () =\n  let n = (\n    5) * 2\n  n\n",
        "let n = (/* a */ x)\n",
        "let width (t: &String) (n: u32) = n\nlet n = width & /* a */ *title 3\n",
    ];
    becomes(&kept.map(|source| (source, source)));
}

#[test]
fn nothing_is_between_a_bracket_and_what_is_in_it() {
    becomes(&[
        ("let a = [ 1, 2 ]\nlet b = ( 1, 2 )\nlet c = [ ]\n", "let a = [1, 2]\nlet b = (1, 2)\nlet c = []\n"),
        ("let a = xs[ 1 ]\nlet f ( x: u32 ) = g ( )\n", "let a = xs[1]\nlet f (x: u32) = g ()\n"),
        ("let a = [\n  1,\n  2\n]\n", "let a = [\n  1,\n  2\n]\n"),
        ("let a = [ /* one */ 1 ]\n", "let a = [ /* one */ 1]\n"),
    ]);
}

/// In the column of the arms it would belong to the last one.
#[test]
fn a_chain_goes_on_left_of_the_arms_in_it() {
    becomes(&[(
        "let first shapes =\n  shapes.map function\n      | .Dot p -> p.x\n      | .Line a _ -> a.x\n    .first\n",
        "let first shapes =\n  shapes.map function\n    | .Dot p -> p.x\n    | .Line a _ -> a.x\n  .first\n",
    )]);
}

/// `f 0 - 200 100` would hide what was meant.
#[test]
fn a_sign_before_an_argument_stays_with_its_number() {
    let kept = ["let n = f 0 -200 100\n", "let n = f -1 b\n"];
    becomes(&kept.map(|source| (source, source)));
    becomes(&[("let n = f a -1\nlet m = a -b\n", "let n = f a - 1\nlet m = a - b\n")]);
}

#[test]
fn a_product_with_a_dereference_keeps_its_space() {
    assert_eq!(format("let square x = x*  *x\n"), "let square x = x * *x\n");
    // No `x * *x`, which would be another program.
    assert_eq!(format("let square x = x**x\n"), "let square x = x**x\n");
}
