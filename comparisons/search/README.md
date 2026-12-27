# A Search Tool, Raced Against `ripgrep` and `grep`

[main.nz](main.nz) finds the lines that match a pattern, in a file or in a folder. It has
111 lines, without empty ones and comments.

```sh
search "ERROR .* timeout" logs --count --ignore-case
```

It prints the path, the number of the line and the line. `--count` and
`--files-with-matches` print less, and `--threads` says how many threads to use, which is
all of them if you don't. In a folder it leaves out hidden files, binary files, and what a
`.gitignore` names.

A fixed text is found with Nozomi's own `String`. Patterns use the crate `regex`, as
`ripgrep` does. The crate `memchr` finds the ends of the lines, and `globset` matches the
names in a `.gitignore`. `ripgrep` uses both of these too.

## The Race

```sh
cargo build --release
python3 comparisons/search/race.py
```

This builds the tool, makes a log of 600,000 lines and a folder with 3,000 source files,
and runs every search with all three tools. The input is the same every time. All tools
have to print exactly the same through a pipe. In a folder each finds the files in another
order, so there the lines are sorted before they are compared.

Some of these searches are also in the group "Tools" of
[the official results](../../benches/RESULTS.md).

| In the log | lines | Nozomi | rg | grep | against rg | Nozomi, all | rg, all | against rg |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| a rare word: `deadlock` | 119 | 18.3 ms | 10.5 ms | 197.1 ms | 1.74x slower | 18.2 ms | 10.6 ms | 1.72x slower |
| a common word: `INFO` | 440,812 | 72.4 ms | 54.6 ms | 128.2 ms | 1.33x slower | 73.2 ms | 54.3 ms | 1.35x slower |
| a common word, counted: `INFO` | 1 | 31.8 ms | 24.7 ms | 64.8 ms | 1.29x slower | 31.8 ms | 24.7 ms | 1.29x slower |
| a word that isn't there: `segfault` | 0 | 12.1 ms | 10.7 ms | 254.4 ms | 1.13x slower | 12.1 ms | 10.7 ms | 1.13x slower |
| a word that isn't ASCII: `Zürich` | 7,449 | 19.8 ms | 12.0 ms | 362.5 ms | 1.65x slower | 19.7 ms | 12.0 ms | 1.65x slower |
| ignoring case: `connection lost` | 2,953 | 23.9 ms | 15.8 ms | 742.1 ms | 1.51x slower | 24.0 ms | 15.8 ms | 1.52x slower |
| ignoring case, not ASCII: `zürich` | 14,907 | 25.5 ms | 17.5 ms | 683.4 ms | 1.46x slower | 25.6 ms | 17.6 ms | 1.45x slower |
| a pattern with a fixed part: `ERROR .* timeout` | 2,897 | 20.9 ms | 12.6 ms | 147.8 ms | 1.66x slower | 20.9 ms | 12.5 ms | 1.67x slower |
| one of three words: `refused\|deadlock\|expired` | 6,051 | 24.1 ms | 16.1 ms | 898.7 ms | 1.50x slower | 24.2 ms | 16.0 ms | 1.51x slower |
| a pattern without a fixed part: `[a-z]+[3-9]/[a-z]+` | 17,882 | 117.2 ms | 104.6 ms | 876.5 ms | 1.12x slower | 116.5 ms | 104.0 ms | 1.12x slower |
| the end of a line: `[0-9]7ms$` | 59,934 | 32.2 ms | 24.4 ms | 561.6 ms | 1.32x slower | 32.4 ms | 24.2 ms | 1.34x slower |

| In the source | lines | Nozomi | rg | grep | against rg | Nozomi, all | rg, all | against rg |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| a rare word: `fix_rounding` | 115 | 59.2 ms | 55.2 ms | 253.3 ms | 1.07x slower | 65.3 ms | 62.8 ms | no clear difference |
| a word that isn't there: `segfault` | 0 | 61.4 ms | 54.9 ms | 185.8 ms | 1.12x slower | 65.0 ms | 63.0 ms | no clear difference |
| files with a common word: `import` | 2,000 | 60.4 ms | 86.1 ms | 128.0 ms | 1.43x faster | 65.0 ms | 87.7 ms | 1.35x faster |
| ignoring case: `todo` | 1,719 | 62.1 ms | 56.4 ms | 568.0 ms | 1.10x slower | 65.9 ms | 62.9 ms | no clear difference |
| a pattern with a fixed part: `let [a-z_]+ = parse_[a-z]+` | 1,656 | 65.4 ms | 59.7 ms | 275.2 ms | 1.10x slower | 65.5 ms | 64.5 ms | no clear difference |
| a pattern without a fixed part: `[a-z]+_[a-z]+[(][0-9]+[)]` | 1,688 | 65.9 ms | 60.2 ms | 689.5 ms | 1.09x slower | 66.0 ms | 64.5 ms | no clear difference |

Medians of 6 to 30 runs in turns, and three of `grep`, with the files already in memory:
an Apple M4 Max with 14 cores, macOS 27.2.1, ripgrep 16.0.0 and the `grep` of macOS. A
difference that is smaller than the noise isn't called one.

- **The log** is one file, and all three tools search a file with one thread. So more
  threads change nothing there.
- **In the log, `ripgrep` is faster**, by up to 1.74x. It reads a file in small parts, and
  Nozomi can only read all of it.
- **In the folder** the two are close, since most of the time goes into opening files. More
  threads make both a little slower on this computer.
- **`ripgrep` needs 7 MB of memory**, and Nozomi up to 199 MB, for the same reasons.
- `ripgrep` runs with `--no-config`, and with the options that make it follow only the
  `.gitignore` files in the folder. `grep` knows none, and is told what to leave out.

## What It Can't Do

A `String` is always UTF-8, so the tool skips a text file in another encoding, and says how
many files it skipped. `ripgrep` and `grep` search those too.
