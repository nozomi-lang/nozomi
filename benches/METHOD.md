# How We Measure

You should be able to check every number that we publish. So each one leads to a file with
the run behind it, and this page says how that run was made.

## Who Races

`nozomi build` turns a program into Rust, and `rustc` compiles it. So the question that counts is how
Nozomi does next to good Rust. Each race has up to three kinds of rival:

- **Plain languages.** `x.rs`, `x.cpp`, `x.go` and `x.py` in `benches` do the job of `x.nz` with only
  what the language comes with: no crates, no other libraries, modules or packages. Nozomi's programs
  use none either.
- **Tuned Rust.** The package `benches/rivals` has what a good Rust developer would write if the speed
  of the program matters. It uses crates, such as `hashbrown` for a map and `itoa` for writing numbers,
  and `mimalloc` in place of the system's allocator where a program asks for many small pieces of
  memory. If there are several, the page shows the fastest in the table, and all of them below it.
- **Libraries in C and C++**, such as `simdjson` and `yyjson`.

Plain Rust says what you get without thinking about it. Tuned Rust says how fast the language is. **If
Nozomi is faster than plain Rust and not than tuned Rust, the difference comes from a default of
Rust's library**, and the last column of the table names that default. A race without a tuned Rust says why it
has none.

If you know a faster way to write one of them, please send it. Nobody here gains from a weak rival.

For our own work, two of these races also have a whole tool, `ripgrep` or `jq`. A run with one of them
there is never published, because a tool does far more than these programs.

The group "Crates" isn't published either: `sales`, `talk` and `tiny_pi` in `benches/crates` spend most
of their time in Rust crates. They race against Rust with the same versions of the same crates,
written as its own people would. That Rust program is there twice: as `same crates`, and as
`our allocator` with the one part of Nozomi that it can have as well, which keeps small blocks of
memory. So you can see how much of a difference comes from that alone.

## Real Tools

The group "Tools" is a check, and no race between equals: is a small tool that you write yourself
quick enough? The programs are in `comparisons`. Each stands next to the tool that everybody knows,
such as `grep`, and the fastest that we know for the same job, such as `ripgrep`.

The real tools do far more. Some use what the processor has for just this job. And the search tool
in Nozomi uses crates, as `ripgrep` does. So these numbers say nothing about the languages. They
stand at the end of the page, and it says so above them.

- **Which one it was.** macOS and Linux have different tools with the same name. The page says
  `sort of macOS` or `GNU sort`, with the version. If both are installed, both race.
- **The same output.** Where tools don't agree on spaces or on the order of files, that is left out
  before we compare, and the race says so.
- **One thread each.** If a tool can use more, there is a second race, with as many as it takes by
  itself. Its name ends with `_threads`.
- **Each tool has a row**, also if Nozomi is slower.
- All run with `LC_ALL=C`, so that letters are bytes for all of them.

`comparisons/inputs.py` writes the files that they read. It needs Python 3.12.

## The Rules

- **The same job.** All programs of a race get the same input and have to print exactly the
  same, byte for byte. If one doesn't, there is no result.
- **The same processor.** On x86-64, Nozomi, Rust and C++ target `x86-64-v3`, and Go uses
  `GOAMD64=v3`. On ARM the compilers use their defaults. The result file lists the build
  commands. The separate tuned build uses the local processor and never counts in the race.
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
- a whole tool was among the rivals outside of the group "Tools";
- something in the folder wasn't committed, because then nobody else could run the same.

A refused run may be repeated. A good run may not be thrown away because we don't like its
numbers.

### When We Measure Twice

Each race can be good enough, and the whole run still come from a loud time. All programs of a
race get slower then. The comparisons change less, but the times on the page are too high.

So we make the whole run again if other programs used more than 2% of the processors in the typical
race: half of the races had less, and half had more. We go on until a run has at most 2%.

