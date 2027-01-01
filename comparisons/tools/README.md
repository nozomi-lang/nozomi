# Five Everyday Tools in Five Languages

The same five tools in Nozomi, Rust, C++, Go and Python. Each is one file that uses only what
its language comes with: no crates, no modules, no packages, and no `unsafe` code in Nozomi.
In Nozomi, the options are the parameters of `main`.

| Lines | Nozomi | Rust | C++ | Go | Python | |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `count` | [25](count.nz) | [47](count.rs) | [40](count.cpp) | [62](count.go) | [26](count.py) | `count --words notes.txt` |
| `sort_lines` | [58](sort_lines.nz) | [75](sort_lines.rs) | [91](sort_lines.cpp) | [95](sort_lines.go) | [33](sort_lines.py) | `sort_lines --numeric --unique prices.txt` |
| `sum` | [76](sum.nz) | [75](sum.rs) | [78](sum.cpp) | [91](sum.go) | [48](sum.py) | `sum notes.txt` |
| `pick` | [65](pick.nz) | | | [110](pick.go) | [37](pick.py) | `pick --raw ".items[].name" orders.json` |
| `columns` | [65](columns.nz) | [82](columns.rs) | [92](columns.cpp) | [104](columns.go) | [42](columns.py) | `columns 2,5 orders.csv` and `columns --total 5 2 orders.csv` |

Lines are counted without empty ones and comments.

- **`sort_lines` and `columns --total` use every core in Nozomi**. For `sort_lines` that is the
  method `par_sort` of a Vector, and `columns` has more lines for it. The others have one thread.
  In the race below, `--one-core` and `--threads 1` keep these two on one as well. The output is
  the same on any number of cores: `columns` adds up pieces of 2 MB, one after another.

- **`pick` races Go and Python only**, because Rust and C++ come without JSON.
- **`sum` is SHA-256 written by hand in every language**, because Rust and C++ come without it.
  Go and Python have a finished one that is many times faster: it uses instructions that the
  processor has for this, or C. So do the `sha256sum` of macOS and of GNU.

## The Race

```sh
cargo build --release
python3 comparisons/tools/race.py
```

This builds everything and makes the files, always the same ones: 40 MB of text, log and CSV,
24 MB of JSON, two million numbers, and 5 MB for `sum`. First, each program has to print the
same bytes as a tool of the system: `wc`, `sort`, `sha256sum`, `jq`, `cut` or `awk`, with
`LC_ALL=C`. That is checked for these files and for small ones that are hard to get right, such
as an empty file, no line break at the end, very long lines, text that isn't ASCII, and numbers
with signs and decimals. Then the programs take turns, with one thread, and write to a pipe.

|  | Nozomi | Rust | C++ | Go | Python | against the fastest other |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `count`: lines, words and bytes of a text | 16.4 ms | 58.3 ms | 24.9 ms | 62.8 ms | 192.2 ms | C++: 1.52x faster |
| `count`: lines of a log | 8.5 ms | 12.3 ms | 17.1 ms | 8.6 ms | 38.7 ms | Go: no clear difference |
| `sort_lines`: sort a text | 98.4 ms | 106.2 ms | 142.5 ms | 147.2 ms | 280.8 ms | Rust: 1.08x faster |
| `sort_lines`: sort a log that is in order | 26.6 ms | 29.0 ms | 31.7 ms | 33.8 ms | 92.7 ms | Rust: 1.09x faster |
| `sort_lines`: sort numbers | 277.7 ms | 264.9 ms | 323.0 ms | 663.9 ms | 1583.7 ms | Rust: 1.05x slower |
| `sum`: SHA-256, written by hand | 14.7 ms | 14.6 ms | 14.2 ms | 19.8 ms | 5777.9 ms | C++: no clear difference |
| `pick`: all names in JSON | 89.4 ms |  |  | 388.7 ms | 371.0 ms | Python: 4.15x faster |
| `pick`: all objects under a name | 113.4 ms |  |  | 501.8 ms | 644.6 ms | Go: 4.42x faster |
| `columns`: two columns | 49.0 ms | 98.7 ms | 76.5 ms | 108.6 ms | 431.7 ms | C++: 1.56x faster |
| `columns`: a total for each name | 60.0 ms | 104.6 ms | 89.0 ms | 118.1 ms | 337.9 ms | C++: 1.48x faster |

