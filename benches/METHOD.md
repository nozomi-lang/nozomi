# How We Measure

You should be able to check every number that we publish. So each one leads to a file with
the run behind it, and this page says how that run was made.

## Who Races

Nozomi races against Rust, C++, Go and Python, each with only what the language comes with: no
crates, no other libraries, modules or packages, and no finished tools such as `ripgrep` or `jq`.
Nozomi's programs use no crate either. So each program is short, and you can read it: `x.rs`,
`x.cpp`, `x.go` and `x.py` in `benches` do the job of `x.nz`.

A library can be faster than what a language comes with. A Rust program that needs the fastest
JSON takes a crate for it, and our numbers don't show that. Where a language doesn't come with
what a job needs, it isn't in that race, and the page says so.

For our own work, `nozomi bench` also races against some of the best libraries and tools. It
calls them `library or tool`, and a run with one of them is never published.

## The Rules

- **The same job.** All programs of a race get the same input and have to print exactly the
  same, byte for byte. If one doesn't, there is no result.
- **In turns.** The programs run one after the other, then again in the opposite order, and
  so on, at least 20 times each. If the computer slows down for a moment, it hits all of
  them, and no program always comes first. A program that needs more than two seconds runs
  only 4 times.
- **The one in the middle.** Of all the times of a program, we show the one in the middle
  (the median). One very slow or very fast run doesn't change it. It is the whole time from
  the start of the program to its end.
- **How sure we are.** Next to each comparison is a range, such as `1.05x (1.02 to 1.09)`.
  We are 95% sure that the real number is inside. To find it, we draw times at random from
  those that we measured, 2,000 times, and look how much the result changes.
- **When it counts.** Nozomi is faster or slower only if the whole range is on one side of 1,
  and the difference is more than 3%. Otherwise there is no clear difference.
- **Losses too.** Each group is one table, sorted by name and not by result.

## When We Don't Publish

Times aren't good enough if

- other programs used more than 10% of the processors while the benchmark was timed;
- Nozomi raced against itself, and one of the two looked faster. Both are the same program,
  so this can only be noise, and then the other differences could be noise as well. Every
  benchmark has this race.

Then `nozomi bench --publish` throws all times of this benchmark away, without showing them,
and measures it again, up to 5 times. These two are the only reasons. How Nozomi did against a
rival is never one, and a test makes sure of that. The result file says how often each benchmark
was measured again and why, and the page has the total.

Before each benchmark it waits until other programs use at most 10% of the processors, and says
which one is the busiest.

It refuses the run, and changes nothing, if

- a benchmark still wasn't good enough after the fifth repeat;
- the computer wasn't quiet after ten minutes of waiting;
- a program failed;
- a rival wasn't a plain language;
- something in the folder wasn't committed, because then nobody else could run the same.

A refused run may be repeated. A good run may not be thrown away because we don't like its
numbers.

## Three Kinds of Race

They never share a row, because they answer different questions.

| Race | The question |
| --- | --- |
| same steps | Both programs do the same work in the same order. How fast is the language? |
| own style | Each is written the way its own people write it. How fast is what I would really write? |
| unsafe | The rival is C++. How much do we pay for checking memory and numbers? |

Rust's standard library has `unsafe` code inside, and so has Nozomi's. What counts is
the program that uses them. Rust doesn't check whether a number got too large in a finished
program. Nozomi does, in every race.

A plain Rust program is built in two ways, and we count the faster one.

## Why Some Races Are Far Apart

Nozomi's programs become Rust code, so a plain loop takes about as long in both. A large
difference comes from the library, and mostly from two choices:

- **Maps.** Rust's `HashMap` uses a hash function (SipHash) that was made to resist somebody who
  sends keys that all land in the same place. It is slow for short keys. Nozomi's `Map` uses a
  faster one, with a start value that is different in each run. That makes such an attack harder,
  but it promises less than SipHash. Nozomi's `Map` also keeps its entries in one row, which
  helps a loop over all of them.
