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
| dickens | 10.2 | 3.9 | 11.1 | 43.4 | 9.5 | 8.9 | 22.4 | 24.2 |
| mozilla | 51.2 | 19.1 | 58.6 | 197.5 | 54.5 | 46.6 | 108.6 | 97.7 |
| mr | 10.0 | 3.7 | 10.8 | 40.7 | 9.8 | 8.6 | 20.7 | 18.1 |
| nci | 33.6 | 3.2 | 12.0 | 41.7 | 11.2 | 8.4 | 22.5 | 24.9 |
| ooffice | 6.2 | 3.1 | 9.7 | 32.4 | 8.7 | 7.7 | 18.3 | 16.2 |
| osdb | 10.1 | 3.7 | 8.7 | 34.6 | 8.7 | 7.1 | 17.2 | 14.4 |
| reymont | 6.6 | 1.9 | 5.3 | 21.8 | 4.9 | 4.2 | 11.4 | 12.9 |
| samba | 21.6 | 5.5 | 15.6 | 57.0 | 14.5 | 12.2 | 30.4 | 31.2 |
| sao | 7.3 | 5.3 | 12.6 | 41.2 | 11.2 | 10.6 | 18.8 | 17.0 |
| webster | 41.5 | 12.2 | 37.2 | 141.7 | 33.5 | 29.3 | 76.0 | 84.3 |
| x-ray | 8.5 | 6.0 | 17.0 | 57.9 | 14.9 | 14.0 | 27.1 | 23.2 |
| xml | 5.3 | 0.7 | 2.3 | 8.6 | 2.2 | 1.6 | 4.6 | 5.1 |
| all | 211.9 |  | 201 | 718 | 184 | 159 | 378 | 369 |
| GB in a second |  |  | 1.05 | 0.29 | 1.15 | 1.33 | 0.56 | 0.57 |
| its time by ours |  |  | 1.00 | 3.58 | 0.91 | 0.79 | 1.88 | 1.84 |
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
| dickens | 10.2 | 55 / 41.4 % | 66 / 40.8 % | 124 / 41.1 % | 37 / 41.4 % | 120 / 41.1 % | 58 / 43.5 % |
| mozilla | 51.2 | 202 / 39.6 % | 289 / 39.7 % | 539 / 39.0 % | 170 / 39.4 % | 525 / 39.0 % | 316 / 39.3 % |
| mr | 10.0 | 45 / 37.5 % | 63 / 37.6 % | 97 / 36.9 % | 26 / 37.5 % | 90 / 36.9 % | 46 / 37.9 % |
| nci | 33.6 | 68 / 11.3 % | 72 / 11.3 % | 108 / 12.0 % | 44 / 11.4 % | 93 / 12.0 % | 72 / 12.5 % |
| ooffice | 6.2 | 35 / 53.3 % | 55 / 53.7 % | 91 / 51.9 % | 31 / 53.2 % | 87 / 51.9 % | 54 / 52.5 % |
| osdb | 10.1 | 35 / 38.3 % | 54 / 38.3 % | 87 / 39.0 % | 30 / 38.4 % | 84 / 39.0 % | 60 / 39.5 % |
| reymont | 6.6 | 29 / 33.2 % | 36 / 31.8 % | 73 / 32.2 % | 21 / 33.2 % | 69 / 32.2 % | 33 / 33.7 % |
| samba | 21.6 | 70 / 27.2 % | 84 / 27.1 % | 143 / 27.7 % | 55 / 27.2 % | 132 / 27.7 % | 93 / 27.6 % |
| sao | 7.3 | 39 / 76.9 % | 76 / 77.7 % | 132 / 75.0 % | 39 / 76.9 % | 128 / 75.0 % | 80 / 76.2 % |
| webster | 41.5 | 191 / 32.7 % | 244 / 32.7 % | 368 / 32.9 % | 135 / 32.7 % | 351 / 32.9 % | 207 / 34.2 % |
| x-ray | 8.5 | 44 / 74.8 % | 80 / 75.6 % | 123 / 70.4 % | 48 / 74.3 % | 119 / 70.4 % | 83 / 71.4 % |
| xml | 5.3 | 14 / 16.5 % | 16 / 16.2 % | 23 / 15.4 % | 9 / 16.6 % | 21 / 15.4 % | 15 / 17.2 % |
| all | 211.9 | 827 / 34.73 % | 1134 / 34.74 % | 1908 / 34.43 % | 644 / 34.68 % | 1818 / 34.43 % | 1116 / 35.21 % |
| GB in a second |  | 0.26 | 0.19 | 0.11 | 0.33 | 0.12 | 0.19 |
| its time by ours |  | 1.00 | 1.37 | 2.31 | 0.78 | 2.20 | 1.35 |
| most memory |  | 73 MB | 119 MB | 122 MB | 70 MB | 70 MB | 90 MB |