| The most memory | Nozomi | Rust | C++ | Go | Python |
| --- | ---: | ---: | ---: | ---: | ---: |
| `count`: lines, words and bytes of a text | 41 MB | 41 MB | 41 MB | 44 MB | 395 MB |
| `count`: lines of a log | 42 MB | 42 MB | 41 MB | 45 MB | 56 MB |
| `sort_lines`: sort a text | 92 MB | 98 MB | 106 MB | 122 MB | 227 MB |
| `sort_lines`: sort a log that is in order | 93 MB | 90 MB | 96 MB | 125 MB | 201 MB |
| `sort_lines`: sort numbers | 258 MB | 191 MB | 209 MB | 234 MB | 421 MB |
| `sum`: SHA-256, written by hand | 7 MB | 7 MB | 7 MB | 10 MB | 24 MB |
| `pick`: all names in JSON | 220 MB |  |  | 288 MB | 275 MB |
| `pick`: all objects under a name | 220 MB |  |  | 306 MB | 275 MB |
| `columns`: two columns | 3 MB | 40 MB | 78 MB | 81 MB | 303 MB |
| `columns`: a total for each name | 3 MB | 40 MB | 40 MB | 81 MB | 303 MB |

The same way from the source to the result, after one line has changed. All have one thread here:

| From a change to the result | Compile | First start | Run, 1,000 lines | Together | Run, 100,000 lines | Together |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `count`: `nozomi run` | - | - |  |  |  |  |
| `count`: `nozomi build`, then run |  |  |  |  |  |  |
| `count`: `rustc -Copt-level=3`, then run |  |  |  |  |  |  |
| `count`: `rustc` without optimization, then run |  |  |  |  |  |  |
| `count`: Python | - | - |  |  |  |  |
| `columns`: `nozomi run` | - | - |  |  |  |  |
| `columns`: `nozomi build`, then run |  |  |  |  |  |  |
| `columns`: `rustc -Copt-level=3`, then run |  |  |  |  |  |  |
| `columns`: `rustc` without optimization, then run |  |  |  |  |  |  |
| `columns`: Python | - | - |  |  |  |  |

The cells are empty because nobody has measured this yet. [From a Change to the
Result](../README.md#from-a-change-to-the-result) says what the rows mean.

Medians of 6 to 30 runs in turns, two of Python, and one of Python for `sum`, with the files
already in memory: an Apple M4 Max with 14 cores, macOS 27.2.1, rustc 1.100.1, Apple clang
21.0.0, Go 1.27.5 and Python 3.15.3, on 2026-12-31. The computer had no other work. The last
column compares Nozomi with the fastest of the others.
[results.json](results.json) has every single run.

The group "Tools" of [the official results](../../benches/RESULTS.md) has the times of the real
tools themselves. `nozomi bench tool_sort_text` runs one of these races.

## Why Nozomi Is Slower Where It Is

Only `sort_lines` is, with numbers: by 5%, and it needs more memory for them. For text it's the
fastest.

`count`, `sum` and `columns` read the file in parts in every language, so they need only a few MB,
however long the file is. When this race was run, only `columns` in Nozomi did so.

## What They Don't Do

- `sort_lines`, `pick` and `columns` need UTF-8. The tools of the system take any bytes.
- `pick` makes an `f64` of each number, as `Json` does, so `2.50` is printed as `2.5` and a whole
  number with more than 15 digits may be rounded. `jq` 1.7 keeps a number as it is written, so it
  multiplies each by 1 before the outputs are compared. The path can't have quotes in it.
- `columns --total` takes a field as 0 unless all of it is a number. `awk` reads `12abc` as 12.
- `count` puts the spaces where `wc` on macOS does. GNU's has others.
- On macOS, `cut` leaves out the last line break if the file has none and the line has no comma.
  `columns` always writes it, as GNU's `cut` does.
