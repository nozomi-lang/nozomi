# A Search Tool, Raced Against `ripgrep` and `grep`

[main.nz](main.nz) finds the lines that match a pattern, in a file or in a folder. It has
115 lines, without empty ones and comments.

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
| a rare word: `deadlock` | 119 | 8.8 ms | 8.5 ms | 185.3 ms | 1.04x slower | 8.9 ms | 8.4 ms | 1.06x slower |
| a common word: `INFO` | 440,812 | 37.2 ms | 48.1 ms | 123.1 ms | 1.29x faster | 37.4 ms | 48.0 ms | 1.28x faster |
| a common word, counted: `INFO` | 1 | 19.3 ms | 21.5 ms | 59.6 ms | 1.12x faster | 19.3 ms | 21.4 ms | 1.11x faster |
| a word that isn't there: `segfault` | 0 | 9.1 ms | 8.6 ms | 245.0 ms | 1.06x slower | 9.1 ms | 8.6 ms | 1.06x slower |
| a word that isn't ASCII: `Zürich` | 7,449 | 9.9 ms | 9.8 ms | 339.3 ms | no clear difference | 9.8 ms | 9.8 ms | no clear difference |
| ignoring case: `connection lost` | 2,953 | 13.2 ms | 13.0 ms | 684.3 ms | no clear difference | 13.3 ms | 13.0 ms | no clear difference |
| ignoring case, not ASCII: `zürich` | 14,907 | 14.6 ms | 14.9 ms | 635.1 ms | no clear difference | 14.6 ms | 14.9 ms | no clear difference |
| a pattern with a fixed part: `ERROR .* timeout` | 2,897 | 10.6 ms | 10.2 ms | 136.2 ms | 1.04x slower | 10.6 ms | 10.1 ms | 1.05x slower |
| one of three words: `refused\|deadlock\|expired` | 6,051 | 13.3 ms | 13.0 ms | 825.1 ms | no clear difference | 13.2 ms | 13.0 ms | no clear difference |
| a pattern without a fixed part: `[a-z]+[3-9]/[a-z]+` | 17,882 | 93.1 ms | 90.5 ms | 827.8 ms | no clear difference | 93.2 ms | 90.5 ms | no clear difference |
| the end of a line: `[0-9]7ms$` | 59,934 | 19.1 ms | 20.6 ms | 526.8 ms | 1.08x faster | 19.2 ms | 20.6 ms | 1.08x faster |

| In the source | lines | Nozomi | rg | grep | against rg | Nozomi, all | rg, all | against rg |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| a rare word: `fix_rounding` | 115 | 47.4 ms | 49.7 ms | 234.2 ms | 1.05x faster | 66.9 ms | 66.9 ms | no clear difference |
| a word that isn't there: `segfault` | 0 | 48.9 ms | 50.7 ms | 174.8 ms | 1.04x faster | 65.9 ms | 67.4 ms | no clear difference |
| files with a common word: `import` | 2,000 | 46.4 ms | 80.8 ms | 116.3 ms | 1.74x faster | 66.5 ms | 100.4 ms | 1.51x faster |
| ignoring case: `todo` | 1,719 | 49.7 ms | 52.4 ms | 520.7 ms | 1.06x faster | 66.5 ms | 67.9 ms | no clear difference |
| a pattern with a fixed part: `let [a-z_]+ = parse_[a-z]+` | 1,656 | 54.2 ms | 56.2 ms | 263.5 ms | 1.04x faster | 65.5 ms | 66.8 ms | no clear difference |
| a pattern without a fixed part: `[a-z]+_[a-z]+[(][0-9]+[)]` | 1,688 | 53.9 ms | 57.1 ms | 660.8 ms | 1.06x faster | 66.2 ms | 67.6 ms | no clear difference |

Medians of 6 to 30 runs in turns, and three of `grep`, with the files already in memory:
an Apple M4 Max with 14 cores, macOS 27.2.1, ripgrep 16.0.0 and the `grep` of macOS. A
difference that is smaller than the noise isn't called one. The computer had no other work.

- **The log** is one file, and all three tools search a file with one thread. So more
  threads change nothing there.
- **In the log** the two are close. `ripgrep` is up to 1.06x faster where little or nothing
  matches, and Nozomi up to 1.29x where many lines do. Both read a file in parts, look for a
  word or a pattern in each part, and find the ends of the lines only around a match.
- **In the folder** Nozomi is a little faster with one thread, and the two are level with all
  of them, since most of the time goes into opening files. In the official results, `ripgrep`
  is 1.1x faster with all threads. It needs longer for the names of files with a common word.
- **Both need little memory**, at most 7 MB here, though the log has 59 MB.
- `ripgrep` runs with `--no-config`, and with the options that make it follow only the
  `.gitignore` files in the folder. `grep` knows none, and is told what to leave out.

## What It Can't Do

A `String` is always UTF-8, so the tool skips a text file in another encoding, and says how
many files it skipped. If one large file isn't UTF-8 only near its end, the lines before that
are printed already. `ripgrep` and `grep` search such files too.
