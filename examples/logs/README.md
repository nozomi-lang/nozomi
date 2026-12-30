# logs

A tool for log files of several hundred megabytes. It reads a file in parts, one on each core.

`src/line.nz` takes a line apart without copying it. `src/parts.nz` reads the file, and calls a
function for each line. `src/reports.nz` has what is counted, and `src/main.nz` reads the options
with `clap` and prints, in colours if somebody looks at it.

A line has a time, a level, a source and a message:

```text
2026-12-29T10:15:40Z WARN db: the query for order 18 took=340ms
```

## Run

```sh
nozomi run -- stats sample.log
```

| Command | What it does |
| --- | --- |
| `stats FILE` | Counts the lines of each level, source and hour |
| `find TEXT FILE` | Prints the lines that contain a text. `--level warn` leaves out what is less bad, `--from 2026-12-29T10` what is older, and `-c` only counts |
| `top FILE -n 5` | The most common messages. `order 17` and `order 18` are the same here |
| `slow FILE` | How long things took in each source, from `took=340ms` |

## Test

```sh
nozomi test
```

## A race

`find` does what [`rg`](https://github.com/BurntSushi/ripgrep) does. This makes a file of 273 MB
with 5 million lines:

```sh
yes "$(cat sample.log)" | head -n 5000000 > big.log
nozomi build -o logs
```

On an Apple M4 Max with 14 cores and ripgrep 16.0.0, with the file in memory:

| Command | `logs` | `rg` |
| --- | --- | --- |
| `find -c 'order 1' big.log` | 14.2 ms | 40.3 ms |
| `find 'attempt' big.log` | 16.7 ms | 38.5 ms |
| `stats big.log` | 24.8 ms | |
| `slow big.log` | 26.3 ms | |
| `top big.log` | 29.7 ms | |

The cores make the difference: `rg` searches a single file with one thread, and `logs` uses all of
them. `rg` also takes patterns, reads other encodings and goes through folders. `logs` only looks
for a text.
