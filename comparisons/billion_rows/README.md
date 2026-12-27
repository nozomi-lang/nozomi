# The One Billion Row Challenge

The task of [a contest](https://github.com/gunnarmorling/1brc) from 2024: read a file with a
billion rows such as `Hamburg;12.0`, and print the lowest, mean and highest temperature of each
weather station, in the order of their names.

- **`simple`** is what one would write first: read a line, split it, look the name up in a map.
- **`fast`** reads parts of the file on every core, takes eight bytes at a time, and has its
  own hash table. Neither language has `unsafe` in it.

Each uses only what its language comes with. We wrote all of them ourselves from the text of the
task, and sent none to the contest.

| 100,000,000 rows | lines | median | fastest | against Rust | memory |
| --- | ---: | ---: | ---: | ---: | ---: |
| [simple.nz](simple.nz) | 29 | 3237.0 ms | 3225.4 ms | 1.46x faster | 3 MB |
| [simple.rs](simple.rs) | 40 | 4722.9 ms | 4683.9 ms |  | 2 MB |
| [simple.go](simple.go) | 56 | 4792.4 ms | 4788.2 ms | no clear difference | 5 MB |
| [fast.nz](fast.nz) | 125 | 119.3 ms | 113.0 ms | 1.14x slower | 37 MB |
| [fast.rs](fast.rs) | 180 | 104.7 ms | 101.4 ms |  | 20 MB |

An Apple M4 Max with 14 cores, macOS 27.2, rustc 1.100.1 and Go 1.27.5. The computer had other
work at the time. At the pace of `fast.nz`, a billion rows would take about 1.2 s if the 13 GB
fit into memory. That is an estimate: we haven't run it.

## The Race

```sh
cargo build --release
python3 comparisons/billion_rows/race.py 100000000
```

- **The answers are right.** Each program first has to print what the contest expects for each
  of its 12 samples. For the large file, all have to print the same.
- **The rows are ours.** The generator of the contest needs Java and makes other rows each time.
  [measurements.py](measurements.py) does the same with the contest's 413 stations, and always
  makes the same rows.
- **The file is in memory already.** Each program reads it once before the race, so this
  measures the programs and not the disk. The contest reads it from a RAM disk.
- **All check their input.** A row such as `Oslo;1x.0` stops each of them with an error. The fast
  ones take names of up to 119 bytes, where the contest has at most 100, and only numbers with one
  digit after the dot. The contest promises that all rows are right, so its entries
  don't need such checks, and their times aren't comparable with these.

## What It Showed

- **`Fs.open` could only start at the start of a file.** `Fs.open_range` is new: it reads the
  lines that start in a range of bytes, so every core can take its own.
- **Checking that a text is UTF-8 was half as fast as it could be** when some of it isn't ASCII,
  and now takes blocks of 64 bytes without a branch. `file.read` does it for the whole file. The
  fast Rust program reads bytes and checks just the names, and that is most of what is left
  between the two.
