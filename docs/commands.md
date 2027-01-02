# All the Commands

`nozomi --help` lists them with every option. In a project, `run`, `build`, `check` and `why`
need no file: they take `src/main.nz`.

## Every Day

| Command | What it does |
| --- | --- |
| `nozomi file.nz` | Checks and runs a program, as `nozomi run file.nz` does. It shows errors, and no warnings. What follows the file goes to the program |
| `nozomi check file.nz` | Reports every error and warning, without running the program. If that has Rust crates, [their `build.rs` and macros run](../SECURITY.md) |
| `nozomi fix file.nz` | Makes the fixes that need no decision, in the modules of the program too, and shows what is left. Without a file it takes the whole project. The files that you name can be new ones: `nozomi fix main.nz shop.nz`. All others have to be in a Git commit, so that you can go back: `git add -A && git commit -m start` makes the first one. `--allow-dirty` goes without |
| `nozomi explain code` | Explains an error or a warning, such as `use-after-move`. `--last` takes the last one |
| `nozomi guide Map` | Shows what a type or a module of the library has. Without a name it prints [the whole language](language.md), for an AI. There is a [skill](../skills/nozomi/SKILL.md) that uses it |
| `nozomi fmt file.nz` | Formats a file, and never changes what the program does. `--check` only lists the files that would change, and fails if there are any. `--diff` shows the changes |
| `nozomi test` | Runs the functions with `#[test]` above them, and the examples in doc comments. A file or a part of a name chooses some. `--promote` updates [`Test.record`](language.md#tests), and `--seed 2751` gives [`Test.check`](language.md#tests) the inputs of an earlier run again |
| `nozomi build file.nz` | Makes a native program. [Below](#ways-to-build) are its options |
| `nozomi eval '1 + 2'` | Prints what an expression gives. See [below](#one-expression) |
| `nozomi repl` | Tries Nozomi line by line. See [below](#line-by-line) |

## A Project

| Command | What it does |
| --- | --- |
| `nozomi new name` | Starts a project in a new folder, with `git init`. `--lib` makes a [library package](packages.md#writing-a-package) instead of a program. In a Cargo workspace whose `members` take the folder in, it says what to add to `exclude`, and changes nothing |
| `nozomi init` | Makes a project of this folder, and overwrites nothing. `--lib` is as for `new`. Like `new`, it says what a workspace needs, and changes nothing there |
| `nozomi add regex` | Adds a Rust crate to `package.toml`. `--features derive,env` chooses features of it. With `--path folder` or `--git address` it adds a [package](packages.md). A folder with a `Cargo.toml` and no `package.toml` is a Rust crate: `--path` writes its line under `[rust]`, with the name from that `Cargo.toml` |
| `nozomi remove name` | Removes a package or a Rust crate |
| `nozomi update` | Gets newer versions of all of them, or of the one that you name, and prints them |
| `nozomi lint file.nz` | The same as `check`, but a warning fails too, for CI. `--pedantic` adds stricter ones |
| `nozomi interface file.nz` | Shows a draft of a module's `.nzi`, with `_` where the code doesn't say the type. `--write` makes the file, and takes out of `file.nz` what may only be in one of them, such as an enum. It never changes a `.nzi` that is there |
| `nozomi toolchain` | Shows which Rust `build` uses. `install` downloads one for Nozomi only, `remove` removes it, and `use own` [takes it](install.md#the-rust-that-builds-your-programs) even if yours is new enough, until `use path` |

## A Look Inside

| Command | What it does |
| --- | --- |
| `nozomi types file.nz` | Shows the file with the types that were inferred |
| `nozomi why function file.nz` | Shows the overflow and index checks that stay in a function. See [below](#which-checks-stay) |
| `nozomi why alloc function file.nz` | Shows what a function gets memory for. See [below](#what-gets-memory) |
| `nozomi why reuse function file.nz` | Shows which new values can't use the memory of an old one again. See [below](#what-uses-memory-again) |
| `nozomi asm function file.nz` | Shows the instructions of a function in the built program. See [below](#the-instructions-of-a-function) |
| `nozomi run --check-unsafe file.nz` | Runs a program slowly, and stops at the first wrong use of memory. It needs Miri, and says how to install it |
| `nozomi bench` | Times the programs in the folder `benches` against the last run, and shows their memory. `--against <commit>` compares with an older version. [How We Measure](../benches/METHOD.md) says more, also about the benchmarks of Nozomi itself |
| `nozomi lsp` | Runs the [language server](../README.md#editors) for an editor |

## One Expression

Put the expression in single quotes, so that the shell leaves it alone:

```sh
nozomi eval '"a,b,c".split "," |> .reversed'
```

```text
["c", "b", "a"]
```

A whole number is an `i64` here if nothing says otherwise, which a program needs written, as in
`5i64`. It can also be a few lines, with `use` and `let`, and then the last one is printed. With
`-` they come from the standard input:

```sh
echo '[3, 1, 2].sorted' | nozomi eval -
```

```text
[1, 2, 3]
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

The lines from before run again each time, so one that writes a file writes it again. One that reads
the input, as `Io.read_line` does, finds nothing there, because it holds your lines. Ctrl-D ends it. A line that needs a built program, such as one with `async` or a Rust crate, is refused.

## Again After Each Change

With `--watch`, `nozomi check`, `nozomi test` and `nozomi build` run again whenever you save a
file, until you press Ctrl-C:

```sh
nozomi test --watch
```

They watch the `.nz` and `.nzi` files and the `package.toml` of the program, and of its packages in
folders. The terminal is cleared between two runs, and `--no-clear` leaves what was there.

## Without Surprises

`run`, `build`, `check` and `test` download the packages and crates that a program needs, and write
their versions into `package.lock`. With `--locked` they fail if that file would change, and with
`--offline` they never use the network. [Using Packages](packages.md#the-same-everywhere) says more.

## Ways to Build

`nozomi run` starts at once, as it only compiles what its interpreter can't do: Rust crates, C
libraries, `async`, `par for` and `par_sort`. `nozomi build` takes longer and makes a fast program.
When that crashes, it shows the line and the calls that led there. On a Mac the calls are in
[the cache](#what-nozomi-keeps), so another computer shows only the line.

A function that calls itself forever fills the stack. On a Mac with an Apple chip the program shows
these calls too. Elsewhere it only says `stack overflow`.

| Option | What it does |
| --- | --- |
| `-o path` | Gives the program another name |
| `--debug` | Makes a program that is quick to build and slow to run. After a change, `rustc` compiles only [what changed](#what-a-debug-build-keeps) |
| `--target-cpu=native` | Makes a program for the processor of this computer, which may not start on another. See [below](#for-which-processor) |
| `--lto=thin` | Optimizes the program together with its Rust crates, which takes a few seconds more after each change. It helps a program that spends its time in tiny functions of a crate, and few others |
| `--lto=fat` | Optimizes the program, its crates and Rust's library as one. It takes longest, and is only sometimes faster |
| `--pgo file.nz -- args` | Runs the program once with these arguments, and builds it again for what it did most. See [below](#learning-from-a-run) |
| `--crate file.nz -o folder` | Makes [a Rust crate](rust-crates.md#calling-nozomi-from-rust) of what the file's `.nzi` lists. With `--check` it writes nothing, and fails when the crate in the folder is out of date. `--depfile path` writes a list of all files that it read |
| `--c file.nz -o folder` | Makes [a library for C](c-libraries.md#calling-nozomi-from-c), with a header |

### For Which Processor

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
`nozomi run`, `nozomi test` and `nozomi build --debug` ignore this.

### Learning From a Run

`--pgo` is for a program that has a typical job. Give it that job after `--`:

```sh
nozomi build --pgo words.nz -- notes.txt
```

What the program prints in that run isn't shown. It has to end by itself, without an error. Time
both programs: most get faster, and a few slower. It needs `llvm-profdata`, and says how to install
it.

### A Small Program

A program that prints one line has about 500 KB on a Mac, and most of that is Rust's library. If
the size matters, `strip shop` removes the names of the functions, and makes it about 30% smaller.
A crash then still says what went wrong and where, but not which calls led there. `--lto=fat`
saves at most 4% more.

A function that takes another function is in the program once for each one that it's given, as with
`impl Fn` in Rust. That's fast, but a very long one with a hundred different functions makes the
program larger and its build slower.

### On the Main Thread

`main` runs on a thread of its own with a large stack, so a function can call itself very often. But
a Mac allows windows only on the main thread, the one that the system starts, and so do most crates
that open one. Say in `package.toml` that `main` stays there:

```toml
[build]
main-thread = true
```

This counts for `nozomi run`, `test` and `build`. The stack of the main thread is smaller: 512 MB
instead of 1 GB on a Mac, and on Linux what `ulimit -s` says, usually 8 MB.

### For a Debugger

`lldb` stops at the lines of every program, and with `--debug` it shows the variables too:

```sh
nozomi build --debug cart.nz -o cart
lldb cart
```

An optimised program has only lines, and some of them are gone. Stepping into the library shows the
Rust that Nozomi made of it. How to see texts and lists as Nozomi prints them, and how to set a
breakpoint in VS Code, is in
[`editors`](https://github.com/nozomi-lang/nozomi/tree/main/editors#a-debugger).

## Which Checks Stay

A sum that gets too large stops the program, and so does an index outside of a list. Nozomi
leaves out the checks for that where it can show that they never fail. When a loop is slower
than you expect, `nozomi why` shows the ones that stay. In this program it is four:

```fsharp steps.nz
/// The smallest step from one price to the next.
let main () =
  let prices = [30u32, 32, 39, 41]
  let mut least = u32.MAX
  let mut i: usize = 1

  while i != prices.len
    least = least.min (prices[i] - prices[i - 1])
    i += 1

  print least
```

```sh
nozomi why main steps.nz
```

```text
`main` keeps 4 checks in loops

steps.nz:8:23: overflow in `prices[i] - prices[i - 1]`
    nothing shows that `prices[i]` is at least `prices[i - 1]`, and Nozomi only follows the limits of variables
steps.nz:8:31: index in `prices[i]`
    nothing shows that the index is less than `prices.len`: a test for `i < prices.len` before it removes the check
…
```

With `while i < prices.len`, only the first one is left.

- A test for `i < xs.len` removes the check of `xs[i]`, `xs.len > 0` or `!xs.is_empty` that of
  `xs[0]`, and `a >= b` that of `a - b`. So does a `match` or a loop that shows the same. It
  counts until something changes the list or one of the numbers.
- `+%`, `-%` and `*%` wrap around instead of stopping the program, so they have no check.
- Without a function, `nozomi why file.nz` shows how many checks each one keeps. A method is
  `Order.total`, or only `total`.
- The code in a closure counts as a loop, since it may run for each item of a list.
- For a function that is used with several types, it shows what stays for any of them.
- What the library checks inside its own functions isn't shown, nor what you test yourself,
  such as with `assert` or `.unwrap`.

These are the checks that Nozomi leaves to `rustc`, which may still remove some of them.
[`nozomi asm`](#the-instructions-of-a-function) shows what is really there.

## What Gets Memory

To ask for memory takes time, most of all in a loop. `nozomi why alloc` shows where a function
does that, or calls something that can:

```fsharp words.nz
/// Every word of a text that is longer than three letters, once.
let main () =
  let text = "the train to the town"
  let mut seen = []

  for word in text.words
    let word = word.clone
    if word.len > 3 && !(seen.contains word) then seen.push word

  print "#{seen:?}"
```

```sh
nozomi why alloc main words.nz
```

```text
`main` can get memory in 2 places in loops, and 1 outside of them

words.nz:7:16: `word.clone`
    it makes a copy of a `String`, with all that is in it
words.nz:8:51: `seen.push word`
    it gets more memory when there is no room left

Outside of loops:
words.nz:10:3: `print "#{seen:?}"`
    it puts the line together before it prints it
```

- The `.clone` runs for each word, also for those that are left out. Without that line, `seen`
  borrows its words from `text`, and nothing is copied.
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

`nozomi why reuse simplify expr.nz` shows the new values that need a new box, though the code around
them has opened one that they fit into. With `match e` instead of `match move e`, and `e: &Expr`:

```text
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

`nozomi asm` builds the program as `nozomi build` does, and shows the instructions that are really
in it for one function, below the lines that they are for:

```sh
nozomi asm main benches/fannkuch.nz
```

```text
main: 429 instructions
…
    L114:
benches/fannkuch.nz:18: count[left - 1] = left
        str     x27, [x26, x27, lsl #3]
        sub     x27, x27, #0x1
    L11c:
benches/fannkuch.nz:17: while left != 1
        cmp     x27, #0x1
        b.ne    L114
…
```

This is the whole loop that sets `count`, on a Mac. `nozomi why` lists three checks in it, and here
you see that `rustc` removed all of them.

- `rustc` puts many functions into the ones that call them. If nothing else is left of a
  function, `nozomi asm` shows its instructions there.
- A generic function is shown once for each type that it is used with.
- `L1e4` is a place in the function that a jump goes to.
- On x86-64, it uses Intel syntax: `mov rax, rbx` puts `rbx` into `rax`.
- What `--target-cpu`, `--lto` and `--pgo` change isn't shown.
- It reads the program with `otool` or `objdump`, and `atos` on a Mac or `addr2line`
  on Linux. They come with the linker that `nozomi build` needs.

## What Nozomi Keeps

To be faster the next time, Nozomi keeps some files outside your projects, in
`~/Library/Caches/nozomi` on a Mac and `~/.cache/nozomi` on Linux. `NOZOMI_CACHE` in the environment
names another folder.

| Folder | What is in it |
| --- | --- |
| `programs` | Programs that `nozomi build` made, and those that `nozomi run` and `nozomi test` had to |
| `lines` | On a Mac, the line numbers of built programs, for the calls that led to a crash |
| `changes` | [Debug builds](#what-a-debug-build-keeps) of files without a project |
| `runtimes` | The compiled runtime of debug builds, and the part of every program that reports a crash |
| `packages` | The [packages](packages.md) that programs use |
| `std`, `rustc-…` | Nozomi's library, for editors, and what is in Rust's library |
| `crates` | The [Rust crates](#rust-crates-of-all-projects) that Cargo built for your projects |
| `work` | The files of commands that run now |

Without `crates`, all of it takes about 1 GB at most. What nobody used for the longest time goes
first, and packages last, since `--offline` can't fetch them again.

You can always delete the whole folder: what a program needs is made or downloaded again. On a Mac,
a crash of a program built before then shows only its own line, until you build it again.

`nozomi toolchain install` puts Rust in `~/.local/share/nozomi`, which stays until `nozomi toolchain
remove`. Miri keeps about 90 MB in a folder of its own.

### Rust Crates of All Projects

Cargo builds the crates of all your projects in one folder, so the second project with `serde_json`
doesn't build it again. Another version, other features or another `rustc` get a build of their own.

- A project copies what it needs into its `target/nozomi`. On a Mac, and on some file systems of
  Linux, a copy takes no space until one of the two changes.
- One project at a time can build crates there. Another one waits, and says so on a terminal.
- The folder takes about 2 GB at most. To empty it, delete it while no command of Nozomi runs.
- If you chose a folder for Cargo yourself, crates are built there, and Nozomi never removes
  anything in it. That is `CARGO_TARGET_DIR` or `CARGO_BUILD_BUILD_DIR` in the environment, or
  `build-dir` in the `config.toml` of your `~/.cargo`.
- A project with [crates in folders](rust-crates.md#your-own-crates), `{ path = "../shop" }`, builds
  all its crates in its own `target/nozomi`. So does everything with a Cargo older than 1.91.

### What a Debug Build Keeps

`nozomi build --debug`, and `nozomi run` and `nozomi test` if they have to build, compile a program
in pieces. The next build compiles only the pieces that changed, and links them with the others. A
change inside a function changes one or two small ones. After a new or changed type, `rustc` also
compiles those that use it.

- The pieces are in `target/nozomi/changes` of a project, and otherwise in the cache. They take about
  25 MB for 10,000 lines, and 10 to 30 MB more with large Rust crates.
- All programs of a project may take 1 GB, and then the oldest go first. From about 110,000 lines, a
  single program could need more than that. It keeps nothing, and `rustc` compiles all of it.
- On a Mac, the first start of a new program takes about a quarter of a second longer than the next
  ones, also for a program that Cargo built. So after a change, `run` and `test` take that much
  longer than `build --debug`.
- You can always delete this folder too. On a Mac, the line numbers of the program are in there.

## When Nozomi Itself Crashes

An error about your program has a line of it. When a command says "Nozomi itself crashed" instead,
the mistake is in Nozomi. It shows the command, the versions and the place, and where to
[report it](https://github.com/nozomi-lang/nozomi/issues/new/choose). It sends nothing by itself. An
editor shows the same text once, and the language server goes on.

With `RUST_BACKTRACE=1` in the environment, it also shows the calls that led there.
