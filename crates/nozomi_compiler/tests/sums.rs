//! A loop that only adds to one number does that in blocks, see `ranges/sums.rs`. It has to give
//! the same sum, or stop with the same error at the same place, as the interpreter does, which
//! adds one by one.

use nozomi_compiler::build::{build, to_rust, BuildError};
use nozomi_compiler::check::check_file_facts;
use nozomi_compiler::eval::{run_checked, Output};
use nozomi_compiler::link::{link, Linked};
use std::process::Command;

/// `ones 700` has more than two blocks, and an end that isn't a whole one.
const SHARED: &str = "
struct Order
  price: i64
  count: u32

let ones (count: usize) : Vector<i64> = Vector.filled count 1
let small (count: usize) : Vector<i32> = Vector.filled count 1
let sizes (count: usize) : Vector<u64> = Vector.filled count 1
let said (x: i64) =
  print \"added #{x}\"
  x
";

const OVERFLOW: &str = "integer overflow in `+`";

/// A sum that goes in blocks, and what it prints or the start of its error. `one` is 1, which the
/// compiler doesn't know.
const IN_BLOCKS: &[(&str, &str, &str)] = &[
    (
        "a Vector",
        "let xs = ones 700
let mut sum: i64 = 5
for x in xs
  sum += x
print sum",
        "705",
    ),
    (
        "an index",
        "let xs = ones 700
let mut sum: i64 = 0
for i in 0..xs.len
  sum += xs[i]
print sum",
        "700",
    ),
    (
        "no items",
        "let xs = ones (one - 1)
let mut sum: i64 = 5
for x in xs
  sum += x
print sum",
        "5",
    ),
    (
        "one block, and one more item",
        "let mut sum: i64 = 0
for x in ones 256
  sum += x
let xs = ones 257
for x in xs
  sum += x
print sum",
        "513",
    ),
    (
        "too large in the middle, and back at the end of the block",
        "let mut xs = ones 700
xs[300] = i64.MAX
xs[301] = i64.MIN
let mut sum: i64 = 0
for x in xs
  sum += x
print sum",
        OVERFLOW,
    ),
    (
        "too small in the middle, and back at the end of the block",
        "let mut xs = ones 700
xs[300] = i64.MIN
xs[301] = i64.MIN
xs[302] = i64.MAX
xs[303] = i64.MAX
let mut sum: i64 = 0
for x in xs
  sum += x
print sum",
        OVERFLOW,
    ),
    (
        "large numbers that never get too large",
        "let mut xs = ones 700
xs[300] = i64.MIN
xs[301] = i64.MAX
xs[302] = i64.MAX - 700
xs[303] = i64.MIN + 1
let mut sum: i64 = 0
for x in xs
  sum += x
print sum",
        "-5",
    ),
    (
        "up to the largest number",
        "let xs = ones 700
let mut sum = i64.MAX - 700
for x in xs
  sum += x
print (sum == i64.MAX)",
        "true",
    ),
    (
        "one more than the largest number",
        "let xs = ones 700
let mut sum = i64.MAX - 699
for x in xs
  sum += x
print sum",
        OVERFLOW,
    ),
    (
        "down to the smallest number",
        "let xs: Vector<i64> = Vector.filled 700 (0 - i64.truncate_from one)
let mut sum = i64.MIN + 700
for x in xs
  sum += x
print (sum == i64.MIN)",
        "true",
    ),
    (
        "one less than the smallest number",
        "let xs: Vector<i64> = Vector.filled 700 (0 - i64.truncate_from one)
let mut sum = i64.MIN + 699
for x in xs
  sum += x
print sum",
        OVERFLOW,
    ),
    (
        "one more than the largest `u64`",
        "let xs = sizes 700
let mut sum = u64.MAX - 699
for x in xs
  sum += x
print sum",
        OVERFLOW,
    ),
    (
        "a `u64` of the largest size",
        "let mut xs = sizes 700
xs[0] = u64.MAX - 699
let mut sum: u64 = 0
for x in xs
  sum += x
print (sum == u64.MAX)",
        "true",
    ),
    (
        "`i32` numbers in an `i32`",
        "let mut xs = small 700
xs[500] = 2147483647
let mut sum: i32 = 0
for x in xs
  sum += x
print sum",
        OVERFLOW,
    ),
    (
        "`i32` numbers in an `i64`",
        "let mut xs = small 700
xs[500] = 2147483647
xs[501] = 2147483647
let mut sum: i64 = 0
for x in xs
  sum += i64.from x
print sum",
        "4294967992",
    ),
    (
        "`i32` numbers in an `i64` without room",
        "let xs = small 700
let mut sum = i64.MAX - 600
for x in xs
  sum += i64.from x
print sum",
        OVERFLOW,
    ),
    (
        "a product",
        "let mut xs = small 700
xs[600] = i32.MIN
let mut sum: i64 = 0
for x in xs
  sum += i64.from x * i64.from x
print sum",
        "4611686018427388603",
    ),
    (
        "a product without room",
        "let mut xs = small 700
xs[600] = i32.MIN
xs[601] = i32.MIN
let mut sum: i64 = 0
for x in xs
  sum += i64.from x * i64.from x
print sum",
        OVERFLOW,
    ),
    (
        "a count",
        "let xs = ones 700
let mut count: u32 = 0
for x in xs
  if x > 0 then count += 1
print count",
        "700",
    ),
    (
        "a count without room",
        "let xs = ones 700
let mut count = u32.MAX - 500
for x in xs
  if x > 0 then count += 1
print count",
        OVERFLOW,
    ),
    (
        "a name in the loop",
        "let xs = ones 700
let mut sum: i64 = 0
for x in xs
  let half = x / 2
  let all = half +% x
  sum += all
print sum",
        "700",
    ),
    (
        "a field",
        "let orders = [Order { price: 3, count: 1 }, Order { price: 4, count: 2 }]
let mut sum: i64 = 0
for order in orders
  if order.count > 1 then sum += order.price
print sum",
        "4",
    ),
    (
        "a range",
        "let mut sum: u64 = 0
let last = u64.from one * 1000
for i in 1..=last
  sum += i
print sum",
        "500500",
    ),
    (
        "a range that ends with the largest number",
        "let mut sum: i64 = 0
for i in (i32.MAX - 300)..=i32.MAX
  sum += i64.from i
print sum",
        "646392532597",
    ),
    (
        "a range of small numbers",
        "let mut sum: i64 = i64.truncate_from one
for i in i8.MIN..=i8.MAX
  sum += i64.from i
print sum",
        "-127",
    ),
    (
        "a range that ends before it starts",
        "let mut sum: i64 = 7
let last = i64.truncate_from one
for i in 5..=last
  sum += i
for i in 5..last
  sum += i
print sum",
        "7",
    ),
    (
        "a range without room",
        "let mut sum = i64.MAX - 1000
let last = i64.truncate_from one * 100
for i in 1..=last
  sum += i
print sum",
        OVERFLOW,
    ),
    (
        "`.sum`",
        "let mut xs = ones 700
print xs.iter.sum
xs[300] = i64.MAX
xs[301] = i64.MIN
print xs.iter.sum",
        OVERFLOW,
    ),
    (
        "`.sum` after steps",
        "let xs = small 700
print (xs.iter.map (fun x -> i64.from x) |> .map (fun x -> x / 2 +% 3) |> .sum)",
        "2100",
    ),
    (
        "`.sum` of a field",
        "let orders = [Order { price: 3, count: 1 }, Order { price: 4, count: 2 }]
print (orders.iter.map (fun order -> order.price) |> .sum)",
        "7",
    ),
];

