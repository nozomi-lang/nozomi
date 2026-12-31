<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/nozomi-wordmark-dark.svg">
    <img src="assets/nozomi-wordmark.svg" width="360" alt="Nozomi">
  </picture>
</p>

<p align="center">
  <b>A companion language to Rust, as Kotlin is to Java.</b>
</p>

<p align="center">
  <a href="https://nozomi-lang.org">Website</a> ·
  <a href="https://nozomi-lang.org/play/">Playground</a> ·
  <a href="#install">Install</a> ·
  <a href="docs/tour.md">Tour</a> ·
  <a href="docs/language.md">Language</a> ·
  <a href="examples">Examples</a> ·
  <a href="docs">Docs</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="https://discord.gg/AfRNMKqVrQ">Discord</a>
</p>

Nozomi keeps what is good about Rust: its ownership, its crates and `rustc`. You call a crate
without writing bindings, and there is no garbage collector.

What changes is how it is checked. Rust looks at each function alone, so you often have to
write down how long a borrow lives. Nozomi reads the whole program and works that out by itself.
`nozomi run` starts your program at once, in an interpreter. `nozomi build` turns it into
ordinary Rust, and `rustc` checks the borrows once more.

**What it costs:** the compiler needs the whole program, so libraries come as source code. And
a change in the body of a function can break its callers, even if its type stays the same.

## A method borrows only what it touches

<table>
<tr><th>Nozomi: compiles</th><th>Rust: error</th></tr>
<tr><td valign="top">

```fsharp
struct Board
  trains: Vector<String>
  log: Vector<String>

impl Board
  let note &mut self (text: String) =
    self.log.push text

  let announce &mut self =
    for train in self.trains
      self.note "#{train} is here"
```

</td><td valign="top">

```rust
struct Board {
    trains: Vec<String>,
    log: Vec<String>,
}

impl Board {
    fn note(&mut self, text: String) {
        self.log.push(text);
    }

    fn announce(&mut self) {
        for train in &self.trains {
            self.note(format!("{train} is here"));
        }
    }
}
```

</td></tr>
</table>

```text
error[E0502]: cannot borrow `*self` as mutable because it is also borrowed as immutable
```

The loop reads `trains`, and `note` changes only `log`, so this is safe. But the type of `note`
says `&mut self`, and Rust looks no further. Nozomi knows which fields `note` touches.

You can write this in Rust too: loop over an index, split the struct, or make `note` a free
function that takes only the `log`. Nozomi does the last one for you, in the Rust that it writes.

For public modules and libraries, a `.nzi` interface file pins the contract explicitly: a listed
method borrows all of `self` unless you name the fields it touches
(`val note : &mut self { log } -> String -> ()`), so changing a body doesn't silently break
callers.

## A script and a native program

The parameters of `main` are the arguments of the command, so this is a whole command-line
tool, `--top` included:

```fsharp
/// Prints the most common words in a file.
let main path ~(top = 3) =
  let text = try Fs.read path
  let mut counts: Map<String, u32> = Map.new

  for word in text.lower.words
    counts[word] += 1

  for (word, count) in counts.top top
    print "#{count:>5}  #{word}"
```

```sh
nozomi run examples/wordcount.nz LICENSE
nozomi build examples/wordcount.nz -o wordcount
./wordcount LICENSE --top 10
```

On an M4 Max, the first of these takes 14 ms, with all the checks. A script that only prints
`hello` takes 8 ms, and Python 3.15 needs 14 ms for that. The build takes 0.6 seconds, and
`wordcount` is a file of 630 KB.

The interpreter is made to start fast, not to compute fast: build a program that has a lot to
do. Programs with Rust crates, `async` or `par for` are always compiled, also by `nozomi run`.
Full and incremental native builds compile through `rustc` (about Rust speed, with Cargo
caching crate dependencies), so the interpreter is what keeps everyday iteration fast.

## What you don't write

- **Lifetimes**, also when a struct, an enum or a closure holds a borrow.
- **How a parameter is passed.** It is a borrow, unless the body changes it or keeps it. The
  call still says `&mut` for an argument that will change, and `nozomi types` shows what the
  compiler found. `Fn` and `FnMut` work the same way.
- **`Box`**, for an enum that contains itself.

A graph doesn't fit the rule of one owner here either. Keep its nodes in a
[`Pool`](std/pool.nzi), and let them point at each other with an `Id`.

