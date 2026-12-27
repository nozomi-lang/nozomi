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
| a rare word: `deadlock` | 119 | 16.8 ms | 14.6 ms | 235.1 ms | no clear difference | 15.6 ms | 13.4 ms | no clear difference |
| a common word: `INFO` | 440,812 | 70.6 ms | 80.4 ms | 209.2 ms | no clear difference | 75.3 ms | 92.4 ms | no clear difference |
| a common word, counted: `INFO` | 1 | 21.2 ms | 24.4 ms | 66.2 ms | 1.15x faster | 21.2 ms | 24.4 ms | 1.15x faster |
| a word that isn't there: `segfault` | 0 | 10.7 ms | 10.6 ms | 268.0 ms | no clear difference | 10.6 ms | 10.6 ms | no clear difference |
| a word that isn't ASCII: `Zürich` | 7,449 | 12.1 ms | 11.8 ms | 357.7 ms | no clear difference | 12.1 ms | 11.8 ms | no clear difference |
| ignoring case: `connection lost` | 2,953 | 15.8 ms | 15.5 ms | 742.0 ms | no clear difference | 15.8 ms | 15.5 ms | no clear difference |
| ignoring case, not ASCII: `zürich` | 14,907 | 17.4 ms | 17.0 ms | 678.7 ms | no clear difference | 17.5 ms | 17.0 ms | no clear difference |
| a pattern with a fixed part: `ERROR .* timeout` | 2,897 | 12.6 ms | 12.2 ms | 148.8 ms | no clear difference | 12.7 ms | 12.1 ms | no clear difference |
| one of three words: `refused\|deadlock\|expired` | 6,051 | 15.8 ms | 15.4 ms | 926.8 ms | no clear difference | 15.7 ms | 15.4 ms | no clear difference |
| a pattern without a fixed part: `[a-z]+[3-9]/[a-z]+` | 17,882 | 107.6 ms | 104.1 ms | 875.1 ms | 1.03x slower | 107.6 ms | 103.7 ms | 1.04x slower |
| the end of a line: `[0-9]7ms$` | 59,934 | 22.9 ms | 23.9 ms | 578.5 ms | no clear difference | 23.7 ms | 24.2 ms | no clear difference |

| In the source | lines | Nozomi | rg | grep | against rg | Nozomi, all | rg, all | against rg |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| a rare word: `fix_rounding` | 115 | 52.7 ms | 57.4 ms | 260.1 ms | 1.09x faster | 63.0 ms | 62.5 ms | no clear difference |
| a word that isn't there: `segfault` | 0 | 58.5 ms | 63.1 ms | 203.2 ms | no clear difference | 60.4 ms | 59.4 ms | no clear difference |
| files with a common word: `import` | 2,000 | 48.3 ms | 83.1 ms | 126.0 ms | 1.72x faster | 64.5 ms | 92.9 ms | 1.44x faster |
| ignoring case: `todo` | 1,719 | 62.8 ms | 71.3 ms | 583.4 ms | no clear difference | 66.3 ms | 63.2 ms | no clear difference |
| a pattern with a fixed part: `let [a-z_]+ = parse_[a-z]+` | 1,656 | 61.7 ms | 66.1 ms | 317.7 ms | no clear difference | 62.2 ms | 59.0 ms | no clear difference |
| a pattern without a fixed part: `[a-z]+_[a-z]+[(][0-9]+[)]` | 1,688 | 58.6 ms | 68.0 ms | 721.9 ms | no clear difference | 64.9 ms | 61.2 ms | no clear difference |

Medians of 6 to 30 runs in turns, and three of `grep`, with the files already in memory:
an Apple M4 Max with 14 cores, macOS 27.2.1, ripgrep 16.0.0 and the `grep` of macOS. A
difference that is smaller than the noise isn't called one. Other programs were running, most
of all during the first two searches.

- **The log** is one file, and all three tools search a file with one thread. So more
  threads change nothing there.
- **In the log** the two are level in most searches. Both read a file in parts, look for a
  word or a pattern in each part, and find the ends of the lines only around a match. Nozomi
  counts a common word 1.15x faster.
- **In the folder** the two are close, since most of the time goes into opening files.
  `ripgrep` needs longer for the names of files with a common word.
- **Both need little memory**, at most 7 MB here, though the log has 59 MB.
- `ripgrep` runs with `--no-config`, and with the options that make it follow only the
  `.gitignore` files in the folder. `grep` knows none, and is told what to leave out.

## What It Can't Do

A `String` is always UTF-8, so the tool skips a text file in another encoding, and says how
many files it skipped. If one large file isn't UTF-8 only near its end, the lines before that
are printed already. `ripgrep` and `grep` search such files too.