/// A sum that has to go one by one, and what it prints or the start of its error.
const ONE_BY_ONE: &[(&str, &str, &str)] = &[
    (
        "an item that prints",
        "let xs = [3, i64.MAX, 4]
let mut sum: i64 = 0
for x in xs
  sum += said x
print sum",
        OVERFLOW,
    ),
    (
        "a step that prints",
        "let xs = [3, i64.MAX, 4]
print (xs.iter.map said |> .sum)",
        OVERFLOW,
    ),
    (
        "a later item that would stop the program too",
        "let mut xs = ones 700
xs[300] = i64.MAX
xs[301] = i64.MAX
let mut sum: i64 = 0
for x in xs
  sum += x * 2 - x
print sum",
        "integer overflow in `*`",
    ),
    (
        "an index that isn't inside",
        "let mut xs = ones 700
xs[300] = i64.MAX
let mut sum: i64 = 0
for i in 0..701 * one
  sum += xs[i]
print sum",
        OVERFLOW,
    ),
    (
        "an index that isn't inside, and a sum with room",
        "let xs = ones 700
let mut sum: i64 = 0
for i in 0..701 * one
  sum += xs[i]
print sum",
        "index 700 is out of bounds for length 700",
    ),
    (
        "a division by a number that can be 0",
        "let xs = ones 700
let mut sum: i64 = i64.MAX
for i in 0..xs.len
  sum += xs[i] / i64.truncate_from (300 -% i)
print sum",
        OVERFLOW,
    ),
    (
        "an item that is made from the sum",
        "let xs = ones 10
let mut sum: i64 = 1
for x in xs
  sum += sum +% x -% 1
print sum",
        "1024",
    ),
    (
        "the sum in a test",
        "let xs = ones 700
let mut sum: i64 = 0
for x in xs
  if sum < 300 then sum += x
print sum",
        "300",
    ),
    (
        "two numbers",
        "let xs = ones 700
let (mut sum, mut most): (i64, i64) = (0, 0)
for x in xs
  sum += x
  most = most.max sum
print \"#{sum} #{most}\"",
        "700 700",
    ),
    (
        "an end in the middle",
        "let mut xs = ones 700
xs[600] = i64.MAX
let mut sum: i64 = 0
for x in xs
  break if x > 1
  sum += x
print sum",
        "600",
    ),
    (
        "a small type",
        "let xs = ones 300
let mut count: u8 = 0
for x in xs
  if x > 0 then count += 1
print count",
        OVERFLOW,
    ),
];

