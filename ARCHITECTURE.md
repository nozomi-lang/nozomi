# How the Compiler Works

For someone who knows Rust and wants to change something. All paths without a
folder are in `crates/nozomi_compiler/src`.

## The Way of a Program

```text
source ─ lexer ─ layout ─ parser ─┬─ tree ─ format            nozomi fmt
                                  └─ ast
                                      │
                                     link       all files become one
                                      │
                                     check      types
                                      │
                                     lower      the typed core
                                      │
                                   ownership    moves and borrows
                                      │
                          ┌───────────┴──────────┐
                    engine, or eval            ranges, rust, rustc
                      nozomi run                nozomi build
```

| Step | Open | What it does |
| --- | --- | --- |
| Lexer | `crates/nozomi_syntax/src/lexer.rs` | Text to tokens. Every byte belongs to a token, a space or a comment |
| Layout | `crates/nozomi_syntax/src/layout.rs` | Indentation becomes the start and end of blocks |
| Parser | `crates/nozomi_syntax/src/parser/` | One reading, two results: `ast.rs` has the meaning, for the compiler, and `tree.rs` every byte, for the formatter |
| Formatter | `crates/nozomi_syntax/src/format/` | A list of small passes over the text, each for one spelling |
| Link | `link.rs` | Joins the files of a program and the library into one, and gives each item its full name. A `.nzi` file says what is public |
| Check | `check/` | Gives everything a type, and finds missing cases in a `match`. The engine works out the constants for it (`check/constants.rs`), so one that stops is an error here |
| Lower | `lower/` | Writes the program again in a small language, `core.rs`: each generic function once for each type, and every copy, move and borrow written out |
| Ownership | `ownership/` | Finds uses after a move, and borrows that clash or last too long. `last_calls.rs` finds the calls that a function makes of itself as its last step and that can be a loop |
| Ranges | `ranges.rs` | Finds the arithmetic that can't overflow, so that it needs no check |
| Rust | `rust.rs`, `build.rs` | Prints the core as one Rust file, with `runtime.rs` in it, and gives it to `rustc`. A big program has its functions in modules, each a file (`rust/parts.rs`): `rustc` compiles modules at the same time, and some of its checks read a file again for every place that they look at |
| Engine | `engine/` | Makes steps from the core, and runs them for `nozomi run`. What it doesn't know yet runs in the interpreter |
| Interpreter | `eval.rs`, `builtins.rs` | Runs the `ast` that `link` made, after all the checks. The engine takes its place part by part |
| World | `world.rs` | What is around a program in either of them: its output, its clock, its limits, and the error that stops it |

`build.rs` calls the steps in this order, in `translate_program`, and those that only a build
needs in `translate_with`. `lint/` puts the
warnings together that the steps find on their way. `steps.rs` notes how long each of them
takes, for `nozomi bench --compile`. `parallel.rs` lets several threads look at the functions
of a large program, and gives what they found in the order of the functions.

The rest:

- **The runtime**, `runtime.rs` and `runtime/`, is Rust code that is pasted into each
  built program: stopping with a message, threads, tasks, sockets. `runtime/crash.rs` finds
  the calls that led to a crash in Rust's backtrace, with a table that `rust.rs` writes. That
  file, the output, the command line, the decimals, what a crash says and the small blocks of
  memory are the same in all programs, so `runtime_crate.rs` compiles them only once, as a crate.
  `runtime/large_stack.rs` starts `main` with room for a deep recursion.
- **The library**, `std/`, is Nozomi, and is built into the compiler. `x.nzi` lists
  what `x.nz` offers. `std/core` has the Vector, String and Map of built programs.
  `std/types/x.nzi` lists what the compiler knows by itself, such as the methods of a
  number. Only the reference reads it: `nozomi_web` gives all of the library as data.
- **Rust crates**, `rust_crates/`: `rustdoc` says what is in a crate, and `rust_crates/import.rs`
  makes Nozomi declarations of the part that a program uses.