- Only `others_busy_pct` in the result file decides that. Who won has no say in it.
- The files of all these runs stay in `benches/results`.
- The page comes from the last one, whatever it says.

This rule came after the run of 1 January 2027, which had 4%, and before the next one was started. So
we knew who had won in that run. The two that were published until then had 1.6% and 0.6%.

## What a Row Says

The table of a group has one row for each program, with the time in every language, and how long Nozomi
takes next to plain and next to tuned Rust. An empty cell means that a run didn't time this rival. Below
the table, each program has all its numbers, with one of these words for each rival:

| Word | What it means |
| --- | --- |
| same steps | Both programs do the same work in the same order. |
| own style | Each is written the way its own people write it. |
| tuned Rust | Rust with crates, written to be fast. |
| without checks | C++, which doesn't check memory or whether a number got too large. |
| library in C or C++ | The name says which one. |

Rust's standard library has `unsafe` code inside, and so has Nozomi's. What counts is
the program that uses them. Rust doesn't check whether a number got too large in a finished
program. Nozomi does, in every race.

A plain Rust program is built in two ways, and we show the faster one. Tuned Rust is always built with
`lto = true` and `codegen-units = 1`. Nozomi is built with `nozomi build` and no options.

We don't count how many races somebody wins. We chose the races ourselves, and eight of them are about
maps, so such a number would say more about our choice than about a language.

## Why Some Races Are Far Apart

Nozomi's programs become Rust code, so a plain loop takes about as long in both. Where Nozomi and plain
Rust are far apart, it is mostly because of one of these:

- **Maps.** Rust's `HashMap` uses a hash function (SipHash) that was made to resist somebody who
  sends keys that all land in the same place. It is slow for short keys. Nozomi's `Map` uses a
  faster one, with a start value that is different in each run. That makes such an attack harder,
  but it promises less than SipHash. Nozomi's `Map` also keeps its entries in one row, which
  helps a loop over all of them. A look-up reads two places for that, so with numbers as keys
  `hashbrown` is ahead.
- **Short texts as keys.** Nozomi hashes and compares a text of up to 16 bytes without a branch for
  its length, which the processor would often guess wrong. Together with how the words and the fields
  are cut, that is why Nozomi is ahead of tuned Rust in `wordcount` and `csv_stats`. We put the same
  into the Rust programs, and then they took as long as Nozomi. Another allocator changed little.
- **Small pieces of memory.** Nozomi's programs keep small blocks that they freed and use them
  again. Plain Rust and C++ ask the system each time, and on macOS that takes a while. The memory
  that Nozomi keeps doesn't go back to the system before the program ends.

- **Numbers in a text.** Rust's `format!` can do a lot, and is slow for a plain number. Nozomi writes
  one directly, as the crates `itoa` and `zmij` do.
- **Searching.** Nozomi's library compares many bytes at once, as the crate `memchr` does.
- **Room for a list.** If a loop says how often it runs, Nozomi makes room for all items before it. In
  Rust you write `with_capacity`.

A Rust program can have all of them, with a crate or a few more words. That is what tuned Rust is for.

## Luck

Where a loop is in the file of a program can change its speed, although the loop is the same. On an
M4 it was up to 1.3x. Any change moves the code after it, so a program can get faster or slower by
luck alone.

So `nozomi bench` looks twice at a program that got up to 1.35x faster or slower than the one
before it. It builds the program at 8 places, with 0 to 15 instructions in front that do nothing.
With `--against <commit>` it does the same with the older program, if that compiler can. All of
them run in turns, 4 to 12 times each. The time of a place is the one in the middle of its runs,
and then the place in the middle counts. If the two programs are at most 3% apart there, the row
says `luck`, as in `1.12x slower, luck`.

`nozomi bench spectral_norm --places` shows the places of any program. This one has a loop that
needs a good one:

```
spectral_norm      27.9 ms    28.3 ms    1.0%
  places         27.4 ms in the middle of 8 places, from 25.6 to 33.2 ms
```

