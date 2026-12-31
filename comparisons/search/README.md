# A Search Tool, Raced Against `ripgrep` and `grep`

[main.nz](main.nz) finds the lines that match a pattern, in a file or in a folder. It has
138 lines, without empty ones and comments.

```sh
search "ERROR .* timeout" logs --count --ignore-case
```

It prints the path, the number of the line and the line. `--count` and
`--files-with-matches` print less, and `--threads` says how many threads to use, which is
up to 8 if you don't. In a folder it leaves out hidden files, binary files, and what a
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

"Nozomi" and "rg" are the times with one thread. "Many" are as many as each takes by itself:
Nozomi 8 here, and `ripgrep` 12.

Some of these searches are also in the group "Tools" of
[the official results](../../benches/RESULTS.md).

| In the log | lines | Nozomi | rg | grep | against rg | Nozomi, many | rg, many | against rg |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| a rare word: `deadlock` | 119 | 9.3 ms | 9.3 ms | 191.6 ms | no clear difference | 9.5 ms | 9.1 ms | 1.04x slower |
| a common word: `INFO` | 440,812 | 42.4 ms | 52.7 ms | 127.4 ms | 1.24x faster | 42.2 ms | 52.3 ms | 1.24x faster |
| a common word, counted: `INFO` | 1 | 20.4 ms | 22.7 ms | 62.2 ms | 1.12x faster | 20.5 ms | 22.7 ms | 1.11x faster |
| a word that isn't there: `segfault` | 0 | 9.6 ms | 9.3 ms | 245.6 ms | 1.03x slower | 9.6 ms | 9.2 ms | 1.04x slower |
| a word that isn't ASCII: `Zürich` | 7,449 | 10.3 ms | 10.6 ms | 346.1 ms | no clear difference | 10.4 ms | 10.5 ms | no clear difference |
| ignoring case: `connection lost` | 2,953 | 14.0 ms | 14.0 ms | 719.3 ms | no clear difference | 14.1 ms | 13.9 ms | no clear difference |
| ignoring case, not ASCII: `zürich` | 14,907 | 15.4 ms | 15.8 ms | 657.2 ms | no clear difference | 15.4 ms | 15.8 ms | no clear difference |
| a pattern with a fixed part: `ERROR .* timeout` | 2,897 | 11.1 ms | 10.9 ms | 140.5 ms | no clear difference | 11.3 ms | 10.9 ms | no clear difference |
| one of three words: `refused\|deadlock\|expired` | 6,051 | 13.8 ms | 14.0 ms | 853.0 ms | no clear difference | 13.9 ms | 13.9 ms | no clear difference |
| a pattern without a fixed part: `[a-z]+[3-9]/[a-z]+` | 17,882 | 98.1 ms | 97.7 ms | 842.8 ms | no clear difference | 98.1 ms | 97.1 ms | no clear difference |
| the end of a line: `[0-9]7ms$` | 59,934 | 20.0 ms | 22.4 ms | 543.0 ms | 1.12x faster | 19.9 ms | 22.2 ms | 1.11x faster |

| In the source | lines | Nozomi | rg | grep | against rg | Nozomi, many | rg, many | against rg |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| a rare word: `fix_rounding` | 115 | 46.5 ms | 49.4 ms | 240.2 ms | 1.06x faster | 42.0 ms | 60.1 ms | 1.43x faster |
| a word that isn't there: `segfault` | 0 | 47.0 ms | 49.6 ms | 175.2 ms | 1.05x faster | 41.8 ms | 59.3 ms | 1.42x faster |
| files with a common word: `import` | 2,000 | 45.2 ms | 77.8 ms | 119.1 ms | 1.72x faster | 41.6 ms | 87.3 ms | 2.10x faster |
| ignoring case: `todo` | 1,719 | 49.3 ms | 52.7 ms | 543.4 ms | 1.07x faster | 41.6 ms | 58.5 ms | 1.40x faster |
| a pattern with a fixed part: `let [a-z_]+ = parse_[a-z]+` | 1,656 | 53.4 ms | 56.6 ms | 270.6 ms | 1.06x faster | 41.3 ms | 58.2 ms | 1.41x faster |
| a pattern without a fixed part: `[a-z]+_[a-z]+[(][0-9]+[)]` | 1,688 | 53.5 ms | 57.9 ms | 674.5 ms | 1.08x faster | 41.1 ms | 57.8 ms | 1.40x faster |

Medians of 6 to 30 runs in turns, and three of `grep`, with the files already in memory:
an Apple M4 Max with 14 cores, macOS 27.2.1, ripgrep 16.0.0 and the `grep` of macOS. A
difference that is smaller than the noise isn't called one. The computer had no other work.

- **The log** is one file, and all three tools search a file with one thread. So more
  threads change nothing there.
- **In the log** the two are close. `ripgrep` is up to 1.04x faster where little or nothing
  matches, and Nozomi up to 1.24x where many lines do. Both read a file in parts, look for a
  word or a pattern in each part, and find the ends of the lines only around a match. But Nozomi
  also checks that the log is UTF-8, since every text is. That takes 1.8 ms, and is why it falls
  behind where nothing else takes long.
- **In the folder** Nozomi is a little faster with one thread. With many, most of the time goes
  into opening files, and on a Mac the threads wait for each other there. So Nozomi is faster
  here mostly because it takes 8 threads and not 12. With the same number, 4, 8 or 12, it was
  1.04x to 1.4x faster. Both tools were at their best with 4 here. But 40 files of 38 MB took
  almost twice as long with 4 threads as with 8, and 1.2x to 1.5x longer with 8 than with 14.
- `ripgrep` needs longer for the names of files with a common word.
- **Both need little memory**, at most 7 MB here, though the log has 59 MB.
- `ripgrep` runs with `--no-config`, and with the options that make it follow only the
  `.gitignore` files in the folder. `grep` knows none, and is told what to leave out.

## What It Can't Do

A `String` is always UTF-8, so the tool skips a text file in another encoding, and says how
many files it skipped. If one large file isn't UTF-8 only near its end, the lines before that
are printed already. `ripgrep` and `grep` search such files too.