- **A crate for Rust**, `export.rs`: `nozomi build --crate` runs the same steps for the
  functions that a `.nzi` lists. `lower/listed.rs` refuses what Rust can't have, and
  `rust/library.rs` prints the functions and types that Rust sees. `runtime/library.rs` has
  what differs from a program, `runtime/program.rs`: an error is a panic there.
- **Release builds**, `release.rs`: which processor a program is for, when `rustc` joins it
  with its Rust crates (`--lto`), and `--pgo`. `runtime/newer_cpu.rs` stops an x86-64 program on a
  processor that is too old. `nozomi run`, `test` and `--debug` use none of it. On ARM
  they share their crates with a usual release build; those of the other ways are apart.
- **Lines for a debugger**, `rust/lines.rs`: in what `rustc` compiles, each function of the program
  is on the lines that it has in Nozomi, in a file that `rustc` takes for the `.nz` file. With
  `--debug`, variables have their own names there, without the number that they have in the rest of
  the Rust. Only `--rust` shows the Rust without them. `editors/lldb` shows the values.
- **Debug builds in pieces**: `rust/apart.rs` prints a big program as many small crates that
  only declare each other's functions, so a change in one of them doesn't touch the others.
  `rust/needs.rs` finds what each needs from the types, and `rust/beside.rs` gives the types
  several crates if there are many.
  `pieces.rs` gives each to `rustc`, keeps the machine code under a hash of all that went into
  it, and links. `last_build.rs` says where, for which programs, and how much. If anything goes
  wrong there, `build.rs` builds the program as a whole.
- **Finding Rust**, `toolchain/`: every `rustc`, `cargo` and `rustdoc` comes from
  `toolchain::find`, which takes the one on `PATH` or Nozomi's own. `install.rs` has
  the files that it downloads, their sums, and how to take a newer Rust.
- **The command**, `crates/nozomi/src`: `main.rs` has the commands, `report.rs`
  prints what the compiler's `report.rs` draws, `crash.rs` says that Nozomi itself crashed, `lsp/` is
  the language server, and `../explain` has the pages of `nozomi explain`. It calls `analyze` in
  `build.rs`, which runs the same steps and keeps what they found.
- **The web page**, `crates/nozomi_web`: the checks, the formatter and the engine as
  one WebAssembly file, for a page that runs Nozomi in a browser. `exports.rs` is what the
  page sees. The engine asks its `World` for all that a browser does in another way, such as how
  deep calls can go: a page can't see how much of its stack is left, so `engine/room.rs` counts
  it, up to `World::max_nested`.

## Ideas That Explain the Rest

**There is an interpreter and a build.** `rustc` makes fast programs, but takes half
a second for the smallest one. The interpreter starts at once, so `nozomi run` feels
like a script. It can't run everything: programs with Rust crates, `async` or
`par for` are built by `nozomi run` too, and `must_build.rs` finds a few more. Both
must print the same, and most tests run a program both ways. The price is that a
built-in function often exists twice, in `builtins.rs` and in `runtime.rs` or
`std/core`.

So that it starts at once, `run` and `check` read a file of `std/core` only if the names
in the program suggest it (`Core::Guessed` in `link.rs`), and check a function of it
only when lowering comes to it (`check/waiting.rs`). The other functions of the library are
checked if something names them. If the guess was too small, lowering
says so, and the program is linked again with all of `std/core`. A function of it gets no
body there (`needs_no_body`), since its types say what it lends, unless there is a borrow or
a `fun` in what it is given. So write all types of a new one.

**The engine runs the core.** Lowering has done the hard part by then: each generic function
is there once for each type, and every copy, move and borrow is written out. So the engine has no
types to look up and no names:

- `engine/make.rs` turns each function that `main` needs into a tree of `Step`s (`steps.rs`). A
  variable is a number: its place on one stack of values. What a step does is chosen here, as
  "add two `u8`, and stop at an overflow". `make/library.rs` says which function of
  `engine/library/` does what one of the library does. If a program has something that `make`
  doesn't know, it gives back what that is, and the program runs as before. No program runs half in
  one and half in the other.
