//! A loop that only adds to one number does that in blocks, see `ranges/sums.rs`, and so does one
//! that only changes each item, see `ranges/changes.rs`. It has to give the same numbers, or stop
//! with the same error at the same place, as the interpreter does, which goes one by one.

use nozomi_compiler::build::{build, to_rust, BuildError};
use nozomi_compiler::check::check_file_facts;
use nozomi_compiler::disk::run_new;
use nozomi_compiler::eval::run_checked;
use nozomi_compiler::link::{link, Linked};
use nozomi_compiler::world::Output;
use std::process::Command;

/// `ones 700` has more than two blocks, and an end that isn't a whole one.
const SHARED: &str = "
struct Order
  price: i64
  count: u32

const SIZE: i64 = 1 << 2

let ones (count: usize) : Vector<i64> = Vector.filled count 1
struct Rates
  factor: i32
  numbers: Vector<i32>

let small (count: usize) : Vector<i32> = Vector.filled count 1
let sizes (count: usize) : Vector<u64> = Vector.filled count 1
let bytes (count: usize) : Vector<u8> = Vector.filled count 1
let raise (rates: &mut Rates) =
  for mut x in rates.numbers
    if x < 500 then x = x * rates.factor + 1
let total (rates: &mut Rates) =
  let mut sum: i64 = 0
  for x in rates.numbers
    sum += i64.from x * i64.from rates.factor
  rates.factor = 0
  sum
let said (x: i64) =
  print \"added #{x}\"
  x
";

const OVERFLOW: &str = "the result of `+` doesn't fit";

/// A sum that goes in blocks, and what it prints or the start of its error. `one` is 1, which the
/// compiler doesn't know. Ones from 0 up always have room, so that sum would need no blocks.
const SUMS: &[(&str, &str, &str)] = &[
    (
        "small items, more than are added at once",
        "let xs = small 140_000
let mut sum: i64 = 5
for x in xs
  sum += i64.from x
print sum",
        "140005",
    ),
    (
        "many small items that just fit",
        "let xs = small 140_000
let mut sum: i64 = i64.MAX - 140_000 * i64.truncate_from one
for x in xs
  sum += i64.from x
print (sum == i64.MAX)",
        "true",
    ),
    (
        "many small items, and one too many",
        "let xs = small 140_000
let mut sum: i64 = i64.MAX - 139_999 * i64.truncate_from one
for x in xs
  sum += i64.from x
print sum",
        OVERFLOW,
    ),
    (
        "many small items below zero, and one too many",
        "let xs = Vector.filled 140_000 (0i32 - i32.truncate_from one)
let mut sum: i64 = i64.MIN + 139_999 * i64.truncate_from one
for x in xs
  sum += i64.from x
print sum",
        OVERFLOW,
    ),
    (
        "many of the smallest numbers, and one too many",
        "let xs = Vector.filled 65_536 (i32.MIN + i32.truncate_from one - 1)
let mut sum: i64 = i64.MIN + 65_536 * 2_147_483_648 - i64.truncate_from one
for x in xs
  sum += i64.from x
print sum",
        OVERFLOW,
    ),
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
let mut sum: i64 = 5
for i in 0..xs.len
  sum += xs[i]
print sum",
        "705",
    ),
    (
        "an index in a part of `n` items",
        "let xs = ones 900
let n = one * 700
let part = &xs[one..one + n]
let mut sum: i64 = 0
for i in 0..n
  sum += part[i]
print sum",
        "700",
    ),
    (
        "the rest after a division by a constant",
        "let xs = ones 700
let mut sum: i64 = 5
for x in xs
  sum += x % SIZE + x / SIZE
print sum",
        "705",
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
let mut sum: i64 = 5
for x in xs
  let half = x / 2
  let all = half +% x
  sum += all
print sum",
        "705",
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
        "let mut sum: i64 = i64.MAX / 2
for i in (i32.MAX - i32.truncate_from (one * 300))..=i32.MAX
  sum += i64.from i
print sum",
        "4611686664819920500",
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
    (
        "`.sum` of one chain behind another",
        "let (xs, ys) = (ones 700, small 300)
print (xs.chain xs |> .map (fun x -> x / 2 +% 3) |> .chain (ys.map (fun y -> i64.from y)) |> .sum)",
        "4500",
    ),
    (
        "`.sum` that gets too large in the second part",
        "let mut xs = ones 700
xs[300] = i64.MAX - 1000
let ys = ones 700
print (xs.chain ys |> .sum)",
        OVERFLOW,
    ),
    (
        "`.fold` with `+`",
        "let mut xs = ones 700
print (xs.fold 5 (+))
xs[300] = i64.MAX
xs[301] = i64.MIN
print (xs.fold 0 (+))",
        OVERFLOW,
    ),
    (
        "`.fold` with a function that adds",
        "let xs = small 700
print (xs.fold (one + 1 |> i64.truncate_from) (fun sum x -> sum + i64.from x))
print (xs.map (fun x -> i64.from x) |> .fold (0i64) (fun sum x -> x / 2 +% 3 + sum))",
        "702\n2100",
    ),
    (
        "`.fold` that adds some items",
        "let xs = ones 700
print (xs.chain xs |> .fold (1i64) (fun sum x -> if x > 0 then sum + x else sum))
print (xs.fold (1i64) fun sum x ->
  let twice = x +% x
  if x > 3 then sum else sum + twice)",
        "1401\n1401",
    ),
    (
        "`.fold` that gets too large in the middle of a block",
        "let mut xs = ones 700
xs[300] = i64.MAX
xs[301] = i64.MIN
print (xs.fold (1i64) (fun sum x -> if x > 3 then sum + x else sum))",
        OVERFLOW,
    ),
];

