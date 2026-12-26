<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/nozomi-wordmark-dark.svg">
    <img src="assets/nozomi-wordmark.svg" width="280" alt="Nozomi">
  </picture>
</h1>

A programming language that aims to run like Rust and read like OCaml and
Ruby. It has no garbage collector, checks memory and threads before a program
runs, and makes native programs.

```nozomi
/// Prints the most common words in a file.
let main path ~(top = 3) =
  let text = try Fs.read path
  let mut counts: Map<String, u32> = Map.new
  for word in text.lower.words
    counts[word] += 1
  let mut pairs = Vector.new
  for (word, n) in move counts
    pairs.push (word, n)
  pairs.sort_by fun (_, n) -> u32.MAX - n
  for (word, n) in pairs.take top
    print "#{n:>5}  #{word}"
```

```sh
nozomi run examples/wordcount.nz LICENSE          # run it like a script
nozomi build examples/wordcount.nz -o wordcount   # or compile it
./wordcount LICENSE --top 10
```

It may interest you if you

- like what Rust guarantees, and want to write less for it,
- like Python or Ruby, and want types, one small program to hand out, and speed,
- want to use Rust crates from a shorter language.

[Five programs side by side](comparisons) with Rust, Go and Python show where it
is shorter and faster, and where it isn't. To try it, [build it from
source](#install), which takes about a minute.

> **Nozomi is young.** The language still changes, and a lot is missing. See
> [what doesn't work yet](#what-doesnt-work-yet).

Nozomi (望み) is Japanese for "hope" or "wish".

## What Makes It Special

### Loops and functions are equals

Write a loop when a loop is clearer, and a chain when a chain is. Neither is
the "proper" way. This is from [`orders.nz`](examples/orders.nz):

```nozomi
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

### No garbage collector, and little ceremony

Memory works as it does in Rust: every value has one owner, and is freed when
its owner goes away. Types are inferred, also for most parameters, and there
are no braces, semicolons or empty `()` after a call. When something is wrong,
the compiler points at both ends of the problem. This is
[`errors.nz`](examples/errors.nz) with a `.clone` left out:

```text
error[use-after-move]: `name` was moved, so it can't be used here
  --> errors.nz:18:26
   |
17 |     match port name with
   |                ---- it was moved here
18 |       | Ok n -> print "#{name} is #{n}"
   |                          ^^^^
   |
   = help: copy it with `.clone` where it is moved, or borrow it instead
   |
17 -     match port name with
17 +     match port name.clone with
```

### Errors are values you can see

There are no exceptions. A function that can fail returns a `Result`, and
`try` marks every place where it can stop early.

```nozomi
enum ConfigError
  | Missing String
  | NotANumber String

let port name : Result<u32, ConfigError> =
  let text = try setting name else .Missing name
  let Ok n = text.parse else fail .NotANumber text
  fail .NotANumber text if n > 65535
  Ok n
```

### Threads without data races

Put `par` in front of a loop and it runs on every core.

```nozomi
let found: Atomic<u32> = Atomic.new 0
par for n in 0..limit
  if is_prime n then _ = found.fetch_add 1 .Relaxed
```

Forget the `Atomic`, and the program doesn't compile:

```text
error[data-race]: `found` is shared by every thread of this `par for`, so it can't be changed here
  |
4 |     found += n
  |     ^^^^^
  |
  = help: count in an `Atomic`, or change the item itself with `par for mut`
```

### `match` never forgets a case

Add a variant to an enum, and every `match` that doesn't handle it is an error:

```text
error[non-exhaustive]: this `match` doesn't cover every `Status`
  |
7 |   match status with
  |   ^^^^^^^^^^^^ not matched: `.Cancelled`
  |
  = help: add the missing arm, with a typed hole for its result: `| .Cancelled -> ???`
```

### Tests live next to the code

```nozomi
#[test]
let open_orders_only () =
  let orders = [order 1 .Pending, order 2 .Cancelled]
  assert count_open orders == 2
```

`nozomi test` finds and runs them, and a wrong `assert` shows both sides:

```text
`open_orders_only` failed, orders.nz:14:1
error: this isn't true
  left:  1
  right: 2
  --> orders.nz:16:10
   |
16 |   assert count_open orders == 2
   |          ^^^^^^^^^^^^^^^^^^^^^^
```

### Rust crates work

List a crate in `package.toml`, next to your program:

```toml
[package]
name = "ids"

[rust]
regex = "1"
```

Then use it as if it were written in Nozomi:

```nozomi
use Rust.regex.Regex

/// Finds every `id=…` in a text, with the `regex` crate.
let find_ids (text: &String) : Result<Vector<String>, Error> =
  let pattern = try Regex.new r"id=(\d+)"
  let mut ids = Vector.new
  for found in pattern.captures_iter text
    if let Some id = found.get 1 then ids.push id.as_str
  Ok ids
```

Derives such as `serde`'s, Rust traits on Nozomi's own types, and Rust's own library
work too: [Using Rust crates](docs/rust-crates.md) shows how, and what is missing.

### Nothing happens behind your back

- Whole numbers that overflow stop the program, in every build. To wrap
  around, write `+%`.
- Number types never convert silently.
- There is one way to write each thing, and `nozomi fmt` knows it.
- Raw memory needs `unsafe`, and `nozomi run` checks even that: it stops when a
  program reads memory nobody wrote to. `nozomi run --check-unsafe` finds far
  more mistakes, with [Miri](https://github.com/rust-lang/miri).

### The library is written in Nozomi

Even [`Vector`](std/core/vector.nz), [`String`](std/core/string.nz) and the
[hash map](std/core/map.nz) of compiled programs. They are short, and meant to
be read.

For trees and graphs, [`Pool`](std/pool.nzi) keeps the nodes together and frees
them together. With `use Nozomi.Pool`, `nodes.add node` gives you an `Id<Node>`
for reading or changing `nodes[id]`. An optional link like `left: Id<Node>?`
takes four bytes. See the [tree benchmark](benches/pool.nz).

For many short strings, [`Texts`](std/texts.nzi) keeps the bytes together.
With `use Nozomi.Texts`, start with `let mut words = Texts.new` and add a text
with `words.push "word #{i}"`. Both `words[i]` and `for word in words` borrow the
text. Use `words[i].clone` to keep a copy. See the [benchmark](benches/texts.nz).

For scripts and command-line tools there are [`Fs`](std/fs.nzi), [`Path`](std/path.nzi),
[`Env`](std/env.nzi) and [`Process`](std/process.nzi), as in [`todos.nz`](examples/todos.nz).

## Install

There are no finished programs to download yet, so build it from source. It needs
macOS or Linux, and [Rust](https://rustup.rs) 1.95 or newer:

```sh
git clone https://github.com/nozomi-lang/nozomi
cd nozomi
cargo install --path crates/nozomi
nozomi run examples/orders.nz
```

That puts `nozomi` in `~/.cargo/bin`, which has to be on your `PATH`. `cargo
uninstall nozomi` removes it.

`nozomi build` (and `nozomi run` for `async`, `par for`, and Rust crates) compiles
Nozomi through Rust. It uses the `rustc` on `PATH` from version 1.85 on, or 1.95 for
SIMD types and Rust crates. If there is none, it offers to download one:

```text
Building needs the Rust compiler, which isn't installed.
Download Rust 1.100.1 for Nozomi only? (97 MB, and 540 MB on the disk) [Y/n]
```

It goes in `~/.local/share/nozomi`, and a Rust that you have stays as it is. In a
script, `nozomi toolchain install` does the same without a question, and `nozomi
toolchain remove` removes it. A linker is needed too: `xcode-select --install` on
macOS, or `gcc` from the package manager on Linux.

## First Steps

```sh
nozomi new shop
cd shop
nozomi run      # runs src/main.nz
nozomi test     # runs its tests
nozomi build    # makes target/release/shop
```

A project is a folder with a `package.toml`. In one, `run`, `build` and `check`
take `src/main.nz`, and `lint` and `fmt` take all of its files. A module is a
file next to `main.nz`, named with `mod`. A single file needs no project:
`nozomi run file.nz`.

While you write, these help most:

| Command | What it does |
| --- | --- |
| `nozomi check` | Reports every error and warning, without running anything |
| `nozomi fix file.nz` | Makes the fixes that need no decision |
| `nozomi explain code` | Explains an error, such as `use-after-move` |
| `nozomi fmt` | Formats the code |

[All the commands](docs/commands.md) are listed in `docs`, and more programs are in
[`examples/`](examples).

### Editors

There are extensions for VS Code and Zed, and a tree-sitter grammar for Neovim and
Helix. Nothing is published yet: [`editors`](editors) says how to install each from
a checkout.

They colour the code and start the language server, which shows errors and warnings
while you type, types and docs on hover, goes to definitions, formats, and offers
fixes. It doesn't complete names, rename them or find their uses yet.

Any other editor that can start a language server needs three things: the command
`nozomi lsp`, which talks over stdin and stdout, and the endings `.nz` and `.nzi`.

## What Doesn't Work Yet

- **The language isn't stable.** A program that works today may need a change next
  month. There are no releases yet.
- **Windows** isn't supported.
  The compiler and its programs run on macOS and Linux.
- **Nozomi libraries.** A program can have many files, but it can't use a Nozomi
  library from somewhere else. There is no package manager.
- **Rust crates** with macros or async functions, such as `tokio`, don't work. [More on
  this](docs/rust-crates.md#what-is-missing).
- **Some correct borrows** are refused.
- **`Net`** has TCP, but no TLS or HTTP yet.
- **`Json`** accepts some texts that aren't JSON, such as `01`.
- **`Process`** gives the output of a program only when it has ended.
- **C interop** is designed, but not built.
- **[Editors](#editors)**: the extensions aren't published, and the language server
  can't complete names.
- **A crash** names the line where it happened, but not the calls that led there.
- **Speed.** `nozomi bench` compares 43 programs with the best Rust or C++ version
  of each. On an Apple M4 Max, 38 of them take at most 10% longer than that one. The
  worst is a long chain of steps, `chains`, which takes 1.8 times as long as in
  Rust. `nozomi build` compiles the whole program each time, which takes about half
  a second for a small one.

The [issues](https://github.com/nozomi-lang/nozomi/issues) have the rest.

## Why I Made This

I've been designing this language for years. For most of that time I couldn't
have built it: I was too young, and not a good enough programmer to write a
compiler. So it stayed a design that I kept coming back to.

When LLMs arrived, I started using it as a benchmark. I would give a model the
design and see how much of it it could implement.

In the meantime I took university courses, got some real-life experience, and
learned a lot of what I'd been missing. At some point I stopped treating the
language as a test and decided to build it properly. LLMs write most of the
code, and I make the design decisions. I'm fully committed to it now.

Nozomi is Japanese for "hope", which is a fair description of what the project
was for most of its life.

## How It Is Made

Most of the code was written by AI models, so a lot goes into checking it. The same
programs run in the interpreter and as built programs, and must print the same.
Random and broken programs are fed to the compiler, and every change has to pass
more than 300 tests. That finds many mistakes, but not all: please
[report](https://github.com/nozomi-lang/nozomi/issues/new/choose) those you meet.

## Taking Part

[CONTRIBUTING.md](CONTRIBUTING.md) shows how to set up, pick something and send
a first pull request, and [ARCHITECTURE.md](ARCHITECTURE.md) the way of a program
through the compiler.

| Folder | What it holds |
| --- | --- |
| [`crates/nozomi_syntax`](crates/nozomi_syntax) | Tokens, indentation, the parser and the formatter |
| [`crates/nozomi_compiler`](crates/nozomi_compiler) | The type checker, interpreter and Rust backend |
| [`crates/nozomi`](crates/nozomi) | The `nozomi` command and the language server |
| [`docs`](docs) | More about the commands and Rust crates |
| [`std`](std) | The standard library: `.nz` is the code, `.nzi` its public types and docs |
| [`editors`](editors) | Extensions for VS Code and Zed, and a tree-sitter grammar |
| [`examples`](examples), [`comparisons`](comparisons) | Programs to read, alone and next to other languages |
| [`benches`](benches) | Programs that measure speed. `benches/rivals` has them with the best Rust and C++ libraries, and `benches/ai/run.py` measures how well an AI writes Nozomi |
| [`tests`](tests) | Nozomi programs with the output or errors they must give |

## Licence

[Apache 2.0 with the LLVM exception](LICENSE). Programs you build with Nozomi
are yours: you don't have to mention Nozomi or ship its licence with them.