- `engine/run.rs` goes through the steps. A step can be asked for its value (`value`), or only for
  a number (`int`), a test (`test`) or nothing (`run`): `a + 1 < b` never makes a `Value`.
  A `break`, a `return` and an error are an `Out`, which goes up through Rust's `?`.
- A `Value` (`value.rs`) has 16 bytes and doesn't know its type. Where the type matters, as in
  `#{x:?}`, `==` and `clone`, the step has a `FormId`, which says how to read the value (`types.rs`).
  A number of 128 bits is a `Value::Int` if it fits in 64, and else a `Value::Wide` (`wide.rs`), so
  each number has only one form.
- A borrow is a place, not a pointer: a slot of the stack, and the way from there, as "field 2,
  item 7" (`place.rs`). The check of the borrows has shown that the value stays there, so this
  needs neither `unsafe` nor a count of who uses it. In a type that contains itself such a way could
  get long, so each value of it is a `Node`, and a borrow starts at the nearest one.
- A `fun` is made in one of two ways (`make/functions.rs`). In `xs.map fun x -> x + n`, the library
  calls it right there, so its body is a part of the function around it and uses the same slots
  (`Here`). One that a name or a field keeps is a function of its own (`Fun`), with what it took
  along: a borrow of a variable, or the value. What it takes is what a closure of Rust takes.
- A constant is there once (`make/constants.rs`), below the values of all functions, and each use
  looks at it or copies it. One that is only written down is made before the program starts. For one
  that takes some work, lowering puts a `constant.kept` around the value (`lower/constants.rs`), and
  the first use makes it: for one at the top of a file that the check can't work out, that is the
  start of `main`. One whose values end with an own `drop` has no such mark: every use makes them
  anew, as in a built program.
- The steps of a chain are a `Walk` around a `Walk` (`walk.rs`, `chain.rs`), and each is asked for
  its next item. So a chain that stops early does no more than the built program.
- A Map (`map.rs`) is the only collection that the engine has itself, next to the Vector. It keeps
  its entries in a row, so a way into it is "turn 7", as in a Vector, and a table finds the place of
  a key. `entries.rs` goes through them. A Set, a `SortedMap`, a `Heap` and the others run as the
  library has written them, and only `show.rs` knows that they are collections.
- Raw memory (`library/memory.rs`), which a `Block`, a `Pool` and a `Mutex` are made of, is a list in
  a `Node`, and a pointer is a borrow of one of its items. So a wrong use of it stops the engine, and
  never changes something else. A lock is only a flag, as everything runs on one thread.
- A value with several numbers, such as an `f32x8`, is a list of them, and `lanes.rs` goes through
  that one by one. This needs no registers, and still beats one step for each number.
- A type can have its own `==`, order or `clone`. `compare.rs` calls it also where such a value is in
  another one, and it is skipped for types without (`has_own`), which is most of them.
- A program with an own `drop` can see when each value ends (`ends.rs`). A value with such an end is
  a `Node`. When it goes, it comes into a list, and the machine goes through that before the next
  call and after each statement. `make/ends.rs` gives every value a slot, also one without a name,
  and a `Scope` empties the slots of a block from last to first. What `rust.rs` gives a variable of
  its own has a slot there too, so look at both when you change one. Programs without a `drop` have
  none of these steps. Nor do the parts of a program in which no type has such an end
  (`find_quiet`).
- A `&dyn Shape` is a variant (`make/dyns.rs`): its tag says which type the value has, and its field
  is the borrow of the value. A call of its method is a `match` over the tag, written where the call
  is, so an error shows the same calls as in the built program.

`NOZOMI_ENGINE=new` refuses what the engine doesn't know and says what that is, and
`NOZOMI_ENGINE=old` uses only the interpreter. Both are for tests.