/// A sum that has to go one by one, and what it prints or the start of its error.
const SUMS_ONE_BY_ONE: &[(&str, &str, &str)] = &[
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
        "`.fold` with an item that prints",
        "let xs = [3, i64.MAX, 4]
print (xs.fold 0 (fun sum x -> sum + said x))",
        OVERFLOW,
    ),
    (
        "`.fold` that looks at the sum",
        "let xs = ones 700
print (xs.fold 0 (fun sum x -> if sum < 300 then sum + x else sum))",
        "300",
    ),
    (
        "`.fold` that adds the sum to itself",
        "let xs = ones 10
print (xs.fold (1i64) (fun sum _ -> sum + sum))",
        "1024",
    ),
    (
        "`.fold` that adds in both branches",
        "let xs = ones 700
print (xs.fold 0 (fun sum x -> if x > 1 then sum + x else sum + (x +% 1)))",
        "1400",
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
        "the result of `*` doesn't fit",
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

/// A loop that changes the items in blocks.
const CHANGES: &[(&str, &str, &str)] = &[
    (
        "each item",
        "let mut xs = small 700
for mut x in xs
  x = x * 3 + 1
print \"#{xs[0]} #{xs[699]} #{xs.iter.sum}\"",
        "4 4 2800",
    ),
    (
        "no items to change",
        "let mut xs = small (one - 1)
for mut x in xs
  x = x * 3 + 1
print xs.len",
        "0",
    ),
    (
        "one block to change, and one more or less",
        "let mut xs = small 256
for mut x in xs
  x -= 3
let mut ys = small 257
for mut x in ys
  x -= 3
let mut zs = small 255
for mut x in zs
  x -= 3
print \"#{xs.iter.sum} #{ys.iter.sum} #{zs.iter.sum}\"",
        "-512 -514 -510",
    ),
    (
        "another number",
        "let mut xs = small 700
let by = i32.truncate_from one * 5
for mut x in xs
  x += by
print \"#{xs[0]} #{xs[699]}\"",
        "6 6",
    ),
    (
        "another number that is too large",
        "let mut xs = small 700
let by = i32.MAX -% i32.truncate_from one +% 1
xs[0] = 0
for mut x in xs
  x += by
print xs[0]",
        OVERFLOW,
    ),
    (
        "another number that is large, and fits",
        "let mut xs: Vector<i32> = Vector.filled 700 (0 - i32.truncate_from one)
let by = i32.MAX -% i32.truncate_from one +% 1
for mut x in xs
  x += by
print (xs[0] == i32.MAX - 1 && xs[699] == i32.MAX - 1)",
        "true",
    ),
    (
        "a product with another number",
        "let mut xs = small 700
let factor = i32.truncate_from one * 46341
for mut x in xs
  x *= factor
print xs[699]
for mut x in xs
  x *= factor
print xs[699]",
        "46341",
    ),
    (
        "a field of something else",
        "let mut rates = Rates { factor: i32.truncate_from one * 7, numbers: small 700 }
for mut x in rates.numbers
  x = x * rates.factor - 1
print rates.numbers[699]",
        "6",
    ),
    (
        "a field of the same thing as the list",
        "let mut rates = Rates { factor: i32.truncate_from one * 7, numbers: small 700 }
raise (&mut rates)
raise (&mut rates)
for mut x in rates.numbers
  x += rates.factor
print \"#{rates.numbers[699]} #{total (&mut rates)} #{total (&mut rates)}\"",
        "64 313600 0",
    ),
    (
        "a square",
        "let mut xs: Vector<i64> = Vector.filled 700 3037000499
for mut x in xs
  x = x * x
print xs[699]
for mut x in xs
  x = x * x
print xs[699]",
        "9223372030926249001",
    ),
    (
        "names in the loop",
        "let mut xs = small 700
for mut x in xs
  let double = x * 2
  let more = double + x
  x = more * double
print xs[699]",
        "6",
    ),
    (
        "a test",
        "let mut xs = small 700
xs[300] = 9
for mut x in xs
  if x > 3 then x *= 2
print \"#{xs[299]} #{xs[300]} #{xs[699]}\"",
        "1 18 1",
    ),
    (
        "a test with both sides",
        "let mut xs = small 700
xs[300] = 9
for mut x in xs
  if x > 3 then
    let less = x - 5
    x = less * 2
  else
    x += 1
print \"#{xs[299]} #{xs[300]} #{xs[699]}\"",
        "2 8 2",
    ),
    (
        "a step in the test that gets too large",
        "let mut xs = small 700
xs[300] = i32.MAX
for mut x in xs
  if x * 2 > 5 then x += 1
print xs[300]",
        "the result of `*` doesn't fit",
    ),
    (
        "a step in the middle that gets too large",
        "let mut xs = small 700
xs[300] = i32.MAX - 3
for mut x in xs
  x = x + 5 - 5
print xs[300]",
        OVERFLOW,
    ),
    (
        "a limit",
        "let mut xs = small 700
xs[300] = 200
for mut x in xs
  x = (x * 3).min 255 - 1
print \"#{xs[299]} #{xs[300]}\"",
        "2 254",
    ),
    (
        "a smaller number",
        "let mut xs = small 700
let by = u8.truncate_from one +% 199
for mut x in xs
  x += i32.from by
print xs[699]",
        "201",
    ),
    (
        "bytes",
        "let mut xs = bytes 700
for mut x in xs
  x = x * 5 + 100
print xs[699]
for mut x in xs
  x = x * 5 + 100
print xs[699]",
        "105",
    ),
    (
        "every `u8` that fits",
        "let mut xs: Vector<u8> = Vector.filled 700 0
for i in 0..xs.len
  xs[i] = u8.truncate_from (i % 86)
for mut x in xs
  x *= 3
print (xs.iter.map (fun x -> i64.from x) |> .sum)",
        "87918",
    ),
    (
        "every `i8` that fits",
        "let mut xs: Vector<i8> = Vector.filled 700 0
for i in 0..xs.len
  xs[i] = i8.truncate_from (i32.truncate_from (i % 85) - 42)
for mut x in xs
  x = x * 3 - 2
print (xs.iter.map (fun x -> i64.from x) |> .sum)",
        "-3350",
    ),
    (
        "large numbers in the first of many blocks",
        "let mut xs: Vector<i32> = Vector.filled 10000 1
xs[3] = i32.MAX - 7
for mut x in xs
  x = x + 7 - 6
print (xs[3] == i32.MAX - 6)
print (xs.iter.map (fun x -> i64.from x) |> .sum)",
        "true\n2147503639",
    ),
    (
        "a list in a list",
        "let mut rows = [small 700, small 3]
for mut row in rows
  for mut x in row
    x = x * 3 + 1
print \"#{rows[0].iter.sum} #{rows[1].iter.sum}\"",
        "2800 12",
    ),
];

/// A loop that has to change the items one by one, or that needs no check.
const CHANGES_ONE_BY_ONE: &[(&str, &str, &str)] = &[
    (
        "a new item that prints",
        "let mut xs = [3, i64.MAX, 4]
for mut x in xs
  x = said x + 1
print xs[0]",
        OVERFLOW,
    ),
    (
        "a second number that changes",
        "let mut xs = small 700
let mut count: u32 = 0
for mut x in xs
  x += 1
  count += 1
print count",
        "700",
    ),
    (
        "two changes of an item",
        "let mut xs = small 700
for mut x in xs
  x += 1
  x *= 3
print xs[699]",
        "6",
    ),
    (
        "an end before all are changed",
        "let mut xs = small 700
xs[600] = 2
for mut x in xs
  break if x > 1
  x += 1
print \"#{xs[599]} #{xs[600]} #{xs[601]}\"",
        "2 2 1",
    ),
    (
        "a number without a sign that can get below 0",
        "let mut xs = sizes 700
xs[600] = 0
for mut x in xs
  x -= 1
print xs[0]",
        "the result of `-` is below 0",
    ),
    (
        "a character, which can be large",
        "let mut xs: Vector<u32> = Vector.filled 700 1
let more = if one == 1 then '\u{10FFFF}' else 'a'
for mut x in xs
  x = x * 3000 + u32.from more * 4000
print xs[0]",
        "the result of `*` doesn't fit",
    ),
    (
        "a division by a number that can be 0 for each item",
        "let mut xs = small 700
let by = i32.truncate_from (one - 1)
for mut x in xs
  x = x + 1 / by
print xs[0]",
        "division by zero",
    ),
    (
        "a test that makes checks needless",
        "let mut xs = small 700
xs[300] = i32.MAX
for mut x in xs
  if x < i32.MAX then x += 1
print (xs[300] == i32.MAX && xs[699] == 2)",
        "true",
    ),
    (
        "changes that need no check",
        "let mut xs = small 700
for mut x in xs
  x = x *% 3 +% 1
print xs[699]",
        "4",
    ),
];

/// `x * 3 + 1` for one item at `place`, of 700. A block ends after 255, and the last one after 511.
fn at_the_limits() -> Vec<Case> {
    let types: [(&str, i128, i128); 5] = [
        ("i32", i32::MIN.into(), i32::MAX.into()),
        ("i64", i64::MIN.into(), i64::MAX.into()),
        ("u8", 0, u8::MAX.into()),
        ("u32", 0, u32::MAX.into()),
        ("usize", 0, u64::MAX.into()),
    ];
    let mut cases = Vec::new();

    for (ty, least, most) in types {
        let last = (most - 1) / 3;
        // The largest size without checks, 1 less than a power of 2, is around these.
        let quick = (1 << last.ilog2()) - 1;
        let mut numbers = vec![last, last + 1, quick, quick + 1];

        if least < 0 {
            numbers.extend([least / 3, least / 3 - 1, -quick - 1, -quick - 2]);
        }

        for x in numbers {
            for place in [5, 255, 256, 511, 512, 600] {
                let fits = |x: i128| (least..=most).contains(&x);
                let new = x * 3 + 1;
                let expected = match (fits(x * 3), fits(new)) {
                    (false, _) => "the result of `*` doesn't fit".to_string(),
                    (_, false) => OVERFLOW.to_string(),
                    _ => format!("4 {new} 4"),
                };
                cases.push((format!("{x} as `{ty}` at {place}"), format!("change_{ty} ({x}) {place}"), expected));
            }
        }
    }

    cases
}

const TYPES: [&str; 5] = ["i32", "i64", "u8", "u32", "usize"];

fn change(ty: &str) -> String {
    format!(
        "
let change_{ty} (one_of_them: {ty}) (place: usize) =
  let mut xs: Vector<{ty}> = Vector.filled 700 1
  xs[place] = one_of_them
  for mut x in xs
    x = x * 3 + 1
  print \"#{{xs[0]}} #{{xs[place]}} #{{xs[699]}}\"
"
    )
}

/// Its name, its code, and what it prints or the start of its error.
type Case = (String, String, String);

fn owned(cases: &[(&str, &str, &str)]) -> Vec<Case> {
    cases.iter().map(|(name, body, expected)| (name.to_string(), body.to_string(), expected.to_string())).collect()
}

fn program(cases: &[Case]) -> String {
    let mut text = SHARED.to_string() + &TYPES.map(change).concat();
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
fn a_loop_does_the_same_in_blocks() {
    let mut cases = [SUMS, SUMS_ONE_BY_ONE, CHANGES, CHANGES_ONE_BY_ONE].map(owned).concat();
    cases.extend(at_the_limits());
    let source = program(&cases);
    let Linked { file, sources, errors, .. } = link("main.nz", &source);
    let shown: Vec<String> = errors.iter().map(|e| format!("{}: {}", sources.place(&e.span), e.message)).collect();
    assert!(shown.is_empty(), "{}", shown.join("\n"));
    let (errors, facts) = check_file_facts(&file);
    let shown: Vec<String> = errors.iter().map(|e| format!("{}: {}", sources.place(&e.span), e.message)).collect();
    assert!(shown.is_empty(), "{}", shown.join("\n"));

    let work = std::env::temp_dir().join(format!("nozomi-test-{}-blocks", std::process::id()));
    // The first one works out everything both ways, and stops when they differ.
    let programs = [("debug", false), ("release", true)].map(|(name, optimize)| {
        let folder = work.join(name);
        (name, folder.join("program"), folder, optimize)
    });
    std::thread::scope(|threads| {
        for (_, built, folder, optimize) in &programs {
            let source = &source;
            threads.spawn(move || {
                build("main.nz", source, folder, built, *optimize).unwrap_or_else(|e| panic!("{}", messages(e)))
            });
        }
    });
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
            said.trim_end() == *expected || error.strip_prefix("error: ").unwrap_or("").starts_with(expected.as_str());
        assert!(is_expected, "{name}: {said}{error}");

        for (build, built, ..) in &programs {
            let out = run_new(Command::new(built).args(&args)).unwrap();
            let (out, err) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));

            if out != said || err.lines().next().unwrap_or("") != error || !err.contains(&place) {
                wrong.push(format!("== {name}, {build}\n--- expected\n{said}{error}\n  {place}\n--- got\n{out}{err}"));
            }
        }
    }

    let _ = std::fs::remove_dir_all(&work);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn only_a_loop_that_nobody_can_tell_apart_goes_in_blocks() {
    let groups = [
        (SUMS, "nz::add_all(", true),
        (SUMS_ONE_BY_ONE, "nz::add_all(", false),
        (CHANGES, "nz::change_all(", true),
        (CHANGES_ONE_BY_ONE, "nz::change_all(", false),
    ];
    let mut wrong = Vec::new();

    for (cases, call, in_blocks) in groups {
        let rust = rust_of(&owned(cases));

        for (i, case) in cases.iter().enumerate() {
            let made = function(&rust, &format!("case_{i}"));

            if made.contains(call) != in_blocks {
                wrong.push(format!("== {}\n{made}", case.0));
            }
        }
    }

    let rust = rust_of(&[owned(CHANGES), at_the_limits()].concat());
    let changes = TYPES.map(|ty| (format!("change_{ty}"), "nz::change_all("));
    let through_a_borrow = [("raise".to_string(), "nz::change_all("), ("total".to_string(), "nz::add_all(")];

    for (name, call) in changes.into_iter().chain(through_a_borrow) {
        let made = function(&rust, &name);

        if !made.contains(call) {
            wrong.push(format!("== {name}\n{made}"));
        }
    }

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn rust_of(cases: &[Case]) -> String {
    to_rust("main.nz", &program(cases)).unwrap_or_else(|e| panic!("{}", messages(e))).source
}

fn function<'a>(rust: &'a str, name: &str) -> &'a str {
    let from = rust.split(&format!("fn {name}_")).nth(1).unwrap_or_else(|| panic!("no {name}"));
    from.split("fn ").next().unwrap()
}
