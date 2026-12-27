# Five Everyday Tools in Five Languages

The same five tools in Nozomi, Rust, C++, Go and Python. Each is one file that uses only what
its language comes with: no crates, no modules, no packages, and no `unsafe` code in Nozomi.
In Nozomi, the options are the parameters of `main`.

| Lines | Nozomi | Rust | C++ | Go | Python | |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `count` | [17](count.nz) | [32](count.rs) | [37](count.cpp) | [42](count.go) | [17](count.py) | `count --words notes.txt` |
| `sort_lines` | [53](sort_lines.nz) | [77](sort_lines.rs) | [92](sort_lines.cpp) | [102](sort_lines.go) | [33](sort_lines.py) | `sort_lines --numeric --unique prices.txt` |
| `sum` | [61](sum.nz) | [64](sum.rs) | [76](sum.cpp) | [74](sum.go) | [41](sum.py) | `sum notes.txt` |
| `pick` | [65](pick.nz) | | | [110](pick.go) | [37](pick.py) | `pick --raw ".items[].name" orders.json` |
| `columns` | [31](columns.nz) | [65](columns.rs) | [80](columns.cpp) | [82](columns.go) | [40](columns.py) | `columns 2,5 orders.csv` and `columns --total 5 2 orders.csv` |

Lines are counted without empty ones and comments.

- **`pick` races Go and Python only**, because Rust and C++ come without JSON.
- **`sum` is SHA-256 written by hand in every language**, because Rust and C++ come without it.
  Go and Python have a finished one that is many times faster: it uses instructions that the
  processor has for this, or C.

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
| `count`: lines, words and bytes of a text | 60.2 ms | 59.9 ms | 25.5 ms | 64.0 ms | 195.1 ms | C++: 2.36x slower |
| `count`: lines of a log | 12.8 ms | 12.8 ms | 17.5 ms | 8.9 ms | 40.8 ms | Go: 1.43x slower |
| `sort_lines`: sort a text | 216.1 ms | 109.1 ms | 145.1 ms | 151.8 ms | 293.3 ms | Rust: 1.98x slower |
| `sort_lines`: sort a log that is in order | 38.7 ms | 27.8 ms | 31.2 ms | 33.2 ms | 88.2 ms | Rust: 1.39x slower |
| `sort_lines`: sort numbers | 626.5 ms | 398.0 ms | 401.5 ms | 928.5 ms | 1660.8 ms | Rust: 1.57x slower |
| `sum`: SHA-256, written by hand | 17.7 ms | 16.7 ms | 16.2 ms | 22.1 ms | 5932.5 ms | C++: 1.09x slower |
| `pick`: all names in JSON | 199.8 ms |  |  | 403.8 ms | 384.5 ms | Python: 1.92x faster |
| `pick`: all objects under a name | 252.9 ms |  |  | 572.6 ms | 1561.6 ms | Go: 2.26x faster |
| `columns`: two columns | 106.1 ms | 99.8 ms | 80.3 ms | 101.5 ms | 447.4 ms | C++: 1.32x slower |
| `columns`: a total for each name | 99.6 ms | 109.7 ms | 92.7 ms | 121.4 ms | 387.3 ms | C++: 1.07x slower |

| The most memory | Nozomi | Rust | C++ | Go | Python |
| --- | ---: | ---: | ---: | ---: | ---: |
| `count`: lines, words and bytes of a text | 41 MB | 41 MB | 41 MB | 44 MB | 395 MB |
| `count`: lines of a log | 42 MB | 42 MB | 41 MB | 45 MB | 56 MB |
| `sort_lines`: sort a text | 210 MB | 98 MB | 106 MB | 161 MB | 228 MB |
| `sort_lines`: sort a log that is in order | 163 MB | 90 MB | 96 MB | 164 MB | 201 MB |
| `sort_lines`: sort numbers | 350 MB | 244 MB | 221 MB | 235 MB | 422 MB |
| `sum`: SHA-256, written by hand | 7 MB | 7 MB | 7 MB | 10 MB | 24 MB |
| `pick`: all names in JSON | 734 MB |  |  | 288 MB | 275 MB |
| `pick`: all objects under a name | 734 MB |  |  | 306 MB | 275 MB |
| `columns`: two columns | 78 MB | 40 MB | 78 MB | 81 MB | 303 MB |
| `columns`: a total for each name | 78 MB | 40 MB | 40 MB | 81 MB | 303 MB |

Medians of 6 to 30 runs in turns, two of Python, and one of Python for `sum`, with the files
already in memory: an Apple M4 Max with 14 cores, macOS 27.2.1, rustc 1.100.1, Apple clang
21.0.0, Go 1.27.5 and Python 3.15.3. The computer had other work at the time, with a load of
about 13. The last column compares Nozomi with the fastest of the others.
[results.json](results.json) has every single run.

The group "Tools" of [the official results](../../benches/RESULTS.md) has the times of the real
tools themselves. `nozomi bench tool_sort_text` runs one of these races.

## Why Nozomi Is Slower Where It Is

- **`sort_lines`**: the other compiled programs sort places in the text. A Nozomi program can't
  keep parts of a String, so each line is a String of its own. With such copies, the Rust
  program takes as long as ours for text. For numbers, about 1.3x is left.
- **`count`** takes as long as in Rust. Clang looks at many bytes at a time to find words,
  and Go has a routine in assembly that counts line breaks.
- **`sum`**: the loop that takes most of the time has no checks left in it.
- **`columns`** copies the text once, only to leave out the last line break.
- **`pick`** is the fastest, but needs the most memory: every object in the file is a Map.

## What They Don't Do

- `sort_lines`, `pick` and `columns` need UTF-8. The tools of the system take any bytes.
- `pick` makes an `f64` of each number, as `Json` does, so `2.50` is printed as `2.5` and a whole
  number with more than 15 digits may be rounded. `jq` 1.7 keeps a number as it is written, so it
  multiplies each by 1 before the outputs are compared. The path can't have quotes in it.
- `columns --total` takes a field as 0 unless all of it is a number. `awk` reads `12abc` as 12.
- `count` puts the spaces where `wc` on macOS does. GNU's has others.
- On macOS, `cut` leaves out the last line break if the file has none and the line has no comma.
  `columns` always writes it, as GNU's `cut` does.
