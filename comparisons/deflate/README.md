# gzip, zlib and PNG

This program compresses and decompresses files of gzip and zlib, as `gzip` and `gunzip` do. It is
written in plain Nozomi, without a library, and has no `unsafe`.

```sh
nozomi build comparisons/deflate/src/main.nz -o deflate
./deflate book.txt --gzip --out book.txt.gz
./deflate book.txt --fast --out larger.gz
./deflate book.txt.gz --out book.txt
./deflate from-somewhere.gz --limit 100000000 > data
```

- `--gzip` compresses as small as `gzip` does by itself, and `--fast` in half the time or less, into
  a file that is about 8 % larger. With `--zlib`, the format is that of zlib.
- `--limit` is the most bytes that a decompressed file may have. A file of 1 MB can become 1 GB, so
  give one for files that you don't know.

The program has the whole file in memory. A file of gzip ends with its size, in 32 bits, so for 4 GB
or more only the rest of a division by 2^32 fits there. Every program that writes gzip does this. We
check it the same way when reading, so such files are read as well. We haven't tried one yet.

- **[inflate.nz](src/inflate.nz)** decompresses DEFLATE, which is inside both formats.
- **[codes.nz](src/codes.nz)** makes the tables that turn bits into bytes and copies.
- **[bits.nz](src/bits.nz)** reads the bits.
- **[formats.nz](src/formats.nz)** knows what gzip and zlib have around it. A gzip file can
  have several parts.
- **[checksum.nz](src/checksum.nz)** has CRC-32 for gzip and Adler-32 for zlib.

And the other way:

- **[matches.nz](src/matches.nz)** finds what came before already, in two ways: fast and well.
- **[deflate.nz](src/deflate.nz)** counts what is in a block, and writes it in the smallest of the
  three ways that there are.
- **[lengths.nz](src/lengths.nz)** gives what is common a short code, and
  **[header.nz](src/header.nz)** writes these codes in front of a block.
- **[writer.nz](src/writer.nz)** writes the bits.

## Pictures

[png.nz](src/png.nz) reads and writes PNG, which has zlib inside. The folder is also a package, so
another program can use it. [to_png.nz](to_png/to_png.nz) does, and turns a PPM into a PNG, such as the
picture of [the ray tracer](../ray_tracer):

```sh
nozomi run comparisons/deflate/to_png/to_png.nz train.ppm train.png
```

Its `package.toml` lists the folder:

```toml
[dependencies]
deflate = { path = ".." }
```

```text
use Deflate.Level
use Deflate.Png

let picture = try Png.read (try Fs.read_bytes "train.png")
try Fs.write_bytes "copy.png" (Png.write picture Level.Normal)
```

It reads every kind of color with 8 bits for each number: grey, RGB, a list of up to 256 colors,
and with or without transparency. What comes out has 1 to 4 bytes for each pixel. It doesn't read
pictures with 1, 2, 4 or 16 bits, or those whose rows are in the order of Adam7, and says so.

For each row, `write` tries all five filters and takes the one that leaves the smallest numbers.
[lib.nzi](src/lib.nzi) lists what else the package has.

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

Then it compresses 11 000 files with this program, at both levels and in both formats, and lets
`zlib`, `gzip` and this program read them. Some have nothing in them or a single byte, some are only
zeros or only noise, and some have a size that is just at a limit of the format. No file may get more
than 5 bytes larger for each 65535, plus what gzip needs around it.

Last come pictures: random ones with every kind of color and filter, damaged ones, and some that this
program writes. There is a slow PNG reader and writer in the script to compare them with.

[A test of the compiler](../../crates/nozomi/tests/comparisons.rs) does some of this with more files.

## The Race

```sh
cargo build --release
python3 comparisons/deflate/race.py
```