**Nobody writes lifetimes.** Rust asks for them in signatures, because it checks each
function alone. Nozomi has the whole program: `ownership/lending.rs` reads the body of
each function to find which arguments its result borrows from, and callers use that.
`rust/lifetimes.rs` writes the same down as lifetimes, for `rustc`. Inside a function,
`graph.rs` writes the small steps and which can follow which, and `flow.rs` follows
them, to know what was moved before each step and which borrows are used after it.

**`rustc` checks once more.** The Rust that Nozomi writes is ordinary, so `rustc` finds
a wrong borrow that Nozomi missed. `rust.rs` remembers which Nozomi code each piece
came from, so the error still points at the `.nz` file. A program that `check` accepts
and `build` refuses is a bug here. In a few places `rustc` can't see a borrow: the
section about those is below.

**How a parameter is passed is inferred.** Without a type, it starts as a borrow. If the
body changes it, it becomes a `&mut`, and if the body keeps it, it is moved in.
`lower/` runs again until nothing changes. A check then lowers only the functions that a change
concerns (`lower/again.rs`), so what one reads about another goes into its `Notes`.

**Wrong borrows are shown beside wrong types.** The functions with a wrong type get no body, and
neither do those that need to know more of them than their written types say
(`lower/beside.rs`). Everything that is left has to be there too once the types are right:
`tests/beside_wrong_types.rs` breaks one function after another to see that. While
somebody types, the editor looks for these only after a pause. Until then, what it has shown stays
in the lines that the edit didn't touch (`lsp/late.rs`).

A callback parameter is passed as a borrow: a `&dyn Fn`, which several places and threads
can share. If a call anywhere gives a parameter a closure that changes something,
`lower/changing.rs` makes that parameter a `&mut dyn FnMut`. A function that can't have
one, such as one with a `par for`, is no error by itself. The call that gives it such a
closure is.

A function returned, chosen by branches or kept inside another value becomes
`Ty::Stored`. It moves and drops with its captures. The ownership graph carries
their borrows through it just as through a struct with a destructor. Rust gets
a boxed trait object with that lifetime. A closure with no captures has size
zero, so its box needs no allocation. Each call lends its arguments anew, so a
stored function can't keep one (`Act::Stored`). If any stored function with the
same signature changes a capture, all calls through that stored type need a
mutable borrow.

## Where `rustc` Can't See a Borrow

There only `check` is left, so a mistake is not a failed build but memory that is used after
it is gone, or changed twice at once. If you add such a place, add a line here, with what
makes it right, and a program in `tests/ownership-errors` that tries to break it.

| What hides it | What makes it right |
| --- | --- |
| `nz::unbound`: the future of a `fun` borrows what the `fun` owns or changes, and Rust has no way to say so | `flow.rs`: the borrow lasts as long as the future (`results`, `outlasts`), and what calls a `fun` several times at once is refused (`Act::Together`) |
| `nz::unbound` again, where a Rust crate calls the `fun` and keeps the future as long as it likes | `flow.rs` refuses a future that borrows from the `fun` itself (`Act::ForRust`). If the crate calls it only once, the `fun` goes along with its future (`called_once` in `rust/convert.rs`) |
| `*place` of a raw pointer in `std/`: `rustc` believes the signature | `of_core` in `lending.rs` reads the types of such a function: a `&` that is written in the result, or in a type of it, is a borrow of the first argument |
| Values that a `Channel` keeps behind its pointer | `kept_behind_pointer` in `lending.rs` |
| A `Mutex` keeps its value in a `Block`, which wouldn't stop a shorter borrow | No `Mutex` can hold a borrow |
| `start_task`: a task of a `Task.scope` is `'static` for Rust | The scope waits for its tasks, and stops them if it is dropped |
| `par for` gives its threads a raw pointer to the job | The call waits for all threads |
| `unsafe impl Send` and `Sync` for types of `std/` | `is_shareable`; with a Rust type inside, a `where` that `rustc` checks |