The rivals stay where they are.

- The program of the last run stays at its one place, because the compiler that made it is gone. So
  luck that it had shows only with `--against`.
- This is for our own work. What we publish is the program as `nozomi build` makes it, with the luck
  that it has.
- Where `rustc` wants a loop at the start of a block of 64 bytes, the code around it moves only by
  whole blocks, or not at all. `json` and `channels` are like that: their 8 places are nearly the
  same, so the row can't show luck.
- It only works on a Mac so far.

## How Big a Program Is

The programs of `nozomi bench --flagship`, and one that only prints `hello`, also have a race about
their size, in bytes. It is in the group "Size", as `size_csv_stats` for example. We compare the
file as it is built, with the commands that the page lists. Next to it are two more numbers: the
size without symbols, after `strip`, and that one packed with `gzip -9`. Of the two ways to build
the Rust, the smaller one counts. A size is always the same, so there is no range.

Go brings along what runs its tasks and cleans up its memory. C++ uses the library that the system
has, which isn't counted. A Python program isn't a file of its own, so it isn't in this race.

`hello` has 500 KB in Nozomi and 471 KB in Rust, on a Mac. Rust with `lto` has 407 KB. Nozomi is built
without that, since the build would take longer. With `nozomi build --lto=fat` it has 473 KB. This is how
much smaller its code and data get without each piece:

| What | Size |
| --- | ---: |
| Showing a crash with the lines of the program that it went through | 11 KB |
| Keeping small blocks of memory, to use them again | 3 KB |
| Checking that the arguments are UTF-8 | 3 KB |
| A large stack for `main`, so that a function may call itself very often | 1 KB |

A program that starts threads, with `par for` for example, has 27 KB more, and in Rust 16 KB. On
Linux every program has these, because the large stack comes from a thread of Rust's library there.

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

## The JSON Files

`json_twitter`, `json_citm`, `json_canada` and `json_gsoc` read the files that most people compare
JSON libraries with, so our numbers can be put next to theirs. `benches/inputs/json_files.py`
downloads them once, from a fixed commit, and checks their SHA-256. This needs `python3` and `curl`.

- **All of it.** Every program reads the whole file into a tree of values, and writes the whole tree
  again. A library that reads only the fields that you ask for has another job, and isn't here.
- **Every bit.** At the end each program adds up all numbers and texts of the tree, and of what it
  wrote. If one reads a single decimal slightly wrong, the sums differ, and there is no result.
- **MB/s** is the size of the file, times how often it was read and written, divided by the whole
  time. So it is lower than the number of a library that only counts the reading.

## How Long the Compiler Takes

```sh
target/release/nozomi bench --compile
target/release/nozomi bench --compile 1000 10000 --against main
```

This times `check`, `build` and `run`, for programs of 1,000, 10,000, 100,000 and a million
lines. Nobody wrote a million lines: `benches/compile` has one file of about a hundred,
`part`, with structs, enums, a trait, generic functions and closures. The program has it once
for every hundred lines, each time with other names, and a `main` that calls every part.
There is the same program in Rust and in Go, and all three have to print the same.

- **First** is a build from nothing. **Change** is the next one, after one number in one
  function became another.