type Case = (&'static str, &'static str, &'static str);

fn program(cases: &[Case]) -> String {
    let mut text = SHARED.to_string();
    let mut calls = String::new();

    for (i, (_, body, _)) in cases.iter().enumerate() {
        let body: String = body.lines().map(|line| format!("  {line}\n")).collect();
        text += &format!("\nlet case_{i} (one: usize) =\n{body}");
        calls += &format!("    | {i} -> case_{i} one\n");
    }

    format!(
        "{text}\nlet main (which: usize) (one: usize) =\n  match which with\n{calls}    | _ -> print \"no such case\"\n"
    )
}

fn messages(e: BuildError) -> String {
    match e {
        BuildError::Tool(m) | BuildError::Elsewhere(m) => m,
        BuildError::Program(errors, sources) => {
            errors.iter().map(|e| format!("{}: {}\n", sources.place(&e.span), e.message)).collect()
        }
    }
}

#[test]
fn a_sum_is_the_same_in_blocks() {
    let cases = [IN_BLOCKS, ONE_BY_ONE].concat();
    let source = program(&cases);
    let Linked { file, sources, errors, .. } = link("main.nz", &source);
    let shown: Vec<String> = errors.iter().map(|e| format!("{}: {}", sources.place(&e.span), e.message)).collect();
    assert!(shown.is_empty(), "{}", shown.join("\n"));
    let (errors, facts) = check_file_facts(&file);
    let shown: Vec<String> = errors.iter().map(|e| format!("{}: {}", sources.place(&e.span), e.message)).collect();
    assert!(shown.is_empty(), "{}", shown.join("\n"));

    let work = std::env::temp_dir().join(format!("nozomi-test-{}-sums", std::process::id()));
    let built = work.join("program");
    build("main.nz", &source, &work, &built, false).unwrap_or_else(|e| panic!("{}", messages(e)));
    let mut wrong = Vec::new();

    for (i, (name, _, expected)) in cases.iter().enumerate() {
        let args = [i.to_string(), "1".to_string()];
        let (result, said) = run_checked(&file, args.to_vec(), Output::Capture(String::new()), facts.clone());
        let Output::Capture(said) = said else { unreachable!() };

        let (error, place) = match result {
            Ok(_) => (String::new(), String::new()),
            Err(e) => (format!("error: {}", e.msg), sources.place(&e.span)),
        };

        let is_expected =
            said.trim_end() == *expected || error.strip_prefix("error: ").unwrap_or("").starts_with(expected);
        assert!(is_expected, "{name}: {said}{error}");

        let out = Command::new(&built).args(&args).output().unwrap();
        let (out, err) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));

        if out != said || err.lines().next().unwrap_or("") != error || !err.contains(&place) {
            wrong.push(format!("== {name}\n--- expected\n{said}{error}\n  {place}\n--- got\n{out}{err}"));
        }
    }

    let _ = std::fs::remove_dir_all(&work);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn only_a_sum_that_nobody_can_tell_apart_goes_in_blocks() {
    let mut wrong = Vec::new();

    for (cases, in_blocks) in [(IN_BLOCKS, true), (ONE_BY_ONE, false)] {
        let rust = to_rust("main.nz", &program(cases)).unwrap_or_else(|e| panic!("{}", messages(e)));

        for (i, case) in cases.iter().enumerate() {
            let start = format!("\nfn case_{i}_");
            let of_case = rust.source.split(&start).nth(1).unwrap().split("\nfn ").next().unwrap();

            if of_case.contains("nz::add_all(") != in_blocks {
                wrong.push(format!("== {}\n{of_case}", case.0));
            }
        }
    }

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