`nz::Stored`, `nz::Borrows` and `nz::Kept` look alike, but a marker in them keeps the
lifetime, so `rustc` does check those. An `AsyncFn` of a crate hides nothing either: its type
says that the future borrows from the `fun`. Functions that a crate awaits (`Program::sent`) can't
keep a future in a value at all, so they need no `unbound`.

## If You Want to Change X, Start in Y

| Change | Start in | Tests |
| --- | --- | --- |
| A function of the library | `std/`, and its line in the `.nzi` | `tests/programs` |
| A built-in method | `check/members.rs`, `builtins.rs`, `std/core` or `runtime.rs`, and its line in `std/types` | `tests/programs` |
| The text of an error | Search for its words in `crates/` | `tests/type-errors`, `tests/ownership-errors` |
| What an error offers as a fix | `fix.rs`, and where the error is made | `crates/nozomi/tests/fixes.rs` |
| Which method a wrong name suggests | `check/hints.rs` | `tests/type-errors` |
| Syntax | `crates/nozomi_syntax/src/parser/`, then `ast.rs` and all that `match` on it | `crates/nozomi_syntax/tests/fixtures` |
| How `nozomi fmt` writes something | `crates/nozomi_syntax/src/format/` | `format/tests.rs` next to it |
| A warning | `lint/walk.rs` | `tests/lints` |
| What a type is found to be | `check/expressions.rs`, `check/members.rs` | `tests/type-errors` |
| A wrong borrow that is accepted | `ownership/graph.rs` | `tests/ownership-errors` |
| A program that runs but doesn't build | `nozomi build --rust file.nz`, then `lower/` or `rust.rs` | `tests/programs` |
| Calls of Rust crates | `rust_crates/import.rs`, `lower/rust_calls.rs` | `tests/rust-crates` |
| What Rust code can call | `export.rs`, `lower/listed.rs`, `rust/library.rs` | `crates/nozomi/tests/crate_for_rust.rs` |
| Sockets, tasks, threads | `runtime/` | `tests/native` |
| The language server | `crates/nozomi/src/lsp/mod.rs` | `crates/nozomi/tests/lsp.rs` |
| Colours in editors | `editors/README.md` | `crates/nozomi_syntax/tests/editors.rs`, `editors/tree-sitter-nozomi/test` |

## The Tests

The folders in `tests/` hold Nozomi programs and what they must print or which errors
they must give. `crates/nozomi_compiler/tests` runs them. `native.rs` builds what
`programs.rs` runs, in both engines. Fuzzing is part of the tests: `random_edits.rs` and
`crates/nozomi_syntax/tests/mutations.rs` break programs at random, and nothing may
crash. `cargo run --release --example fuzz -- 1 10000` in `crates/nozomi_syntax` does
that for longer. `random_programs.rs` makes small typed programs and checks that `check`,
`run` and `build` agree, `random_pages.rs` changes values of a Rust crate and compares
them with the same ones of Nozomi, `fuzz_library.rs` checks the standard library against
Rust's (and `Json` against `serde_json`), and `crates/nozomi/tests/fuzz_tools.rs`
runs the same generator against `fmt`, `fix`, `lsp` and `types`. `older_parser.rs`
compares the parser with an older one on every program, so that no right line is taken for one of
another language: run it after a change to what is said about other languages. To run any of
them for longer locally:

```sh
NOZOMI_FUZZ_SECONDS=600 NOZOMI_FUZZ_SEED=1 cargo test --release -p nozomi_compiler --test random_programs -- --nocapture
NOZOMI_FUZZ_SECONDS=600 NOZOMI_FUZZ_SEED=1 cargo test --release -p nozomi_compiler --test random_pages -- --nocapture
NOZOMI_FUZZ_SECONDS=600 NOZOMI_FUZZ_SEED=1 cargo test --release -p nozomi_compiler --test fuzz_library -- --nocapture
NOZOMI_FUZZ_SECONDS=600 NOZOMI_FUZZ_SEED=1 cargo test --release -p nozomi --test fuzz_tools -- --nocapture
```