- Every command has a cache of its own, which starts empty, and the table says which have one at
  all. Both builds of Nozomi keep a compiled part of its library, which every program uses. So the
  first build of all compiles that too, and the next one doesn't, also if it is of another program.
  `build --debug` also keeps the pieces of the program, and `rustc` compiles [only those that
  changed](../docs/commands.md#what-a-debug-build-keeps). `build` compiles the whole program again.
  `run` starts this program without building it. Nozomi itself reads and checks the whole program
  each time. Go gets its library compiled before, since Rust's comes compiled too.
- **A line** is the time of the first build, divided by how many lines were asked for. If it
  grows from one size to the next, something in the compiler does too much.
- `run` counts until the first line is there, which `main` prints before it does anything.
- The memory is the most that one process of the command had. `cargo run` has none, since it
  becomes the program that it built.
- Up to 1,000 lines, it is the middle of three runs. Above that, there is one, so small
  differences mean nothing.
- A command that takes more than 5 minutes or 12 GB is stopped, and not tried with a bigger
  program.

`nozomi bench --publish` measures 1,000 and 10,000 lines before all the races, five and three times,
and [the results](RESULTS.md) have them in front of the races. It waits for a quiet computer, and
measures again if the computer was busy, as it does for a race. A command that fails stops it.

The second table says where Nozomi's time goes. The environment variable `NOZOMI_STEPS` makes
any `nozomi check`, `build` or `run` add these numbers to a file.

Some things are not like a real program. All parts look alike, no part uses another one, and
the Rust program is a single crate, where a big one would have several.

The programs go in `target/bench/compile`, and are removed after each size. If you stop the
command yourself, remove that folder: a million lines take about 40 MB, and their builds more.

## The Result File

It is JSON. At the top are `schema_version`, the version and the commit of Nozomi, the day
(`measured`, in UTC), `publishable`, the computer (`hardware`), and how the programs were built.
It never has the name of the computer, of its user or of a folder.

`builds` has [how long building took](#how-long-the-compiler-takes): for each number of `lines`, the
`commands` with their `language`, and the `samples` of the `first` build and of the one after a
`change`, in `ms`. Results from before 2027 don't have it. Each of the `benchmarks` has

| Field | What it is |
| --- | --- |
| `name`, `group`, `title` | `word_freq`, `Words`, and what it does in plain words |
| `status` | `ok`, or `error` if there is no result |
| `measured_again` | A reason for each time that it was measured again: `busy` or `against itself`. Mostly empty |
| `others_busy_pct` | How much of the processors other programs used while it was timed, in percent |
| `nozomi` | The numbers of Nozomi |
| `itself` | Those of the same program once more |
| `rivals` | Those of each rival, by its name |
| `source`, `lines` | Only in the group "Tools": the program in Nozomi, and its lines without empty ones and comments |

and the numbers of a program are

| Field | What it is |
| --- | --- |
| `status` | For a rival: `ok`, or `not installed`, and then there is nothing else |
| `language`, `kind` | For a rival: such as `Go`, and one of the kinds above, or `real tool` in the group "Tools" |
| `command`, `version` | Only in the group "Tools": what was run, and for a rival the version of the tool |
| `median`, `unit` | The number to show, in `ms` for a time or `bytes` for a size |
| `ratio` | Nozomi's number divided by this one: `2` is twice as slow, and `0.5` twice as fast |
| `ratio_low`, `ratio_high` | The range that we are 95% sure of |
| `verdict` | What Nozomi is: `faster`, `slower` or `no clear difference`, and for a size `smaller` or `larger` |
| `samples` | Every single number, in the order of the runs |
| `mb_per_second` | Only for [the JSON files](#the-json-files) |
| `stripped_bytes`, `gzip_bytes` | Only for a size: without symbols, and that packed with `gzip`. `null` without these tools |

New fields may come at any time. If one goes away or gets another meaning, `schema_version`
goes up.

## A New Benchmark

Put `x.nz` in `benches`, and give it a line in `crates/nozomi/src/bench/groups.rs` with its
group and a title in plain words. Next to it, `x.rs`, `x.cpp`, `x.go` and `x.py` do the same
with what those languages come with, and a test fails if one needs more. A benchmark with none of
them isn't published. `benches/rivals` has the libraries.

A benchmark with Rust crates goes in `benches/crates`, with its Rust in
`benches/rivals/src/same_crates.rs`.

The races against real tools are in `crates/nozomi/src/bench/real_tools.rs`, with the commands as
you would type them.
