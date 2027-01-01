# Five Programs Side by Side

The same five programs in Nozomi and in Rust, and in Go or Python where that says
something. Each is written the way people who like that language write it, and all
versions of a program print the same.

| Lines | Nozomi | Rust | Go | Python |
| --- | ---: | ---: | ---: | ---: |
| [word_count](word_count) | 11 | 18 | 29 | 6 |
| [todos](todos) | 19 | 35 |  | 20 |
| [json](json) | 20 | 26 |  | 11 |
| [primes](primes) | 13 | 9 | 37 |  |
| [expressions](expressions) | 20 | 33 |  | 19 |

The five [tools](tools) also exist in C++:

| Lines | Nozomi | Rust | C++ | Go | Python |
| --- | ---: | ---: | ---: | ---: | ---: |
| [count](tools/count.nz), like `wc` | 25 | 47 | 40 | 62 | 26 |
| [sort_lines](tools/sort_lines.nz), like `sort` | 58 | 75 | 91 | 95 | 33 |
| [sum](tools/sum.nz), like `sha256sum` | 76 | 75 | 78 | 91 | 48 |
| [pick](tools/pick.nz), like `jq` | 65 |  |  | 110 | 37 |
| [columns](tools/columns.nz), like `cut` and `awk` | 65 | 82 | 92 | 104 | 42 |

Lines are counted without empty lines and comments, after `nozomi fmt`, `rustfmt`
with the settings of this repository, and `gofmt`. Python is formatted by hand.

## What They Show

- **[word_count](word_count)** prints the ten most common words of a file. Python has
  a `Counter`, and needs about half the lines of Nozomi. The Nozomi program looks much like
  the Rust one, with less around it. Words that are equally common have to be
  in alphabetical order here. Without that, `for (word, n) in counts.top 10`
  would do in Nozomi, as `most_common(10)` would in Python.
- **[todos](todos)** is a command with an option, `--word`, that searches the files in a
  folder. The parameters of `main` are the arguments of a Nozomi program, with their
  types and defaults, so it needs no library for them. Rust uses `clap`, and Python
  `argparse`. All three explain each option in their `--help`, and Nozomi
  and `clap` show the defaults too.
- **[json](json)** adds up the orders in a JSON file. Python is the shortest by far, and it
  finds a missing field only when it gets there. Nozomi uses `serde_json`, the same crate as
  the Rust program, so the two are nearly the same. Rust can move the names out of the
  sorted map, and Nozomi has to copy them.
- **[primes](primes)** counts primes on every core. Rust with `rayon` is the shortest.
  Nozomi has the loop in the language, and needs no crate. In Go you hand out the work
  yourself, which is most of the program.
- **[expressions](expressions)** is an enum with `match`. Rust needs a `Box` for each part
  that is an expression itself, and Nozomi puts it there without being asked. Python has
  `match` too, and is as short. It doesn't tell you when a case is missing, unless you add
  types and use a type checker.

## Time and Memory

Only two of the five take long enough to measure. `word_count` reads a file with five
million words, and `primes` goes to 20 million.

| word_count | median | fastest | memory |
| --- | ---: | ---: | ---: |
| Nozomi | 69 ms | 69 ms | 74 MB |
| Rust | 119 ms | 118 ms | 70 MB |
| Go | 196 ms | 188 ms | 67 MB |
| Python | 454 ms | 451 ms | 366 MB |

| primes | median | fastest | memory |
| --- | ---: | ---: | ---: |
| Nozomi | 306 ms | 302 ms | 2 MB |
| Rust | 292 ms | 291 ms | 3 MB |
| Go | 259 ms | 259 ms | 5 MB |

Ten runs each, in turns, of optimized programs: an Apple M4 Max with 14 cores, macOS
27.2.1, rustc 1.100.1, Go 1.27.5 and Python 3.15.3. Measured on 2026-12-31, after commit
`ea2dd0edc`. The computer had no other work.

- In `word_count`, Nozomi is faster than the ordinary Rust program because its `Map` has a
  faster hash than Rust's `HashMap`, whose hash is chosen to resist attacks. With the
  `HashMap` of the crate `hashbrown` instead, the Rust program took 87 ms in the same run. The
  script doesn't measure that one.