- **Small pieces of memory.** Nozomi's programs keep small blocks that they freed and use them
  again. Plain Rust and C++ ask the system each time, and on macOS that takes a while. The memory
  that Nozomi keeps doesn't go back to the system before the program ends.

A Rust program can have both with a crate, and is then about as fast. That is why the
`Maps` say little about the two languages, and more about what each comes with.

## How Big a Program Is

The programs of `nozomi bench --flagship`, and one that only prints `hello`, also have a race about
their size, in bytes. It is in the group "Size", as `size_csv_stats` for example. We compare the
file as it is built, with the commands that the page lists. Next to it are two more numbers: the
size without symbols, after `strip`, and that one packed with `gzip -9`. Of the two ways to build
the Rust, the smaller one counts. A size is always the same, so there is no range.

Go brings along what runs its tasks and cleans up its memory. C++ uses the library that the system
has, which isn't counted. A Python program isn't a file of its own, so it isn't in this race.

`hello` has 556 KB in Nozomi and 471 KB in Rust, on a Mac. These are the 85 KB more:

| What | Size |
| --- | ---: |
| A thread of its own for `main`, so that a function may call itself very often | 28 KB |
| Which line of the program a call is on, for a crash | 5 KB |
| Showing a crash with these lines | 2 KB |
| Checking that the arguments are UTF-8, and memory for small things | 2 KB |
| The rest: what several of these share, printing and texts, and the names of all these functions | 48 KB |

## What Else Is in the File

The memory is the most that a program had at one moment. The size of a program is given if it
was built for one benchmark only. On Linux there is also the number of instructions that the
processor worked through, if `perf` is installed: it hardly changes from run to run.

## Try It Yourself

Close other programs, plug the computer in, and run this in a copy of the repository:

```sh
cargo build --release
target/release/nozomi bench --publish
```

It writes a file to `benches/results/<version>/`, and from it the page `benches/RESULTS.md`
with its charts. Tools that aren't installed are listed as such. `nozomi bench --page` writes
the page again without measuring, and a test fails if the page and the newest file differ.
Nobody edits a number by hand.

To look first, `nozomi bench word_freq --report` times one benchmark and writes the same kind
of file to `target/bench/report`.

## The Result File

It is JSON. At the top are `schema_version`, the version and the commit of Nozomi, the day
(`measured`, in UTC), `publishable`, the computer (`hardware`), and how the programs were built.
It never has the name of the computer, of its user or of a folder. Each of the `benchmarks` has

| Field | What it is |
| --- | --- |
| `name`, `group`, `title` | `word_freq`, `Words`, and what it does in plain words |
| `status` | `ok`, or `error` if there is no result |
| `measured_again` | A reason for each time that it was measured again: `busy` or `against itself`. Mostly empty |
| `nozomi` | The numbers of Nozomi |
| `itself` | Those of the same program once more |
| `rivals` | Those of each rival, by its name |

and the numbers of a program are

| Field | What it is |
| --- | --- |
| `status` | For a rival: `ok`, or `not installed`, and then there is nothing else |
| `language`, `kind` | For a rival: such as `Go`, and one of the three kinds above, or `library or tool` in a run that isn't published |
| `median`, `unit` | The number to show, in `ms` for a time or `bytes` for a size |
| `ratio` | Nozomi's number divided by this one: `2` is twice as slow, and `0.5` twice as fast |
| `ratio_low`, `ratio_high` | The range that we are 95% sure of |
| `verdict` | What Nozomi is: `faster`, `slower` or `no clear difference`, and for a size `smaller` or `larger` |
| `samples` | Every single number, in the order of the runs |
| `stripped_bytes`, `gzip_bytes` | Only for a size: without symbols, and that packed with `gzip`. `null` without these tools |

New fields may come at any time. If one goes away or gets another meaning, `schema_version`
goes up.

## A New Benchmark

Put `x.nz` in `benches`, and give it a line in `crates/nozomi/src/bench/groups.rs` with its
group and a title in plain words. Next to it, `x.rs`, `x.cpp`, `x.go` and `x.py` do the same
with what those languages come with, and a test fails if one needs more. A benchmark with none of
them isn't published. `benches/rivals` has the libraries.