There is no formal proof that these rules are right. That is why `rustc` checks the borrows
again, and a program that Nozomi accepts and `rustc` refuses is a bug in Nozomi. `rustc` misses
one case, a future that borrows from its closure, and there our check is the only one. It also
can't judge the `unsafe` code in our library. For that, `nozomi run --check-unsafe` runs your
program in [Miri](https://github.com/rust-lang/miri).

[Memory safety without lifetimes](docs/ownership.md) has the rules, with programs that pass and
programs that don't.

## Speed

Counting the words of a file with five million of them, each program written the way its
own people would write it:

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/speed-dark.svg">
    <img src="assets/speed.svg" width="640" alt="Nozomi 113 ms, Rust 139 ms, Go 223 ms, Python 503 ms">
  </picture>
</p>

Nozomi wins here because its `Map` has a faster hash than the standard one of Rust. With the
crate `hashbrown`, Rust is about level: 110 ms, next to 118 ms for Nozomi. Counting primes on
every core, Nozomi is the slowest of three: 307 ms, next to 292 ms for Rust and 259 ms for Go.
[Here are the programs and the numbers](comparisons#time-and-memory).

`nozomi bench` runs 75 races against plain Rust, C++, Go and Python, each with only what
it comes with. Nozomi wins 51 of them and loses 11, with no clear difference in 13. Its
overflow checks stay on. Against tuned Rust with crates such as `hashbrown`, Nozomi is
neck-and-neck with Rust (since `nozomi build` compiles through `rustc`); the wins over plain
`std` Rust mostly come from stdlib defaults such as a faster non-SipHash `Map`, compact `Texts`
and `Pool`, and range analysis. [All results](benches/RESULTS.md) and
[how we measure](benches/METHOD.md) are in the repository.

## Errors that show the way out

You see where a problem starts, where it ends, and often the line that would fix it:

<p align="center">
  <img src="assets/error.svg" width="720" alt="nozomi check errors.nz: `name` was moved, so it can't be used here. It shows the line that moved it, the line that uses it, and the line with .clone added.">
</p>

Put `par` in front of a loop and it runs on every core. If the threads would race, it doesn't
compile:

<p align="center">
  <img src="assets/data-race.svg" width="820" alt="nozomi check race.nz: `found` is shared by every thread of this `par for`, so it can't be changed here. Help: count in an `Atomic`, or change the item itself with `par for mut`.">
</p>

`nozomi fix` makes the fixes that need no decision from you, and `nozomi explain data-race`
tells the longer story. Write `???` where you don't know what to put, and the error says which
type fits there.

## Rust crates, without bindings

`nozomi add regex` writes a crate into `package.toml`, and you call it as if it were written
in Nozomi:

```toml
[rust]
regex = "1"
```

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

`serde`, `clap`, `rusqlite`, `ratatui` and `nalgebra` work too, and so do derives and their
attributes, such as `#[arg(short, long)]`. [The crates we test](docs/rust-crates.md#examples)
each have a small program to copy from. Macros don't work yet, and async crates such as
`reqwest` and `sqlx` do, with [some limits](docs/rust-crates.md#async-crates).

`nozomi add --git <address>` adds a package written in Nozomi. To build exactly what is in
`package.lock`, write `nozomi build --locked --offline`.

Rust can call Nozomi too: `nozomi build --crate pricing.nz -o ../pricing` writes an
[ordinary Rust crate](docs/rust-crates.md#calling-nozomi-from-rust) for your Cargo project.

You can also do without crates: files, processes, sockets, JSON, channels and sorted maps are
in the [standard library](std).

## The rest of the box

- `match` knows when you forgot a case. Errors are values, and `try` marks each place where a
  function can stop early.
- Numbers that overflow stop the program, in release builds too. `+%` wraps around when you
  want that.
- Tests sit next to the code, and `nozomi test` shows both sides of a wrong `assert`.
- `nozomi why` shows which overflow and index checks stay in a function and what removes them,
  `nozomi why alloc` what gets memory, and `nozomi asm` the instructions.
- The formatter, linter, language server and benchmarks are all in the one `nozomi` command.
- Even [`Vector`](std/core/vector.nz) and the [hash map](std/core/map.nz) are written in Nozomi.
  Open one: they are short.

## How does it work?

Take [the tour](docs/tour.md) for a first look, or read [the whole language](docs/language.md)
on one page. [How the compiler works](ARCHITECTURE.md) follows a program from text to machine
code.

The [short examples](examples/short) show one thing each, with the same in Rust beside it, and
[`calculator.nz`](examples/calculator.nz) is a lexer, a parser and an interpreter in one file.
[`comparisons`](comparisons) has larger programs next to other languages: an
[order book](comparisons/order_book) that handles 83 million messages in a second (96 million
in Rust), a [ray tracer](comparisons/ray_tracer), two public contests, the One Billion Row
Challenge and `related_post_gen`, and [gzip](comparisons/deflate) in plain Nozomi, without
`unsafe`: it decompresses 212 MB in 0.2 s, 3.6 times as fast as Go's own. Python, which uses a
library in C for it, takes 0.18 s.

## Install

You need macOS or Linux, Git, a C compiler (`xcode-select --install`, or `sudo apt install
gcc`) and [Rust](https://rustup.rs) 1.95 or newer. It takes a few minutes. If you have just
installed Rust, open a new terminal first.

```sh
git clone https://github.com/nozomi-lang/nozomi
cd nozomi
cargo install --path crates/nozomi
nozomi run examples/orders.nz
```

Then make something of your own:

```sh
nozomi new shop
cd shop
nozomi run
```

[Installing Nozomi](docs/install.md) has the details, and [the commands](docs/commands.md)
are all on one page.

## Editors

There are extensions for VS Code and Zed, and a tree-sitter grammar for Neovim and
Helix. Nothing is published yet: [`editors`](editors) says how to install each from
a checkout.

The language server shows errors while you type, inlay hints for omitted parameter and return
types, an outline of the file, and help for the call that you are writing. It completes names,
goes to definitions, finds uses, formats, and offers fixes. A rename is checked before it
happens: if the new name would break the program, or mean something else somewhere, it says so
and changes nothing.

Any other editor that can start a language server needs three things: the command
`nozomi lsp`, which talks over stdin and stdout, and the endings `.nz` and `.nzi`.

## Where It Stands

Nozomi is young. You can write real programs in it today, and you should expect the
language to change under them. There are no releases yet, so you build it from source.

Still missing: Windows, a package registry ([packages](docs/packages.md) come from folders and
Git), and macros from Rust. C functions can be called [with an `extern`
block](docs/c-libraries.md). HTTP, with a client and a server, comes with the package
[`http`](packages/http). The borrow checker still refuses [some programs that are
correct](docs/ownership.md#what-it-costs). The
[issues](https://github.com/nozomi-lang/nozomi/issues) have the rest.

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
was for most of its life. I also like trains, and the Nozomi is the fastest
Shinkansen between Tokyo and Osaka.

## How It Is Made

Most of the code was written by AI models, so a lot goes into checking it. The same
programs run in the interpreter and as built programs, and must print the same. `rustc`
checks the borrows of every program that is built. Random and broken programs are fed to the
compiler, and every change has to pass more than 700 tests. That finds many mistakes, but not
all: please [report](https://github.com/nozomi-lang/nozomi/issues/new/choose) those you meet.

## Taking Part

There is plenty to do, and small changes count. [CONTRIBUTING.md](CONTRIBUTING.md) takes you
to a first pull request. The compiler, the formatter and the language server are about 100,000
lines of Rust, with their unit tests and the runtime, and use no crates at all. The library in
[`std`](std) is about 5,200 lines of Nozomi, and the best place to learn the language. If you
have a question, ask it [on Discord](https://discord.gg/AfRNMKqVrQ).

Code in Nozomi also comes from:

<a href="https://github.com/nozomi-lang/nozomi/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=nozomi-lang/nozomi" alt="Everybody who has sent code to Nozomi">
</a>

| Folder | What it holds |
| --- | --- |
| [`crates/nozomi_syntax`](crates/nozomi_syntax) | Tokens, indentation, the parser and the formatter |
| [`crates/nozomi_compiler`](crates/nozomi_compiler) | The type checker, interpreter and Rust backend |
| [`crates/nozomi`](crates/nozomi) | The `nozomi` command and the language server |
| [`docs`](docs) | The language, how ownership works, the commands, packages and Rust crates |
| [`std`](std) | The standard library: `.nz` is the code, `.nzi` its public types and docs |
| [`editors`](editors) | Extensions for VS Code and Zed, and a tree-sitter grammar |
| [`examples`](examples), [`comparisons`](comparisons) | Programs to read, alone and next to other languages |
| [`benches`](benches) | Programs that measure speed. `benches/rivals` has them with the best Rust and C++ libraries, and `benches/ai/run.py` measures how well an AI writes Nozomi |
| [`tests`](tests) | Nozomi programs with the output or errors they must give |

## Licence

[Apache 2.0 with the LLVM exception](LICENSE). Programs you build with Nozomi
are yours: you don't have to mention Nozomi or ship its licence with them.
