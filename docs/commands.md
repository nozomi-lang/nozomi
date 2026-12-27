# All the Commands

| Command | What it does |
| --- | --- |
| `nozomi new name` | Starts a project in a new folder, with `git init` |
| `nozomi init` | Makes a project of this folder, and overwrites nothing |
| `nozomi run file.nz` | Checks and runs a program. It compiles only what the interpreter can't run, such as Rust crates, `async` and `par for` |
| `nozomi run --check-unsafe file.nz` | Runs a program slowly, and stops at the first wrong use of memory. It needs Miri, and says how to install it |
| `nozomi eval 'expression'` | Prints what an expression gives, such as `7` for `1 + 2 * 3`. See [below](#one-expression) |
| `nozomi build file.nz` | Makes a native program. When it crashes, it shows the line and the calls that led there, as `run` does. It still exits with code 1 if the reader of its error output has closed the pipe. On a Mac it needs files in `~/Library/Caches/nozomi` for the calls, so another computer shows only the line |
| `nozomi build --debug file.nz` | Makes a program that is quick to build and slow to run. After a change in a program with hundreds of functions, `rustc` compiles only what changed. [Below](#what-a-debug-build-keeps) is what it keeps for that |
| `nozomi build --target-cpu=native file.nz` | Makes a program for the processor of this computer, which may not start on another. See [below](#for-which-processor) |
| `nozomi build --lto=fat file.nz` | Optimizes the program, its Rust crates and Rust's library as one. It takes longer than the usual way, and is only sometimes faster |
| `nozomi build --pgo file.nz -- args` | Runs the program once with these arguments, and builds it again for what it did most. It needs `llvm-profdata`, and says how to install it |
| `nozomi build --crate file.nz -o folder` | Makes a Rust crate of what the file's `.nzi` lists, for [a Cargo project](rust-crates.md#calling-nozomi-from-rust). With `--check` it writes nothing, and fails when the crate in the folder isn't what the file makes now |
| `nozomi check file.nz` | Reports every error and warning, without running anything |
| `nozomi lint file.nz` | The same, but a warning fails too, for CI. `--pedantic` adds stricter ones |
| `nozomi fix file.nz` | Makes the fixes that need no decision, for errors and warnings. With the main file of a program, in its modules too. The files must be committed, or add `--allow-dirty` |
| `nozomi explain code` | Explains an error or a warning, such as `use-after-move`. `--last` takes the last one |
| `nozomi guide` | Prints [the whole language](language.md) on one page, for an AI. There is a [skill](../skills/nozomi/SKILL.md) that uses it |
| `nozomi types file.nz` | Shows the inferred types that can be named in the file |
| `nozomi interface file.nz` | Shows a draft of a module's `.nzi`, with `_` where the code doesn't say the type |
| `nozomi fmt file.nz` | Formats a file |
| `nozomi toolchain` | Shows which Rust `build` uses. `install` downloads one for Nozomi only, and `remove` removes it |
| `nozomi lsp` | Runs the [language server](../README.md#editors), which also shows [the types that a file leaves out](../editors/README.md#types-in-the-code) and [the parameters of a call](../editors/README.md#parameters-of-a-call) in an editor |
| `nozomi test` | Runs the functions with `#[test]` above them, and the examples in doc comments |
| `nozomi bench` | Times the programs in the folder `benches` against the last run, and shows their memory. `--against <commit>` compares with an older version. In this repository it also compares with Rust, C++, Go and Python, and with the best Rust and C++ libraries: `--flagship` times only the programs that do a real job, and shows how big they are, and `--report` writes the results to a file |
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
nothing for `()`. A whole number is an `i64` here if nothing says otherwise. It can also be a
few lines, with `use` and `let`, and then the last one is printed. `nozomi eval -` reads
them from the standard input:

```sh
echo '[3, 1, 2].sorted' | nozomi eval -
```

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

## What a Debug Build Keeps

For a program with more than 250 functions, counting those that it uses from the library,
`nozomi build --debug` keeps what `rustc` made of it. The next build compiles only what
changed. It is in `target/nozomi/changes` of a project, and in the cache of this computer
for files without one: `~/Library/Caches/nozomi/changes` on a Mac, `~/.cache/nozomi/changes`
on Linux.

Each of these folders takes 1 GB at most. If that isn't enough, the programs that nobody
built for the longest time go first. From about 60,000 lines, a single program would need
more than that: it keeps nothing, and `rustc` compiles all of it each time.

You can always delete the folder. But on a Mac, the line numbers of a program are in there:
without it, a crash shows only its own line until you build again.

## Learning From a Run

`--pgo` is for a program that has a typical job. Give it that job after `--`:

```sh
nozomi build --pgo words.nz -- notes.txt
```

What the program prints in that run isn't shown. It has to end by itself, without an error.
Time both programs: most get faster, and a few slower.
