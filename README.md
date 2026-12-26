<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/nozomi-wordmark-dark.svg">
    <img src="assets/nozomi-wordmark.svg" width="360" alt="Nozomi">
  </picture>
</p>

<p align="center">
  <b>A fast, memory-safe systems language with clean syntax and no garbage collector.</b>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="docs/tour.md">Tour</a> ·
  <a href="docs/language.md">Language</a> ·
  <a href="examples">Examples</a> ·
  <a href="docs">Docs</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

Nozomi has Rust's kind of safety and far less typing. Memory is freed on time without
a garbage collector, a data race doesn't compile, and you never write a lifetime.

<table>
<tr><th>Nozomi</th><th>Rust</th></tr>
<tr><td valign="top">

```fsharp
enum State
  | OnTime
  | Late u32
  | Cancelled

struct Train
  name: String
  state: State

let note train =
  match train.state with
    | .OnTime -> "on time"
    | .Late n -> "#{n} min late"
    | .Cancelled -> "cancelled"

let show_board (trains: &[Train]) =
  for t in trains
    print "#{t.name}: #{note t}"
```

</td><td valign="top">

```rust
enum State {
    OnTime,
    Late(u32),
    Cancelled,
}

struct Train {
    name: String,
    state: State,
}

fn note(train: &Train) -> String {
    match train.state {
        State::OnTime => "on time".to_string(),
        State::Late(n) => format!("{n} min late"),
        State::Cancelled => "cancelled".to_string(),
    }
}

fn show_board(trains: &[Train]) {
    for t in trains {
        println!("{}: {}", t.name, note(t));
    }
}
```

</td></tr>
</table>

There are [five whole programs side by side](comparisons) in Nozomi, Rust, Go and Python.

The parameters of `main` are the arguments of the command, so this is a whole command-line tool,
`--top` included:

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

Run it like a script, or compile it to a native binary:

```sh
nozomi run examples/wordcount.nz LICENSE
nozomi build examples/wordcount.nz -o wordcount
./wordcount LICENSE --top 10
```

## Fast

Counting the words of a file with five million of them, each program written the way its
own people would write it:

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/speed-dark.svg">
    <img src="assets/speed.svg" width="640" alt="Nozomi 113 ms, Rust 139 ms, Go 223 ms, Python 503 ms">
  </picture>
</p>

And that is no lucky pick. `nozomi bench` races 46 more programs against the best Rust or C++
version of each: 23 beat it by more than 5%, and 43 are faster or within 10%, with every
overflow check on. [See the numbers](comparisons#time-and-memory).

## Errors that tell you what to do

Nozomi shows where a problem starts, where it ends, and the line that fixes it.

<p align="center">
  <img src="assets/error.svg" width="720" alt="nozomi check errors.nz: `name` was moved, so it can't be used here. It shows the line that moved it, the line that uses it, and the line with .clone added.">
</p>

`nozomi fix` applies the obvious fixes for you, and `nozomi explain use-after-move` tells
the longer story.

## Threads without data races

Put `par` in front of a loop and it runs on every core. If the loop isn't safe to share,
you hear about it before it runs:

<p align="center">
  <img src="assets/data-race.svg" width="820" alt="nozomi check race.nz: `found` is shared by every thread of this `par for`, so it can't be changed here. Help: count in an `Atomic`, or change the item itself with `par for mut`.">
</p>

## Rust crates, without bindings

Add a crate to `package.toml` and call it as if it were written in Nozomi:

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

JSON with `serde`, databases with `rusqlite`, command lines with `clap`, terminal screens with
`ratatui`: [the crates we test](docs/rust-crates.md#examples) each have a small program to copy
from.

## The rest of the box

- `match` knows when you forgot a case. Errors are values, and `try` marks each place where a
  function can stop early.
- Numbers that overflow stop the program, in release builds too. `+%` wraps around when you
  want that.
- Tests sit next to the code, and `nozomi test` shows both sides of a wrong `assert`.
- The formatter, linter, language server and benchmarks are all in the one `nozomi` command.
- The standard library is Nozomi all the way down to [`Vector`](std/core/vector.nz) and the
  [hash map](std/core/map.nz). Open one: they are short.

Take [the tour](docs/tour.md) for a first look, or read [the whole language](docs/language.md)
on one page.

## How does it work?

- [Memory safety without lifetimes](docs/ownership.md): what the compiler finds out by
  itself, what it refuses, and what that costs.
- [How the compiler works](ARCHITECTURE.md): the way of a program from text to machine code.
- [`calculator.nz`](examples/calculator.nz): a lexer, a parser and an interpreter in one file.

## Install

You need macOS or Linux, and [Rust](https://rustup.rs) 1.95 or newer. It takes about a
minute:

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

The extensions colour the code and start the language server. It completes names, shows
errors and warnings while you type, and has types and docs on hover. It goes to
definitions, finds uses, formats, and offers fixes. A rename is checked before it
happens: if the new name would break the program, or mean something else somewhere, it
says so and changes nothing.

Any other editor that can start a language server needs three things: the command
`nozomi lsp`, which talks over stdin and stdout, and the endings `.nz` and `.nzi`.

## Where It Stands

Nozomi is young. You can write real programs in it today, and you should expect the
language to change under them. There are no releases yet, so you build it from source.

Still missing: Windows, a package registry ([packages](docs/packages.md) come from folders
and Git), macros and async crates from Rust such as `tokio`, TLS and HTTP in the library, and C interop. The
borrow checker still refuses some programs that are correct. The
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
programs run in the interpreter and as built programs, and must print the same.
Random and broken programs are fed to the compiler, and every change has to pass
more than 300 tests. That finds many mistakes, but not all: please
[report](https://github.com/nozomi-lang/nozomi/issues/new/choose) those you meet.

## Taking Part

There is plenty to do, and small changes count. [CONTRIBUTING.md](CONTRIBUTING.md) takes you
to a first pull request, and [ARCHITECTURE.md](ARCHITECTURE.md) follows a program through the
compiler.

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