- In `primes`, Go is the fastest and Nozomi the slowest: 1.18x behind Go, and 1.05x behind Rust.
  Nozomi stops a program whose numbers overflow, but that isn't the reason. On one core, the loop
  takes as long with that check as without. The compilers put the same few instructions of this
  loop in another order, and the one of Go is better here. Written by hand in both orders, Go's
  took 17% fewer cycles, wherever it was in memory. LLVM makes the code for both Nozomi and Rust.
  We don't know yet why the processor likes that order, or where the 5% between these two come from.
- Building isn't in these numbers. Go is the fastest at that, and Python doesn't need it.
  Nozomi first makes Rust, and then `rustc` compiles all of it, which
  takes about half a second for `word_count`.

## From a Change to the Result

The same `word_count`, after one line of it has changed: how long until it has printed the result?
The source is compiled first, or the interpreter reads it.

| From a change to the result | Compile | First start | Run, 1,000 lines | Together | Run, 100,000 lines | Together |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `word_count`: `nozomi run` | - | - |  |  |  |  |
| `word_count`: `nozomi build`, then run |  |  |  |  |  |  |
| `word_count`: `rustc -Copt-level=3`, then run |  |  |  |  |  |  |
| `word_count`: `rustc` without optimization, then run |  |  |  |  |  |  |
| `word_count`: Python | - | - |  |  |  |  |

The cells are empty because nobody has measured this yet.

- `First start` is how much longer a new file took to start for the first time than the next time.
  Every program from a compiler is a new file, and an interpreter isn't.
- Nozomi itself is optimized here, with `cargo build --release`. An interpreter that isn't would be
  many times slower.
- `nozomi build` can't be faster than `rustc`. It checks the program, writes it as Rust, and then
  `rustc` compiles that with `-Copt-level=3`, together with what the program uses of Nozomi's library.
- `nozomi run` has nothing to compile, so it is for trying a program out with a small file. A loop
  over every byte of a large file is where it is slow. Use `nozomi build` for that.

## Try It Yourself

```sh
cargo build --release
python3 comparisons/measure.py
```

The script needs `cargo`, `go` and Python 3.12 or newer. It builds everything, checks that
all versions print the same, and prints the tables above.

[search](search) is a small search tool in Nozomi. `comparisons/search/race.py` checks whether it is
quick enough next to `ripgrep` and `grep`, which do far more.

[tools](tools) has five everyday tools, such as one that counts words and one that sorts lines.
`comparisons/tools/race.py` checks them against the tools of the system, and races them against
the same tools in Rust, C++, Go and Python.

[ray_tracer](ray_tracer) draws a steam train at dusk, with a tree of boxes and `par for`.
`comparisons/ray_tracer/race.py` checks that Nozomi, Rust, C++ and Go draw the same picture, byte
by byte, and races them.

[markdown](markdown) turns Markdown into HTML, and passes every example of CommonMark.
`comparisons/markdown/race.py` races it against `pulldown-cmark`, `comrak` and `md4c`.

[find_files](find_files) finds files by their name, on all processors.

[deflate](deflate) compresses and decompresses gzip and zlib files, and has PNG on top of that.
`comparisons/deflate/race.py` races it against Go, Python and three libraries, with the files of the
Silesia corpus.

[order_book](order_book) matches those who buy with those who sell, as an exchange does.
`comparisons/order_book/race.py` puts 10 million messages through it in Nozomi, Rust and C++, checks
that they make the same trades, and times the slowest messages too.

[billion_rows](billion_rows) and [related_posts](related_posts) are the tasks of two public
contests, the One Billion Row Challenge and `related_post_gen`. Each has a simple program and a
fast one, in Nozomi and in Rust.

At the end of [the official results](../benches/RESULTS.md), the group "Tools" has the small tools next
to real ones, such as `sort`, `jq` and `fd`. That is a check whether a tool of your own is quick
enough, and no race between equals, since the real ones do far more. `nozomi bench tool_sort_text`
runs one of them.

There are also seven larger programs that do a real job, such as searching a log or
answering HTTP requests. They race libraries such as `simdjson` and `tokio`:

```sh
cargo build --release
target/release/nozomi bench --flagship --report
```