And this is the ordinary level:

|  | MB | Nozomi | Go, level 9 | Python, level 6 | libdeflate (library), level 5 | zlib (library), level 6 | miniz_oxide (library), level 6 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| dickens | 10.2 | 164 / 38.2 % | 407 / 37.6 % | 331 / 38.0 % | 88 / 38.2 % | 321 / 38.0 % | 253 / 38.0 % |
| mozilla | 51.2 | 533 / 37.1 % | 3265 / 38.0 % | 1199 / 37.3 % | 317 / 36.9 % | 1177 / 37.3 % | 1161 / 37.4 % |
| mr | 10.0 | 112 / 36.7 % | 440 / 36.3 % | 293 / 36.9 % | 63 / 36.8 % | 282 / 36.9 % | 261 / 36.9 % |
| nci | 33.6 | 139 / 9.5 % | 1096 / 8.7 % | 242 / 9.5 % | 96 / 9.7 % | 227 / 9.5 % | 246 / 9.3 % |
| ooffice | 6.2 | 96 / 50.2 % | 179 / 51.5 % | 190 / 50.3 % | 55 / 50.1 % | 185 / 50.3 % | 160 / 50.3 % |
| osdb | 10.1 | 108 / 36.4 % | 126 / 36.2 % | 166 / 36.6 % | 60 / 36.4 % | 160 / 36.6 % | 128 / 36.5 % |
| reymont | 6.6 | 80 / 28.7 % | 476 / 27.4 % | 216 / 28.1 % | 45 / 29.0 % | 212 / 28.1 % | 182 / 28.0 % |
| samba | 21.6 | 176 / 24.8 % | 551 / 25.0 % | 296 / 25.2 % | 104 / 25.1 % | 284 / 25.2 % | 285 / 25.2 % |
| sao | 7.3 | 144 / 73.6 % | 171 / 75.0 % | 241 / 73.5 % | 73 / 73.8 % | 235 / 73.5 % | 207 / 73.5 % |
| webster | 41.5 | 474 / 29.7 % | 1303 / 28.8 % | 847 / 29.5 % | 272 / 29.7 % | 817 / 29.5 % | 718 / 29.3 % |
| x-ray | 8.5 | 133 / 71.3 % | 119 / 73.7 % | 207 / 71.3 % | 69 / 70.8 % | 203 / 71.3 % | 163 / 70.8 % |
| xml | 5.3 | 29 / 13.0 % | 102 / 12.3 % | 51 / 12.9 % | 19 / 13.4 % | 49 / 12.9 % | 47 / 12.7 % |
| all | 211.9 | 2189 / 32.15 % | 8234 / 32.15 % | 4278 / 32.19 % | 1262 / 32.16 % | 4154 / 32.19 % | 3811 / 32.13 % |
| GB in a second |  | 0.10 | 0.03 | 0.05 | 0.17 | 0.05 | 0.06 |
| its time by ours |  | 1.00 | 3.76 | 1.95 | 0.58 | 1.90 | 1.74 |
| most memory |  | 72 MB | 120 MB | 119 MB | 69 MB | 69 MB | 88 MB |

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
