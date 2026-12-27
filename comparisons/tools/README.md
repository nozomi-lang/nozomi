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
| `columns` | [40](columns.nz) | [65](columns.rs) | [80](columns.cpp) | [82](columns.go) | [40](columns.py) | `columns 2,5 orders.csv` and `columns --total 5 2 orders.csv` |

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
| `count`: lines, words and bytes of a text | 16.1 ms | 58.6 ms | 24.6 ms | 63.0 ms | 190.1 ms | C++: 1.53x faster |
| `count`: lines of a log | 7.7 ms | 11.8 ms | 16.6 ms | 8.0 ms | 38.9 ms | Go: no clear difference |
| `sort_lines`: sort a text | 124.7 ms | 104.8 ms | 141.6 ms | 144.5 ms | 281.3 ms | Rust: 1.19x slower |
| `sort_lines`: sort a log that is in order | 32.6 ms | 25.4 ms | 28.7 ms | 29.5 ms | 82.6 ms | Rust: 1.28x slower |
| `sort_lines`: sort numbers | 440.0 ms | 416.7 ms | 407.5 ms | 1040.8 ms | 1601.0 ms | C++: no clear difference |
| `sum`: SHA-256, written by hand | 17.4 ms | 16.6 ms | 16.1 ms | 21.8 ms | 5984.7 ms | C++: 1.08x slower |
| `pick`: all names in JSON | 137.0 ms |  |  | 413.3 ms | 390.7 ms | Python: 2.85x faster |
| `pick`: all objects under a name | 158.0 ms |  |  | 517.3 ms | 672.3 ms | Go: 3.27x faster |
| `columns`: two columns | 55.3 ms | 102.9 ms | 79.5 ms | 109.7 ms | 430.8 ms | C++: 1.44x faster |
| `columns`: a total for each name | 68.8 ms | 108.0 ms | 92.9 ms | 122.1 ms | 348.5 ms | C++: 1.35x faster |

| The most memory | Nozomi | Rust | C++ | Go | Python |
| --- | ---: | ---: | ---: | ---: | ---: |
| `count`: lines, words and bytes of a text | 41 MB | 41 MB | 41 MB | 44 MB | 395 MB |
| `count`: lines of a log | 42 MB | 42 MB | 41 MB | 45 MB | 56 MB |
| `sort_lines`: sort a text | 163 MB | 98 MB | 106 MB | 161 MB | 227 MB |
| `sort_lines`: sort a log that is in order | 157 MB | 90 MB | 96 MB | 164 MB | 201 MB |
| `sort_lines`: sort numbers | 352 MB | 244 MB | 221 MB | 235 MB | 423 MB |
| `sum`: SHA-256, written by hand | 7 MB | 7 MB | 7 MB | 10 MB | 24 MB |
| `pick`: all names in JSON | 258 MB |  |  | 288 MB | 275 MB |
| `pick`: all objects under a name | 258 MB |  |  | 306 MB | 275 MB |
| `columns`: two columns | 3 MB | 40 MB | 78 MB | 81 MB | 303 MB |
| `columns`: a total for each name | 3 MB | 40 MB | 40 MB | 82 MB | 303 MB |

Medians of 6 to 30 runs in turns, two of Python, and one of Python for `sum`, with the files
already in memory: an Apple M4 Max with 14 cores, macOS 27.2.1, rustc 1.100.1, Apple clang
21.0.0, Go 1.27.5 and Python 3.15.3. The computer had other work at the time, with a load of
about 5. The last column compares Nozomi with the fastest of the others.
[results.json](results.json) has every single run.

The group "Tools" of [the official results](../../benches/RESULTS.md) has the times of the real
tools themselves. `nozomi bench tool_sort_text` runs one of these races.

## Why Nozomi Is Slower Where It Is

- **`sort_lines`**: the other compiled programs sort places in the text. A Nozomi program can't
  keep parts of a String, so each line is a String of its own, and that needs more time and memory.
- **`sum`**: the loop that takes most of the time has no checks left in it.

`columns` reads the file in parts with `Fs.open`, and the others read all of it at once. So it needs
only 3 MB.

## What They Don't Do

- `sort_lines`, `pick` and `columns` need UTF-8. The tools of the system take any bytes.
- `pick` makes an `f64` of each number, as `Json` does, so `2.50` is printed as `2.5` and a whole
  number with more than 15 digits may be rounded. `jq` 1.7 keeps a number as it is written, so it
  multiplies each by 1 before the outputs are compared. The path can't have quotes in it.
- `columns --total` takes a field as 0 unless all of it is a number. `awk` reads `12abc` as 12.
- `count` puts the spaces where `wc` on macOS does. GNU's has others.
- On macOS, `cut` leaves out the last line break if the file has none and the line has no comma.
  `columns` always writes it, as GNU's `cut` does.
