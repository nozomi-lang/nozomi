# Decompressing gzip and zlib

This program decompresses files of gzip and zlib, as `gunzip` does. It is written in plain
Nozomi, without a library, and has no `unsafe`.

```sh
nozomi build comparisons/deflate/src/main.nz -o inflate
./inflate book.txt.gz --out book.txt
./inflate from-somewhere.gz --limit 100000000 > data
```

`--limit` is the most bytes that the result may have. A file of 1 MB can become 1 GB, so give
one for files that you don't know.

- **[inflate.nz](src/inflate.nz)** decompresses DEFLATE, which is inside both formats.
- **[codes.nz](src/codes.nz)** makes the tables that turn bits into bytes and copies.
- **[bits.nz](src/bits.nz)** reads the bits.
- **[formats.nz](src/formats.nz)** knows what gzip and zlib have around it. A gzip file can
  have several parts.
- **[checksum.nz](src/checksum.nz)** has CRC-32 for gzip and Adler-32 for zlib.

It doesn't compress anything yet.

## Damaged Files

A file that is cut off or damaged gives an error that says what is wrong. The program never
crashes or runs forever, and it needs little more memory than the result has bytes, also if
the file says that it is much larger.

```sh
nozomi test
python3 comparisons/deflate/fuzz.py
```

The first one, in this folder, runs [the tests](src/tests.nz). The second one compresses random
data in many ways, changes and cuts the files at random, always in the same way, and checks that
`zlib` refuses the same files as we do and makes the same of the others.
[A test of the compiler](../../crates/nozomi/tests/comparisons.rs) does this with 5000 files too.

## The Race

```sh
cargo build --release
python3 comparisons/deflate/race.py
```

The files are those of the [Silesia corpus](https://sun.aei.polsl.pl/~sdeor/index.php?page=silesia),
212 MB of texts, programs, pictures and tables, compressed with gzip at level 6. The script
downloads them, checks their SHA-256, and checks that every program makes the same of them as
`zlib`. The numbers are milliseconds with one thread, checksum included:

|  | MB | packed | Nozomi | Go | Python | libdeflate (library) | zlib (library) | miniz_oxide (library) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| dickens | 10.2 | 3.9 | 10.7 | 42.0 | 9.3 | 8.6 | 21.6 | 23.9 |
| mozilla | 51.2 | 19.1 | 56.8 | 191.9 | 52.5 | 44.9 | 105.0 | 95.1 |
| mr | 10.0 | 3.7 | 10.3 | 39.2 | 9.4 | 8.3 | 20.1 | 17.7 |
| nci | 33.6 | 3.2 | 11.5 | 41.0 | 10.8 | 8.2 | 21.8 | 23.9 |
| ooffice | 6.2 | 3.1 | 9.8 | 32.8 | 8.7 | 7.8 | 18.4 | 16.2 |
| osdb | 10.1 | 3.7 | 8.6 | 34.9 | 8.5 | 7.1 | 17.2 | 14.3 |
| reymont | 6.6 | 1.9 | 5.3 | 21.7 | 4.9 | 4.2 | 11.4 | 12.9 |
| samba | 21.6 | 5.5 | 15.7 | 57.1 | 14.5 | 12.2 | 30.4 | 31.0 |
| sao | 7.3 | 5.3 | 12.6 | 41.1 | 11.2 | 10.6 | 19.0 | 16.9 |
| webster | 41.5 | 12.2 | 37.3 | 143.3 | 33.4 | 29.3 | 76.5 | 83.9 |
| x-ray | 8.5 | 6.0 | 17.1 | 58.0 | 14.9 | 14.1 | 27.4 | 24.3 |
| xml | 5.3 | 0.7 | 2.3 | 8.7 | 2.2 | 1.7 | 4.6 | 5.1 |
| all | 211.9 |  | 198 | 712 | 180 | 157 | 373 | 365 |
| GB in a second |  |  | 1.07 | 0.30 | 1.18 | 1.35 | 0.57 | 0.58 |
| its time by ours |  |  | 1.00 | 3.59 | 0.91 | 0.79 | 1.88 | 1.84 |
| memory for mozilla |  |  | 69 MB | 153 MB | 101 MB | 69 MB | 69 MB | 93 MB |

These are medians of 15 rounds, on an Apple M4 Max with macOS 27.2.1, Go 1.27.5 and Python 3.15.3
with `zlib` 1.2.12, while nothing else was measured.

- **Go** and **Python** use what they come with. In Go that is written in Go. In Python it is a
  library in C, and on macOS Apple's own faster version of `zlib`, so Python is ahead of us here.
- **The other three are libraries.** `libdeflate` 1.24 is made for speed, and needs the whole file at
  once, as we do. It and `zlib` 1.3.1 are in C, `miniz_oxide` is in Rust.
- `libdeflate` and `zlib` get the size of the result from the end of the file. We take it as a
  guess, and `miniz_oxide` doesn't know it.

`race.py --delete` removes all that it made, which is 350 MB.

## What the Fast Parts Do

The first version was as short and clear as possible, and took five times as long. These are the
parts that measuring asked for:

- **A table for the next 11 bits.** They say at once which symbol comes and how long its code is.
  A longer code has a second, small table. An entry has all that is known about a symbol, so there
  is one place to look.
- **8 bytes at a time.** The program always loads 8 bytes, even if it still has some of
  them. So there are at least 56 bits, enough for up to three bytes in a row, or a length.
- **Tables that double.** The table for codes of up to 5 bits is the one for 4 bits, twice, with the
  codes of 5 bits written over it. Files with many small blocks need a lot of tables.
- **Copies of 32 bytes.** Most copies are shorter, and then it doesn't matter that a few bytes
  too many are written, because the next ones go over them. If a copy starts less than 16 bytes
  back, what is there already is a pattern, which grows to twice its size each time.
- **No loop in memory.** The loop has its numbers in variables of its own, and not in the structs,
  so they stay in the registers of the processor.
- **A CRC-32 with hardly any table.** There is a pattern of five bits, spread over 4800 bytes,
  that has no effect on a CRC-32. With it, the program makes 16 bytes at once 0 by XORing them into
  four later places, until only the last 4800 bytes are left. That is about 19 GB in a second.
- **An Adler-32 without a division for each byte.** Two plain sums over 4096 bytes are enough, and
  the compiler adds up many bytes at once.

Every access to a list is still checked. So is every number, except where the code has `+%` or `*%`,
which may wrap around. In the loop of `inflate.nz`, the checks of the numbers cost 1 to 2 % of the
time, so they stay.
