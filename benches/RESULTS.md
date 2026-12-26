# How Fast Nozomi Is

Nozomi 0.1.0 against Rust, C++, Go and Python, each with only what it comes with. The computer: Apple M4 Max with macOS 27.2.1.

**Of 56 races, Nozomi wins 35 and loses 15. In 6 there is no clear difference.**

All programs of a race get the same input and print exactly the same. Each one ran at least 20 times, or 4 times if it needs more than two seconds, in turns with the others, and its time is the one in the middle. `2.00x (1.95 to 2.04)` means: Nozomi takes twice as long as the best rival, and we are 95% sure that the real number is between 1.95 and 2.04. If that could as well be 1, or is less than 3% away from it, there is no clear difference.

There are three kinds of race, and each has a row of its own:

- **same steps**: the rival does the same work in the same order.
- **own style**: each program is written the way its own people write it.
- **unsafe**: the rival is C++, where nothing checks for wrong memory or for numbers that got too large. Nozomi always checks.

[How we measure](METHOD.md) says more, and [the result file](results/0.1.0/2026-12-26-2220.json) has every single time. This page is written from that file by `nozomi bench --page`.

## Search

| Program | Race | Nozomi | Rust | C++ | Go | Python | Nozomi / best rival | Nozomi is |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`find_long`](#find_long) | same steps | 15.6 ms | 36.6 ms | - | - | - | 0.42x (0.42 to 0.43) | 2.35x faster |
| [`find_short`](#find_short) | same steps | 16.3 ms | 34.6 ms | - | - | - | 0.47x (0.46 to 0.48) | 2.12x faster |
| [`log_search`](#log_search) | same steps | 8.54 ms | 9.03 ms | - | 10.2 ms | 53.9 ms | 0.95x (0.94 to 0.96) | 1.06x faster |
| [`log_search`](#log_search) | unsafe | 8.54 ms | - | 10.2 ms | - | - | 0.84x (0.83 to 0.85) | 1.19x faster |
| [`search`](#search) | same steps | 34.2 ms | 58.4 ms | - | - | - | 0.59x (0.58 to 0.59) | 1.71x faster |

### find_long

Find a text near the end of 4 MB.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/find_long-dark.svg">
  <img src="charts/find_long.svg" width="640" alt="Find a text near the end of 4 MB: Nozomi 15.6 ms, Rust 36.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 15.6 ms | 15.8 ms | - | 6.3 MB | 584 KB |
| Nozomi, the same program again | - | 15.6 ms | 16.3 ms | 1.00x (0.99 to 1.00) | 6.3 MB | 584 KB |
| Nozomi, tuned for this processor | - | 15.7 ms | 15.8 ms | 0.99x (0.99 to 1.00) | 6.2 MB | 489 KB |
| Rust (LTO) | same steps | 36.6 ms | 38.1 ms | 0.42x (0.42 to 0.43) | 6.1 MB | 409 KB |
| Rust | same steps | 40.1 ms | 41.8 ms | 0.39x (0.38 to 0.39) | 6.2 MB | 471 KB |

</details>

### find_short

Find a text in many short lines.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/find_short-dark.svg">
  <img src="charts/find_short.svg" width="640" alt="Find a text in many short lines: Nozomi 16.3 ms, Rust 34.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 16.3 ms | 17.4 ms | - | 10.0 MB | 602 KB |
| Nozomi, the same program again | - | 16.4 ms | 16.7 ms | 0.99x (0.98 to 1.02) | 10.0 MB | 602 KB |
| Nozomi, tuned for this processor | - | 18.7 ms | 19.4 ms | 0.87x (0.86 to 0.89) | 9.9 MB | 490 KB |
| Rust (LTO) | same steps | 34.6 ms | 35.1 ms | 0.47x (0.46 to 0.48) | 9.2 MB | 410 KB |
| Rust | same steps | 35.4 ms | 36.8 ms | 0.46x (0.45 to 0.47) | 9.3 MB | 489 KB |

</details>

### log_search

Find the errors in the log of a server. All read the whole file, go through its lines, and print those with the text. All use one thread.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/log_search-dark.svg">
  <img src="charts/log_search.svg" width="640" alt="Find the errors in the log of a server: Nozomi 8.54 ms, Rust 9.03 ms, Go 10.2 ms, Python 53.9 ms, C++ 10.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 8.54 ms | 8.87 ms | - | 31.2 MB | 603 KB |
| Nozomi, the same program again | - | 8.56 ms | 8.73 ms | 1.00x (0.99 to 1.01) | 31.2 MB | 603 KB |
| Nozomi, tuned for this processor | - | 8.65 ms | 8.92 ms | 0.99x (0.98 to 1.00) | 31.2 MB | 506 KB |
| Rust (LTO) | same steps | 9.03 ms | 9.28 ms | 0.95x (0.94 to 0.96) | 30.9 MB | 411 KB |
| Rust | same steps | 9.30 ms | 9.53 ms | 0.92x (0.91 to 0.93) | 30.9 MB | 492 KB |
| Go | same steps | 10.2 ms | 10.5 ms | 0.84x (0.83 to 0.85) | 63.3 MB | 2.2 MB |
| Python | same steps | 53.9 ms | 56.3 ms | 0.16x (0.16 to 0.16) | 120.1 MB | - |
| C++ | unsafe | 10.2 ms | 10.4 ms | 0.84x (0.83 to 0.85) | 30.8 MB | 37 KB |

</details>

### search

Search, split and replace in a text of 4 MB.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/search-dark.svg">
  <img src="charts/search.svg" width="640" alt="Search, split and replace in a text of 4 MB: Nozomi 34.2 ms, Rust 58.4 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 34.2 ms | 35.5 ms | - | 11.2 MB | 601 KB |
| Nozomi, the same program again | - | 34.1 ms | 34.9 ms | 1.00x (1.00 to 1.02) | 11.2 MB | 601 KB |
| Nozomi, tuned for this processor | - | 35.5 ms | 36.5 ms | 0.96x (0.95 to 0.97) | 11.1 MB | 489 KB |
| Rust (LTO) | same steps | 58.4 ms | 61.1 ms | 0.59x (0.58 to 0.59) | 87.5 MB | 410 KB |
| Rust | same steps | 62.5 ms | 64.5 ms | 0.55x (0.54 to 0.55) | 87.6 MB | 488 KB |

</details>

## JSON

| Program | Race | Nozomi | Rust | C++ | Go | Python | Nozomi / best rival | Nozomi is |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`json_filter`](#json_filter) | own style | 19.4 ms | - | - | 28.4 ms | 72.8 ms | 0.68x (0.68 to 0.69) | 1.46x faster |

### json_filter

Find the slow requests in a file with JSON on each line. Go and Python come with JSON. Rust and C++ don't, so they aren't here. Go reads only the four fields that count. Nozomi and Python read all of them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/json_filter-dark.svg">
  <img src="charts/json_filter.svg" width="640" alt="Find the slow requests in a file with JSON on each line: Nozomi 19.4 ms, Go 28.4 ms, Python 72.8 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 19.4 ms | 19.7 ms | - | 8.0 MB | 704 KB |
| Nozomi, the same program again | - | 19.5 ms | 19.9 ms | 0.99x (0.99 to 1.00) | 8.0 MB | 704 KB |
| Nozomi, tuned for this processor | - | 19.4 ms | 19.7 ms | 1.00x (1.00 to 1.01) | 7.9 MB | 584 KB |
| Go | own style | 28.4 ms | 29.2 ms | 0.68x (0.68 to 0.69) | 18.1 MB | 3.8 MB |
| Python | own style | 72.8 ms | 73.7 ms | 0.27x (0.27 to 0.27) | 34.9 MB | - |

</details>

## Words

| Program | Race | Nozomi | Rust | C++ | Go | Python | Nozomi / best rival | Nozomi is |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`word_freq`](#word_freq) | own style | 29.1 ms | 30.9 ms | - | 52.4 ms | 123.0 ms | 0.94x (0.94 to 0.95) | 1.06x faster |
| [`word_freq`](#word_freq) | unsafe | 29.1 ms | - | 40.2 ms | - | - | 0.72x (0.72 to 0.73) | 1.38x faster |
| [`wordcount`](#wordcount) | same steps | 32.0 ms | 63.7 ms | - | - | - | 0.50x (0.50 to 0.51) | 1.99x faster |

### word_freq

Find the 20 most common words of a file. All read the file, make it lower case, count, and print the first 20. Words that are equally common are in the order of the alphabet. C++ only makes the letters from A to Z lower case, which is all that the file has.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/word_freq-dark.svg">
  <img src="charts/word_freq.svg" width="640" alt="Find the 20 most common words of a file: Nozomi 29.1 ms, Rust 30.9 ms, Go 52.4 ms, Python 123.0 ms, C++ 40.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 29.1 ms | 29.7 ms | - | 26.2 MB | 630 KB |
| Nozomi, the same program again | - | 29.1 ms | 29.6 ms | 1.00x (1.00 to 1.01) | 26.2 MB | 630 KB |
| Nozomi, tuned for this processor | - | 29.7 ms | 30.1 ms | 0.98x (0.97 to 0.99) | 26.1 MB | 529 KB |
| Rust (LTO) | own style | 30.9 ms | 31.8 ms | 0.94x (0.94 to 0.95) | 25.6 MB | 433 KB |
| Rust | own style | 33.8 ms | 34.8 ms | 0.86x (0.85 to 0.87) | 25.7 MB | 515 KB |
| Go | own style | 52.4 ms | 53.3 ms | 0.56x (0.55 to 0.56) | 54.1 MB | 2.5 MB |
| Python | own style | 123.0 ms | 124.9 ms | 0.24x (0.24 to 0.24) | 131.2 MB | - |
| C++ | unsafe | 40.2 ms | 40.7 ms | 0.72x (0.72 to 0.73) | 14.6 MB | 39 KB |

</details>

### wordcount

Count the words of a text.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/wordcount-dark.svg">
  <img src="charts/wordcount.svg" width="640" alt="Count the words of a text: Nozomi 32.0 ms, Rust 63.7 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 32.0 ms | 32.6 ms | - | 4.4 MB | 606 KB |
| Nozomi, the same program again | - | 32.0 ms | 32.8 ms | 1.00x (0.98 to 1.01) | 4.4 MB | 606 KB |
| Nozomi, tuned for this processor | - | 33.3 ms | 33.6 ms | 0.96x (0.95 to 0.97) | 4.8 MB | 508 KB |
| Rust (LTO) | same steps | 63.7 ms | 67.2 ms | 0.50x (0.50 to 0.51) | 5.0 MB | 411 KB |
| Rust | same steps | 72.2 ms | 74.2 ms | 0.44x (0.44 to 0.45) | 4.8 MB | 491 KB |

</details>

## Server

| Program | Race | Nozomi | Rust | C++ | Go | Python | Nozomi / best rival | Nozomi is |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`http_echo`](#http_echo) | own style | 190.0 ms | 159.5 ms | - | 209.2 ms | 366.6 ms | 1.19x (1.18 to 1.20) | 1.19x slower |
| [`http_echo`](#http_echo) | unsafe | 190.0 ms | - | 156.5 ms | - | - | 1.21x (1.21 to 1.22) | 1.21x slower |

### http_echo

Answer HTTP requests on all processors. The server and its clients are in one program, and understand only as much HTTP as this test needs. All have the same connections and requests. Nozomi and Go have light tasks on all processors. Rust and C++ come without them, so they have a thread for each connection. Python has tasks on one processor.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/http_echo-dark.svg">
  <img src="charts/http_echo.svg" width="640" alt="Answer HTTP requests on all processors: Nozomi 190.0 ms, Rust 159.5 ms, Go 209.2 ms, Python 366.6 ms, C++ 156.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 190.0 ms | 192.8 ms | - | 4.1 MB | 745 KB |
| Nozomi, the same program again | - | 189.7 ms | 192.1 ms | 1.00x (0.99 to 1.01) | 4.1 MB | 745 KB |
| Nozomi, tuned for this processor | - | 190.8 ms | 193.0 ms | 1.00x (0.99 to 1.00) | 4.0 MB | 602 KB |
| Rust (LTO) | own style | 159.5 ms | 162.7 ms | 1.19x (1.18 to 1.20) | 4.1 MB | 457 KB |
| Rust | own style | 160.8 ms | 163.4 ms | 1.18x (1.17 to 1.19) | 4.3 MB | 544 KB |
| Go | own style | 209.2 ms | 210.6 ms | 0.91x (0.90 to 0.91) | 9.7 MB | 3.4 MB |
| Python | own style | 366.6 ms | 368.8 ms | 0.52x (0.52 to 0.52) | 25.0 MB | - |
| C++ | unsafe | 156.5 ms | 158.8 ms | 1.21x (1.21 to 1.22) | 4.0 MB | 40 KB |

</details>

## Numbers

| Program | Race | Nozomi | Rust | C++ | Go | Python | Nozomi / best rival | Nozomi is |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`binary_hash`](#binary_hash) | same steps | 200.0 ms | 193.5 ms | - | 204.0 ms | 10108.3 ms | 1.03x (1.03 to 1.04) | 1.03x slower |
| [`binary_hash`](#binary_hash) | unsafe | 200.0 ms | - | 197.5 ms | - | - | 1.01x (1.01 to 1.02) | no clear difference |
| [`csv_stats`](#csv_stats) | own style | 31.7 ms | 17.5 ms | - | 33.5 ms | 190.8 ms | 1.81x (1.80 to 1.84) | 1.81x slower |
| [`csv_stats`](#csv_stats) | unsafe | 31.7 ms | - | 20.9 ms | - | - | 1.51x (1.51 to 1.53) | 1.51x slower |
| [`dot`](#dot) | same steps | 15.9 ms | 15.6 ms | - | - | - | 1.02x (1.00 to 1.03) | no clear difference |
| [`fannkuch`](#fannkuch) | same steps | 118.7 ms | 177.3 ms | - | - | - | 0.67x (0.67 to 0.67) | 1.49x faster |
| [`format`](#format) | same steps | 302.9 ms | 388.5 ms | - | - | - | 0.78x (0.77 to 0.78) | 1.28x faster |
| [`formula`](#formula) | same steps | 104.3 ms | 108.8 ms | - | - | - | 0.96x (0.93 to 1.00) | 1.04x faster |
| [`life`](#life) | same steps | 20.4 ms | 18.1 ms | - | - | - | 1.13x (1.11 to 1.15) | 1.13x slower |
| [`matrix`](#matrix) | same steps | 64.9 ms | 65.1 ms | - | - | - | 1.00x (0.99 to 1.00) | no clear difference |
| [`nbody`](#nbody) | same steps | 25.2 ms | 25.0 ms | - | - | - | 1.01x (1.00 to 1.02) | no clear difference |
| [`parts`](#parts) | same steps | 25.3 ms | 24.3 ms | - | - | - | 1.04x (1.04 to 1.05) | 1.04x slower |
| [`sieve`](#sieve) | same steps | 57.2 ms | 55.4 ms | - | - | - | 1.03x (1.03 to 1.04) | 1.03x slower |

### binary_hash

Work out checksums of a file, and make it smaller. Nozomi checks every sum for overflow. Rust, C++ and Go don't.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/binary_hash-dark.svg">
  <img src="charts/binary_hash.svg" width="640" alt="Work out checksums of a file, and make it smaller: Nozomi 200.0 ms, Rust 193.5 ms, Go 204.0 ms, Python 10108.3 ms, C++ 197.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 200.0 ms | 201.5 ms | - | 32.6 MB | 604 KB |
| Nozomi, the same program again | - | 199.7 ms | 202.8 ms | 1.00x (0.99 to 1.01) | 32.7 MB | 604 KB |
| Nozomi, tuned for this processor | - | 201.3 ms | 202.8 ms | 0.99x (0.99 to 1.00) | 32.6 MB | 507 KB |
| Nozomi, without overflow checks | - | 198.4 ms | 199.8 ms | 1.01x (1.00 to 1.01) | 32.7 MB | 604 KB |
| Rust (LTO) | same steps | 193.5 ms | 195.8 ms | 1.03x (1.03 to 1.04) | 32.4 MB | 410 KB |
| Rust | same steps | 193.7 ms | 195.2 ms | 1.03x (1.03 to 1.04) | 32.5 MB | 491 KB |
| Go | same steps | 204.0 ms | 208.8 ms | 0.98x (0.97 to 0.98) | 67.9 MB | 2.4 MB |
| Python | same steps | 10108.3 ms | 10116.2 ms | 0.02x (0.02 to 0.02) | 44.5 MB | - |
| C++ | unsafe | 197.5 ms | 198.8 ms | 1.01x (1.01 to 1.02) | 47.0 MB | 37 KB |

</details>

### csv_stats

Add up the sales in a CSV file. All read the same file, and add up whole cents for each region and category.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/csv_stats-dark.svg">
  <img src="charts/csv_stats.svg" width="640" alt="Add up the sales in a CSV file: Nozomi 31.7 ms, Rust 17.5 ms, Go 33.5 ms, Python 190.8 ms, C++ 20.9 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 31.7 ms | 32.2 ms | - | 30.7 MB | 627 KB |
| Nozomi, the same program again | - | 31.5 ms | 31.9 ms | 1.01x (1.00 to 1.02) | 30.7 MB | 627 KB |
| Nozomi, tuned for this processor | - | 33.7 ms | 34.1 ms | 0.94x (0.94 to 0.95) | 30.7 MB | 528 KB |
| Rust (LTO) | own style | 17.5 ms | 17.9 ms | 1.81x (1.80 to 1.84) | 12.0 MB | 433 KB |
| Rust | own style | 21.2 ms | 21.7 ms | 1.49x (1.49 to 1.51) | 12.1 MB | 514 KB |
| Go | own style | 33.5 ms | 34.1 ms | 0.95x (0.94 to 0.96) | 27.2 MB | 2.5 MB |
| Python | own style | 190.8 ms | 194.8 ms | 0.17x (0.16 to 0.17) | 59.9 MB | - |
| C++ | unsafe | 20.9 ms | 21.3 ms | 1.51x (1.51 to 1.53) | 11.8 MB | 40 KB |

</details>

### dot

Multiply two lists of decimals, sixteen at a time.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/dot-dark.svg">
  <img src="charts/dot.svg" width="640" alt="Multiply two lists of decimals, sixteen at a time: Nozomi 15.9 ms, Rust 15.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 15.9 ms | 16.1 ms | - | 2.5 MB | 622 KB |
| Nozomi, the same program again | - | 15.9 ms | 16.7 ms | 1.00x (0.99 to 1.01) | 2.5 MB | 622 KB |
| Nozomi, tuned for this processor | - | 15.7 ms | 16.1 ms | 1.01x (1.00 to 1.02) | 2.4 MB | 509 KB |
| Rust | same steps | 15.6 ms | 16.5 ms | 1.02x (1.00 to 1.03) | 2.2 MB | 492 KB |
| Rust (LTO) | same steps | 15.6 ms | 16.8 ms | 1.02x (1.00 to 1.03) | 2.1 MB | 429 KB |

</details>

### fannkuch

Flip cards in every order of ten.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/fannkuch-dark.svg">
  <img src="charts/fannkuch.svg" width="640" alt="Flip cards in every order of ten: Nozomi 118.7 ms, Rust 177.3 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 118.7 ms | 119.9 ms | - | 2.4 MB | 584 KB |
| Nozomi, the same program again | - | 119.2 ms | 120.1 ms | 1.00x (0.99 to 1.00) | 2.4 MB | 584 KB |
| Nozomi, tuned for this processor | - | 120.7 ms | 121.9 ms | 0.98x (0.98 to 0.99) | 2.3 MB | 489 KB |
| Rust (LTO) | same steps | 177.3 ms | 180.1 ms | 0.67x (0.67 to 0.67) | 1.9 MB | 409 KB |
| Rust | same steps | 181.7 ms | 183.7 ms | 0.65x (0.65 to 0.66) | 2.0 MB | 471 KB |

</details>

### format

Turn numbers into text and back.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/format-dark.svg">
  <img src="charts/format.svg" width="640" alt="Turn numbers into text and back: Nozomi 302.9 ms, Rust 388.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 302.9 ms | 309.3 ms | - | 2.5 MB | 623 KB |
| Nozomi, the same program again | - | 301.2 ms | 307.5 ms | 1.01x (1.00 to 1.01) | 2.4 MB | 623 KB |
| Nozomi, tuned for this processor | - | 288.2 ms | 294.8 ms | 1.05x (1.04 to 1.06) | 2.3 MB | 511 KB |
| Rust (LTO) | same steps | 388.5 ms | 396.7 ms | 0.78x (0.77 to 0.78) | 2.0 MB | 430 KB |
| Rust | same steps | 409.5 ms | 414.1 ms | 0.74x (0.74 to 0.75) | 2.1 MB | 510 KB |

</details>

### formula

Work out a formula for many points.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/formula-dark.svg">
  <img src="charts/formula.svg" width="640" alt="Work out a formula for many points: Nozomi 104.3 ms, Rust 108.8 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 104.3 ms | 116.4 ms | - | 2.2 MB | 621 KB |
| Nozomi, the same program again | - | 104.8 ms | 114.7 ms | 1.00x (0.95 to 1.03) | 2.2 MB | 621 KB |
| Nozomi, tuned for this processor | - | 164.6 ms | 165.3 ms | 0.63x (0.62 to 0.65) | 2.1 MB | 508 KB |
| Rust | same steps | 108.8 ms | 112.6 ms | 0.96x (0.93 to 1.00) | 2.1 MB | 492 KB |
| Rust (LTO) | same steps | 158.2 ms | 158.8 ms | 0.66x (0.64 to 0.68) | 2.0 MB | 429 KB |

</details>

### life

Play the Game of Life.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/life-dark.svg">
  <img src="charts/life.svg" width="640" alt="Play the Game of Life: Nozomi 20.4 ms, Rust 18.1 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 20.4 ms | 21.6 ms | - | 4.6 MB | 601 KB |
| Nozomi, the same program again | - | 20.5 ms | 20.8 ms | 1.00x (0.99 to 1.01) | 4.6 MB | 601 KB |
| Nozomi, tuned for this processor | - | 17.4 ms | 18.5 ms | 1.17x (1.15 to 1.19) | 4.5 MB | 489 KB |
| Rust (LTO) | same steps | 18.1 ms | 18.5 ms | 1.13x (1.11 to 1.15) | 4.4 MB | 409 KB |
| Rust | same steps | 19.2 ms | 19.6 ms | 1.07x (1.05 to 1.08) | 4.5 MB | 471 KB |

</details>

### matrix

Multiply two matrices.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/matrix-dark.svg">
  <img src="charts/matrix.svg" width="640" alt="Multiply two matrices: Nozomi 64.9 ms, Rust 65.1 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 64.9 ms | 65.2 ms | - | 10.6 MB | 621 KB |
| Nozomi, the same program again | - | 64.7 ms | 65.1 ms | 1.00x (1.00 to 1.01) | 10.6 MB | 621 KB |
| Nozomi, tuned for this processor | - | 65.0 ms | 65.5 ms | 1.00x (1.00 to 1.00) | 10.5 MB | 509 KB |
| Rust | same steps | 65.1 ms | 65.4 ms | 1.00x (0.99 to 1.00) | 10.5 MB | 509 KB |
| Rust (LTO) | same steps | 65.1 ms | 65.4 ms | 1.00x (0.99 to 1.00) | 10.4 MB | 429 KB |

</details>

### nbody

Move the planets around the sun.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/nbody-dark.svg">
  <img src="charts/nbody.svg" width="640" alt="Move the planets around the sun: Nozomi 25.2 ms, Rust 25.0 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 25.2 ms | 25.7 ms | - | 2.2 MB | 621 KB |
| Nozomi, the same program again | - | 25.0 ms | 25.6 ms | 1.01x (0.99 to 1.02) | 2.2 MB | 621 KB |
| Nozomi, tuned for this processor | - | 26.9 ms | 27.5 ms | 0.94x (0.93 to 0.95) | 2.1 MB | 508 KB |
| Rust | same steps | 25.0 ms | 25.4 ms | 1.01x (1.00 to 1.02) | 2.0 MB | 509 KB |
| Rust (LTO) | same steps | 25.1 ms | 25.5 ms | 1.00x (0.99 to 1.02) | 1.9 MB | 429 KB |

</details>

### parts

Find the part of a list with the largest sum.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/parts-dark.svg">
  <img src="charts/parts.svg" width="640" alt="Find the part of a list with the largest sum: Nozomi 25.3 ms, Rust 24.3 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 25.3 ms | 27.9 ms | - | 20.3 MB | 584 KB |
| Nozomi, the same program again | - | 25.4 ms | 25.6 ms | 1.00x (0.99 to 1.01) | 20.3 MB | 584 KB |
| Nozomi, tuned for this processor | - | 25.4 ms | 26.3 ms | 1.00x (0.99 to 1.00) | 20.3 MB | 489 KB |
| Rust (LTO) | same steps | 24.3 ms | 24.9 ms | 1.04x (1.04 to 1.05) | 20.1 MB | 409 KB |
| Rust | same steps | 24.5 ms | 25.5 ms | 1.03x (1.01 to 1.04) | 20.2 MB | 472 KB |

</details>

### sieve

Find the primes below 5 million.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sieve-dark.svg">
  <img src="charts/sieve.svg" width="640" alt="Find the primes below 5 million: Nozomi 57.2 ms, Rust 55.4 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 57.2 ms | 57.5 ms | - | 7.2 MB | 583 KB |
| Nozomi, the same program again | - | 57.2 ms | 57.7 ms | 1.00x (1.00 to 1.00) | 7.2 MB | 583 KB |
| Nozomi, tuned for this processor | - | 60.0 ms | 60.2 ms | 0.95x (0.95 to 0.96) | 7.1 MB | 488 KB |
| Rust | same steps | 55.4 ms | 56.0 ms | 1.03x (1.03 to 1.04) | 7.1 MB | 471 KB |
| Rust (LTO) | same steps | 58.6 ms | 59.0 ms | 0.98x (0.97 to 0.98) | 7.0 MB | 408 KB |

</details>

## Text

| Program | Race | Nozomi | Rust | C++ | Go | Python | Nozomi / best rival | Nozomi is |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`characters`](#characters) | same steps | 20.7 ms | 17.0 ms | - | - | - | 1.21x (1.18 to 1.24) | 1.21x slower |
| [`many_texts`](#many_texts) | same steps | 21.7 ms | 53.2 ms | - | - | - | 0.41x (0.40 to 0.42) | 2.45x faster |
| [`short_texts`](#short_texts) | same steps | 39.4 ms | 84.5 ms | - | - | - | 0.47x (0.46 to 0.47) | 2.14x faster |
| [`texts`](#texts) | same steps | 23.2 ms | 23.9 ms | - | - | - | 0.97x (0.93 to 0.99) | 1.03x faster |

### characters

Walk over the characters of a text and build a new one.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/characters-dark.svg">
  <img src="charts/characters.svg" width="640" alt="Walk over the characters of a text and build a new one: Nozomi 20.7 ms, Rust 17.0 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 20.7 ms | 21.6 ms | - | 3.6 MB | 583 KB |
| Nozomi, the same program again | - | 20.4 ms | 21.5 ms | 1.01x (0.98 to 1.04) | 3.6 MB | 583 KB |
| Nozomi, tuned for this processor | - | 22.7 ms | 23.5 ms | 0.91x (0.89 to 0.93) | 3.5 MB | 488 KB |
| Rust (LTO) | same steps | 17.0 ms | 17.4 ms | 1.21x (1.18 to 1.24) | 3.4 MB | 409 KB |
| Rust | same steps | 17.2 ms | 17.5 ms | 1.20x (1.17 to 1.23) | 3.5 MB | 471 KB |

</details>

### many_texts

Make 2 million short texts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/many_texts-dark.svg">
  <img src="charts/many_texts.svg" width="640" alt="Make 2 million short texts: Nozomi 21.7 ms, Rust 53.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 21.7 ms | 22.6 ms | - | 82.5 MB | 585 KB |
| Nozomi, the same program again | - | 21.6 ms | 23.0 ms | 1.00x (0.96 to 1.02) | 82.5 MB | 585 KB |
| Nozomi, tuned for this processor | - | 20.8 ms | 21.8 ms | 1.05x (1.02 to 1.06) | 82.4 MB | 489 KB |
| Rust (LTO) | same steps | 53.2 ms | 56.3 ms | 0.41x (0.40 to 0.42) | 83.8 MB | 409 KB |
| Rust | same steps | 58.5 ms | 61.0 ms | 0.37x (0.37 to 0.38) | 83.9 MB | 472 KB |

</details>

### short_texts

Make, compare, copy and grow texts of a few bytes.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/short_texts-dark.svg">
  <img src="charts/short_texts.svg" width="640" alt="Make, compare, copy and grow texts of a few bytes: Nozomi 39.4 ms, Rust 84.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 39.4 ms | 41.3 ms | - | 122.9 MB | 583 KB |
| Nozomi, the same program again | - | 39.3 ms | 39.7 ms | 1.00x (0.99 to 1.01) | 122.6 MB | 583 KB |
| Nozomi, tuned for this processor | - | 37.8 ms | 39.1 ms | 1.04x (1.03 to 1.05) | 122.5 MB | 488 KB |
| Rust (LTO) | same steps | 84.5 ms | 90.9 ms | 0.47x (0.46 to 0.47) | 123.9 MB | 409 KB |
| Rust | same steps | 90.5 ms | 92.6 ms | 0.44x (0.43 to 0.45) | 124.0 MB | 471 KB |

</details>

### texts

Keep 2 million short texts in one piece of memory.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/texts-dark.svg">
  <img src="charts/texts.svg" width="640" alt="Keep 2 million short texts in one piece of memory: Nozomi 23.2 ms, Rust 23.9 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 23.2 ms | 24.0 ms | - | 23.6 MB | 602 KB |
| Nozomi, the same program again | - | 23.0 ms | 23.8 ms | 1.01x (0.98 to 1.04) | 23.6 MB | 602 KB |
| Nozomi, tuned for this processor | - | 20.0 ms | 20.8 ms | 1.16x (1.12 to 1.19) | 23.6 MB | 490 KB |
| Rust | same steps | 23.9 ms | 25.1 ms | 0.97x (0.93 to 0.99) | 33.8 MB | 472 KB |
| Rust (LTO) | same steps | 24.4 ms | 25.3 ms | 0.95x (0.92 to 0.98) | 33.7 MB | 410 KB |

</details>

## Lists

| Program | Race | Nozomi | Rust | C++ | Go | Python | Nozomi / best rival | Nozomi is |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`chains`](#chains) | same steps | 17.7 ms | 18.5 ms | - | - | - | 0.96x (0.95 to 0.97) | 1.04x faster |
| [`heap`](#heap) | same steps | 82.1 ms | 78.3 ms | - | - | - | 1.05x (1.04 to 1.06) | 1.05x slower |
| [`heap_text`](#heap_text) | same steps | 107.7 ms | 110.0 ms | - | - | - | 0.98x (0.97 to 0.98) | no clear difference |
| [`list`](#list) | unsafe | 27.7 ms | - | 35.2 ms | - | - | 0.79x (0.78 to 0.79) | 1.27x faster |
| [`sort`](#sort) | same steps | 30.6 ms | 40.8 ms | - | - | - | 0.75x (0.75 to 0.76) | 1.33x faster |
| [`sort_numbers`](#sort_numbers) | same steps | 110.9 ms | 111.7 ms | - | - | - | 0.99x (0.99 to 1.00) | no clear difference |
| [`sort_texts`](#sort_texts) | same steps | 29.7 ms | 42.2 ms | - | - | - | 0.70x (0.62 to 0.72) | 1.42x faster |
| [`vector_push`](#vector_push) | same steps | 33.1 ms | 130.1 ms | - | - | - | 0.25x (0.25 to 0.26) | 3.93x faster |
| [`vectors`](#vectors) | same steps | 36.5 ms | 113.0 ms | - | - | - | 0.32x (0.32 to 0.32) | 3.10x faster |

### chains

Filter and change lists in several steps.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/chains-dark.svg">
  <img src="charts/chains.svg" width="640" alt="Filter and change lists in several steps: Nozomi 17.7 ms, Rust 18.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 17.7 ms | 18.3 ms | - | 14.2 MB | 588 KB |
| Nozomi, the same program again | - | 17.5 ms | 18.6 ms | 1.01x (0.99 to 1.02) | 14.2 MB | 588 KB |
| Nozomi, tuned for this processor | - | 20.6 ms | 21.7 ms | 0.86x (0.85 to 0.87) | 14.1 MB | 488 KB |
| Rust (LTO) | same steps | 18.5 ms | 19.1 ms | 0.96x (0.95 to 0.97) | 14.0 MB | 409 KB |
| Rust | same steps | 18.5 ms | 19.7 ms | 0.96x (0.94 to 0.97) | 14.1 MB | 472 KB |

</details>

### heap

Always take the largest of many numbers.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/heap-dark.svg">
  <img src="charts/heap.svg" width="640" alt="Always take the largest of many numbers: Nozomi 82.1 ms, Rust 78.3 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 82.1 ms | 83.1 ms | - | 3.9 MB | 583 KB |
| Nozomi, the same program again | - | 82.4 ms | 82.9 ms | 1.00x (0.99 to 1.01) | 5.6 MB | 583 KB |
| Nozomi, tuned for this processor | - | 81.8 ms | 82.3 ms | 1.00x (1.00 to 1.01) | 3.8 MB | 488 KB |
| Rust | same steps | 78.3 ms | 80.1 ms | 1.05x (1.04 to 1.06) | 3.8 MB | 471 KB |
| Rust (LTO) | same steps | 78.7 ms | 79.6 ms | 1.04x (1.04 to 1.05) | 3.7 MB | 409 KB |

</details>

### heap_text

Always take the last of many texts, by the alphabet.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/heap_text-dark.svg">
  <img src="charts/heap_text.svg" width="640" alt="Always take the last of many texts, by the alphabet: Nozomi 107.7 ms, Rust 110.0 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 107.7 ms | 108.6 ms | - | 6.7 MB | 584 KB |
| Nozomi, the same program again | - | 107.5 ms | 108.6 ms | 1.00x (1.00 to 1.01) | 6.7 MB | 584 KB |
| Nozomi, tuned for this processor | - | 107.4 ms | 111.8 ms | 1.00x (1.00 to 1.01) | 7.9 MB | 488 KB |
| Rust (LTO) | same steps | 110.0 ms | 112.3 ms | 0.98x (0.97 to 0.98) | 4.9 MB | 409 KB |
| Rust | same steps | 113.0 ms | 114.5 ms | 0.95x (0.95 to 0.96) | 5.0 MB | 472 KB |

</details>

### list

Add and remove in the middle of a linked list.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/list-dark.svg">
  <img src="charts/list.svg" width="640" alt="Add and remove in the middle of a linked list: Nozomi 27.7 ms, C++ 35.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 27.7 ms | 28.1 ms | - | 36.4 MB | 584 KB |
| Nozomi, the same program again | - | 27.7 ms | 28.2 ms | 1.00x (0.99 to 1.01) | 36.4 MB | 584 KB |
| Nozomi, tuned for this processor | - | 28.0 ms | 28.3 ms | 0.99x (0.98 to 0.99) | 36.3 MB | 488 KB |
| C++ | unsafe | 35.2 ms | 36.2 ms | 0.79x (0.78 to 0.79) | 41.5 MB | 34 KB |

</details>

### sort

Sort a million numbers, then 200,000 texts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sort-dark.svg">
  <img src="charts/sort.svg" width="640" alt="Sort a million numbers, then 200,000 texts: Nozomi 30.6 ms, Rust 40.8 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 30.6 ms | 31.5 ms | - | 23.7 MB | 606 KB |
| Nozomi, the same program again | - | 30.7 ms | 31.0 ms | 1.00x (0.99 to 1.01) | 23.7 MB | 606 KB |
| Nozomi, tuned for this processor | - | 30.4 ms | 30.8 ms | 1.01x (1.00 to 1.02) | 23.7 MB | 507 KB |
| Rust (LTO) | same steps | 40.8 ms | 41.1 ms | 0.75x (0.75 to 0.76) | 31.2 MB | 412 KB |
| Rust | same steps | 41.3 ms | 42.0 ms | 0.74x (0.73 to 0.75) | 31.4 MB | 491 KB |

</details>

### sort_numbers

Sort a million numbers, ten times.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sort_numbers-dark.svg">
  <img src="charts/sort_numbers.svg" width="640" alt="Sort a million numbers, ten times: Nozomi 110.9 ms, Rust 111.7 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 110.9 ms | 112.0 ms | - | 18.8 MB | 604 KB |
| Nozomi, the same program again | - | 110.8 ms | 111.8 ms | 1.00x (1.00 to 1.01) | 18.8 MB | 604 KB |
| Nozomi, tuned for this processor | - | 108.2 ms | 109.1 ms | 1.02x (1.02 to 1.03) | 16.6 MB | 490 KB |
| Rust | same steps | 111.7 ms | 112.7 ms | 0.99x (0.99 to 1.00) | 84.6 MB | 472 KB |
| Rust (LTO) | same steps | 112.4 ms | 112.8 ms | 0.99x (0.98 to 0.99) | 84.5 MB | 410 KB |

</details>

### sort_texts

Sort 300,000 texts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sort_texts-dark.svg">
  <img src="charts/sort_texts.svg" width="640" alt="Sort 300,000 texts: Nozomi 29.7 ms, Rust 42.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 29.7 ms | 38.2 ms | - | 21.6 MB | 603 KB |
| Nozomi, the same program again | - | 29.8 ms | 38.4 ms | 1.00x (0.99 to 1.01) | 21.6 MB | 603 KB |
| Nozomi, tuned for this processor | - | 29.9 ms | 38.3 ms | 0.99x (0.99 to 1.00) | 21.6 MB | 489 KB |
| Rust (LTO) | same steps | 42.2 ms | 53.8 ms | 0.70x (0.62 to 0.72) | 25.6 MB | 411 KB |
| Rust | same steps | 42.7 ms | 54.2 ms | 0.69x (0.66 to 0.70) | 25.7 MB | 490 KB |

</details>

### vector_push

Grow a list to a million numbers, 100 times.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/vector_push-dark.svg">
  <img src="charts/vector_push.svg" width="640" alt="Grow a list to a million numbers, 100 times: Nozomi 33.1 ms, Rust 130.1 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 33.1 ms | 33.5 ms | - | 16.6 MB | 584 KB |
| Nozomi, the same program again | - | 33.2 ms | 33.5 ms | 1.00x (0.98 to 1.01) | 16.6 MB | 584 KB |
| Nozomi, tuned for this processor | - | 32.9 ms | 33.6 ms | 1.01x (0.99 to 1.01) | 18.7 MB | 488 KB |
| Rust | same steps | 130.1 ms | 132.2 ms | 0.25x (0.25 to 0.26) | 526.1 MB | 471 KB |
| Rust (LTO) | same steps | 131.5 ms | 133.5 ms | 0.25x (0.25 to 0.25) | 526.1 MB | 409 KB |

</details>

### vectors

Grow many small lists and a few large ones.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/vectors-dark.svg">
  <img src="charts/vectors.svg" width="640" alt="Grow many small lists and a few large ones: Nozomi 36.5 ms, Rust 113.0 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 36.5 ms | 36.9 ms | - | 164.6 MB | 583 KB |
| Nozomi, the same program again | - | 36.4 ms | 36.8 ms | 1.00x (1.00 to 1.01) | 164.6 MB | 583 KB |
| Nozomi, tuned for this processor | - | 36.1 ms | 36.7 ms | 1.01x (1.00 to 1.01) | 164.5 MB | 488 KB |
| Rust (LTO) | same steps | 113.0 ms | 121.0 ms | 0.32x (0.32 to 0.32) | 164.2 MB | 409 KB |
| Rust | same steps | 117.0 ms | 121.8 ms | 0.31x (0.31 to 0.31) | 164.3 MB | 471 KB |

</details>

## Maps

| Program | Race | Nozomi | Rust | C++ | Go | Python | Nozomi / best rival | Nozomi is |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`map_big`](#map_big) | same steps | 71.4 ms | 154.1 ms | - | - | - | 0.46x (0.46 to 0.46) | 2.16x faster |
| [`map_get`](#map_get) | same steps | 18.8 ms | 36.3 ms | - | - | - | 0.52x (0.51 to 0.52) | 1.94x faster |
| [`map_insert`](#map_insert) | same steps | 34.9 ms | 61.7 ms | - | - | - | 0.56x (0.56 to 0.57) | 1.77x faster |
| [`map_loop`](#map_loop) | same steps | 17.8 ms | 124.0 ms | - | - | - | 0.14x (0.14 to 0.15) | 6.95x faster |
| [`map_missing`](#map_missing) | same steps | 11.8 ms | 52.9 ms | - | - | - | 0.22x (0.22 to 0.23) | 4.47x faster |
| [`map_remove`](#map_remove) | same steps | 13.6 ms | 24.2 ms | - | - | - | 0.56x (0.56 to 0.57) | 1.78x faster |
| [`map_small`](#map_small) | same steps | 16.7 ms | 79.9 ms | - | - | - | 0.21x (0.21 to 0.21) | 4.80x faster |
| [`map_text`](#map_text) | same steps | 21.0 ms | 45.6 ms | - | - | - | 0.46x (0.46 to 0.46) | 2.18x faster |
| [`sorted_get`](#sorted_get) | same steps | 181.6 ms | 222.3 ms | - | - | - | 0.82x (0.81 to 0.82) | 1.22x faster |
| [`sorted_insert`](#sorted_insert) | same steps | 130.4 ms | 142.5 ms | - | - | - | 0.92x (0.91 to 0.92) | 1.09x faster |
| [`sorted_loop`](#sorted_loop) | same steps | 24.9 ms | 32.6 ms | - | - | - | 0.76x (0.76 to 0.77) | 1.31x faster |
| [`sorted_remove`](#sorted_remove) | same steps | 127.0 ms | 143.1 ms | - | - | - | 0.89x (0.88 to 0.89) | 1.13x faster |
| [`sorted_text`](#sorted_text) | same steps | 141.5 ms | 137.4 ms | - | - | - | 1.03x (1.03 to 1.04) | 1.03x slower |
| [`verify`](#verify) | same steps | 50.4 ms | 76.2 ms | - | - | - | 0.66x (0.66 to 0.66) | 1.51x faster |

### map_big

Use a map with 3 million keys.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_big-dark.svg">
  <img src="charts/map_big.svg" width="640" alt="Use a map with 3 million keys: Nozomi 71.4 ms, Rust 154.1 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 71.4 ms | 75.6 ms | - | 83.5 MB | 604 KB |
| Nozomi, the same program again | - | 71.3 ms | 71.9 ms | 1.00x (0.99 to 1.00) | 83.5 MB | 604 KB |
| Nozomi, tuned for this processor | - | 70.9 ms | 71.9 ms | 1.01x (1.00 to 1.01) | 83.4 MB | 489 KB |
| Rust | same steps | 154.1 ms | 154.6 ms | 0.46x (0.46 to 0.46) | 145.0 MB | 489 KB |
| Rust (LTO) | same steps | 154.2 ms | 154.8 ms | 0.46x (0.46 to 0.46) | 144.9 MB | 409 KB |

</details>

### map_get

Look up keys that are in a map.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_get-dark.svg">
  <img src="charts/map_get.svg" width="640" alt="Look up keys that are in a map: Nozomi 18.8 ms, Rust 36.3 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 18.8 ms | 19.3 ms | - | 8.9 MB | 606 KB |
| Nozomi, the same program again | - | 18.8 ms | 19.1 ms | 1.00x (0.99 to 1.01) | 8.9 MB | 606 KB |
| Nozomi, tuned for this processor | - | 18.9 ms | 19.2 ms | 0.99x (0.99 to 1.01) | 8.8 MB | 491 KB |
| Rust | same steps | 36.3 ms | 37.2 ms | 0.52x (0.51 to 0.52) | 6.7 MB | 490 KB |
| Rust (LTO) | same steps | 36.4 ms | 37.2 ms | 0.52x (0.51 to 0.52) | 6.6 MB | 411 KB |

</details>

### map_insert

Fill a map with 100,000 keys.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_insert-dark.svg">
  <img src="charts/map_insert.svg" width="640" alt="Fill a map with 100,000 keys: Nozomi 34.9 ms, Rust 61.7 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 34.9 ms | 35.2 ms | - | 7.9 MB | 602 KB |
| Nozomi, the same program again | - | 34.8 ms | 35.2 ms | 1.00x (1.00 to 1.00) | 7.9 MB | 602 KB |
| Nozomi, tuned for this processor | - | 34.8 ms | 35.2 ms | 1.00x (1.00 to 1.01) | 7.8 MB | 490 KB |
| Rust (LTO) | same steps | 61.7 ms | 62.5 ms | 0.56x (0.56 to 0.57) | 6.7 MB | 409 KB |
| Rust | same steps | 61.8 ms | 62.5 ms | 0.56x (0.56 to 0.57) | 9.1 MB | 473 KB |

</details>

### map_loop

Walk over all of a map.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_loop-dark.svg">
  <img src="charts/map_loop.svg" width="640" alt="Walk over all of a map: Nozomi 17.8 ms, Rust 124.0 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 17.8 ms | 18.8 ms | - | 7.7 MB | 603 KB |
| Nozomi, the same program again | - | 17.9 ms | 18.4 ms | 1.00x (0.98 to 1.01) | 7.7 MB | 603 KB |
| Nozomi, tuned for this processor | - | 74.8 ms | 75.9 ms | 0.24x (0.23 to 0.24) | 7.5 MB | 489 KB |
| Rust (LTO) | same steps | 124.0 ms | 125.1 ms | 0.14x (0.14 to 0.15) | 6.6 MB | 409 KB |
| Rust | same steps | 125.8 ms | 126.9 ms | 0.14x (0.14 to 0.14) | 6.7 MB | 473 KB |

</details>

### map_missing

Look up keys that aren't in a map.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_missing-dark.svg">
  <img src="charts/map_missing.svg" width="640" alt="Look up keys that aren't in a map: Nozomi 11.8 ms, Rust 52.9 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 11.8 ms | 12.0 ms | - | 8.8 MB | 606 KB |
| Nozomi, the same program again | - | 12.0 ms | 12.3 ms | 0.99x (0.97 to 1.00) | 8.8 MB | 606 KB |
| Nozomi, tuned for this processor | - | 11.8 ms | 12.1 ms | 1.00x (0.99 to 1.01) | 8.8 MB | 491 KB |
| Rust (LTO) | same steps | 52.9 ms | 54.5 ms | 0.22x (0.22 to 0.23) | 6.6 MB | 411 KB |
| Rust | same steps | 53.6 ms | 54.1 ms | 0.22x (0.22 to 0.22) | 6.7 MB | 490 KB |

</details>

### map_remove

Add a key and remove the oldest, again and again.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_remove-dark.svg">
  <img src="charts/map_remove.svg" width="640" alt="Add a key and remove the oldest, again and again: Nozomi 13.6 ms, Rust 24.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 13.6 ms | 14.9 ms | - | 12.5 MB | 604 KB |
| Nozomi, the same program again | - | 13.7 ms | 14.2 ms | 1.00x (0.99 to 1.01) | 12.5 MB | 604 KB |
| Nozomi, tuned for this processor | - | 13.5 ms | 14.7 ms | 1.01x (1.00 to 1.02) | 12.4 MB | 489 KB |
| Rust | same steps | 24.2 ms | 24.6 ms | 0.56x (0.56 to 0.57) | 10.3 MB | 473 KB |
| Rust (LTO) | same steps | 24.3 ms | 24.8 ms | 0.56x (0.56 to 0.56) | 10.2 MB | 409 KB |

</details>

### map_small

Make many maps with eight keys.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_small-dark.svg">
  <img src="charts/map_small.svg" width="640" alt="Make many maps with eight keys: Nozomi 16.7 ms, Rust 79.9 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 16.7 ms | 17.3 ms | - | 2.4 MB | 603 KB |
| Nozomi, the same program again | - | 16.9 ms | 17.4 ms | 0.98x (0.98 to 1.00) | 2.4 MB | 603 KB |
| Nozomi, tuned for this processor | - | 17.2 ms | 17.7 ms | 0.97x (0.96 to 0.99) | 2.3 MB | 489 KB |
| Rust (LTO) | same steps | 79.9 ms | 81.0 ms | 0.21x (0.21 to 0.21) | 2.0 MB | 409 KB |
| Rust | same steps | 80.2 ms | 82.5 ms | 0.21x (0.21 to 0.21) | 2.1 MB | 473 KB |

</details>

### map_text

Use a map whose keys are texts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_text-dark.svg">
  <img src="charts/map_text.svg" width="640" alt="Use a map whose keys are texts: Nozomi 21.0 ms, Rust 45.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 21.0 ms | 21.2 ms | - | 11.2 MB | 604 KB |
| Nozomi, the same program again | - | 21.1 ms | 21.3 ms | 1.00x (0.99 to 1.01) | 11.2 MB | 604 KB |
| Nozomi, tuned for this processor | - | 32.1 ms | 32.7 ms | 0.65x (0.65 to 0.66) | 11.1 MB | 491 KB |
| Rust (LTO) | same steps | 45.6 ms | 47.1 ms | 0.46x (0.46 to 0.46) | 13.0 MB | 411 KB |
| Rust | same steps | 46.8 ms | 47.9 ms | 0.45x (0.44 to 0.45) | 12.5 MB | 491 KB |

</details>

### sorted_get

Look up keys in a sorted map, and the ones after them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sorted_get-dark.svg">
  <img src="charts/sorted_get.svg" width="640" alt="Look up keys in a sorted map, and the ones after them: Nozomi 181.6 ms, Rust 222.3 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 181.6 ms | 184.2 ms | - | 7.6 MB | 602 KB |
| Nozomi, the same program again | - | 181.3 ms | 183.4 ms | 1.00x (1.00 to 1.01) | 7.6 MB | 602 KB |
| Nozomi, tuned for this processor | - | 182.0 ms | 183.5 ms | 1.00x (0.99 to 1.00) | 7.5 MB | 489 KB |
| Rust | same steps | 222.3 ms | 223.9 ms | 0.82x (0.81 to 0.82) | 5.7 MB | 488 KB |
| Rust (LTO) | same steps | 226.0 ms | 227.5 ms | 0.80x (0.80 to 0.81) | 5.6 MB | 409 KB |

</details>

### sorted_insert

Fill a sorted map with 100,000 keys.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sorted_insert-dark.svg">
  <img src="charts/sorted_insert.svg" width="640" alt="Fill a sorted map with 100,000 keys: Nozomi 130.4 ms, Rust 142.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 130.4 ms | 132.1 ms | - | 7.0 MB | 602 KB |
| Nozomi, the same program again | - | 130.6 ms | 131.0 ms | 1.00x (0.99 to 1.00) | 7.0 MB | 602 KB |
| Nozomi, tuned for this processor | - | 137.0 ms | 138.9 ms | 0.95x (0.95 to 0.96) | 6.8 MB | 489 KB |
| Rust | same steps | 142.5 ms | 144.2 ms | 0.92x (0.91 to 0.92) | 4.9 MB | 471 KB |
| Rust (LTO) | same steps | 145.0 ms | 146.2 ms | 0.90x (0.89 to 0.90) | 4.8 MB | 408 KB |

</details>

### sorted_loop

Walk over a sorted map, and over parts of it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sorted_loop-dark.svg">
  <img src="charts/sorted_loop.svg" width="640" alt="Walk over a sorted map, and over parts of it: Nozomi 24.9 ms, Rust 32.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 24.9 ms | 25.1 ms | - | 6.6 MB | 602 KB |
| Nozomi, the same program again | - | 24.8 ms | 25.2 ms | 1.00x (1.00 to 1.01) | 6.6 MB | 602 KB |
| Nozomi, tuned for this processor | - | 25.2 ms | 25.5 ms | 0.99x (0.98 to 0.99) | 6.5 MB | 490 KB |
| Rust (LTO) | same steps | 32.6 ms | 33.1 ms | 0.76x (0.76 to 0.77) | 4.7 MB | 408 KB |
| Rust | same steps | 32.7 ms | 33.5 ms | 0.76x (0.75 to 0.76) | 4.8 MB | 487 KB |

</details>

### sorted_remove

Take the first out of a sorted map, and add a later one.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sorted_remove-dark.svg">
  <img src="charts/sorted_remove.svg" width="640" alt="Take the first out of a sorted map, and add a later one: Nozomi 127.0 ms, Rust 143.1 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 127.0 ms | 128.0 ms | - | 2.8 MB | 604 KB |
| Nozomi, the same program again | - | 126.7 ms | 127.7 ms | 1.00x (1.00 to 1.01) | 2.8 MB | 604 KB |
| Nozomi, tuned for this processor | - | 137.5 ms | 138.6 ms | 0.92x (0.92 to 0.93) | 2.8 MB | 490 KB |
| Rust (LTO) | same steps | 143.1 ms | 146.9 ms | 0.89x (0.88 to 0.89) | 2.3 MB | 410 KB |
| Rust | same steps | 143.5 ms | 145.9 ms | 0.88x (0.88 to 0.89) | 2.4 MB | 489 KB |

</details>

### sorted_text

Use a sorted map whose keys are texts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sorted_text-dark.svg">
  <img src="charts/sorted_text.svg" width="640" alt="Use a sorted map whose keys are texts: Nozomi 141.5 ms, Rust 137.4 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 141.5 ms | 142.9 ms | - | 34.4 MB | 603 KB |
| Nozomi, the same program again | - | 141.8 ms | 143.0 ms | 1.00x (1.00 to 1.01) | 34.4 MB | 603 KB |
| Nozomi, tuned for this processor | - | 141.2 ms | 146.7 ms | 1.00x (1.00 to 1.01) | 34.3 MB | 491 KB |
| Rust (LTO) | same steps | 137.4 ms | 144.2 ms | 1.03x (1.03 to 1.04) | 30.1 MB | 409 KB |
| Rust | same steps | 139.5 ms | 141.2 ms | 1.01x (1.01 to 1.02) | 30.1 MB | 489 KB |

</details>

### verify

Find all million states of a model.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/verify-dark.svg">
  <img src="charts/verify.svg" width="640" alt="Find all million states of a model: Nozomi 50.4 ms, Rust 76.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 50.4 ms | 51.6 ms | - | 43.5 MB | 624 KB |
| Nozomi, the same program again | - | 50.2 ms | 50.7 ms | 1.00x (1.00 to 1.01) | 43.5 MB | 624 KB |
| Nozomi, tuned for this processor | - | 50.4 ms | 50.8 ms | 1.00x (0.99 to 1.01) | 43.4 MB | 508 KB |
| Rust (LTO) | same steps | 76.2 ms | 76.7 ms | 0.66x (0.66 to 0.66) | 73.4 MB | 411 KB |
| Rust | same steps | 77.7 ms | 78.3 ms | 0.65x (0.64 to 0.65) | 73.4 MB | 490 KB |

</details>

## Trees

| Program | Race | Nozomi | Rust | C++ | Go | Python | Nozomi / best rival | Nozomi is |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`graph_arena`](#graph_arena) | same steps | 15.7 ms | 15.0 ms | - | 14.9 ms | 306.3 ms | 1.05x (1.03 to 1.07) | 1.05x slower |
| [`graph_arena`](#graph_arena) | unsafe | 15.7 ms | - | 10.7 ms | - | - | 1.46x (1.43 to 1.49) | 1.46x slower |
| [`pool`](#pool) | same steps | 15.0 ms | 13.7 ms | - | - | - | 1.09x (1.08 to 1.10) | 1.09x slower |
| [`tree_in_vector`](#tree_in_vector) | same steps | 21.7 ms | 17.2 ms | - | - | - | 1.26x (1.25 to 1.27) | 1.26x slower |
| [`trees`](#trees) | same steps | 6.83 ms | 27.2 ms | - | - | - | 0.25x (0.25 to 0.25) | 3.98x faster |

### graph_arena

Walk through 300,000 things that depend on each other. All keep the 300,000 things in one list, and take the same walks. All but Python keep the names in one text.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/graph_arena-dark.svg">
  <img src="charts/graph_arena.svg" width="640" alt="Walk through 300,000 things that depend on each other: Nozomi 15.7 ms, Go 14.9 ms, Rust 15.0 ms, Python 306.3 ms, C++ 10.7 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 15.7 ms | 16.5 ms | - | 26.2 MB | 603 KB |
| Nozomi, the same program again | - | 15.6 ms | 15.8 ms | 1.01x (0.99 to 1.01) | 26.2 MB | 603 KB |
| Nozomi, tuned for this processor | - | 15.4 ms | 16.2 ms | 1.02x (1.00 to 1.03) | 26.5 MB | 489 KB |
| Nozomi, without overflow checks | - | 15.3 ms | 15.6 ms | 1.03x (1.01 to 1.03) | 26.1 MB | 603 KB |
| Go | same steps | 14.9 ms | 15.4 ms | 1.05x (1.03 to 1.07) | 53.5 MB | 2.4 MB |
| Rust (LTO) | same steps | 15.0 ms | 15.5 ms | 1.05x (1.03 to 1.06) | 24.2 MB | 410 KB |
| Rust | same steps | 15.1 ms | 15.3 ms | 1.04x (1.03 to 1.05) | 24.3 MB | 472 KB |
| Python | same steps | 306.3 ms | 308.1 ms | 0.05x (0.05 to 0.05) | 154.3 MB | - |
| C++ | unsafe | 10.7 ms | 11.1 ms | 1.46x (1.43 to 1.49) | 23.3 MB | 36 KB |

</details>

### pool

Build and drop many trees, in a pool of memory.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/pool-dark.svg">
  <img src="charts/pool.svg" width="640" alt="Build and drop many trees, in a pool of memory: Nozomi 15.0 ms, Rust 13.7 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 15.0 ms | 15.3 ms | - | 52.7 MB | 584 KB |
| Nozomi, the same program again | - | 15.0 ms | 15.2 ms | 1.00x (0.99 to 1.01) | 52.7 MB | 584 KB |
| Nozomi, tuned for this processor | - | 15.0 ms | 15.5 ms | 1.00x (0.98 to 1.01) | 52.6 MB | 489 KB |
| Rust (LTO) | same steps | 13.7 ms | 14.3 ms | 1.09x (1.08 to 1.10) | 53.9 MB | 409 KB |
| Rust | same steps | 13.9 ms | 14.1 ms | 1.08x (1.07 to 1.09) | 54.0 MB | 471 KB |

</details>

### tree_in_vector

Build one large tree inside a list.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tree_in_vector-dark.svg">
  <img src="charts/tree_in_vector.svg" width="640" alt="Build one large tree inside a list: Nozomi 21.7 ms, Rust 17.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 21.7 ms | 22.3 ms | - | 54.1 MB | 585 KB |
| Nozomi, the same program again | - | 21.8 ms | 21.9 ms | 1.00x (0.99 to 1.00) | 54.1 MB | 585 KB |
| Nozomi, tuned for this processor | - | 23.1 ms | 23.4 ms | 0.94x (0.93 to 0.94) | 54.1 MB | 489 KB |
| Rust (LTO) | same steps | 17.2 ms | 17.6 ms | 1.26x (1.25 to 1.27) | 54.0 MB | 409 KB |
| Rust | same steps | 17.3 ms | 18.0 ms | 1.25x (1.24 to 1.26) | 54.0 MB | 471 KB |

</details>

### trees

Build and drop many trees.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/trees-dark.svg">
  <img src="charts/trees.svg" width="640" alt="Build and drop many trees: Nozomi 6.83 ms, Rust 27.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 6.83 ms | 7.08 ms | - | 6.9 MB | 583 KB |
| Nozomi, the same program again | - | 6.76 ms | 7.07 ms | 1.01x (0.99 to 1.02) | 6.9 MB | 583 KB |
| Nozomi, tuned for this processor | - | 6.46 ms | 6.63 ms | 1.06x (1.04 to 1.08) | 6.8 MB | 489 KB |
| Rust (LTO) | same steps | 27.2 ms | 29.7 ms | 0.25x (0.25 to 0.25) | 10.9 MB | 409 KB |
| Rust | same steps | 30.2 ms | 32.7 ms | 0.23x (0.22 to 0.23) | 11.0 MB | 471 KB |

</details>

## The Computer and the Run

| | |
| --- | --- |
| Processor | Apple M4 Max, 14 cores (aarch64) |
| Memory | 36 GiB |
| System | macOS 27.2.1 |
| Day | 2026-12-26 |
| Commit | `25a4f8e88ebcc96bb5acfed99a8f9a1cc01f1ec5` |
| Used by other programs | at most 8% of the processors |
| Measured again | 2 times: 2 because the computer was busy |
| Nozomi against itself | no clear difference, at most 1.6% apart |
| nozomi | nozomi 0.1.0 |
| rustc | rustc 1.100.1 (20ddd0171 2026-11-25) |
| c++ | Apple clang version 21.0.0 (clang-2100.4.1.1) |
| go | go version go1.27.5 darwin/arm64 |
| python3 | Python 3.15.3 |

How each program was built:

| Program | Command |
| --- | --- |
| Nozomi | `nozomi build` |
| Nozomi, tuned | `nozomi build --target-cpu=native --lto=fat` |
| Rust | `rustc --edition=2021 -Copt-level=3 -Cpanic=abort` |
| Rust (LTO) | `rustc --edition=2021 -Copt-level=3 -Cpanic=abort -Clto=fat -Ccodegen-units=1` |
| C++ | `c++ -std=c++20 -O3 -pthread` |
| Go | `go build` |
| Python | `python3 -I -S` |
