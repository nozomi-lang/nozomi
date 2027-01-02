# Taking Part

Nozomi is young, so there is a lot to do, and small changes count. This page has
all you need for a first pull request. If something here isn't clear, ask
[on Discord](https://discord.gg/AfRNMKqVrQ).

## Set Up

You need macOS or Linux, and [Rust](https://rustup.rs) 1.95 or newer. Fork the
repository on GitHub, and clone your fork:

```sh
git clone https://github.com/<your name>/nozomi && cd nozomi
rustup component add rust-src rustfmt clippy
```

Then run some tests:

```sh
cargo test --test type_errors                                 # one file of tests
cargo test ownership_mistakes                                 # those with this in their name
NOZOMI_ONLY=name cargo test --test native native_programs     # one program in a folder test
NOZOMI_ONLY=name cargo test --test programs programs_run      # the same in the interpreter
cargo test                                                    # all of them
```

The first line takes about a minute, because it builds the compiler. All tests take
about ten minutes on a fast laptop, since they build hundreds of programs. While you
work, run the files that belong to your change, and all of them once before you send it.

The first full run needs the network, because some tests use Rust crates. The tests of
`--check-unsafe` pass without checking anything if
[Miri](https://github.com/rust-lang/miri) isn't installed. The one that compiles the
compiler for a web page needs `rustup target add wasm32-unknown-unknown`.

`cargo run guide` shows the whole language on one page.

## Try a Change

The library in `std/` is built into the compiler, so a change there needs a new
build too:

```sh
cargo build
target/debug/nozomi run examples/orders.nz
target/debug/nozomi build --rust examples/orders.nz   # the Rust it becomes
```

Most tests are Nozomi programs, and need no Rust:

| Folder | A test is |
| --- | --- |
| `tests/programs` | `x.nz`, and `x.out` with what it prints. It runs in the interpreter and as a built program |
| `tests/native` | The same, for what the interpreter can't run. Where `nozomi run` ends in another way, a `.run.err` says how |
| `tests/type-errors` | `x.nz`, and `x.expect` with its errors |
| `tests/ownership-errors` | The same, for moves and borrows, with line numbers |
| `tests/lints` | The same, for warnings |
| `tests/build-errors` | `x.nz` that only the interpreter runs yet, `x.expect` with the errors of `nozomi build`, and `x.out` |

`tests/popular-crates` has a program for each of 105 popular crates. They download and build
hundreds of crates, so they run only when you ask for it, which takes about ten minutes. Do that
after a larger change of how Nozomi reads crates:

```sh
cargo test -p nozomi --test popular_crates -- --ignored
```

You write the `.out` or `.expect` file yourself. If it's wrong, the failing test shows
what it got instead.

[ARCHITECTURE.md](ARCHITECTURE.md) says where to start for each kind of change.

## Pick Something

The [issues](https://github.com/nozomi-lang/nozomi/issues) have labels:

- [`good first issue`](https://github.com/nozomi-lang/nozomi/labels/good%20first%20issue)
  needs little knowledge of the compiler. It says which files to open, and when it is
  done. Start with one of these.
- `size: small` is a change in one place.
- [`help wanted`](https://github.com/nozomi-lang/nozomi/labels/help%20wanted) is
  bigger, and nobody is on it.
- `area: …` says which part it is about.

Say in the issue that you are working on it, and ask there if you get stuck. These parts
want help the most:

- **The library**, in `std/`. It is written in Nozomi, so it is the best place to
  learn the language.
- **Editors:** try the extensions in [`editors`](editors), and add more to the language
  server.
- **Rust crates:** try one that you like, and report what doesn't work.
- **Systems:** Linux on Intel and AMD processors, where the tests have hardly run, and
  Windows later.
- **The compiler:** wrong programs that it accepts, right ones that it refuses, and
  errors that don't help.

A bug that you met yourself is as good as any issue.

## What to Discuss First

Open an issue before you write code for new syntax, a new function in the library,
or anything else that a user would notice. The design is meant to stay small, and
the answer may be no. A fix for a bug needs no question.

## How a Pull Request Is Judged

- A test fails without the change and passes with it.
- The code is simple, and the change does one thing.
- The compiler gets no new crates. It has none.
- `nozomi run` and `nozomi build` do the same.
- `cargo test` passes. CI is started by hand, so say which system you ran it on.
- Nozomi code went through `nozomi fmt`. Use `rustfmt` on the Rust files that you
  change, and leave the others as they are.
- A message to the user says what is wrong and what to do, in plain words.
- For `std/core` and the Rust that programs become, `nozomi bench --against main`
  shows no slower program.

Code written with AI is welcome under the same rules. Whoever sends it has read it,
tested it, and can explain it.

## When Rust Has a New Beta

Rust has a new version every six weeks, and people update on the same day. Its beta is there
six weeks earlier, so somebody tries each one by hand:

```sh
tests/with_rust.sh beta
```

`rustup` installs it next to your usual Rust, which still builds the compiler. Only the
programs of `tests/rust-crates` get the beta. That takes about 20 minutes, and covers what
has changed in Rust before, or will:

- The script says if the JSON of `rustdoc` has a newer format than `NEWEST_FORMAT` in
  `crates/nozomi_compiler/src/rust_crates/docs.rs`. If all tests pass, write the new number
  there. If not, the
  [changes of `rustdoc-json-types`](https://github.com/rust-lang/rust/commits/main/src/rustdoc-json-types)
  say what is different.
- `errors/hidden.nz` fails if `rustdoc` says in another way that an item has `#[doc(hidden)]`
  ([rust#153512](https://github.com/rust-lang/rust/issues/153512)).
- Every program is built with `-generate-arange-section=false`, a flag of LLVM that can go away.

Then write the version in [docs/install.md](docs/install.md) and in `NEWEST_TESTED` in
`crates/nozomi_compiler/src/build.rs`, and open an issue for what fails.

## Looking After a Part

Someone who has sent a few good pull requests in one area may be asked to look
after it: to answer its issues, and to review what others send. There is no other
way in, and no rule for how many it takes. One person decides about the design of
the language.

What you send is under the licence of the project,
[Apache 2.0 with the LLVM exception](LICENSE).