The files are those of the [Silesia corpus](https://sun.aei.polsl.pl/~sdeor/index.php?page=silesia),
212 MB of texts, programs, pictures and tables. The script downloads them, checks their SHA-256,
and checks that every program makes the same of them as `zlib`, and that `zlib` can read what each
of them compresses. The numbers are milliseconds with one thread, checksum included.

### Decompressing

The files are compressed with gzip at level 6.

|  | MB | packed | Nozomi | Go | Python | libdeflate (library) | zlib (library) | miniz_oxide (library) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| dickens | 10.2 | 3.9 | 10.7 | 42.0 | 9.3 | 8.6 | 21.2 | 23.9 |
| mozilla | 51.2 | 19.1 | 56.2 | 191.0 | 52.3 | 44.6 | 102.0 | 93.9 |
| mr | 10.0 | 3.7 | 10.3 | 38.5 | 9.3 | 8.2 | 19.5 | 17.3 |
| nci | 33.6 | 3.2 | 12.0 | 41.1 | 10.9 | 8.4 | 22.7 | 24.8 |
| ooffice | 6.2 | 3.1 | 9.6 | 32.2 | 8.7 | 7.6 | 17.7 | 16.0 |
| osdb | 10.1 | 3.7 | 8.6 | 34.3 | 8.5 | 6.9 | 16.7 | 14.2 |
| reymont | 6.6 | 1.9 | 5.4 | 22.2 | 5.0 | 4.2 | 11.6 | 13.2 |
| samba | 21.6 | 5.5 | 15.9 | 57.2 | 14.7 | 12.5 | 31.0 | 31.8 |
| sao | 7.3 | 5.3 | 12.4 | 41.0 | 11.0 | 10.5 | 18.5 | 16.7 |
| webster | 41.5 | 12.2 | 37.5 | 141.3 | 33.5 | 30.0 | 74.9 | 83.2 |
| x-ray | 8.5 | 6.0 | 17.0 | 57.8 | 14.8 | 13.9 | 26.9 | 23.0 |
| xml | 5.3 | 0.7 | 2.2 | 8.5 | 2.2 | 1.6 | 4.6 | 5.0 |
| all | 211.9 |  | 198 | 707 | 180 | 157 | 367 | 363 |
| GB in a second |  |  | 1.07 | 0.30 | 1.18 | 1.35 | 0.58 | 0.58 |
| its time by ours |  |  | 1.00 | 3.57 | 0.91 | 0.79 | 1.85 | 1.83 |
| most memory |  |  | 69 MB | 153 MB | 101 MB | 69 MB | 69 MB | 93 MB |

- **Go** and **Python** use what they come with. In Go that is written in Go. In Python it is a
  library in C, and on macOS Apple's own faster version of `zlib`, so Python is ahead of us here.
- **The other three are libraries.** `libdeflate` 1.24 is made for speed, and needs the whole file at
  once, as we do. It and `zlib` 1.3.1 are in C, `miniz_oxide` is in Rust.
- `libdeflate` and `zlib` get the size of the result from the end of the file. We take it as a
  guess, and `miniz_oxide` doesn't know it.

### Compressing

A fast program with larger files proves nothing, so each has its time and its size, in % of the
file. The others run at the level that comes closest to our size, which isn't the same number for
all of them. This is `--fast`:

|  | MB | Nozomi | Go, level 4 | Python, level 3 | libdeflate (library), level 1 | zlib (library), level 3 | miniz_oxide (library), level 2 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| dickens | 10.2 | 55 / 41.4 % | 66 / 40.8 % | 123 / 41.1 % | 37 / 41.4 % | 119 / 41.1 % | 59 / 43.5 % |
| mozilla | 51.2 | 201 / 39.6 % | 288 / 39.7 % | 535 / 39.0 % | 171 / 39.4 % | 512 / 39.0 % | 310 / 39.3 % |
| mr | 10.0 | 42 / 37.5 % | 60 / 37.6 % | 92 / 36.9 % | 25 / 37.5 % | 86 / 36.9 % | 44 / 37.9 % |
| nci | 33.6 | 65 / 11.3 % | 69 / 11.3 % | 104 / 12.0 % | 42 / 11.4 % | 90 / 12.0 % | 69 / 12.5 % |
| ooffice | 6.2 | 33 / 53.3 % | 52 / 53.7 % | 85 / 51.9 % | 29 / 53.2 % | 83 / 51.9 % | 52 / 52.5 % |
| osdb | 10.1 | 33 / 38.3 % | 51 / 38.3 % | 84 / 39.0 % | 29 / 38.4 % | 79 / 39.0 % | 59 / 39.5 % |
| reymont | 6.6 | 28 / 33.2 % | 34 / 31.8 % | 69 / 32.2 % | 20 / 33.2 % | 67 / 32.2 % | 31 / 33.7 % |
| samba | 21.6 | 68 / 27.2 % | 82 / 27.1 % | 137 / 27.7 % | 52 / 27.2 % | 127 / 27.7 % | 89 / 27.6 % |
| sao | 7.3 | 37 / 76.9 % | 72 / 77.7 % | 126 / 75.0 % | 37 / 76.9 % | 122 / 75.0 % | 76 / 76.2 % |
| webster | 41.5 | 185 / 32.7 % | 235 / 32.7 % | 352 / 32.9 % | 131 / 32.7 % | 337 / 32.9 % | 201 / 34.2 % |
| x-ray | 8.5 | 43 / 74.8 % | 77 / 75.6 % | 120 / 70.4 % | 47 / 74.3 % | 116 / 70.4 % | 81 / 71.4 % |
| xml | 5.3 | 13 / 16.5 % | 15 / 16.2 % | 22 / 15.4 % | 9 / 16.6 % | 20 / 15.4 % | 14 / 17.2 % |
| all | 211.9 | 803 / 34.73 % | 1100 / 34.74 % | 1848 / 34.43 % | 629 / 34.68 % | 1757 / 34.43 % | 1086 / 35.21 % |
| GB in a second |  | 0.26 | 0.19 | 0.11 | 0.34 | 0.12 | 0.20 |
| its time by ours |  | 1.00 | 1.37 | 2.30 | 0.78 | 2.19 | 1.35 |
| most memory |  | 73 MB | 120 MB | 122 MB | 70 MB | 70 MB | 90 MB |

And this is the ordinary level:

|  | MB | Nozomi | Go, level 9 | Python, level 6 | libdeflate (library), level 5 | zlib (library), level 6 | miniz_oxide (library), level 6 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| dickens | 10.2 | 153 / 38.2 % | 386 / 37.6 % | 306 / 38.0 % | 84 / 38.2 % | 302 / 38.0 % | 238 / 38.0 % |
| mozilla | 51.2 | 516 / 37.1 % | 3170 / 38.0 % | 1125 / 37.3 % | 303 / 36.9 % | 1114 / 37.3 % | 1094 / 37.4 % |
| mr | 10.0 | 107 / 36.7 % | 421 / 36.3 % | 271 / 36.9 % | 60 / 36.8 % | 262 / 36.9 % | 244 / 36.9 % |
| nci | 33.6 | 132 / 9.5 % | 1021 / 8.7 % | 223 / 9.5 % | 89 / 9.7 % | 212 / 9.5 % | 227 / 9.3 % |
| ooffice | 6.2 | 88 / 50.2 % | 167 / 51.5 % | 172 / 50.3 % | 51 / 50.1 % | 170 / 50.3 % | 147 / 50.3 % |
| osdb | 10.1 | 101 / 36.4 % | 119 / 36.2 % | 153 / 36.6 % | 56 / 36.4 % | 147 / 36.6 % | 119 / 36.5 % |
| reymont | 6.6 | 75 / 28.7 % | 435 / 27.4 % | 196 / 28.1 % | 42 / 29.0 % | 195 / 28.1 % | 168 / 28.0 % |
| samba | 21.6 | 166 / 24.8 % | 520 / 25.0 % | 275 / 25.2 % | 98 / 25.1 % | 266 / 25.2 % | 265 / 25.2 % |
| sao | 7.3 | 138 / 73.6 % | 163 / 75.0 % | 223 / 73.5 % | 69 / 73.8 % | 220 / 73.5 % | 192 / 73.5 % |
| webster | 41.5 | 435 / 29.7 % | 1208 / 28.8 % | 770 / 29.5 % | 255 / 29.7 % | 752 / 29.5 % | 662 / 29.3 % |
| x-ray | 8.5 | 128 / 71.3 % | 114 / 73.7 % | 194 / 71.3 % | 66 / 70.8 % | 190 / 71.3 % | 153 / 70.8 % |
| xml | 5.3 | 27 / 13.0 % | 94 / 12.3 % | 47 / 12.9 % | 18 / 13.4 % | 44 / 12.9 % | 43 / 12.7 % |
| all | 211.9 | 2066 / 32.15 % | 7818 / 32.15 % | 3955 / 32.19 % | 1191 / 32.16 % | 3875 / 32.19 % | 3552 / 32.13 % |
| GB in a second |  | 0.10 | 0.03 | 0.05 | 0.18 | 0.05 | 0.06 |
| its time by ours |  | 1.00 | 3.78 | 1.91 | 0.58 | 1.88 | 1.72 |
| most memory |  | 71 MB | 120 MB | 119 MB | 69 MB | 69 MB | 88 MB |

- `libdeflate` is faster at both: we take 1.3 times as long at the fast level, and 1.7 times at the
  ordinary one. It also has levels that make smaller files than ours.
- At the fast level, Python and `zlib` make files that are 1 % smaller than ours, and those of
  `miniz_oxide` are 1 % larger. At the ordinary one, all are within 0.2 % of each other.
- That is for all files together. Go at level 9 is better with texts, and we are better with
  programs.

All times are medians, of 15 rounds for decompressing and 5 for compressing, on an Apple M4 Max with
macOS 27.2.1, Go 1.27.5 and Python 3.15.3 with `zlib` 1.2.12.

`race.py --delete` removes all that it made, which is 350 MB.

## What the Fast Parts Do

The first version was as short and clear as possible, and took five times as long to decompress.
These are the parts that measuring asked for:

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

And for compressing:

- **The last two places with the same four bytes.** The fast level looks at no others. Both are in one
  number, so putting a new one in front is a shift.
- **Larger steps where nothing is found.** After each 64 bytes without a match, the steps get one
  byte longer. So bytes that are only noise take little time.
- **A look at the end first.** The ordinary level looks at up to 24 places. Most of them have the
  right start, but aren't longer than what it has, so it compares the last four bytes that would be
  needed before it compares the rest.
- **A better match at the next byte.** Before the ordinary level takes a match, it looks if waiting for
  one byte gives a longer one, with half the effort.
- **One code for a length.** For each of the 256 lengths, the code and the bits after it are put
  together once in each block.

Every access to a list is still checked. So is every number, except where the code has `+%` or `*%`,
which may wrap around. In the loop of `inflate.nz`, the checks of the numbers cost 1 to 2 % of the
time, so they stay.
