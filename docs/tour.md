# A Tour of Nozomi

Each part is short and can be read alone. The programs are in [`examples/`](../examples).

## Ask, and read the answer

A file can be a program as it stands. This one asks for a name and for a number:

```fsharp
print "What is your name?"
let name = Io.read_line.unwrap_or ""

print "How old are you?"
let line = Io.read_line.unwrap_or ""
let age: u32 = try line.parse

print "Hi #{name}, next year you are #{age + 1}"
```

`Io.read_line` gives an Option, since the input can be at its end: then `unwrap_or ""`
takes an empty text. `line.parse` makes a number of the text, and `: u32` says which kind.
If the text is no number, `try` ends the program and says so:

```text
error: `abc` is not a number
```

## Loops and functions are equals

Write a loop when a loop is clearer, and a chain when a chain is. Neither is
the "proper" way. This is from [`orders.nz`](../examples/orders.nz):

```fsharp
let total_with_a_loop (orders: &[Order]) =
  let mut total = 0

  for order in orders
    continue if !(is_open order)

    total += order.total

  total

let total_with_a_chain (orders: &[Order]) =
  orders
    .filter is_open
    .map .total
    .sum
```

A list can also be taken apart. `rest` is a part of `xs`, and nothing is copied for it:

```fsharp
let sum (xs: &Vector<i64>) : i64 =
  match xs with
    | [] -> 0
    | [x, ..rest] -> x + sum rest
```

## No garbage collector, and little ceremony

Memory works as it does in Rust: every value has one owner, and is freed when
its owner goes away. There are no braces, semicolons or empty `()` after a call, and
types are inferred, also for most parameters:

```fsharp
let note train = print "#{train.name} is here"
```

The compiler reads the whole program, so it knows the type of `train` from what the
function does with it and from its callers. Writing `(train: &Train)` is allowed and
changes nothing, and it is needed only where nothing else says the type.

When something is wrong, the compiler points at both ends of the problem. This is
[`errors.nz`](../examples/errors.nz) with a `.clone` left out:

```text
error[use-after-move]: `name` was moved, so it can't be used here
  --> errors.nz:20:26
   |
19 |     match port name with
   |                ---- it was moved here
20 |       | Ok n -> print "#{name} is #{n}"
   |                          ^^^^
   |
   = help: copy it with `.clone` where it is moved, or borrow it instead
   |
19 -     match port name with
19 +     match port name.clone with
```

## Every file is a module

`mod` names a file that belongs to the program, and `use` makes a name shorter. In a
project of `nozomi new`, this is `src/copy.nz`:

```fsharp
let twice text = "#{text} #{text}"
```

And this is `src/main.nz`:

```fsharp
mod Copy

let main () = print (Copy.twice "tea")
```

A module has its own modules in a folder with its name, and needs a `mod` line for each.
To have `copy.nz` in `src/lib/`, add a file `src/lib.nz`:

```text
src/main.nz        mod Lib
src/lib.nz         mod Copy
src/lib/copy.nz    let twice text = …
```

Now it is `Lib.Copy.twice`. A path that starts with `Crate` begins at `main.nz`, in
every file of the program:

```fsharp
mod Lib

use Crate.Lib.Copy

let main () = print (Copy.twice "tea")
```

After `use Crate.Lib.Copy.twice`, the name `twice` is enough.

## Errors are values you can see

There are no exceptions. A function that can fail returns a `Result`, and
`try` marks every place where it can stop early.

```fsharp
enum ConfigError
  | Missing String
  | NotANumber String

let port name : Result<u32, ConfigError> =
  let text = try setting name else .Missing name
  let Ok n = text.parse else fail .NotANumber text

  fail .NotANumber text if n > 65535

  Ok n
```

## Threads without data races

Put `par` in front of a loop and it runs on every core.

```fsharp
let found: Atomic<u32> = Atomic.new 0

par for n in 0..limit
  if is_prime n then _ = found.fetch_add 1 .Relaxed
```

Forget the `Atomic`, and the program doesn't compile:

```text
error[data-race]: `found` is shared by every thread of this `par for`, so it can't be changed here
 --> race.nz:4:5
  |
4 |     found += n
  |     ^^^^^
  |
  = help: count in an `Atomic`, or change the item itself with `par for mut`
```

## `match` never forgets a case

Add a variant to an enum, and every `match` that doesn't handle it is an error:

```text
error[non-exhaustive]: this `match` doesn't cover every `Status`
 --> status.nz:7:3
  |
7 |   match status with
  |   ^^^^^^^^^^^^ not matched: `.Cancelled`
  |
  = help: add the missing arm, with a typed hole for its result: `| .Cancelled -> ???`
```

## Tests live next to the code

```fsharp
#[test]
let open_orders_only () =
  let orders = [order 1 .Pending, order 2 .Cancelled]

  assert count_open orders == 2
```

`nozomi test` finds and runs them, and a wrong `assert` shows both sides:

```text
`open_orders_only` failed, shop.nz:14:1
error: this isn't true
  left:  1
  right: 2
  --> shop.nz:17:10
   |
17 |   assert count_open orders == 2
   |          ^^^^^^^^^^^^^^^^^^^^^^
```

## Rust crates work

List a crate in `package.toml`, next to your program:

```toml
[package]
name = "ids"

[rust]
regex = "1"
```

Then use it as if it were written in Nozomi:

```fsharp
use Rust.regex.Regex

/// Finds every `id=…` in a text, with the `regex` crate.
let find_ids (text: &String) : Result<Vector<String>, Error> =
  let pattern = try Regex.new "id=([0-9]+)"
  let mut ids = Vector.new

  for found in pattern.captures_iter text
    if let Some id = found.get 1 then ids.push id.as_str

  Ok ids
```

Derives such as `serde`'s, Rust traits on Nozomi's own types, and Rust's own library
work too: [Using Rust crates](rust-crates.md) shows how, and what is missing.

## Nothing happens behind your back

- Whole numbers that overflow stop the program, in every build. To wrap
  around, write `+%`.
- Number types never convert silently.
- There is one way to write each thing, and `nozomi fmt` knows it.
- Raw memory needs `unsafe`, and `nozomi run` checks even that: it stops when a
  program reads memory nobody wrote to. `nozomi run --check-unsafe` finds far
  more mistakes, with [Miri](https://github.com/rust-lang/miri).

## The library is written in Nozomi

Even [`Vector`](../std/core/vector.nz), [`String`](../std/core/string.nz) and the
[hash map](../std/core/map.nz) of compiled programs. They are short, and meant to
be read.

For trees and graphs, [`Pool`](../std/pool.nzi) keeps the nodes together and frees
them together. With `use Nozomi.Pool`, `nodes.add node` gives you an `Id<Node>`
for reading or changing `nodes[id]`. An optional link like `left: Id<Node>?`
takes four bytes. See the [tree benchmark](../benches/pool.nz).

For many short strings, [`Texts`](../std/texts.nzi) keeps the bytes together.
With `use Nozomi.Texts`, start with `let mut words = Texts.new` and add a text
with `words.push "word #{i}"`. Both `words[i]` and `for word in words` borrow the
text. Use `words[i].clone` to keep a copy. See the [benchmark](../benches/texts.nz).

For scripts and command-line tools there are [`Fs`](../std/fs.nzi), [`Path`](../std/path.nzi),
[`Env`](../std/env.nzi) and [`Process`](../std/process.nzi), as in [`todos.nz`](../examples/todos.nz).
