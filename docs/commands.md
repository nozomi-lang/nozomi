# All the Commands

| Command | What it does |
| --- | --- |
| `nozomi new name` | Starts a project in a new folder, with `git init`. `--lib` makes a [library package](packages.md#writing-a-package) instead of a program |
| `nozomi init` | Makes a project of this folder, and overwrites nothing. `--lib` as for `new`. Inside another project it says that the outer one doesn't use it |
| `nozomi add regex` | Adds a Rust crate to `package.toml`. With `--path folder` or `--git address` it adds a [package](packages.md) |
| `nozomi remove name` | Removes a package or a Rust crate from `package.toml` |
| `nozomi update` | Gets newer versions of the packages and Rust crates, and prints them. A name chooses one |
| `nozomi run file.nz` | Checks and runs a program, and `nozomi file.nz` is short for it. What follows the file goes to the program. It compiles only what the interpreter can't run, such as Rust crates, `async`, `par for` and `par_sort` |
| `nozomi run --check-unsafe file.nz` | Runs a program slowly, and stops at the first wrong use of memory. It needs Miri, and says how to install it |
| `nozomi eval 'expression'` | Prints what an expression gives, such as `7` for `1 + 2 * 3`. See [below](#one-expression) |
| `nozomi repl` | Tries Nozomi line by line from the standard input. See [below](#line-by-line) |
| `nozomi build file.nz` | Makes a native program. When it crashes, it shows the line and the calls that led there, as `run` does. It still exits with code 1 if the reader of its error output has closed the pipe. On a Mac it needs files in `~/Library/Caches/nozomi` for the calls, so another computer shows only the line. [Below](#what-nozomi-keeps) is all that it keeps |
| `nozomi build --debug file.nz` | Makes a program that is quick to build and slow to run. After a change in a program with hundreds of functions, `rustc` compiles only what changed. [Below](#what-a-debug-build-keeps) is what it keeps for that |
| `nozomi build --target-cpu=native file.nz` | Makes a program for the processor of this computer, which may not start on another. See [below](#for-which-processor) |
| `nozomi build --lto=thin file.nz` | Optimizes the program together with its Rust crates, which takes a few seconds more after each change. Use it for a program that spends its time in tiny functions of a crate; most others don't get faster |
| `nozomi build --lto=fat file.nz` | Optimizes the program, its Rust crates and Rust's library as one. It takes longest, and is only sometimes faster |
| `nozomi build --pgo file.nz -- args` | Runs the program once with these arguments, and builds it again for what it did most. It needs `llvm-profdata`, and says how to install it |
| `nozomi build --crate file.nz -o folder` | Makes a Rust crate of what the file's `.nzi` lists, for [a Cargo project](rust-crates.md#calling-nozomi-from-rust). With `--check` it writes nothing, and fails when the crate in the folder isn't what the file makes now. `--depfile path` writes a Makefile-style list of every `.nz`, `.nzi` and `package.toml` read |
| `nozomi check file.nz` | Reports every error and warning, without running anything |
| `nozomi lint file.nz` | The same, but a warning fails too, for CI. `--pedantic` adds stricter ones |
| `nozomi fix file.nz` | Makes the fixes that need no decision, for errors and warnings. With the main file of a program, in its modules too, and without a file in all of a project. The files must be committed, or add `--allow-dirty` |
| `nozomi explain code` | Explains an error or a warning, such as `use-after-move`. `--last` takes the last one |
| `nozomi guide` | Prints [the whole language](language.md) on one page, for an AI. There is a [skill](../skills/nozomi/SKILL.md) that uses it |
| `nozomi why function file.nz` | Shows the overflow and index checks that stay in a function, and why. See [below](#which-checks-stay) |
| `nozomi why alloc function file.nz` | Shows what a function gets memory for. See [below](#what-gets-memory) |
| `nozomi why reuse function file.nz` | Shows which new values can't use the memory of an old one again. See [below](#what-uses-memory-again) |
| `nozomi asm function file.nz` | Shows the instructions of a function in the built program. See [below](#the-instructions-of-a-function) |
| `nozomi types file.nz` | Shows the inferred types that can be named in the file |
| `nozomi interface file.nz` | Shows a draft of a module's `.nzi`, with `_` where the code doesn't say the type |
| `nozomi fmt file.nz` | Formats a file, and never changes what the program does. `--check` lists files that would change and exits non-zero without writing; `--diff` prints a unified diff for each file that would change without writing. What only the types can say, such as an `&` or a `()` that a call doesn't need, `nozomi check` finds and `nozomi fix` changes |
| `nozomi toolchain` | Shows which Rust `build` uses. `install` downloads one for Nozomi only, and `remove` removes it |
| `nozomi lsp` | Runs the [language server](../README.md#editors), which also shows [the types that a file leaves out](../editors/README.md#types-in-the-code) and [the parameters of a call](../editors/README.md#parameters-of-a-call) in an editor |
| `nozomi test` | Runs the functions with `#[test]` above them, and the examples in doc comments. `--promote` updates [`Test.record`](language.md#tests) in the source, and `--seed 2751` gives [`Test.check`](language.md#tests) the same inputs as in the run that showed this number |
| `nozomi bench` | Times the programs in the folder `benches` against the last run, and shows their memory. `--against <commit>` compares with an older version. A small difference can come from the place of a loop in the file, so on a Mac the program then races at 8 places, and the row says if it was [luck](../benches/METHOD.md#luck). `--places` does that for any program. In this repository it also compares with Rust, C++, Go and Python, and with the best Rust and C++ libraries: `--flagship` times only the programs that do a real job, and shows how big they are, and `--report` writes the results to a file |
| `nozomi bench --publish` | Times those that have a rival in plain Rust, C++, Go or Python carefully, without the libraries, and the tools in `comparisons` against real ones such as `grep`, and writes a file to `benches/results` and the page `benches/RESULTS.md`. It waits until the computer is quiet, and measures a benchmark again if other programs were busy meanwhile, or if Nozomi raced against itself and one looked faster. [How we measure](../benches/METHOD.md) says more |
| `nozomi bench --compile` | Times `check`, `build` and `run` for made-up programs of 1,000, 10,000, 100,000 and a million lines, next to Cargo and Go, and shows which step of the compiler takes the time. `--compile 10000` measures one size, and `--against <commit>` compares with an older version. [How Long the Compiler Takes](../benches/METHOD.md#how-long-the-compiler-takes) says more |
| `nozomi bench --page` | Writes that page and its charts again from the newest result file, without measuring |

## One Expression

`nozomi eval` is for a quick look at what something gives. Put the expression in single
quotes, so that the shell leaves it alone:

```sh
nozomi eval '"a,b,c".split "," |> .reversed'
```

It prints the value as `print` does, or as `#{x:?}` does for a type without `Display`, and
nothing for `()`. A whole number is an `i64` here if nothing says otherwise, which a program
needs written, as in `5i64`. It can also be a few lines, with `use` and `let`, and then the
last one is printed. `nozomi eval -` reads them from the standard input:

```sh
echo '[3, 1, 2].sorted' | nozomi eval -
```

## Line by Line

`nozomi repl` keeps the lines that worked and runs them with each new one. A line that
gives a value prints it; a `print` runs only when you type its line. A wrong line shows
its error, and what you typed before stays:

```text
$ nozomi repl
> let prices = [3.5, 2.0, 8.25]
> prices.sum
13.75
> let twice (x: f64) = x * 2.0
> prices.map twice
[7.0, 4.0, 16.5]
> pricse
error[unknown-name]: `pricse` is not defined
…
```

The lines from before run again each time, so one that writes a file writes it again. Ctrl-D ends
it. A line that needs a built program, such as one with `async` or a Rust
crate, is refused with a message that names `nozomi build`.

## Without Surprises

`nozomi run`, `build`, `check` and `test` download the packages and Rust crates that a program
needs, and write down their versions in `package.lock`. With `--locked` they fail if that file
would change, and with `--offline` they never use the network. [Using
Packages](packages.md#the-same-everywhere) says more.

## Again After Each Change

With `--watch`, `nozomi check`, `nozomi test` and `nozomi build` don't end: they run again
whenever you save a file, until you press Ctrl-C.

```sh
nozomi test --watch
```

They watch the `.nz` and `.nzi` files and the `package.toml` of the program, and of the
packages that it has from a folder. They leave out `target` and folders that start with a dot.
A last line says how long it took. The terminal is cleared between two runs, and `--no-clear`
leaves what was there.

## For Which Processor

On x86-64, `nozomi build` makes programs for processors with AVX2 (`x86-64-v3`). Most have
it since 2013, but a cheap Pentium or Celeron may not, also when it is newer. Without it,
the program stops at once and says why. This makes one that runs on all of them:

```sh
nozomi build --target-cpu=x86-64 file.nz
```

Or say it in `package.toml`, for every build of the program:

```toml
[build]
target-cpu = "x86-64"
```

On ARM, programs run on every 64-bit processor, and on a Mac on every one since the M1.
`nozomi run`, `nozomi test` and `nozomi build --debug` ignore this: they are quick to build.
Only Rust crates are the same for `check`, `run`, `test` and `build` if your computer has AVX2, so
they are built once.

## On the Main Thread

`main` runs on a thread of its own with a large stack, so a function can call itself very often. But
a Mac allows windows only on the main thread, the one that the system starts, and so do most crates
that open one. Say in `package.toml` that `main` stays there:

```toml
[build]
main-thread = true
```

This counts for `nozomi run`, `test` and `build`. The stack of the main thread is smaller: 512 MB
instead of 1 GB on a Mac, and on Linux what `ulimit -s` says, usually 8 MB.

## Which Checks Stay

A sum that gets too large stops the program, and so does an index outside of a list. Nozomi
leaves out the checks for that where it can show that they never fail. When a loop is slower
than you expect, `nozomi why` shows the ones that stay:

```sh
nozomi why main benches/fannkuch.nz
```

```
`main` keeps 21 checks in loops

benches/fannkuch.nz:19:7: overflow in `left -= 1`
    nothing shows that `left` is at least 1: a test for `left >= 1` before it removes the check
benches/fannkuch.nz:28:26: index in `cards[low]`
    nothing shows that the index is less than `cards.len`: a test for `low < cards.len` before it removes the check
…
```

Here `while left > 1` instead of `while left != 1` removes the first one. The second one is in
a loop that goes on while `low < high`, and `high` only gets smaller there. So a single
`if high < cards.len` before the loop removes all four checks of `cards` in it.

- A test for `i < xs.len` removes the check of `xs[i]`, `xs.len > 0` or `!xs.is_empty` that of
  `xs[0]`, and `a >= b` that of `a - b`. So does a `match` or a loop that shows the same. It
  counts until something changes the list or one of the numbers.
- Without a function, `nozomi why file.nz` shows how many checks each one keeps. In a project
  it needs no file either.
- A method is `Order.total`, or only `total`.
- The code in a closure counts as a loop, since it may run for each item of a list.
- For a function that is used with several types, it shows what stays for any of them.
- What the library checks inside its own functions isn't shown, nor what you test yourself,
  such as with `assert` or `.unwrap`.
- `+%`, `-%` and `*%` wrap around instead of stopping the program, so they have no check.

These are the checks that Nozomi leaves to `rustc`, which may still remove some of them.
[`nozomi asm`](#the-instructions-of-a-function) shows what is really there.

## What Gets Memory

To ask for memory takes time, most of all in a loop. `nozomi why alloc` shows where a function
does that, or calls something that can:

```sh
nozomi why alloc main benches/fannkuch.nz
```

```
`main` can get memory in 2 places in loops, and 2 outside of them

benches/fannkuch.nz:7:5: `order.push i`
    it gets more memory when there is no room left
benches/fannkuch.nz:21:21: `order.clone`
    it makes a copy of a `Vector<usize>`, with all that is in it

Outside of loops:
benches/fannkuch.nz:9:19: `Vector.filled size 0`
    it makes a new `Vector<usize>`
…
```

- Here `order.clone` runs for each order of the cards. One list that is made before the loop,
  and filled again in it, needs memory only once.
- "Can" means that it depends on the values: `push` only gets memory when the list is full.
- A `const` list is a part of the program. To index it, to loop over it or to pass it as a `&`
  needs no memory, but `let mut own = PRIMES` makes a new list.
- What a closure gets memory for is shown where the closure is written, and not where it is
  called.
- Nozomi can't look into Rust code, so a call of that is always shown. If the text it lends is
  copied into a `String`, that is said too. [Paths and Other Texts](rust-crates.md#paths-and-other-texts)
  has the rules.
- Without a function, it shows how many such places each one has.

As with the checks, this is what Nozomi leaves to `rustc`.

### What Uses Memory Again

A value of a type that contains itself, such as a tree, has its fields in memory of their own: a
box. A `match move` opens the box, and a new value of the same variant, or the same struct, goes
into it. So this function changes a tree without asking for memory:

```fsharp
let simplify (e: Expr) : Expr =
  match move e with
    | .Add (.Num 0) e | .Add e (.Num 0) -> simplify e
    | .Add a b -> .Add (simplify a) (simplify b)
    | e -> e
```

`nozomi why reuse` shows the new values that need a new box, though the code around them has
opened one that they fit into, and why. With `match e` instead of `match move e`, and `e: &Expr`:

```
`simplify` needs a new box in 1 place, and none in a loop

expr.nz:9:19: `.Add (simplify a) (simplify b)`
    `e` is only borrowed here: code that has the value itself could use its box again
```

If all goes well, it says that too: "`simplify` puts 1 new value into the box of an old one, and
wastes none".

- A box goes to one new value. If an arm makes two, the other one needs a new box.
- A loop, a closure or a future only uses boxes that are opened inside of it.
- When the old fields are dropped doesn't change. So if a pattern leaves some out with `..`, and
  the program has a type with an `impl Drop`, the box isn't used again.

## The Instructions of a Function

`nozomi asm` builds the program as `nozomi build` does, and shows the instructions that are
really in it for one function, below the lines that they are for:

```sh
nozomi asm main benches/fannkuch.nz
```

```
main: 560 instructions
…
    L1e4:
benches/fannkuch.nz:18: count[left - 1] = left
        str     x24, [x23, x24, lsl #3]
        sub     x24, x24, #0x1
    L1ec:
benches/fannkuch.nz:17: while left != 1
        cmp     x24, #0x1
        b.ne    L1e4
…
```

This is the whole loop that sets `count`. `nozomi why` lists three checks in it, and here you
see that `rustc` removed all of them.

- `rustc` puts many functions into the ones that call them. If nothing else is left of a
  function, `nozomi asm` shows its instructions there.
- A generic function is shown once for each type that it is used with.
- `L1e4` is a place in the function that a jump goes to.
- On x86-64, it uses Intel syntax: `mov rax, rbx` puts `rbx` into `rax`.
- It has no flags. The processor is the one that `package.toml` names, or else the usual one
  for `nozomi build`. What `--target-cpu`, `--lto` and `--pgo` change isn't shown.
- It reads the program with `otool` or `objdump`, and `atos` on a Mac or `addr2line`
  on Linux. They come with the linker that `nozomi build` needs.

## A Small Program

A program that prints one line has about 500 KB on a Mac, and most of that is Rust's library.
About 150 KB of it read the line numbers for a crash, and a program in Rust has that too.
If the size matters, remove the names of the functions:

```sh
nozomi build shop.nz
strip shop
```

That makes a program about 30% smaller. A crash still says what went wrong and where, but no
longer which calls led there. `nozomi build --lto=fat` leaves out more of Rust's library too. But
after `strip`, that is at most 4% less, and the build of a small program takes two seconds more.

A function that takes another function is in the program once for each one that it's given, as
with `impl Fn` in Rust: that's fast, but a very long one that's given a hundred different
functions makes the program larger and its build slower.

## What Nozomi Keeps

To be faster the next time, Nozomi keeps some files outside your projects, in the cache of
this computer: `~/Library/Caches/nozomi` on a Mac, `~/.cache/nozomi` on Linux.

| Folder | What is in it |
| --- | --- |
| `programs` | Programs that `nozomi build` made, and those that `nozomi run` and `nozomi test` had to |
| `lines` | On a Mac, the line numbers of built programs, for the calls that led to a crash |
| `changes` | Debug builds of files without a project: see [below](#what-a-debug-build-keeps) |
| `runtimes` | The compiled runtime of debug builds, which most programs share, and the part of every program that says what an error was and which calls led to it |
| `packages` | The [packages](packages.md) that programs use |
| `std` | Nozomi's library, for editors |
| `rustc-…` | What is in Rust's library, one folder for each version |
| `crates` | The Rust crates that Cargo built for your projects: see [below](#rust-crates-of-all-projects) |
| `work` | The files of commands that run now. After one that was stopped, the next one removes them |

All of it together, without `crates`, takes about 1 GB at most: builds look at it once a minute. If it is more, what
nobody used for the longest time goes first, but nothing that was used in the last minute. Packages
only go if they alone are more than that, since `--offline` can't fetch them again. With
`NOZOMI_CACHE` in the environment, the files go into that folder.

If nothing changed since the last `nozomi build` (the program, the options, the crates and
`rustc`), the next one leaves the program as it is, or writes it again from there.

You can always delete the whole folder. What a program needs is made again, or for a package,
downloaded again. On a Mac, a crash of a program built before then shows only its own line,
until you build it again.

`nozomi toolchain install` puts Rust in `~/.local/share/nozomi`. That stays until
`nozomi toolchain remove`. Miri keeps its own files, about 90 MB, in a folder of its own.

### Rust Crates of All Projects

Cargo builds the crates of all your projects in one folder, `crates` in the cache. So the second
project with `serde_json` doesn't build it again. Cargo itself decides what fits: another version
of a crate, other features, flags or variables, another `rustc` and another target each get a
build of their own.

- A project copies what it needs into its `target/nozomi`. On a Mac, and on some file systems of
  Linux, a copy takes no space until one of the two changes. A project that is built needs neither
  the folder nor Cargo, until its crates change.
- One project at a time can build crates there. Another one waits, and says so on a terminal.
- The folder takes about 2 GB at most. After a build that is more, the crates that no project
  used for the longest time go first, but nothing of the last minute.
- To empty it, delete `~/Library/Caches/nozomi/crates` on a Mac, or `~/.cache/nozomi/crates` on
  Linux, while no command of Nozomi builds something.
- If you chose a folder for Cargo yourself, crates are built there, and Nozomi never removes
  anything in it. That is `CARGO_TARGET_DIR` or `CARGO_BUILD_BUILD_DIR` in the environment, or
  `build-dir` in the `config.toml` of your `~/.cargo`.
- A project with [crates in folders](rust-crates.md#your-own-crates) of its own, `{ path = "../shop" }`, builds all
  its crates in its own `target/nozomi`. It asks Cargo after each change in
  them, or each time if one has a build script, and would often wait for others.
  So does everything with a Cargo older than 1.91.

### What a Debug Build Keeps

`nozomi build --debug` compiles a program in pieces: the runtime, the types, and some functions
in each of the others. So do `nozomi run` and `nozomi test`, if they have to build the program.
What `rustc` made of each piece stays. The next build compiles only the pieces that changed, and
the linker joins them with the others. A change inside a function changes one or
two small pieces. Most programs have the same runtime, so only the first one on a computer
compiles it. The types of a large program are in several pieces too: from about 3,000 lines
there are two, and up to sixteen. After a new or changed type, `rustc` compiles the piece with it,
and those that use it.

The generic code of a Rust crate is compiled with the piece that uses it, and is often much larger
than the piece. So `rustc` splits such a piece into up to 16 units, and compiles only those that
changed.

In a project that is in `target/nozomi/changes`, and for a file without a project in the
[cache](#what-nozomi-keeps). It takes about 20 MB for 10,000 lines, and with large Rust crates 10
to 30 MB more. The pieces of up to ten builds stay, if together they are at most three times as
large as the newest build. All programs of a project may take 1 GB, and then those that nobody
built for the longest time go first.

From about 130,000 lines, a single program could need more than 1 GB. It keeps nothing, and
`rustc` compiles all of it each time.

A piece is used again only if its code, all that it uses, the version of `rustc`, its options
and the Rust crates are the same. If a file is damaged or gone, it is made again.

On a Mac, the first start of a new program takes about a quarter of a second longer than the next
ones, also for a program that Cargo built. So after a change, `run` and `test` take that much longer
than `build --debug`.

You can always delete this folder too. On a Mac, the line numbers of the program are in there.

## Learning From a Run

`--pgo` is for a program that has a typical job. Give it that job after `--`:

```sh
nozomi build --pgo words.nz -- notes.txt
```

What the program prints in that run isn't shown. It has to end by itself, without an error.
Time both programs: most get faster, and a few slower.
