# How Fast Nozomi Is

Nozomi 0.1.0 next to Rust, C++, Go and Python. The computer: Apple M4 Max with macOS 27.2.1.

`nozomi build` turns a program into Rust, and `rustc` compiles it. So a plain loop takes about as long in both languages. Where they are far apart, the reason is mostly in what each comes with, and the last column says what that is.

- **Plain Rust** uses only what Rust comes with.
- **Tuned Rust** is what you would write if speed matters, with crates such as `hashbrown`. Compare Nozomi with this one to learn something about the language. Where a race has none, the last column says why.
- **C++**, **Go** and **Python** use only what they come with. A library in C or C++ has its name next to its time.

This run is older than the column for tuned Rust. The column stays empty until the next one.

All programs of a race get the same input and print exactly the same. Each one ran at least 20 times, or 4 times if it needs more than two seconds, in turns with the others, and its time is the one in the middle. `1.20x (1.15 to 1.24)` means: Nozomi takes 1.20 times as long, and we are 95% sure that the real number is between 1.15 and 1.24. Below 1, Nozomi takes less time. A difference of less than 3% says nothing.

[How we measure](METHOD.md) says more, and [the result file](results/0.1.0/2026-12-27-0734.json) has every single time. This page is written from that file by `nozomi bench --page`.

## Search

| Program | Nozomi | Plain Rust | Tuned Rust | C++ | Go | Python | Nozomi / plain Rust | Nozomi / tuned Rust | What makes the difference |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`find_long`](#find_long) | 15.3 ms | 35.7 ms |  | - | - | - | 0.43x (0.43 to 0.43) |  | How a text is found: `memchr` and Nozomi compare many bytes at once, and plain Rust fewer. |
| [`find_short`](#find_short) | 12.5 ms | 33.6 ms |  | - | - | - | 0.37x (0.36 to 0.38) |  | How a text is found: `memchr` and Nozomi compare many bytes at once, and plain Rust fewer. |
| [`log_search`](#log_search) | 4.45 ms | 8.42 ms |  | 9.54 ms | 9.76 ms | 51.5 ms | 0.53x (0.52 to 0.53) |  | How a text is found: `memchr` and Nozomi compare many bytes at once, and plain Rust fewer. |
| [`search`](#search) | 31.1 ms | 56.6 ms |  | - | - | - | 0.55x (0.54 to 0.56) |  | How a text is found: `memchr` and Nozomi compare many bytes at once, and plain Rust fewer. |

### find_long

Find a text near the end of 4 MB.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/find_long-dark.svg">
  <img src="charts/find_long.svg" width="640" alt="Find a text near the end of 4 MB: Nozomi 15.3 ms, Rust 35.7 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 15.3 ms | 15.5 ms | - | 6.3 MB | 559 KB |
| Nozomi, the same program again | - | 15.2 ms | 15.5 ms | 1.01x (1.00 to 1.02) | 6.3 MB | 559 KB |
| Nozomi, tuned for this processor | - | 15.4 ms | 15.9 ms | 0.99x (0.99 to 1.01) | 6.2 MB | 486 KB |
| Rust (LTO) | same steps | 35.7 ms | 36.3 ms | 0.43x (0.43 to 0.43) | 6.1 MB | 409 KB |
| Rust | same steps | 39.7 ms | 41.0 ms | 0.39x (0.38 to 0.39) | 6.2 MB | 471 KB |

</details>

### find_short

Find a text in many short lines.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/find_short-dark.svg">
  <img src="charts/find_short.svg" width="640" alt="Find a text in many short lines: Nozomi 12.5 ms, Rust 33.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 12.5 ms | 13.5 ms | - | 9.9 MB | 559 KB |
| Nozomi, the same program again | - | 12.3 ms | 12.9 ms | 1.02x (0.98 to 1.04) | 9.9 MB | 559 KB |
| Nozomi, tuned for this processor | - | 11.6 ms | 12.4 ms | 1.08x (1.06 to 1.11) | 9.8 MB | 486 KB |
| Rust (LTO) | same steps | 33.6 ms | 34.2 ms | 0.37x (0.36 to 0.38) | 9.2 MB | 410 KB |
| Rust | same steps | 34.5 ms | 35.9 ms | 0.36x (0.36 to 0.37) | 9.3 MB | 489 KB |

</details>

### log_search

Find the errors in the log of a server. All read the whole file, go through its lines, and print those with the text. All use one thread.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/log_search-dark.svg">
  <img src="charts/log_search.svg" width="640" alt="Find the errors in the log of a server: Nozomi 4.45 ms, Rust 8.42 ms, Go 9.76 ms, Python 51.5 ms, C++ 9.54 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 4.45 ms | 4.54 ms | - | 31.2 MB | 603 KB |
| Nozomi, the same program again | - | 4.50 ms | 4.62 ms | 0.99x (0.97 to 1.00) | 31.2 MB | 603 KB |
| Nozomi, tuned for this processor | - | 4.47 ms | 4.64 ms | 1.00x (0.98 to 1.01) | 31.1 MB | 506 KB |
| Rust (LTO) | same steps | 8.42 ms | 8.56 ms | 0.53x (0.52 to 0.53) | 30.9 MB | 411 KB |
| Rust | same steps | 8.65 ms | 8.76 ms | 0.51x (0.51 to 0.52) | 30.9 MB | 492 KB |
| Go | same steps | 9.76 ms | 10.0 ms | 0.46x (0.45 to 0.46) | 63.4 MB | 2.2 MB |
| Python | same steps | 51.5 ms | 53.2 ms | 0.09x (0.08 to 0.09) | 120.1 MB | - |
| C++ | without checks | 9.54 ms | 9.66 ms | 0.47x (0.46 to 0.47) | 30.8 MB | 37 KB |

</details>

### search

Search, split and replace in a text of 4 MB.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/search-dark.svg">
  <img src="charts/search.svg" width="640" alt="Search, split and replace in a text of 4 MB: Nozomi 31.1 ms, Rust 56.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 31.1 ms | 32.3 ms | - | 11.1 MB | 576 KB |
| Nozomi, the same program again | - | 31.6 ms | 33.1 ms | 0.99x (0.96 to 1.01) | 11.1 MB | 576 KB |
| Nozomi, tuned for this processor | - | 30.0 ms | 31.6 ms | 1.04x (1.01 to 1.06) | 11.1 MB | 486 KB |
| Rust (LTO) | same steps | 56.6 ms | 59.0 ms | 0.55x (0.54 to 0.56) | 87.5 MB | 410 KB |
| Rust | same steps | 60.7 ms | 63.6 ms | 0.51x (0.50 to 0.53) | 87.6 MB | 488 KB |

</details>

## Tools

Tools written in Nozomi against the real ones for the same job: the one that everybody knows, and the fastest that we know. **These races aren't equal.** The real tools can do much more, and those in Nozomi have only some of their options. `sha256sum` uses instructions that the processor has for SHA-256, and in Nozomi it is written by hand. The search tool uses the crates `regex` and `memchr`, as `ripgrep` does. `find_files` only knows a part of a name and an ending, and `fd` knows patterns.

All run with `LC_ALL=C`, so letters are bytes, and with one thread. A name with `_threads` at its end is the same race again for a tool that can use more, with as many threads as it takes by itself. Each tool has a row of its own, and these races don't count in the numbers at the top.

| Race | Against | Nozomi | The tool | Nozomi / the tool | Nozomi is |
| --- | --- | ---: | ---: | ---: | --- |
| [`tool_checksum`](#tool_checksum) | GNU sha256sum | 102.9 ms | 16.2 ms | 6.37x (6.24 to 6.61) | 6.37x slower |
| [`tool_checksum`](#tool_checksum) | sha256sum of macOS | 102.9 ms | 18.3 ms | 5.61x (5.54 to 5.78) | 5.61x slower |
| [`tool_count_all`](#tool_count_all) | wc of macOS | 12.9 ms | 49.4 ms | 0.26x (0.26 to 0.26) | 3.84x faster |
| [`tool_count_all`](#tool_count_all) | GNU wc | 12.9 ms | 63.6 ms | 0.20x (0.20 to 0.20) | 4.94x faster |
| [`tool_count_lines`](#tool_count_lines) | GNU wc | 5.72 ms | 7.65 ms | 0.75x (0.74 to 0.77) | 1.34x faster |
| [`tool_count_lines`](#tool_count_lines) | wc of macOS | 5.72 ms | 30.6 ms | 0.19x (0.19 to 0.19) | 5.35x faster |
| [`tool_csv_columns`](#tool_csv_columns) | xan | 43.6 ms | 51.3 ms | 0.85x (0.85 to 0.85) | 1.18x faster |
| [`tool_csv_columns`](#tool_csv_columns) | GNU cut | 43.6 ms | 106.0 ms | 0.41x (0.41 to 0.41) | 2.43x faster |
| [`tool_csv_columns`](#tool_csv_columns) | cut of macOS | 43.6 ms | 368.7 ms | 0.12x (0.12 to 0.12) | 8.46x faster |
| [`tool_csv_totals`](#tool_csv_totals) | xan | 56.0 ms | 140.8 ms | 0.40x (0.39 to 0.40) | 2.51x faster |
| [`tool_csv_totals`](#tool_csv_totals) | GNU awk | 56.0 ms | 270.0 ms | 0.21x (0.21 to 0.21) | 4.82x faster |
| [`tool_csv_totals`](#tool_csv_totals) | awk of macOS | 56.0 ms | 826.3 ms | 0.07x (0.07 to 0.07) | 14.75x faster |
| [`tool_csv_totals_threads`](#tool_csv_totals_threads) | xan | 56.2 ms | 43.3 ms | 1.30x (1.21 to 1.37) | 1.30x slower |
| [`tool_find_ending`](#tool_find_ending) | fd | 55.2 ms | 74.7 ms | 0.74x (0.73 to 0.74) | 1.35x faster |
| [`tool_find_ending`](#tool_find_ending) | find of macOS | 55.2 ms | 132.4 ms | 0.42x (0.41 to 0.42) | 2.40x faster |
| [`tool_find_ending_threads`](#tool_find_ending_threads) | fd | 48.6 ms | 51.7 ms | 0.94x (0.93 to 0.95) | 1.06x faster |
| [`tool_find_name`](#tool_find_name) | fd | 54.9 ms | 62.8 ms | 0.87x (0.87 to 0.88) | 1.14x faster |
| [`tool_find_name`](#tool_find_name) | find of macOS | 54.9 ms | 132.5 ms | 0.41x (0.40 to 0.42) | 2.41x faster |
| [`tool_find_name_threads`](#tool_find_name_threads) | fd | 49.2 ms | 50.5 ms | 0.97x (0.96 to 0.99) | no clear difference |
| [`tool_json_names`](#tool_json_names) | jaq | 95.0 ms | 299.7 ms | 0.32x (0.32 to 0.32) | 3.16x faster |
| [`tool_json_names`](#tool_json_names) | jq of macOS | 95.0 ms | 371.5 ms | 0.26x (0.25 to 0.26) | 3.91x faster |
| [`tool_json_objects`](#tool_json_objects) | jaq | 114.5 ms | 342.9 ms | 0.33x (0.33 to 0.34) | 2.99x faster |
| [`tool_json_objects`](#tool_json_objects) | jq of macOS | 114.5 ms | 506.7 ms | 0.23x (0.22 to 0.23) | 4.42x faster |
| [`tool_search_code_any`](#tool_search_code_any) | ripgrep | 53.6 ms | 55.8 ms | 0.96x (0.95 to 0.97) | 1.04x faster |
| [`tool_search_code_any`](#tool_search_code_any) | grep of macOS | 53.6 ms | 1414.1 ms | 0.04x (0.04 to 0.04) | 26.39x faster |
| [`tool_search_code_any_threads`](#tool_search_code_any_threads) | ripgrep | 69.2 ms | 62.2 ms | 1.11x (1.10 to 1.13) | 1.11x slower |
| [`tool_search_code_common`](#tool_search_code_common) | ripgrep | 45.2 ms | 79.2 ms | 0.57x (0.57 to 0.57) | 1.75x faster |
| [`tool_search_code_common`](#tool_search_code_common) | grep of macOS | 45.2 ms | 115.7 ms | 0.39x (0.39 to 0.39) | 2.56x faster |
| [`tool_search_code_common_threads`](#tool_search_code_common_threads) | ripgrep | 70.5 ms | 94.1 ms | 0.75x (0.74 to 0.75) | 1.34x faster |
| [`tool_search_code_ignore_case`](#tool_search_code_ignore_case) | ripgrep | 49.0 ms | 51.0 ms | 0.96x (0.95 to 0.97) | 1.04x faster |
| [`tool_search_code_ignore_case`](#tool_search_code_ignore_case) | grep of macOS | 49.0 ms | 518.6 ms | 0.09x (0.09 to 0.10) | 10.59x faster |
| [`tool_search_code_ignore_case_threads`](#tool_search_code_ignore_case_threads) | ripgrep | 69.7 ms | 62.9 ms | 1.11x (1.10 to 1.12) | 1.11x slower |
| [`tool_search_code_pattern`](#tool_search_code_pattern) | ripgrep | 53.1 ms | 55.4 ms | 0.96x (0.95 to 0.97) | 1.04x faster |
| [`tool_search_code_pattern`](#tool_search_code_pattern) | grep of macOS | 53.1 ms | 296.9 ms | 0.18x (0.18 to 0.18) | 5.59x faster |
| [`tool_search_code_pattern_threads`](#tool_search_code_pattern_threads) | ripgrep | 69.0 ms | 62.6 ms | 1.10x (1.10 to 1.11) | 1.10x slower |
| [`tool_search_code_rare`](#tool_search_code_rare) | ripgrep | 46.1 ms | 48.1 ms | 0.96x (0.95 to 0.97) | 1.04x faster |
| [`tool_search_code_rare`](#tool_search_code_rare) | grep of macOS | 46.1 ms | 230.7 ms | 0.20x (0.20 to 0.20) | 5.01x faster |
| [`tool_search_code_rare_threads`](#tool_search_code_rare_threads) | ripgrep | 70.0 ms | 63.1 ms | 1.11x (1.11 to 1.12) | 1.11x slower |
| [`tool_search_log_any`](#tool_search_log_any) | ripgrep | 92.3 ms | 89.5 ms | 1.03x (1.03 to 1.04) | 1.03x slower |
| [`tool_search_log_any`](#tool_search_log_any) | grep of macOS | 92.3 ms | 2012.0 ms | 0.05x (0.04 to 0.05) | 21.80x faster |
| [`tool_search_log_common`](#tool_search_log_common) | ripgrep | 35.6 ms | 46.5 ms | 0.76x (0.76 to 0.77) | 1.31x faster |
| [`tool_search_log_common`](#tool_search_log_common) | grep of macOS | 35.6 ms | 110.2 ms | 0.32x (0.32 to 0.33) | 3.09x faster |
| [`tool_search_log_ignore_case`](#tool_search_log_ignore_case) | ripgrep | 12.5 ms | 11.9 ms | 1.05x (1.02 to 1.07) | 1.05x slower |
| [`tool_search_log_ignore_case`](#tool_search_log_ignore_case) | grep of macOS | 12.5 ms | 680.6 ms | 0.02x (0.02 to 0.02) | 54.41x faster |
| [`tool_search_log_pattern`](#tool_search_log_pattern) | ripgrep | 9.51 ms | 9.09 ms | 1.05x (1.04 to 1.06) | 1.05x slower |
| [`tool_search_log_pattern`](#tool_search_log_pattern) | grep of macOS | 9.51 ms | 111.3 ms | 0.09x (0.08 to 0.09) | 11.71x faster |
| [`tool_search_log_rare`](#tool_search_log_rare) | ripgrep | 7.93 ms | 7.61 ms | 1.04x (1.04 to 1.06) | 1.04x slower |
| [`tool_search_log_rare`](#tool_search_log_rare) | grep of macOS | 7.93 ms | 165.8 ms | 0.05x (0.05 to 0.05) | 20.92x faster |
| [`tool_sort_in_order`](#tool_sort_in_order) | GNU sort | 19.8 ms | 37.3 ms | 0.53x (0.53 to 0.53) | 1.88x faster |
| [`tool_sort_in_order`](#tool_sort_in_order) | sort of macOS | 19.8 ms | 61.7 ms | 0.32x (0.32 to 0.32) | 3.11x faster |
| [`tool_sort_in_order_threads`](#tool_sort_in_order_threads) | GNU sort | 19.8 ms | 29.0 ms | 0.68x (0.68 to 0.69) | 1.46x faster |
| [`tool_sort_in_order_threads`](#tool_sort_in_order_threads) | sort of macOS | 19.8 ms | 62.0 ms | 0.32x (0.32 to 0.32) | 3.13x faster |
| [`tool_sort_numbers`](#tool_sort_numbers) | GNU sort | 336.8 ms | 731.0 ms | 0.46x (0.46 to 0.46) | 2.17x faster |
| [`tool_sort_numbers`](#tool_sort_numbers) | sort of macOS | 336.8 ms | 1096.6 ms | 0.31x (0.31 to 0.31) | 3.26x faster |
| [`tool_sort_numbers_threads`](#tool_sort_numbers_threads) | GNU sort | 338.1 ms | 208.7 ms | 1.62x (1.59 to 1.64) | 1.62x slower |
| [`tool_sort_numbers_threads`](#tool_sort_numbers_threads) | sort of macOS | 338.1 ms | 1100.0 ms | 0.31x (0.31 to 0.31) | 3.25x faster |
| [`tool_sort_text`](#tool_sort_text) | sort of macOS | 85.6 ms | 183.2 ms | 0.47x (0.47 to 0.47) | 2.14x faster |
| [`tool_sort_text`](#tool_sort_text) | GNU sort | 85.6 ms | 224.7 ms | 0.38x (0.38 to 0.40) | 2.63x faster |
| [`tool_sort_text_threads`](#tool_sort_text_threads) | GNU sort | 86.0 ms | 89.5 ms | 0.96x (0.96 to 0.96) | 1.04x faster |
| [`tool_sort_text_threads`](#tool_sort_text_threads) | sort of macOS | 86.0 ms | 184.0 ms | 0.47x (0.46 to 0.47) | 2.14x faster |

### tool_checksum

Work out the SHA-256 of a file of 41 MB.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_checksum-dark.svg">
  <img src="charts/tool_checksum.svg" width="640" alt="Work out the SHA-256 of a file of 41 MB: Nozomi 102.9 ms, GNU sha256sum 16.2 ms, sha256sum of macOS 18.3 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [sum](../comparisons/tools/sum.nz), with 61 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `sum text.txt` | - |
| sha256sum of macOS | `sha256sum text.txt` | sha256sum (Darwin) 1.0 |
| GNU sha256sum | `gsha256sum text.txt` | sha256sum (GNU coreutils) 9.13 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 102.9 ms | 114.3 ms | - | 42.8 MB | 603 KB |
| Nozomi, the same program again | - | 102.0 ms | 119.1 ms | 1.01x (0.99 to 1.04) | 42.8 MB | 603 KB |
| GNU sha256sum | real tool | 16.2 ms | 16.5 ms | 6.37x (6.24 to 6.61) | 2.2 MB | - |
| sha256sum of macOS | real tool | 18.3 ms | 18.5 ms | 5.61x (5.54 to 5.78) | 1.8 MB | - |

</details>

### tool_count_all

Count the lines, words and bytes of a text of 41 MB. GNU's `wc` puts other spaces between the numbers, so they don't count.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_count_all-dark.svg">
  <img src="charts/tool_count_all.svg" width="640" alt="Count the lines, words and bytes of a text of 41 MB: Nozomi 12.9 ms, wc of macOS 49.4 ms, GNU wc 63.6 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [count](../comparisons/tools/count.nz), with 17 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `count text.txt` | - |
| wc of macOS | `wc text.txt` | it doesn't say |
| GNU wc | `gwc text.txt` | wc (GNU coreutils) 9.13 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 12.9 ms | 13.5 ms | - | 42.7 MB | 603 KB |
| Nozomi, the same program again | - | 12.8 ms | 12.9 ms | 1.01x (1.00 to 1.02) | 42.7 MB | 603 KB |
| wc of macOS | real tool | 49.4 ms | 50.1 ms | 0.26x (0.26 to 0.26) | 2.3 MB | - |
| GNU wc | real tool | 63.6 ms | 65.7 ms | 0.20x (0.20 to 0.20) | 2.1 MB | - |

</details>

### tool_count_lines

Count the lines of a log of 42 MB. GNU's `wc` puts other spaces between the numbers, so they don't count.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_count_lines-dark.svg">
  <img src="charts/tool_count_lines.svg" width="640" alt="Count the lines of a log of 42 MB: Nozomi 5.72 ms, GNU wc 7.65 ms, wc of macOS 30.6 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [count](../comparisons/tools/count.nz), with 17 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `count --lines server.log` | - |
| wc of macOS | `wc -l server.log` | it doesn't say |
| GNU wc | `gwc -l server.log` | wc (GNU coreutils) 9.13 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 5.72 ms | 6.07 ms | - | 43.7 MB | 603 KB |
| Nozomi, the same program again | - | 5.61 ms | 5.75 ms | 1.02x (1.01 to 1.03) | 43.7 MB | 603 KB |
| GNU wc | real tool | 7.65 ms | 7.83 ms | 0.75x (0.74 to 0.77) | 2.1 MB | - |
| wc of macOS | real tool | 30.6 ms | 30.8 ms | 0.19x (0.19 to 0.19) | 2.3 MB | - |

</details>

### tool_csv_columns

Print two columns of a CSV file with 1.1 million lines. `xan` knows quotes in CSV. `cut` and `columns` don't.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_csv_columns-dark.svg">
  <img src="charts/tool_csv_columns.svg" width="640" alt="Print two columns of a CSV file with 1.1 million lines: Nozomi 43.6 ms, xan 51.3 ms, GNU cut 106.0 ms, cut of macOS 368.7 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [columns](../comparisons/tools/columns.nz), with 40 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `columns 2,5 orders.csv` | - |
| cut of macOS | `cut -d, -f2,5 orders.csv` | it doesn't say |
| GNU cut | `gcut -d, -f2,5 orders.csv` | cut (GNU coreutils) 9.13 |
| xan | `xan select region,price orders.csv` | 0.61.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 43.6 ms | 44.0 ms | - | 2.6 MB | 683 KB |
| Nozomi, the same program again | - | 43.7 ms | 44.2 ms | 1.00x (0.99 to 1.00) | 2.7 MB | 683 KB |
| xan | real tool | 51.3 ms | 51.7 ms | 0.85x (0.85 to 0.85) | 12.2 MB | - |
| GNU cut | real tool | 106.0 ms | 107.6 ms | 0.41x (0.41 to 0.41) | 2.2 MB | - |
| cut of macOS | real tool | 368.7 ms | 382.7 ms | 0.12x (0.12 to 0.12) | 1.2 MB | - |

</details>

### tool_csv_totals

Add up a column of a CSV file with 1.1 million lines, for each of 200 names. `xan` gives the names in another order and calls the column something else, so that doesn't count. `awk` and `columns` don't know quotes in CSV.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_csv_totals-dark.svg">
  <img src="charts/tool_csv_totals.svg" width="640" alt="Add up a column of a CSV file with 1.1 million lines, for each of 200 names: Nozomi 56.0 ms, xan 140.8 ms, GNU awk 270.0 ms, awk of macOS 826.3 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [columns](../comparisons/tools/columns.nz), with 40 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `columns --total 5 2 orders.csv` | - |
| awk of macOS | `awk -F, '!($2 in total) { names[++n] = $2 } { total[$2] += $5 } END { for (i = 1; i <= n; i++) printf "%s,%.2f\n", names[i], total[names[i]] }' orders.csv` | awk version 20200816 |
| GNU awk | `gawk -F, '!($2 in total) { names[++n] = $2 } { total[$2] += $5 } END { for (i = 1; i <= n; i++) printf "%s,%.2f\n", names[i], total[names[i]] }' orders.csv` | GNU Awk 5.4.2, API 4.1, PMA Avon 8-g1, (GNU MPFR 4.2.2, GNU MP 6.3.0) |
| xan | `xan groupby region 'sum(price)' orders.csv` | 0.61.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 56.0 ms | 56.5 ms | - | 2.4 MB | 683 KB |
| Nozomi, the same program again | - | 56.0 ms | 56.8 ms | 1.00x (0.99 to 1.01) | 2.4 MB | 683 KB |
| xan | real tool | 140.8 ms | 142.6 ms | 0.40x (0.39 to 0.40) | 13.1 MB | - |
| GNU awk | real tool | 270.0 ms | 276.7 ms | 0.21x (0.21 to 0.21) | 7.4 MB | - |
| awk of macOS | real tool | 826.3 ms | 863.3 ms | 0.07x (0.07 to 0.07) | 1.4 MB | - |

</details>

### tool_csv_totals_threads

Add up a column of a CSV file with 1.1 million lines, for each of 200 names. The program in Nozomi has only one thread here too.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_csv_totals_threads-dark.svg">
  <img src="charts/tool_csv_totals_threads.svg" width="640" alt="Add up a column of a CSV file with 1.1 million lines, for each of 200 names: Nozomi 56.2 ms, xan 43.3 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [columns](../comparisons/tools/columns.nz), with 40 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `columns --total 5 2 orders.csv` | - |
| xan | `xan groupby --parallel region 'sum(price)' orders.csv` | 0.61.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 56.2 ms | 56.7 ms | - | 2.4 MB | 683 KB |
| Nozomi, the same program again | - | 56.1 ms | 57.4 ms | 1.00x (0.99 to 1.01) | 2.4 MB | 683 KB |
| xan | real tool | 43.3 ms | 51.9 ms | 1.30x (1.21 to 1.37) | 16.2 MB | - |

</details>

### tool_find_ending

Find some of 50,000 files by the ending. Each tool finds the files in another order, so the lines are sorted before they are compared.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_find_ending-dark.svg">
  <img src="charts/tool_find_ending.svg" width="640" alt="Find some of 50,000 files by the ending: Nozomi 55.2 ms, fd 74.7 ms, find of macOS 132.4 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [find_files](../comparisons/find_files/main.nz), with 26 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `find_files '' tree --extension rs --threads 1` | - |
| find of macOS | `find tree -name '.?*' -prune -o -type f -name '*.rs' -print` | it doesn't say |
| fd | `fd --no-ignore --case-sensitive --fixed-strings --type file --threads 1 --extension rs '' tree` | fd 10.5.2 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 55.2 ms | 55.8 ms | - | 4.0 MB | 699 KB |
| Nozomi, the same program again | - | 54.8 ms | 56.0 ms | 1.01x (1.00 to 1.02) | 4.1 MB | 699 KB |
| fd | real tool | 74.7 ms | 75.3 ms | 0.74x (0.73 to 0.74) | 8.7 MB | - |
| find of macOS | real tool | 132.4 ms | 143.5 ms | 0.42x (0.41 to 0.42) | 1.3 MB | - |

</details>

### tool_find_ending_threads

Find some of 50,000 files by the ending. Each tool finds the files in another order, so the lines are sorted before they are compared.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_find_ending_threads-dark.svg">
  <img src="charts/tool_find_ending_threads.svg" width="640" alt="Find some of 50,000 files by the ending: Nozomi 48.6 ms, fd 51.7 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [find_files](../comparisons/find_files/main.nz), with 26 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `find_files '' tree --extension rs` | - |
| fd | `fd --no-ignore --case-sensitive --fixed-strings --type file --extension rs '' tree` | fd 10.5.2 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 48.6 ms | 50.4 ms | - | 5.4 MB | 699 KB |
| Nozomi, the same program again | - | 49.1 ms | 50.2 ms | 0.99x (0.98 to 1.00) | 5.6 MB | 699 KB |
| fd | real tool | 51.7 ms | 53.9 ms | 0.94x (0.93 to 0.95) | 11.0 MB | - |

</details>

### tool_find_name

Find some of 50,000 files by a part of the name. Each tool finds the files in another order, so the lines are sorted before they are compared.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_find_name-dark.svg">
  <img src="charts/tool_find_name.svg" width="640" alt="Find some of 50,000 files by a part of the name: Nozomi 54.9 ms, fd 62.8 ms, find of macOS 132.5 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [find_files](../comparisons/find_files/main.nz), with 26 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `find_files invoice tree --threads 1` | - |
| find of macOS | `find tree -name '.?*' -prune -o -type f -name '*invoice*' -print` | it doesn't say |
| fd | `fd --no-ignore --case-sensitive --fixed-strings --type file --threads 1 invoice tree` | fd 10.5.2 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 54.9 ms | 55.4 ms | - | 3.0 MB | 699 KB |
| Nozomi, the same program again | - | 54.4 ms | 55.9 ms | 1.01x (1.00 to 1.02) | 3.0 MB | 699 KB |
| fd | real tool | 62.8 ms | 63.1 ms | 0.87x (0.87 to 0.88) | 8.1 MB | - |
| find of macOS | real tool | 132.5 ms | 142.7 ms | 0.41x (0.40 to 0.42) | 1.3 MB | - |

</details>

### tool_find_name_threads

Find some of 50,000 files by a part of the name. Each tool finds the files in another order, so the lines are sorted before they are compared.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_find_name_threads-dark.svg">
  <img src="charts/tool_find_name_threads.svg" width="640" alt="Find some of 50,000 files by a part of the name: Nozomi 49.2 ms, fd 50.5 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [find_files](../comparisons/find_files/main.nz), with 26 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `find_files invoice tree` | - |
| fd | `fd --no-ignore --case-sensitive --fixed-strings --type file invoice tree` | fd 10.5.2 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 49.2 ms | 50.7 ms | - | 4.0 MB | 699 KB |
| Nozomi, the same program again | - | 48.8 ms | 50.1 ms | 1.01x (1.00 to 1.02) | 3.9 MB | 699 KB |
| fd | real tool | 50.5 ms | 52.9 ms | 0.97x (0.96 to 0.99) | 9.8 MB | - |

</details>

### tool_json_names

Print the name of each of 250,000 things in a JSON file.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_json_names-dark.svg">
  <img src="charts/tool_json_names.svg" width="640" alt="Print the name of each of 250,000 things in a JSON file: Nozomi 95.0 ms, jaq 299.7 ms, jq of macOS 371.5 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [pick](../comparisons/tools/pick.nz), with 65 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `pick --raw '.items[].name' orders.json` | - |
| jq of macOS | `jq -r '.items[].name' orders.json` | jq-1.7.1-apple |
| jaq | `jaq -r '.items[].name' orders.json` | jaq 3.2.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 95.0 ms | 95.5 ms | - | 230.7 MB | 723 KB |
| Nozomi, the same program again | - | 95.1 ms | 95.9 ms | 1.00x (1.00 to 1.00) | 230.7 MB | 723 KB |
| jaq | real tool | 299.7 ms | 301.9 ms | 0.32x (0.32 to 0.32) | 452.2 MB | - |
| jq of macOS | real tool | 371.5 ms | 374.6 ms | 0.26x (0.25 to 0.26) | 440.7 MB | - |

</details>

### tool_json_objects

Print an object from each of 250,000 things in a JSON file.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_json_objects-dark.svg">
  <img src="charts/tool_json_objects.svg" width="640" alt="Print an object from each of 250,000 things in a JSON file: Nozomi 114.5 ms, jaq 342.9 ms, jq of macOS 506.7 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [pick](../comparisons/tools/pick.nz), with 65 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `pick '.items[].stock' orders.json` | - |
| jq of macOS | `jq '.items[].stock' orders.json` | jq-1.7.1-apple |
| jaq | `jaq '.items[].stock' orders.json` | jaq 3.2.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 114.5 ms | 116.9 ms | - | 230.8 MB | 723 KB |
| Nozomi, the same program again | - | 114.3 ms | 115.0 ms | 1.00x (1.00 to 1.01) | 230.8 MB | 723 KB |
| jaq | real tool | 342.9 ms | 346.6 ms | 0.33x (0.33 to 0.34) | 452.2 MB | - |
| jq of macOS | real tool | 506.7 ms | 520.7 ms | 0.23x (0.22 to 0.23) | 448.0 MB | - |

</details>

### tool_search_code_any

Find a pattern without a fixed part in 3,000 files of code: `[a-z]+_[a-z]+[(][0-9]+[)]`. Each tool finds the files in another order, so the lines are sorted before they are compared. `grep` doesn't know `.gitignore`, and is told what to leave out.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_code_any-dark.svg">
  <img src="charts/tool_search_code_any.svg" width="640" alt="Find a pattern without a fixed part in 3,000 files of code: `[a-z]+_[a-z]+[(][0-9]+[)]`: Nozomi 53.6 ms, ripgrep 55.8 ms, grep of macOS 1414.1 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search '[a-z]+_[a-z]+[(][0-9]+[)]' source --threads 1` | - |
| grep of macOS | `grep -rInH -E --exclude='*.min.js' --exclude=.gitignore -e '[a-z]+_[a-z]+[(][0-9]+[)]' source` | grep (BSD grep, GNU compatible) 2.6.0-FreeBSD |
| ripgrep | `rg -j1 --no-config -nH --no-require-git --no-ignore-global --no-ignore-parent --no-ignore-dot --no-ignore-exclude -e '[a-z]+_[a-z]+[(][0-9]+[)]' source` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 53.6 ms | 54.5 ms | - | 4.1 MB | 2.5 MB |
| Nozomi, the same program again | - | 52.9 ms | 54.0 ms | 1.01x (1.00 to 1.02) | 4.1 MB | 2.5 MB |
| ripgrep | real tool | 55.8 ms | 56.6 ms | 0.96x (0.95 to 0.97) | 5.7 MB | - |
| grep of macOS | real tool | 1414.1 ms | 1576.0 ms | 0.04x (0.04 to 0.04) | 1.5 MB | - |

</details>

### tool_search_code_any_threads

Find a pattern without a fixed part in 3,000 files of code: `[a-z]+_[a-z]+[(][0-9]+[)]`. Each tool finds the files in another order, so the lines are sorted before they are compared.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_code_any_threads-dark.svg">
  <img src="charts/tool_search_code_any_threads.svg" width="640" alt="Find a pattern without a fixed part in 3,000 files of code: `[a-z]+_[a-z]+[(][0-9]+[)]`: Nozomi 69.2 ms, ripgrep 62.2 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search '[a-z]+_[a-z]+[(][0-9]+[)]' source` | - |
| ripgrep | `rg --no-config -nH --no-require-git --no-ignore-global --no-ignore-parent --no-ignore-dot --no-ignore-exclude -e '[a-z]+_[a-z]+[(][0-9]+[)]' source` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 69.2 ms | 70.1 ms | - | 5.5 MB | 2.5 MB |
| Nozomi, the same program again | - | 69.3 ms | 69.9 ms | 1.00x (0.99 to 1.00) | 5.6 MB | 2.5 MB |
| ripgrep | real tool | 62.2 ms | 63.0 ms | 1.11x (1.10 to 1.13) | 7.5 MB | - |

</details>

### tool_search_code_common

Find the files with a common word in 3,000 files of code: `import`. Each tool finds the files in another order, so the lines are sorted before they are compared. `grep` doesn't know `.gitignore`, and is told what to leave out.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_code_common-dark.svg">
  <img src="charts/tool_search_code_common.svg" width="640" alt="Find the files with a common word in 3,000 files of code: `import`: Nozomi 45.2 ms, ripgrep 79.2 ms, grep of macOS 115.7 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'import' source --files-with-matches --threads 1` | - |
| grep of macOS | `grep -rInH -F --exclude='*.min.js' --exclude=.gitignore -l -e 'import' source` | grep (BSD grep, GNU compatible) 2.6.0-FreeBSD |
| ripgrep | `rg -j1 --no-config -nH --no-require-git --no-ignore-global --no-ignore-parent --no-ignore-dot --no-ignore-exclude -l -e 'import' source` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 45.2 ms | 45.6 ms | - | 4.0 MB | 2.5 MB |
| Nozomi, the same program again | - | 44.7 ms | 45.8 ms | 1.01x (1.00 to 1.02) | 4.1 MB | 2.5 MB |
| ripgrep | real tool | 79.2 ms | 80.4 ms | 0.57x (0.57 to 0.57) | 5.7 MB | - |
| grep of macOS | real tool | 115.7 ms | 117.1 ms | 0.39x (0.39 to 0.39) | 1.4 MB | - |

</details>

### tool_search_code_common_threads

Find the files with a common word in 3,000 files of code: `import`. Each tool finds the files in another order, so the lines are sorted before they are compared.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_code_common_threads-dark.svg">
  <img src="charts/tool_search_code_common_threads.svg" width="640" alt="Find the files with a common word in 3,000 files of code: `import`: Nozomi 70.5 ms, ripgrep 94.1 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'import' source --files-with-matches` | - |
| ripgrep | `rg --no-config -nH --no-require-git --no-ignore-global --no-ignore-parent --no-ignore-dot --no-ignore-exclude -l -e 'import' source` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 70.5 ms | 70.9 ms | - | 5.4 MB | 2.5 MB |
| Nozomi, the same program again | - | 70.3 ms | 71.2 ms | 1.00x (1.00 to 1.01) | 5.3 MB | 2.5 MB |
| ripgrep | real tool | 94.1 ms | 94.7 ms | 0.75x (0.74 to 0.75) | 7.5 MB | - |

</details>

### tool_search_code_ignore_case

Find a word in small or capital letters in 3,000 files of code: `todo`. Each tool finds the files in another order, so the lines are sorted before they are compared. `grep` doesn't know `.gitignore`, and is told what to leave out.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_code_ignore_case-dark.svg">
  <img src="charts/tool_search_code_ignore_case.svg" width="640" alt="Find a word in small or capital letters in 3,000 files of code: `todo`: Nozomi 49.0 ms, ripgrep 51.0 ms, grep of macOS 518.6 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'todo' source --ignore-case --threads 1` | - |
| grep of macOS | `grep -rInH -F --exclude='*.min.js' --exclude=.gitignore -i -e 'todo' source` | grep (BSD grep, GNU compatible) 2.6.0-FreeBSD |
| ripgrep | `rg -j1 --no-config -nH --no-require-git --no-ignore-global --no-ignore-parent --no-ignore-dot --no-ignore-exclude -i -e 'todo' source` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 49.0 ms | 51.2 ms | - | 4.3 MB | 2.5 MB |
| Nozomi, the same program again | - | 48.5 ms | 49.6 ms | 1.01x (1.00 to 1.03) | 4.2 MB | 2.5 MB |
| ripgrep | real tool | 51.0 ms | 51.4 ms | 0.96x (0.95 to 0.97) | 5.8 MB | - |
| grep of macOS | real tool | 518.6 ms | 523.1 ms | 0.09x (0.09 to 0.10) | 1.5 MB | - |

</details>

### tool_search_code_ignore_case_threads

Find a word in small or capital letters in 3,000 files of code: `todo`. Each tool finds the files in another order, so the lines are sorted before they are compared.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_code_ignore_case_threads-dark.svg">
  <img src="charts/tool_search_code_ignore_case_threads.svg" width="640" alt="Find a word in small or capital letters in 3,000 files of code: `todo`: Nozomi 69.7 ms, ripgrep 62.9 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'todo' source --ignore-case` | - |
| ripgrep | `rg --no-config -nH --no-require-git --no-ignore-global --no-ignore-parent --no-ignore-dot --no-ignore-exclude -i -e 'todo' source` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 69.7 ms | 70.5 ms | - | 5.6 MB | 2.5 MB |
| Nozomi, the same program again | - | 69.7 ms | 70.6 ms | 1.00x (1.00 to 1.00) | 5.7 MB | 2.5 MB |
| ripgrep | real tool | 62.9 ms | 63.7 ms | 1.11x (1.10 to 1.12) | 7.8 MB | - |

</details>

### tool_search_code_pattern

Find a pattern with a fixed part in 3,000 files of code: `let [a-z_]+ = parse_[a-z]+`. Each tool finds the files in another order, so the lines are sorted before they are compared. `grep` doesn't know `.gitignore`, and is told what to leave out.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_code_pattern-dark.svg">
  <img src="charts/tool_search_code_pattern.svg" width="640" alt="Find a pattern with a fixed part in 3,000 files of code: `let [a-z_]+ = parse_[a-z]+`: Nozomi 53.1 ms, ripgrep 55.4 ms, grep of macOS 296.9 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'let [a-z_]+ = parse_[a-z]+' source --threads 1` | - |
| grep of macOS | `grep -rInH -E --exclude='*.min.js' --exclude=.gitignore -e 'let [a-z_]+ = parse_[a-z]+' source` | grep (BSD grep, GNU compatible) 2.6.0-FreeBSD |
| ripgrep | `rg -j1 --no-config -nH --no-require-git --no-ignore-global --no-ignore-parent --no-ignore-dot --no-ignore-exclude -e 'let [a-z_]+ = parse_[a-z]+' source` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 53.1 ms | 53.6 ms | - | 4.1 MB | 2.5 MB |
| Nozomi, the same program again | - | 52.4 ms | 53.3 ms | 1.01x (1.01 to 1.02) | 4.1 MB | 2.5 MB |
| ripgrep | real tool | 55.4 ms | 57.2 ms | 0.96x (0.95 to 0.97) | 5.7 MB | - |
| grep of macOS | real tool | 296.9 ms | 298.6 ms | 0.18x (0.18 to 0.18) | 1.5 MB | - |

</details>

### tool_search_code_pattern_threads

Find a pattern with a fixed part in 3,000 files of code: `let [a-z_]+ = parse_[a-z]+`. Each tool finds the files in another order, so the lines are sorted before they are compared.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_code_pattern_threads-dark.svg">
  <img src="charts/tool_search_code_pattern_threads.svg" width="640" alt="Find a pattern with a fixed part in 3,000 files of code: `let [a-z_]+ = parse_[a-z]+`: Nozomi 69.0 ms, ripgrep 62.6 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'let [a-z_]+ = parse_[a-z]+' source` | - |
| ripgrep | `rg --no-config -nH --no-require-git --no-ignore-global --no-ignore-parent --no-ignore-dot --no-ignore-exclude -e 'let [a-z_]+ = parse_[a-z]+' source` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 69.0 ms | 69.8 ms | - | 5.6 MB | 2.5 MB |
| Nozomi, the same program again | - | 69.5 ms | 70.2 ms | 0.99x (0.99 to 1.00) | 5.8 MB | 2.5 MB |
| ripgrep | real tool | 62.6 ms | 64.2 ms | 1.10x (1.10 to 1.11) | 7.6 MB | - |

</details>

### tool_search_code_rare

Find a rare word in 3,000 files of code: `fix_rounding`. Each tool finds the files in another order, so the lines are sorted before they are compared. `grep` doesn't know `.gitignore`, and is told what to leave out.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_code_rare-dark.svg">
  <img src="charts/tool_search_code_rare.svg" width="640" alt="Find a rare word in 3,000 files of code: `fix_rounding`: Nozomi 46.1 ms, ripgrep 48.1 ms, grep of macOS 230.7 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'fix_rounding' source --threads 1` | - |
| grep of macOS | `grep -rInH -F --exclude='*.min.js' --exclude=.gitignore -e 'fix_rounding' source` | grep (BSD grep, GNU compatible) 2.6.0-FreeBSD |
| ripgrep | `rg -j1 --no-config -nH --no-require-git --no-ignore-global --no-ignore-parent --no-ignore-dot --no-ignore-exclude -e 'fix_rounding' source` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 46.1 ms | 48.0 ms | - | 3.9 MB | 2.5 MB |
| Nozomi, the same program again | - | 45.5 ms | 46.5 ms | 1.01x (1.00 to 1.02) | 3.9 MB | 2.5 MB |
| ripgrep | real tool | 48.1 ms | 48.5 ms | 0.96x (0.95 to 0.97) | 5.6 MB | - |
| grep of macOS | real tool | 230.7 ms | 232.4 ms | 0.20x (0.20 to 0.20) | 1.5 MB | - |

</details>

### tool_search_code_rare_threads

Find a rare word in 3,000 files of code: `fix_rounding`. Each tool finds the files in another order, so the lines are sorted before they are compared.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_code_rare_threads-dark.svg">
  <img src="charts/tool_search_code_rare_threads.svg" width="640" alt="Find a rare word in 3,000 files of code: `fix_rounding`: Nozomi 70.0 ms, ripgrep 63.1 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'fix_rounding' source` | - |
| ripgrep | `rg --no-config -nH --no-require-git --no-ignore-global --no-ignore-parent --no-ignore-dot --no-ignore-exclude -e 'fix_rounding' source` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 70.0 ms | 70.9 ms | - | 5.3 MB | 2.5 MB |
| Nozomi, the same program again | - | 70.2 ms | 70.7 ms | 1.00x (1.00 to 1.00) | 5.3 MB | 2.5 MB |
| ripgrep | real tool | 63.1 ms | 63.8 ms | 1.11x (1.11 to 1.12) | 7.4 MB | - |

</details>

### tool_search_log_any

Find a pattern without a fixed part in a log of 59 MB: `[a-z]+[3-9]/[a-z]+`.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_log_any-dark.svg">
  <img src="charts/tool_search_log_any.svg" width="640" alt="Find a pattern without a fixed part in a log of 59 MB: `[a-z]+[3-9]/[a-z]+`: Nozomi 92.3 ms, ripgrep 89.5 ms, grep of macOS 2012.0 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search '[a-z]+[3-9]/[a-z]+' log --threads 1` | - |
| grep of macOS | `grep -nH -E -e '[a-z]+[3-9]/[a-z]+' log` | grep (BSD grep, GNU compatible) 2.6.0-FreeBSD |
| ripgrep | `rg --no-config -nH -j1 -e '[a-z]+[3-9]/[a-z]+' log` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 92.3 ms | 93.5 ms | - | 3.8 MB | 2.5 MB |
| Nozomi, the same program again | - | 92.5 ms | 93.6 ms | 1.00x (0.99 to 1.01) | 3.9 MB | 2.5 MB |
| ripgrep | real tool | 89.5 ms | 89.7 ms | 1.03x (1.03 to 1.04) | 5.7 MB | - |
| grep of macOS | real tool | 2012.0 ms | 2223.9 ms | 0.05x (0.04 to 0.05) | 1.3 MB | - |

</details>

### tool_search_log_common

Find a common word in a log of 59 MB: `INFO`.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_log_common-dark.svg">
  <img src="charts/tool_search_log_common.svg" width="640" alt="Find a common word in a log of 59 MB: `INFO`: Nozomi 35.6 ms, ripgrep 46.5 ms, grep of macOS 110.2 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'INFO' log --threads 1` | - |
| grep of macOS | `grep -nH -F -e 'INFO' log` | grep (BSD grep, GNU compatible) 2.6.0-FreeBSD |
| ripgrep | `rg --no-config -nH -j1 -e 'INFO' log` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 35.6 ms | 35.8 ms | - | 3.2 MB | 2.5 MB |
| Nozomi, the same program again | - | 35.5 ms | 36.0 ms | 1.00x (0.99 to 1.01) | 3.2 MB | 2.5 MB |
| ripgrep | real tool | 46.5 ms | 47.1 ms | 0.76x (0.76 to 0.77) | 5.6 MB | - |
| grep of macOS | real tool | 110.2 ms | 115.8 ms | 0.32x (0.32 to 0.33) | 1.3 MB | - |

</details>

### tool_search_log_ignore_case

Find two words in small or capital letters in a log of 59 MB: `connection lost`.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_log_ignore_case-dark.svg">
  <img src="charts/tool_search_log_ignore_case.svg" width="640" alt="Find two words in small or capital letters in a log of 59 MB: `connection lost`: Nozomi 12.5 ms, ripgrep 11.9 ms, grep of macOS 680.6 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'connection lost' log --ignore-case --threads 1` | - |
| grep of macOS | `grep -nH -F -i -e 'connection lost' log` | grep (BSD grep, GNU compatible) 2.6.0-FreeBSD |
| ripgrep | `rg --no-config -nH -j1 -i -e 'connection lost' log` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 12.5 ms | 13.1 ms | - | 4.0 MB | 2.5 MB |
| Nozomi, the same program again | - | 12.4 ms | 13.1 ms | 1.01x (0.96 to 1.02) | 4.0 MB | 2.5 MB |
| ripgrep | real tool | 11.9 ms | 12.0 ms | 1.05x (1.02 to 1.07) | 6.1 MB | - |
| grep of macOS | real tool | 680.6 ms | 685.7 ms | 0.02x (0.02 to 0.02) | 1.3 MB | - |

</details>

### tool_search_log_pattern

Find a pattern with a fixed part in a log of 59 MB: `ERROR .* timeout`.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_log_pattern-dark.svg">
  <img src="charts/tool_search_log_pattern.svg" width="640" alt="Find a pattern with a fixed part in a log of 59 MB: `ERROR .* timeout`: Nozomi 9.51 ms, ripgrep 9.09 ms, grep of macOS 111.3 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'ERROR .* timeout' log --threads 1` | - |
| grep of macOS | `grep -nH -E -e 'ERROR .* timeout' log` | grep (BSD grep, GNU compatible) 2.6.0-FreeBSD |
| ripgrep | `rg --no-config -nH -j1 -e 'ERROR .* timeout' log` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 9.51 ms | 9.77 ms | - | 3.8 MB | 2.5 MB |
| Nozomi, the same program again | - | 9.55 ms | 9.95 ms | 1.00x (0.99 to 1.00) | 3.8 MB | 2.5 MB |
| ripgrep | real tool | 9.09 ms | 9.28 ms | 1.05x (1.04 to 1.06) | 6.1 MB | - |
| grep of macOS | real tool | 111.3 ms | 112.9 ms | 0.09x (0.08 to 0.09) | 1.3 MB | - |

</details>

### tool_search_log_rare

Find a rare word in a log of 59 MB: `deadlock`.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_search_log_rare-dark.svg">
  <img src="charts/tool_search_log_rare.svg" width="640" alt="Find a rare word in a log of 59 MB: `deadlock`: Nozomi 7.93 ms, ripgrep 7.61 ms, grep of macOS 165.8 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [search](../comparisons/search/main.nz), with 115 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `search 'deadlock' log --threads 1` | - |
| grep of macOS | `grep -nH -F -e 'deadlock' log` | grep (BSD grep, GNU compatible) 2.6.0-FreeBSD |
| ripgrep | `rg --no-config -nH -j1 -e 'deadlock' log` | ripgrep 16.0.0 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 7.93 ms | 8.51 ms | - | 2.8 MB | 2.5 MB |
| Nozomi, the same program again | - | 7.91 ms | 8.11 ms | 1.00x (0.99 to 1.02) | 2.8 MB | 2.5 MB |
| ripgrep | real tool | 7.61 ms | 7.65 ms | 1.04x (1.04 to 1.06) | 5.6 MB | - |
| grep of macOS | real tool | 165.8 ms | 167.0 ms | 0.05x (0.05 to 0.05) | 1.3 MB | - |

</details>

### tool_sort_in_order

Sort a log of 42 MB that is in order already.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_sort_in_order-dark.svg">
  <img src="charts/tool_sort_in_order.svg" width="640" alt="Sort a log of 42 MB that is in order already: Nozomi 19.8 ms, GNU sort 37.3 ms, sort of macOS 61.7 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [sort_lines](../comparisons/tools/sort_lines.nz), with 53 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `sort_lines server.log` | - |
| sort of macOS | `sort --parallel=1 server.log` | 2.3-Apple (201) |
| GNU sort | `gsort --parallel=1 server.log` | sort (GNU coreutils) 9.13 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 19.8 ms | 20.2 ms | - | 97.5 MB | 697 KB |
| Nozomi, the same program again | - | 19.8 ms | 20.2 ms | 1.00x (1.00 to 1.01) | 97.5 MB | 697 KB |
| GNU sort | real tool | 37.3 ms | 38.7 ms | 0.53x (0.53 to 0.53) | 63.8 MB | - |
| sort of macOS | real tool | 61.7 ms | 64.5 ms | 0.32x (0.32 to 0.32) | 70.6 MB | - |

</details>

### tool_sort_in_order_threads

Sort a log of 42 MB that is in order already. The program in Nozomi has only one thread here too.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_sort_in_order_threads-dark.svg">
  <img src="charts/tool_sort_in_order_threads.svg" width="640" alt="Sort a log of 42 MB that is in order already: Nozomi 19.8 ms, GNU sort 29.0 ms, sort of macOS 62.0 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [sort_lines](../comparisons/tools/sort_lines.nz), with 53 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `sort_lines server.log` | - |
| sort of macOS | `sort server.log` | 2.3-Apple (201) |
| GNU sort | `gsort server.log` | sort (GNU coreutils) 9.13 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 19.8 ms | 20.2 ms | - | 97.5 MB | 697 KB |
| Nozomi, the same program again | - | 19.9 ms | 20.2 ms | 1.00x (0.99 to 1.00) | 97.5 MB | 697 KB |
| GNU sort | real tool | 29.0 ms | 29.8 ms | 0.68x (0.68 to 0.69) | 84.1 MB | - |
| sort of macOS | real tool | 62.0 ms | 65.1 ms | 0.32x (0.32 to 0.32) | 70.6 MB | - |

</details>

### tool_sort_numbers

Sort two million numbers.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_sort_numbers-dark.svg">
  <img src="charts/tool_sort_numbers.svg" width="640" alt="Sort two million numbers: Nozomi 336.8 ms, GNU sort 731.0 ms, sort of macOS 1096.6 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [sort_lines](../comparisons/tools/sort_lines.nz), with 53 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `sort_lines --numeric numbers.txt` | - |
| sort of macOS | `sort --parallel=1 -n numbers.txt` | 2.3-Apple (201) |
| GNU sort | `gsort --parallel=1 -n numbers.txt` | sort (GNU coreutils) 9.13 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 336.8 ms | 338.4 ms | - | 299.5 MB | 697 KB |
| Nozomi, the same program again | - | 336.6 ms | 337.9 ms | 1.00x (1.00 to 1.00) | 301.6 MB | 697 KB |
| GNU sort | real tool | 731.0 ms | 744.7 ms | 0.46x (0.46 to 0.46) | 117.9 MB | - |
| sort of macOS | real tool | 1096.6 ms | 1102.9 ms | 0.31x (0.31 to 0.31) | 195.9 MB | - |

</details>

### tool_sort_numbers_threads

Sort two million numbers. The program in Nozomi has only one thread here too.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_sort_numbers_threads-dark.svg">
  <img src="charts/tool_sort_numbers_threads.svg" width="640" alt="Sort two million numbers: Nozomi 338.1 ms, GNU sort 208.7 ms, sort of macOS 1100.0 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [sort_lines](../comparisons/tools/sort_lines.nz), with 53 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `sort_lines --numeric numbers.txt` | - |
| sort of macOS | `sort -n numbers.txt` | 2.3-Apple (201) |
| GNU sort | `gsort -n numbers.txt` | sort (GNU coreutils) 9.13 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 338.1 ms | 339.8 ms | - | 300.5 MB | 697 KB |
| Nozomi, the same program again | - | 339.8 ms | 342.1 ms | 1.00x (0.99 to 1.00) | 301.7 MB | 697 KB |
| GNU sort | real tool | 208.7 ms | 217.7 ms | 1.62x (1.59 to 1.64) | 278.1 MB | - |
| sort of macOS | real tool | 1100.0 ms | 1106.9 ms | 0.31x (0.31 to 0.31) | 195.9 MB | - |

</details>

### tool_sort_text

Sort the 700,000 lines of a text.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_sort_text-dark.svg">
  <img src="charts/tool_sort_text.svg" width="640" alt="Sort the 700,000 lines of a text: Nozomi 85.6 ms, sort of macOS 183.2 ms, GNU sort 224.7 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [sort_lines](../comparisons/tools/sort_lines.nz), with 53 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `sort_lines text.txt` | - |
| sort of macOS | `sort --parallel=1 text.txt` | 2.3-Apple (201) |
| GNU sort | `gsort --parallel=1 text.txt` | sort (GNU coreutils) 9.13 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 85.6 ms | 86.4 ms | - | 96.9 MB | 697 KB |
| Nozomi, the same program again | - | 85.6 ms | 86.4 ms | 1.00x (0.99 to 1.00) | 99.1 MB | 697 KB |
| sort of macOS | real tool | 183.2 ms | 184.3 ms | 0.47x (0.47 to 0.47) | 80.4 MB | - |
| GNU sort | real tool | 224.7 ms | 227.3 ms | 0.38x (0.38 to 0.40) | 76.4 MB | - |

</details>

### tool_sort_text_threads

Sort the 700,000 lines of a text. The program in Nozomi has only one thread here too.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tool_sort_text_threads-dark.svg">
  <img src="charts/tool_sort_text_threads.svg" width="640" alt="Sort the 700,000 lines of a text: Nozomi 86.0 ms, GNU sort 89.5 ms, sort of macOS 184.0 ms">
</picture>

<details><summary>All the numbers</summary>

The program in Nozomi is [sort_lines](../comparisons/tools/sort_lines.nz), with 53 lines.

| Program | Command | Version |
| --- | --- | --- |
| Nozomi | `sort_lines text.txt` | - |
| sort of macOS | `sort text.txt` | 2.3-Apple (201) |
| GNU sort | `gsort text.txt` | sort (GNU coreutils) 9.13 |

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 86.0 ms | 87.2 ms | - | 96.9 MB | 697 KB |
| Nozomi, the same program again | - | 86.3 ms | 87.5 ms | 1.00x (0.99 to 1.00) | 96.9 MB | 697 KB |
| GNU sort | real tool | 89.5 ms | 91.1 ms | 0.96x (0.96 to 0.96) | 132.5 MB | - |
| sort of macOS | real tool | 184.0 ms | 192.5 ms | 0.47x (0.46 to 0.47) | 80.4 MB | - |

</details>

## JSON

| Program | Nozomi | Plain Rust | Tuned Rust | C++ | Go | Python | Nozomi / plain Rust | Nozomi / tuned Rust | What makes the difference |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`json_canada`](#json_canada) | 100.7 ms | - |  | - | 494.5 ms | 1011.4 ms | - |  | Rust and C++ come without JSON, so only their libraries are here. |
| [`json_citm`](#json_citm) | 87.8 ms | - |  | - | 482.1 ms | 409.7 ms | - |  | Rust and C++ come without JSON, so only their libraries are here. |
| [`json_filter`](#json_filter) | 13.2 ms | - |  | - | 27.2 ms | 70.3 ms | - |  | Rust and C++ come without JSON, so only their libraries are here. |
| [`json_gsoc`](#json_gsoc) | 119.3 ms | - |  | - | 574.3 ms | 683.9 ms | - |  | Rust and C++ come without JSON, so only their libraries are here. |
| [`json_twitter`](#json_twitter) | 153.3 ms | - |  | - | 827.2 ms | 580.8 ms | - |  | Rust and C++ come without JSON, so only their libraries are here. |

### json_canada

Read and write a map with 111,000 decimals (`canada.json`).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/json_canada-dark.svg">
  <img src="charts/json_canada.svg" width="640" alt="Read and write a map with 111,000 decimals (`canada.json`): Nozomi 100.7 ms, Go 494.5 ms, Python 1011.4 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 100.7 ms | 101.9 ms | - | 25.3 MB | 722 KB |
| Nozomi, the same program again | - | 100.9 ms | 101.3 ms | 1.00x (0.99 to 1.00) | 33.8 MB | 722 KB |
| Nozomi, tuned for this processor | - | 101.5 ms | 102.2 ms | 0.99x (0.99 to 1.00) | 25.3 MB | 604 KB |
| Go | same steps | 494.5 ms | 502.7 ms | 0.20x (0.20 to 0.20) | 44.8 MB | 3.8 MB |
| Python | same steps | 1011.4 ms | 1015.8 ms | 0.10x (0.10 to 0.10) | 47.5 MB | - |

</details>

### json_citm

Read and write a list of concerts with many small objects (`citm_catalog.json`).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/json_citm-dark.svg">
  <img src="charts/json_citm.svg" width="640" alt="Read and write a list of concerts with many small objects (`citm_catalog.json`): Nozomi 87.8 ms, Python 409.7 ms, Go 482.1 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 87.8 ms | 88.6 ms | - | 14.4 MB | 722 KB |
| Nozomi, the same program again | - | 88.1 ms | 89.0 ms | 1.00x (0.99 to 1.00) | 17.2 MB | 722 KB |
| Nozomi, tuned for this processor | - | 89.1 ms | 91.7 ms | 0.99x (0.98 to 0.99) | 14.4 MB | 604 KB |
| Python | same steps | 409.7 ms | 414.0 ms | 0.21x (0.21 to 0.22) | 32.9 MB | - |
| Go | same steps | 482.1 ms | 487.5 ms | 0.18x (0.18 to 0.18) | 26.7 MB | 3.8 MB |

</details>

### json_filter

Find the slow requests in a file with JSON on each line. Go and Python come with JSON. Rust and C++ don't, so they aren't here. Go reads only the four fields that count. Nozomi and Python read all of them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/json_filter-dark.svg">
  <img src="charts/json_filter.svg" width="640" alt="Find the slow requests in a file with JSON on each line: Nozomi 13.2 ms, Go 27.2 ms, Python 70.3 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 13.2 ms | 13.4 ms | - | 7.9 MB | 681 KB |
| Nozomi, the same program again | - | 13.2 ms | 13.5 ms | 1.00x (0.99 to 1.00) | 7.9 MB | 681 KB |
| Nozomi, tuned for this processor | - | 13.0 ms | 13.3 ms | 1.01x (1.00 to 1.02) | 7.9 MB | 581 KB |
| Go | own style | 27.2 ms | 27.5 ms | 0.48x (0.48 to 0.49) | 18.3 MB | 3.8 MB |
| Python | own style | 70.3 ms | 71.0 ms | 0.19x (0.19 to 0.19) | 34.8 MB | - |

</details>

### json_gsoc

Read and write long texts (`gsoc-2018.json`).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/json_gsoc-dark.svg">
  <img src="charts/json_gsoc.svg" width="640" alt="Read and write long texts (`gsoc-2018.json`): Nozomi 119.3 ms, Go 574.3 ms, Python 683.9 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 119.3 ms | 120.4 ms | - | 31.6 MB | 722 KB |
| Nozomi, the same program again | - | 119.6 ms | 120.7 ms | 1.00x (0.99 to 1.00) | 31.6 MB | 722 KB |
| Nozomi, tuned for this processor | - | 123.7 ms | 124.3 ms | 0.96x (0.96 to 0.97) | 33.8 MB | 604 KB |
| Go | same steps | 574.3 ms | 580.3 ms | 0.21x (0.21 to 0.21) | 53.8 MB | 3.8 MB |
| Python | same steps | 683.9 ms | 687.9 ms | 0.17x (0.17 to 0.18) | 187.6 MB | - |

</details>

### json_twitter

Read and write 100 tweets, many in Japanese (`twitter.json`).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/json_twitter-dark.svg">
  <img src="charts/json_twitter.svg" width="640" alt="Read and write 100 tweets, many in Japanese (`twitter.json`): Nozomi 153.3 ms, Python 580.8 ms, Go 827.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 153.3 ms | 155.4 ms | - | 9.6 MB | 722 KB |
| Nozomi, the same program again | - | 153.4 ms | 154.9 ms | 1.00x (0.99 to 1.00) | 9.6 MB | 722 KB |
| Nozomi, tuned for this processor | - | 157.6 ms | 158.8 ms | 0.97x (0.97 to 0.98) | 7.8 MB | 604 KB |
| Python | same steps | 580.8 ms | 585.7 ms | 0.26x (0.26 to 0.27) | 37.7 MB | - |
| Go | same steps | 827.2 ms | 832.5 ms | 0.19x (0.18 to 0.19) | 18.5 MB | 3.8 MB |

</details>

## Words

| Program | Nozomi | Plain Rust | Tuned Rust | C++ | Go | Python | Nozomi / plain Rust | Nozomi / tuned Rust | What makes the difference |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`word_freq`](#word_freq) | 18.7 ms | 30.0 ms |  | 39.2 ms | 51.4 ms | 119.9 ms | 0.63x (0.62 to 0.64) |  | The hash, as in the maps. The file has only ASCII, and a tuned program may know that. Nozomi and plain Rust don't. |
| [`wordcount`](#wordcount) | 22.8 ms | 61.1 ms |  | - | - | - | 0.37x (0.37 to 0.38) |  | The hash: plain Rust has SipHash, which is slow for short keys. `hashbrown` and Nozomi have a faster one that protects less against an attack. |

### word_freq

Find the 20 most common words of a file. All read the file, make it lower case, count, and print the first 20. Words that are equally common are in the order of the alphabet. C++ only makes the letters from A to Z lower case, which is all that the file has.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/word_freq-dark.svg">
  <img src="charts/word_freq.svg" width="640" alt="Find the 20 most common words of a file: Nozomi 18.7 ms, Rust 30.0 ms, Go 51.4 ms, Python 119.9 ms, C++ 39.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 18.7 ms | 18.9 ms | - | 26.0 MB | 674 KB |
| Nozomi, the same program again | - | 18.6 ms | 19.2 ms | 1.01x (1.00 to 1.01) | 26.0 MB | 674 KB |
| Nozomi, tuned for this processor | - | 19.7 ms | 19.9 ms | 0.95x (0.94 to 0.96) | 25.9 MB | 568 KB |
| Rust (LTO) | own style | 30.0 ms | 30.6 ms | 0.63x (0.62 to 0.64) | 25.6 MB | 433 KB |
| Rust | own style | 32.7 ms | 33.0 ms | 0.57x (0.57 to 0.58) | 25.7 MB | 515 KB |
| Go | own style | 51.4 ms | 52.0 ms | 0.36x (0.36 to 0.37) | 53.9 MB | 2.5 MB |
| Python | own style | 119.9 ms | 121.0 ms | 0.16x (0.15 to 0.16) | 131.3 MB | - |
| C++ | without checks | 39.2 ms | 39.5 ms | 0.48x (0.47 to 0.48) | 14.6 MB | 39 KB |

</details>

### wordcount

Count the words of a text.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/wordcount-dark.svg">
  <img src="charts/wordcount.svg" width="640" alt="Count the words of a text: Nozomi 22.8 ms, Rust 61.1 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 22.8 ms | 23.2 ms | - | 4.5 MB | 578 KB |
| Nozomi, the same program again | - | 22.6 ms | 23.1 ms | 1.01x (1.00 to 1.02) | 4.5 MB | 578 KB |
| Nozomi, tuned for this processor | - | 23.0 ms | 23.3 ms | 0.99x (0.98 to 1.00) | 4.4 MB | 488 KB |
| Rust (LTO) | same steps | 61.1 ms | 63.3 ms | 0.37x (0.37 to 0.38) | 4.7 MB | 411 KB |
| Rust | same steps | 69.7 ms | 72.3 ms | 0.33x (0.32 to 0.33) | 4.8 MB | 491 KB |

</details>

## Server

| Program | Nozomi | Plain Rust | Tuned Rust | C++ | Go | Python | Nozomi / plain Rust | Nozomi / tuned Rust | What makes the difference |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`http_echo`](#http_echo) | 188.8 ms | 158.1 ms |  | 155.8 ms | 208.2 ms | 360.2 ms | 1.19x (1.18 to 1.20) |  | Light tasks: Nozomi has them. Rust comes without, so plain Rust has a thread for each connection, and tuned Rust has `tokio`. |

### http_echo

Answer HTTP requests on all processors. The server and its clients are in one program, and understand only as much HTTP as this test needs. All have the same connections and requests. Nozomi and Go have light tasks on all processors. Rust and C++ come without them, so they have a thread for each connection. Python has tasks on one processor.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/http_echo-dark.svg">
  <img src="charts/http_echo.svg" width="640" alt="Answer HTTP requests on all processors: Nozomi 188.8 ms, Rust 158.1 ms, Go 208.2 ms, Python 360.2 ms, C++ 155.8 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 188.8 ms | 190.5 ms | - | 4.1 MB | 736 KB |
| Nozomi, the same program again | - | 189.0 ms | 191.6 ms | 1.00x (0.99 to 1.00) | 4.1 MB | 736 KB |
| Nozomi, tuned for this processor | - | 188.8 ms | 190.5 ms | 1.00x (0.99 to 1.01) | 4.0 MB | 599 KB |
| Rust (LTO) | own style | 158.1 ms | 161.4 ms | 1.19x (1.18 to 1.20) | 4.1 MB | 457 KB |
| Rust | own style | 158.3 ms | 162.8 ms | 1.19x (1.18 to 1.20) | 4.3 MB | 544 KB |
| Go | own style | 208.2 ms | 209.3 ms | 0.91x (0.90 to 0.91) | 9.7 MB | 3.4 MB |
| Python | own style | 360.2 ms | 363.8 ms | 0.52x (0.52 to 0.53) | 24.9 MB | - |
| C++ | without checks | 155.8 ms | 157.8 ms | 1.21x (1.20 to 1.22) | 4.0 MB | 40 KB |

</details>

## Numbers

| Program | Nozomi | Plain Rust | Tuned Rust | C++ | Go | Python | Nozomi / plain Rust | Nozomi / tuned Rust | What makes the difference |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`binary_hash`](#binary_hash) | 200.2 ms | 192.9 ms | - | 197.2 ms | 203.7 ms | 10047.8 ms | 1.04x (1.03 to 1.04) | - | No tuned Rust: all work out the checksums by hand. A crate such as `sha2` uses instructions that the processor has for it, and would be another race. |
| [`csv_stats`](#csv_stats) | 12.4 ms | 17.3 ms |  | 20.9 ms | 33.3 ms | 189.7 ms | 0.71x (0.71 to 0.72) |  | The hash: plain Rust has SipHash, which is slow for short keys. `hashbrown` and Nozomi have a faster one that protects less against an attack. |
| [`dot`](#dot) | 15.6 ms | 15.3 ms | - | - | - | - | 1.01x (1.01 to 1.02) | - | No tuned Rust: it is a plain loop, and nothing that Rust comes with plays a part. |
| [`fannkuch`](#fannkuch) | 118.1 ms | 174.8 ms |  | - | - | - | 0.68x (0.67 to 0.68) |  | A copy of a short list in each round: plain Rust asks the system for its memory, Nozomi uses a small piece again, and the tuned one copies into the same list. |
| [`format`](#format) | 263.5 ms | 379.5 ms |  | - | - | - | 0.69x (0.69 to 0.70) |  | Numbers in a text: `itoa` and Nozomi write the digits directly, and plain Rust has `format!`, which can do more and is slower. |
| [`formula`](#formula) | 101.5 ms | 102.3 ms | - | - | - | - | 0.99x (0.96 to 1.04) | - | No tuned Rust: it is a plain loop, and nothing that Rust comes with plays a part. |
| [`life`](#life) | 18.3 ms | 17.6 ms | - | - | - | - | 1.04x (1.02 to 1.05) | - | No tuned Rust: it is a plain loop, and nothing that Rust comes with plays a part. |
| [`mandelbrot`](#mandelbrot) | 14.1 ms | 13.5 ms | - | 13.8 ms | 38.3 ms | 1597.2 ms | 1.04x (1.04 to 1.05) | - | No tuned Rust: it is a plain loop, and nothing that Rust comes with plays a part. |
| [`matrix`](#matrix) | 64.2 ms | 64.5 ms | - | - | - | - | 1.00x (0.99 to 1.00) | - | No tuned Rust: it is a plain loop, and nothing that Rust comes with plays a part. |
| [`nbody`](#nbody) | 24.7 ms | 24.5 ms | - | - | - | - | 1.01x (1.00 to 1.01) | - | No tuned Rust: it is a plain loop, and nothing that Rust comes with plays a part. |
| [`parts`](#parts) | 24.4 ms | 24.0 ms | - | - | - | - | 1.02x (1.00 to 1.03) | - | No tuned Rust: it is a plain loop, and nothing that Rust comes with plays a part. |
| [`read_floats`](#read_floats) | 17.5 ms | 20.1 ms |  | 30.4 ms | 45.6 ms | 256.0 ms | 0.87x (0.86 to 0.88) |  | Plain Rust first makes sure that the file is UTF-8, and the tuned one only reads numbers. |
| [`sieve`](#sieve) | 54.5 ms | 54.5 ms | - | - | - | - | 1.00x (1.00 to 1.00) | - | No tuned Rust: it is a plain loop, and nothing that Rust comes with plays a part. |
| [`spectral_norm`](#spectral_norm) | 24.6 ms | 23.3 ms | - | 23.0 ms | 22.7 ms | 2908.0 ms | 1.05x (1.04 to 1.07) | - | No tuned Rust: it is a plain loop, and nothing that Rust comes with plays a part. |
| [`write_floats`](#write_floats) | 27.4 ms | 45.7 ms |  | 33.8 ms | 42.4 ms | 524.6 ms | 0.60x (0.60 to 0.60) |  | The digits of a decimal: `zmij` and Nozomi find the shortest text faster than plain Rust. |

### binary_hash

Work out checksums of a file, and make it smaller. Nozomi checks every sum for overflow. Rust, C++ and Go don't.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/binary_hash-dark.svg">
  <img src="charts/binary_hash.svg" width="640" alt="Work out checksums of a file, and make it smaller: Nozomi 200.2 ms, Rust 192.9 ms, Go 203.7 ms, Python 10047.8 ms, C++ 197.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 200.2 ms | 206.7 ms | - | 32.6 MB | 603 KB |
| Nozomi, the same program again | - | 199.2 ms | 204.2 ms | 1.00x (0.99 to 1.01) | 32.6 MB | 603 KB |
| Nozomi, tuned for this processor | - | 200.6 ms | 204.7 ms | 1.00x (0.99 to 1.01) | 32.6 MB | 506 KB |
| Nozomi, without overflow checks | - | 197.3 ms | 205.2 ms | 1.01x (1.01 to 1.02) | 32.6 MB | 603 KB |
| Rust (LTO) | same steps | 192.9 ms | 199.6 ms | 1.04x (1.03 to 1.04) | 32.4 MB | 410 KB |
| Rust | same steps | 193.7 ms | 199.6 ms | 1.03x (1.03 to 1.04) | 32.5 MB | 491 KB |
| Go | same steps | 203.7 ms | 212.0 ms | 0.98x (0.98 to 0.99) | 68.2 MB | 2.4 MB |
| Python | same steps | 10047.8 ms | 11287.5 ms | 0.02x (0.02 to 0.02) | 44.6 MB | - |
| C++ | without checks | 197.2 ms | 202.7 ms | 1.01x (1.01 to 1.02) | 47.0 MB | 37 KB |

</details>

### csv_stats

Add up the sales in a CSV file. All read the same file, and add up whole cents for each region and category.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/csv_stats-dark.svg">
  <img src="charts/csv_stats.svg" width="640" alt="Add up the sales in a CSV file: Nozomi 12.4 ms, Rust 17.3 ms, Go 33.3 ms, Python 189.7 ms, C++ 20.9 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 12.4 ms | 12.7 ms | - | 12.4 MB | 670 KB |
| Nozomi, the same program again | - | 12.4 ms | 12.7 ms | 1.00x (0.99 to 1.01) | 12.4 MB | 670 KB |
| Nozomi, tuned for this processor | - | 12.2 ms | 12.3 ms | 1.02x (1.01 to 1.02) | 12.3 MB | 549 KB |
| Rust (LTO) | own style | 17.3 ms | 17.7 ms | 0.71x (0.71 to 0.72) | 12.0 MB | 433 KB |
| Rust | own style | 21.2 ms | 21.6 ms | 0.58x (0.58 to 0.59) | 12.1 MB | 514 KB |
| Go | own style | 33.3 ms | 33.9 ms | 0.37x (0.37 to 0.37) | 27.0 MB | 2.5 MB |
| Python | own style | 189.7 ms | 193.1 ms | 0.07x (0.06 to 0.07) | 59.9 MB | - |
| C++ | without checks | 20.9 ms | 21.1 ms | 0.59x (0.59 to 0.60) | 11.9 MB | 40 KB |

</details>

### dot

Multiply two lists of decimals, sixteen at a time.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/dot-dark.svg">
  <img src="charts/dot.svg" width="640" alt="Multiply two lists of decimals, sixteen at a time: Nozomi 15.6 ms, Rust 15.3 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 15.6 ms | 15.8 ms | - | 2.4 MB | 576 KB |
| Nozomi, the same program again | - | 15.6 ms | 15.8 ms | 1.00x (0.99 to 1.01) | 2.4 MB | 576 KB |
| Nozomi, tuned for this processor | - | 15.7 ms | 15.8 ms | 0.99x (0.99 to 1.01) | 2.3 MB | 487 KB |
| Rust (LTO) | same steps | 15.3 ms | 15.7 ms | 1.01x (1.01 to 1.02) | 2.1 MB | 429 KB |
| Rust | same steps | 15.4 ms | 15.7 ms | 1.01x (1.01 to 1.02) | 2.2 MB | 492 KB |

</details>

### fannkuch

Flip cards in every order of ten.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/fannkuch-dark.svg">
  <img src="charts/fannkuch.svg" width="640" alt="Flip cards in every order of ten: Nozomi 118.1 ms, Rust 174.8 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 118.1 ms | 119.0 ms | - | 2.4 MB | 559 KB |
| Nozomi, the same program again | - | 118.2 ms | 119.6 ms | 1.00x (0.99 to 1.00) | 2.4 MB | 559 KB |
| Nozomi, tuned for this processor | - | 119.0 ms | 120.0 ms | 0.99x (0.99 to 1.00) | 2.3 MB | 485 KB |
| Rust (LTO) | same steps | 174.8 ms | 177.7 ms | 0.68x (0.67 to 0.68) | 1.9 MB | 409 KB |
| Rust | same steps | 178.3 ms | 181.0 ms | 0.66x (0.66 to 0.67) | 2.0 MB | 471 KB |

</details>

### format

Turn numbers into text and back.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/format-dark.svg">
  <img src="charts/format.svg" width="640" alt="Turn numbers into text and back: Nozomi 263.5 ms, Rust 379.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 263.5 ms | 265.2 ms | - | 2.4 MB | 597 KB |
| Nozomi, the same program again | - | 263.5 ms | 265.8 ms | 1.00x (1.00 to 1.00) | 2.4 MB | 597 KB |
| Nozomi, tuned for this processor | - | 251.0 ms | 253.2 ms | 1.05x (1.04 to 1.05) | 2.3 MB | 507 KB |
| Rust (LTO) | same steps | 379.5 ms | 384.8 ms | 0.69x (0.69 to 0.70) | 2.0 MB | 430 KB |
| Rust | same steps | 399.5 ms | 402.9 ms | 0.66x (0.66 to 0.66) | 2.1 MB | 510 KB |

</details>

### formula

Work out a formula for many points.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/formula-dark.svg">
  <img src="charts/formula.svg" width="640" alt="Work out a formula for many points: Nozomi 101.5 ms, Rust 102.3 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 101.5 ms | 109.0 ms | - | 2.2 MB | 595 KB |
| Nozomi, the same program again | - | 102.9 ms | 113.2 ms | 0.99x (0.96 to 1.03) | 2.2 MB | 595 KB |
| Nozomi, tuned for this processor | - | 160.9 ms | 162.0 ms | 0.63x (0.62 to 0.65) | 2.1 MB | 507 KB |
| Rust | same steps | 102.3 ms | 107.1 ms | 0.99x (0.96 to 1.04) | 2.1 MB | 492 KB |
| Rust (LTO) | same steps | 154.5 ms | 155.5 ms | 0.66x (0.64 to 0.68) | 2.0 MB | 429 KB |

</details>

### life

Play the Game of Life.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/life-dark.svg">
  <img src="charts/life.svg" width="640" alt="Play the Game of Life: Nozomi 18.3 ms, Rust 17.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 18.3 ms | 19.1 ms | - | 4.6 MB | 557 KB |
| Nozomi, the same program again | - | 18.3 ms | 18.8 ms | 1.00x (0.98 to 1.01) | 4.6 MB | 557 KB |
| Nozomi, tuned for this processor | - | 17.1 ms | 17.8 ms | 1.07x (1.06 to 1.08) | 4.5 MB | 486 KB |
| Rust (LTO) | same steps | 17.6 ms | 18.3 ms | 1.04x (1.02 to 1.05) | 4.4 MB | 409 KB |
| Rust | same steps | 18.7 ms | 19.1 ms | 0.98x (0.97 to 0.99) | 4.5 MB | 471 KB |

</details>

### mandelbrot

Draw the Mandelbrot set, on all processors. From the Benchmarks Game, with a smaller picture. All use every processor. Nozomi, Rust, C++ and Go take eight points at once. Python takes one after the other, which is faster there, and has processes instead of threads, so its memory is that of the first one. Nozomi and Rust say where to multiply and add in one step, C++ and Go do that by themselves, and Python doesn't.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/mandelbrot-dark.svg">
  <img src="charts/mandelbrot.svg" width="640" alt="Draw the Mandelbrot set, on all processors: Nozomi 14.1 ms, Rust 13.5 ms, Go 38.3 ms, Python 1597.2 ms, C++ 13.8 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 14.1 ms | 14.2 ms | - | 8.0 MB | 608 KB |
| Nozomi, the same program again | - | 14.1 ms | 14.2 ms | 1.00x (1.00 to 1.00) | 8.0 MB | 608 KB |
| Nozomi, tuned for this processor | - | 14.1 ms | 14.1 ms | 1.00x (1.00 to 1.00) | 8.0 MB | 513 KB |
| Rust (LTO) | same steps | 13.5 ms | 13.6 ms | 1.04x (1.04 to 1.05) | 4.5 MB | 435 KB |
| Rust | same steps | 13.5 ms | 13.7 ms | 1.04x (1.04 to 1.05) | 4.5 MB | 501 KB |
| Go | same steps | 38.3 ms | 39.1 ms | 0.37x (0.36 to 0.37) | 7.7 MB | 2.4 MB |
| Python | own style | 1597.2 ms | 1641.3 ms | 0.01x (0.01 to 0.01) | 24.6 MB | - |
| C++ | without checks | 13.8 ms | 14.0 ms | 1.02x (1.01 to 1.02) | 4.3 MB | 35 KB |

</details>

### matrix

Multiply two matrices.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/matrix-dark.svg">
  <img src="charts/matrix.svg" width="640" alt="Multiply two matrices: Nozomi 64.2 ms, Rust 64.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 64.2 ms | 64.4 ms | - | 10.5 MB | 596 KB |
| Nozomi, the same program again | - | 64.2 ms | 64.5 ms | 1.00x (1.00 to 1.00) | 10.5 MB | 596 KB |
| Nozomi, tuned for this processor | - | 64.5 ms | 64.8 ms | 1.00x (0.99 to 1.00) | 10.5 MB | 507 KB |
| Rust (LTO) | same steps | 64.5 ms | 65.1 ms | 1.00x (0.99 to 1.00) | 10.4 MB | 429 KB |
| Rust | same steps | 64.6 ms | 65.0 ms | 0.99x (0.99 to 1.00) | 10.5 MB | 509 KB |

</details>

### nbody

Move the planets around the sun.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/nbody-dark.svg">
  <img src="charts/nbody.svg" width="640" alt="Move the planets around the sun: Nozomi 24.7 ms, Rust 24.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 24.7 ms | 25.2 ms | - | 2.1 MB | 595 KB |
| Nozomi, the same program again | - | 24.7 ms | 25.2 ms | 1.00x (0.99 to 1.01) | 2.1 MB | 595 KB |
| Nozomi, tuned for this processor | - | 27.5 ms | 27.8 ms | 0.90x (0.89 to 0.91) | 2.1 MB | 506 KB |
| Rust (LTO) | same steps | 24.5 ms | 25.0 ms | 1.01x (1.00 to 1.01) | 1.9 MB | 429 KB |
| Rust | same steps | 24.9 ms | 25.2 ms | 0.99x (0.98 to 1.01) | 2.0 MB | 509 KB |

</details>

### parts

Find the part of a list with the largest sum.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/parts-dark.svg">
  <img src="charts/parts.svg" width="640" alt="Find the part of a list with the largest sum: Nozomi 24.4 ms, Rust 24.0 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 24.4 ms | 25.2 ms | - | 20.3 MB | 558 KB |
| Nozomi, the same program again | - | 24.4 ms | 24.8 ms | 1.00x (1.00 to 1.01) | 20.3 MB | 558 KB |
| Nozomi, tuned for this processor | - | 24.5 ms | 25.7 ms | 1.00x (0.99 to 1.01) | 20.2 MB | 486 KB |
| Rust (LTO) | same steps | 24.0 ms | 25.4 ms | 1.02x (1.00 to 1.03) | 20.1 MB | 409 KB |
| Rust | same steps | 24.1 ms | 24.8 ms | 1.01x (1.00 to 1.03) | 20.2 MB | 472 KB |

</details>

### read_floats

Read a million decimals. Half of the numbers are places on a map, such as `-122.4194155`, and half have all 17 digits. All keep every number, and then compute one number from all of their bits, so that a single wrong bit shows. C++ finds the end of a line while it reads the number, and the others look for it first. For Python, that check takes about as long as the reading.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/read_floats-dark.svg">
  <img src="charts/read_floats.svg" width="640" alt="Read a million decimals: Nozomi 17.5 ms, Rust 20.1 ms, Go 45.6 ms, Python 256.0 ms, C++ 30.4 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 17.5 ms | 17.8 ms | - | 28.1 MB | 646 KB |
| Nozomi, the same program again | - | 17.5 ms | 17.8 ms | 1.01x (0.99 to 1.01) | 28.1 MB | 646 KB |
| Nozomi, tuned for this processor | - | 16.5 ms | 16.7 ms | 1.06x (1.05 to 1.07) | 28.0 MB | 546 KB |
| Rust (LTO) | same steps | 20.1 ms | 20.6 ms | 0.87x (0.86 to 0.88) | 27.9 MB | 428 KB |
| Rust | same steps | 21.5 ms | 21.8 ms | 0.82x (0.81 to 0.82) | 28.0 MB | 510 KB |
| Go | same steps | 45.6 ms | 46.6 ms | 0.38x (0.38 to 0.39) | 56.4 MB | 2.4 MB |
| Python | same steps | 256.0 ms | 262.6 ms | 0.07x (0.07 to 0.07) | 160.3 MB | - |
| C++ | without checks | 30.4 ms | 30.9 ms | 0.58x (0.57 to 0.58) | 34.1 MB | 37 KB |

</details>

### sieve

Find the primes below 5 million.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sieve-dark.svg">
  <img src="charts/sieve.svg" width="640" alt="Find the primes below 5 million: Nozomi 54.5 ms, Rust 54.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 54.5 ms | 55.5 ms | - | 7.2 MB | 556 KB |
| Nozomi, the same program again | - | 54.5 ms | 54.9 ms | 1.00x (1.00 to 1.00) | 7.2 MB | 556 KB |
| Nozomi, tuned for this processor | - | 54.4 ms | 54.9 ms | 1.00x (1.00 to 1.01) | 7.1 MB | 485 KB |
| Rust | same steps | 54.5 ms | 55.0 ms | 1.00x (1.00 to 1.00) | 7.1 MB | 471 KB |
| Rust (LTO) | same steps | 57.8 ms | 58.1 ms | 0.94x (0.94 to 0.95) | 7.0 MB | 408 KB |

</details>

### spectral_norm

Work with a matrix without an end. From the Benchmarks Game, with a smaller size. All work out each cell of the matrix again when they need it, one after the other, and use one thread.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/spectral_norm-dark.svg">
  <img src="charts/spectral_norm.svg" width="640" alt="Work with a matrix without an end: Nozomi 24.6 ms, Go 22.7 ms, Rust 23.3 ms, Python 2908.0 ms, C++ 23.0 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 24.6 ms | 25.2 ms | - | 2.2 MB | 596 KB |
| Nozomi, the same program again | - | 24.7 ms | 25.4 ms | 1.00x (0.98 to 1.01) | 2.2 MB | 596 KB |
| Nozomi, tuned for this processor | - | 24.9 ms | 25.6 ms | 0.99x (0.97 to 1.01) | 2.2 MB | 507 KB |
| Go | same steps | 22.7 ms | 23.3 ms | 1.08x (1.06 to 1.10) | 5.0 MB | 2.4 MB |
| Rust (LTO) | same steps | 23.3 ms | 23.8 ms | 1.05x (1.04 to 1.07) | 2.0 MB | 429 KB |
| Rust | same steps | 23.7 ms | 24.0 ms | 1.04x (1.02 to 1.05) | 2.1 MB | 492 KB |
| Python | same steps | 2908.0 ms | 2941.5 ms | 0.01x (0.01 to 0.01) | 13.1 MB | - |
| C++ | without checks | 23.0 ms | 23.4 ms | 1.07x (1.05 to 1.09) | 1.9 MB | 35 KB |

</details>

### write_floats

Write a million decimals, each as short as it can be. The same numbers as in `read_floats`. All make them first, and then write the shortest text that reads back the same. For Python, making them takes about a third of the time.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/write_floats-dark.svg">
  <img src="charts/write_floats.svg" width="640" alt="Write a million decimals, each as short as it can be: Nozomi 27.4 ms, Go 42.4 ms, Rust 45.7 ms, Python 524.6 ms, C++ 33.8 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 27.4 ms | 27.6 ms | - | 27.8 MB | 560 KB |
| Nozomi, the same program again | - | 27.4 ms | 28.0 ms | 1.00x (0.99 to 1.00) | 27.8 MB | 560 KB |
| Nozomi, tuned for this processor | - | 26.1 ms | 26.5 ms | 1.05x (1.05 to 1.06) | 27.7 MB | 486 KB |
| Go | same steps | 42.4 ms | 43.1 ms | 0.65x (0.64 to 0.65) | 76.5 MB | 2.1 MB |
| Rust (LTO) | same steps | 45.7 ms | 46.9 ms | 0.60x (0.60 to 0.60) | 27.6 MB | 431 KB |
| Rust | same steps | 50.3 ms | 50.8 ms | 0.55x (0.54 to 0.55) | 27.7 MB | 510 KB |
| Python | same steps | 524.6 ms | 532.1 ms | 0.05x (0.05 to 0.05) | 144.9 MB | - |
| C++ | without checks | 33.8 ms | 34.4 ms | 0.81x (0.81 to 0.82) | 52.7 MB | 36 KB |

</details>

## Text

| Program | Nozomi | Plain Rust | Tuned Rust | C++ | Go | Python | Nozomi / plain Rust | Nozomi / tuned Rust | What makes the difference |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`characters`](#characters) | 14.5 ms | 16.9 ms |  | - | - | - | 0.86x (0.85 to 0.88) |  | Room for the new text: the tuned one makes it once. We don't know yet what else differs. |
| [`fasta`](#fasta) | 80.6 ms | 77.7 ms | - | 81.6 ms | 99.9 ms | 701.3 ms | 1.04x (1.01 to 1.05) | - | No tuned Rust: it is a plain loop, and nothing that Rust comes with plays a part. |
| [`many_texts`](#many_texts) | 15.3 ms | 52.9 ms |  | - | - | - | 0.29x (0.29 to 0.29) |  | The memory: plain Rust asks the system for every text. Nozomi uses small pieces again, and `compact_str` needs none for a short text. |
| [`reverse_complement`](#reverse_complement) | 21.2 ms | 19.0 ms | - | 24.1 ms | 26.0 ms | 83.1 ms | 1.11x (1.11 to 1.12) | - | No tuned Rust: nothing that Rust comes with slows it down, so one would write nearly the same. |
| [`short_texts`](#short_texts) | 36.9 ms | 82.2 ms |  | - | - | - | 0.45x (0.44 to 0.45) |  | The memory: plain Rust asks the system for every text. Nozomi uses small pieces again, and `compact_str` needs none for a short text. |
| [`texts`](#texts) | 14.3 ms | 23.4 ms |  | - | - | - | 0.61x (0.59 to 0.62) |  | Numbers in a text: `itoa` and Nozomi write the digits directly, and plain Rust has `format!`, which can do more and is slower. |

### characters

Walk over the characters of a text and build a new one.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/characters-dark.svg">
  <img src="charts/characters.svg" width="640" alt="Walk over the characters of a text and build a new one: Nozomi 14.5 ms, Rust 16.9 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 14.5 ms | 15.8 ms | - | 3.5 MB | 558 KB |
| Nozomi, the same program again | - | 14.7 ms | 15.5 ms | 0.99x (0.97 to 1.01) | 3.5 MB | 558 KB |
| Nozomi, tuned for this processor | - | 15.3 ms | 15.9 ms | 0.95x (0.94 to 0.98) | 3.5 MB | 485 KB |
| Rust (LTO) | same steps | 16.9 ms | 17.2 ms | 0.86x (0.85 to 0.88) | 3.4 MB | 409 KB |
| Rust | same steps | 17.2 ms | 17.4 ms | 0.85x (0.84 to 0.87) | 3.5 MB | 471 KB |

</details>

### fasta

Make up a DNA, and write its 10 million letters. From the Benchmarks Game, with a smaller size. All work out one random number after the other, find its letter in a list, and write lines of 60 letters.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/fasta-dark.svg">
  <img src="charts/fasta.svg" width="640" alt="Make up a DNA, and write its 10 million letters: Nozomi 80.6 ms, Rust 77.7 ms, Go 99.9 ms, Python 701.3 ms, C++ 81.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 80.6 ms | 81.9 ms | - | 2.3 MB | 559 KB |
| Nozomi, the same program again | - | 80.4 ms | 81.0 ms | 1.00x (1.00 to 1.01) | 2.3 MB | 559 KB |
| Nozomi, tuned for this processor | - | 80.3 ms | 82.0 ms | 1.00x (0.99 to 1.01) | 2.2 MB | 486 KB |
| Rust | same steps | 77.7 ms | 80.0 ms | 1.04x (1.01 to 1.05) | 2.1 MB | 489 KB |
| Rust (LTO) | same steps | 78.4 ms | 80.5 ms | 1.03x (1.02 to 1.04) | 2.0 MB | 409 KB |
| Go | same steps | 99.9 ms | 100.6 ms | 0.81x (0.80 to 0.81) | 4.6 MB | 2.1 MB |
| Python | same steps | 701.3 ms | 707.3 ms | 0.11x (0.11 to 0.12) | 13.0 MB | - |
| C++ | without checks | 81.6 ms | 82.4 ms | 0.99x (0.98 to 1.00) | 1.9 MB | 35 KB |

</details>

### many_texts

Make 2 million short texts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/many_texts-dark.svg">
  <img src="charts/many_texts.svg" width="640" alt="Make 2 million short texts: Nozomi 15.3 ms, Rust 52.9 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 15.3 ms | 15.6 ms | - | 82.5 MB | 557 KB |
| Nozomi, the same program again | - | 15.4 ms | 15.8 ms | 0.99x (0.99 to 1.00) | 82.5 MB | 557 KB |
| Nozomi, tuned for this processor | - | 10.9 ms | 11.2 ms | 1.40x (1.39 to 1.41) | 82.4 MB | 486 KB |
| Rust (LTO) | same steps | 52.9 ms | 56.5 ms | 0.29x (0.29 to 0.29) | 83.8 MB | 409 KB |
| Rust | same steps | 56.7 ms | 58.3 ms | 0.27x (0.27 to 0.27) | 83.9 MB | 472 KB |

</details>

### reverse_complement

Turn a DNA of 25 million letters round. From the Benchmarks Game, with a smaller input. All read the whole file, join the lines of a sequence, and write it backwards with other letters. All use one thread.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/reverse_complement-dark.svg">
  <img src="charts/reverse_complement.svg" width="640" alt="Turn a DNA of 25 million letters round: Nozomi 21.2 ms, Rust 19.0 ms, Go 26.0 ms, Python 83.1 ms, C++ 24.1 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 21.2 ms | 21.7 ms | - | 71.6 MB | 603 KB |
| Nozomi, the same program again | - | 21.1 ms | 21.7 ms | 1.00x (0.99 to 1.01) | 71.6 MB | 603 KB |
| Nozomi, tuned for this processor | - | 20.1 ms | 20.7 ms | 1.05x (1.05 to 1.06) | 71.6 MB | 507 KB |
| Rust (LTO) | same steps | 19.0 ms | 19.2 ms | 1.11x (1.11 to 1.12) | 67.4 MB | 409 KB |
| Rust | same steps | 19.3 ms | 19.7 ms | 1.10x (1.09 to 1.11) | 67.6 MB | 490 KB |
| Go | same steps | 26.0 ms | 26.6 ms | 0.81x (0.81 to 0.83) | 142.6 MB | 2.1 MB |
| Python | same steps | 83.1 ms | 83.9 ms | 0.25x (0.25 to 0.26) | 198.7 MB | - |
| C++ | without checks | 24.1 ms | 24.2 ms | 0.88x (0.87 to 0.88) | 122.6 MB | 37 KB |

</details>

### short_texts

Make, compare, copy and grow texts of a few bytes.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/short_texts-dark.svg">
  <img src="charts/short_texts.svg" width="640" alt="Make, compare, copy and grow texts of a few bytes: Nozomi 36.9 ms, Rust 82.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 36.9 ms | 37.5 ms | - | 122.6 MB | 559 KB |
| Nozomi, the same program again | - | 36.7 ms | 37.3 ms | 1.01x (1.00 to 1.01) | 122.6 MB | 559 KB |
| Nozomi, tuned for this processor | - | 34.4 ms | 35.1 ms | 1.07x (1.06 to 1.08) | 122.5 MB | 485 KB |
| Rust (LTO) | same steps | 82.2 ms | 89.9 ms | 0.45x (0.44 to 0.45) | 123.9 MB | 409 KB |
| Rust | same steps | 87.3 ms | 90.2 ms | 0.42x (0.42 to 0.43) | 124.0 MB | 471 KB |

</details>

### texts

Keep 2 million short texts in one piece of memory.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/texts-dark.svg">
  <img src="charts/texts.svg" width="640" alt="Keep 2 million short texts in one piece of memory: Nozomi 14.3 ms, Rust 23.4 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 14.3 ms | 14.7 ms | - | 23.6 MB | 560 KB |
| Nozomi, the same program again | - | 14.4 ms | 14.8 ms | 0.99x (0.97 to 1.01) | 23.6 MB | 560 KB |
| Nozomi, tuned for this processor | - | 13.5 ms | 14.1 ms | 1.06x (1.04 to 1.07) | 23.5 MB | 486 KB |
| Rust | same steps | 23.4 ms | 24.7 ms | 0.61x (0.59 to 0.62) | 33.8 MB | 472 KB |
| Rust (LTO) | same steps | 23.9 ms | 25.2 ms | 0.60x (0.58 to 0.61) | 33.7 MB | 410 KB |

</details>

## Lists

| Program | Nozomi | Plain Rust | Tuned Rust | C++ | Go | Python | Nozomi / plain Rust | Nozomi / tuned Rust | What makes the difference |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`chains`](#chains) | 16.9 ms | 17.9 ms | - | - | - | - | 0.94x (0.93 to 0.95) | - | No tuned Rust: nothing that Rust comes with slows it down, so one would write nearly the same. |
| [`heap`](#heap) | 78.3 ms | 75.9 ms | - | - | - | - | 1.03x (1.02 to 1.04) | - | No tuned Rust: nothing that Rust comes with slows it down, so one would write nearly the same. |
| [`heap_text`](#heap_text) | 101.4 ms | 106.8 ms |  | - | - | - | 0.95x (0.94 to 0.95) |  | The memory: plain Rust asks the system for every text. Nozomi uses small pieces again, and `compact_str` needs none for a short text. |
| [`list`](#list) | 26.0 ms | - | - | 33.2 ms | - | - | - | - | No tuned Rust: there is no plain Rust to tune. |
| [`sort`](#sort) | 29.0 ms | 39.7 ms |  | - | - | - | 0.73x (0.73 to 0.74) |  | The memory: plain Rust asks the system for every small piece. Nozomi uses them again, and so does `mimalloc`. |
| [`sort_numbers`](#sort_numbers) | 109.1 ms | 109.8 ms | - | - | - | - | 0.99x (0.99 to 1.00) | - | No tuned Rust: plain Rust has `sort_unstable`, and a tuned program would too. |
| [`sort_texts`](#sort_texts) | 27.5 ms | 41.0 ms |  | - | - | - | 0.67x (0.67 to 0.68) |  | The memory: plain Rust asks the system for every small piece. Nozomi uses them again, and so does `mimalloc`. |
| [`vector_push`](#vector_push) | 32.0 ms | 127.8 ms |  | - | - | - | 0.25x (0.25 to 0.25) |  | Room for a list: Nozomi makes it before the loop, and keeps the memory for the next list. In Rust you write that yourself, as the tuned one does. |
| [`vectors`](#vectors) | 35.9 ms | 111.8 ms |  | - | - | - | 0.32x (0.31 to 0.33) |  | Room for a list: Nozomi makes it before the loop, and keeps the memory for the next list. In Rust you write that yourself, as the tuned one does. |

### chains

Filter and change lists in several steps.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/chains-dark.svg">
  <img src="charts/chains.svg" width="640" alt="Filter and change lists in several steps: Nozomi 16.9 ms, Rust 17.9 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 16.9 ms | 17.3 ms | - | 14.1 MB | 559 KB |
| Nozomi, the same program again | - | 16.7 ms | 16.9 ms | 1.01x (1.00 to 1.02) | 14.1 MB | 559 KB |
| Nozomi, tuned for this processor | - | 19.6 ms | 19.8 ms | 0.86x (0.85 to 0.87) | 14.1 MB | 486 KB |
| Rust (LTO) | same steps | 17.9 ms | 18.1 ms | 0.94x (0.93 to 0.95) | 14.0 MB | 409 KB |
| Rust | same steps | 18.1 ms | 18.6 ms | 0.93x (0.92 to 0.94) | 14.1 MB | 472 KB |

</details>

### heap

Always take the largest of many numbers.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/heap-dark.svg">
  <img src="charts/heap.svg" width="640" alt="Always take the largest of many numbers: Nozomi 78.3 ms, Rust 75.9 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 78.3 ms | 78.9 ms | - | 5.6 MB | 555 KB |
| Nozomi, the same program again | - | 78.2 ms | 79.1 ms | 1.00x (0.99 to 1.01) | 3.9 MB | 555 KB |
| Nozomi, tuned for this processor | - | 78.8 ms | 79.3 ms | 0.99x (0.99 to 1.00) | 3.8 MB | 485 KB |
| Rust | same steps | 75.9 ms | 76.4 ms | 1.03x (1.02 to 1.04) | 3.8 MB | 471 KB |
| Rust (LTO) | same steps | 76.2 ms | 76.5 ms | 1.03x (1.02 to 1.03) | 3.7 MB | 409 KB |

</details>

### heap_text

Always take the last of many texts, by the alphabet.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/heap_text-dark.svg">
  <img src="charts/heap_text.svg" width="640" alt="Always take the last of many texts, by the alphabet: Nozomi 101.4 ms, Rust 106.8 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 101.4 ms | 101.8 ms | - | 6.7 MB | 556 KB |
| Nozomi, the same program again | - | 101.5 ms | 102.0 ms | 1.00x (1.00 to 1.00) | 6.7 MB | 556 KB |
| Nozomi, tuned for this processor | - | 101.6 ms | 102.2 ms | 1.00x (1.00 to 1.00) | 7.8 MB | 485 KB |
| Rust (LTO) | same steps | 106.8 ms | 107.9 ms | 0.95x (0.94 to 0.95) | 4.9 MB | 409 KB |
| Rust | same steps | 109.6 ms | 111.2 ms | 0.92x (0.92 to 0.93) | 5.0 MB | 472 KB |

</details>

### list

Add and remove in the middle of a linked list.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/list-dark.svg">
  <img src="charts/list.svg" width="640" alt="Add and remove in the middle of a linked list: Nozomi 26.0 ms, C++ 33.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 26.0 ms | 26.5 ms | - | 36.3 MB | 557 KB |
| Nozomi, the same program again | - | 26.1 ms | 26.5 ms | 1.00x (0.99 to 1.00) | 36.3 MB | 557 KB |
| Nozomi, tuned for this processor | - | 26.5 ms | 26.9 ms | 0.98x (0.98 to 0.99) | 36.2 MB | 485 KB |
| C++ | without checks | 33.2 ms | 35.0 ms | 0.78x (0.77 to 0.79) | 40.1 MB | 34 KB |

</details>

### sort

Sort a million numbers, then 200,000 texts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sort-dark.svg">
  <img src="charts/sort.svg" width="640" alt="Sort a million numbers, then 200,000 texts: Nozomi 29.0 ms, Rust 39.7 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 29.0 ms | 29.4 ms | - | 23.7 MB | 621 KB |
| Nozomi, the same program again | - | 29.0 ms | 29.2 ms | 1.00x (1.00 to 1.01) | 23.7 MB | 621 KB |
| Nozomi, tuned for this processor | - | 28.1 ms | 28.5 ms | 1.03x (1.03 to 1.04) | 23.6 MB | 489 KB |
| Rust (LTO) | same steps | 39.7 ms | 40.4 ms | 0.73x (0.73 to 0.74) | 31.2 MB | 412 KB |
| Rust | same steps | 40.3 ms | 41.1 ms | 0.72x (0.71 to 0.73) | 31.3 MB | 491 KB |

</details>

### sort_numbers

Sort a million numbers, ten times.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sort_numbers-dark.svg">
  <img src="charts/sort_numbers.svg" width="640" alt="Sort a million numbers, ten times: Nozomi 109.1 ms, Rust 109.8 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 109.1 ms | 109.9 ms | - | 16.6 MB | 576 KB |
| Nozomi, the same program again | - | 109.1 ms | 109.9 ms | 1.00x (0.99 to 1.01) | 16.6 MB | 576 KB |
| Nozomi, tuned for this processor | - | 106.4 ms | 107.3 ms | 1.03x (1.02 to 1.03) | 18.7 MB | 487 KB |
| Rust | same steps | 109.8 ms | 110.3 ms | 0.99x (0.99 to 1.00) | 86.7 MB | 472 KB |
| Rust (LTO) | same steps | 110.5 ms | 111.1 ms | 0.99x (0.98 to 0.99) | 84.5 MB | 410 KB |

</details>

### sort_texts

Sort 300,000 texts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sort_texts-dark.svg">
  <img src="charts/sort_texts.svg" width="640" alt="Sort 300,000 texts: Nozomi 27.5 ms, Rust 41.0 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 27.5 ms | 27.8 ms | - | 21.6 MB | 601 KB |
| Nozomi, the same program again | - | 27.3 ms | 27.5 ms | 1.01x (1.00 to 1.01) | 21.6 MB | 601 KB |
| Nozomi, tuned for this processor | - | 26.7 ms | 27.2 ms | 1.03x (1.02 to 1.04) | 21.6 MB | 487 KB |
| Rust (LTO) | same steps | 41.0 ms | 41.5 ms | 0.67x (0.67 to 0.68) | 25.6 MB | 411 KB |
| Rust | same steps | 41.3 ms | 42.5 ms | 0.67x (0.66 to 0.67) | 25.7 MB | 490 KB |

</details>

### vector_push

Grow a list to a million numbers, 100 times.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/vector_push-dark.svg">
  <img src="charts/vector_push.svg" width="640" alt="Grow a list to a million numbers, 100 times: Nozomi 32.0 ms, Rust 127.8 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 32.0 ms | 33.0 ms | - | 16.6 MB | 556 KB |
| Nozomi, the same program again | - | 31.9 ms | 32.5 ms | 1.00x (0.99 to 1.01) | 16.6 MB | 556 KB |
| Nozomi, tuned for this processor | - | 32.0 ms | 32.7 ms | 1.00x (0.99 to 1.01) | 16.5 MB | 486 KB |
| Rust | same steps | 127.8 ms | 129.3 ms | 0.25x (0.25 to 0.25) | 528.3 MB | 471 KB |
| Rust (LTO) | same steps | 129.7 ms | 131.0 ms | 0.25x (0.24 to 0.25) | 528.2 MB | 409 KB |

</details>

### vectors

Grow many small lists and a few large ones.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/vectors-dark.svg">
  <img src="charts/vectors.svg" width="640" alt="Grow many small lists and a few large ones: Nozomi 35.9 ms, Rust 111.8 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 35.9 ms | 36.4 ms | - | 164.6 MB | 556 KB |
| Nozomi, the same program again | - | 35.8 ms | 36.5 ms | 1.00x (0.99 to 1.01) | 164.6 MB | 556 KB |
| Nozomi, tuned for this processor | - | 34.3 ms | 35.1 ms | 1.05x (1.03 to 1.05) | 164.5 MB | 485 KB |
| Rust (LTO) | same steps | 111.8 ms | 121.1 ms | 0.32x (0.31 to 0.33) | 164.2 MB | 409 KB |
| Rust | same steps | 117.5 ms | 121.9 ms | 0.31x (0.30 to 0.31) | 164.3 MB | 471 KB |

</details>

## Maps

| Program | Nozomi | Plain Rust | Tuned Rust | C++ | Go | Python | Nozomi / plain Rust | Nozomi / tuned Rust | What makes the difference |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`k_nucleotide`](#k_nucleotide) | 37.7 ms | 30.5 ms | - | 88.4 ms | 130.0 ms | 1113.6 ms | 1.24x (1.23 to 1.24) | - | No tuned Rust: plain Rust has a fast hash of its own in the program, so a crate would change nothing. |
| [`map_big`](#map_big) | 65.3 ms | 152.4 ms |  | - | - | - | 0.43x (0.43 to 0.43) |  | The hash: plain Rust has SipHash, which is slow for short keys. `hashbrown` and Nozomi have a faster one that protects less against an attack. The tuned one also makes room for all keys first. |
| [`map_get`](#map_get) | 17.3 ms | 36.7 ms |  | - | - | - | 0.47x (0.47 to 0.48) |  | The hash: plain Rust has SipHash, which is slow for short keys. `hashbrown` and Nozomi have a faster one that protects less against an attack. The tuned one also makes room for all keys first. |
| [`map_insert`](#map_insert) | 31.9 ms | 61.7 ms |  | - | - | - | 0.52x (0.51 to 0.52) |  | The hash: plain Rust has SipHash, which is slow for short keys. `hashbrown` and Nozomi have a faster one that protects less against an attack. The tuned one also makes room for all keys first. |
| [`map_loop`](#map_loop) | 17.5 ms | 124.1 ms |  | - | - | - | 0.14x (0.14 to 0.14) |  | How a map is kept: Nozomi and `indexmap` have the entries in one row. Those of plain Rust and `hashbrown` have gaps between them. |
| [`map_missing`](#map_missing) | 10.7 ms | 52.2 ms |  | - | - | - | 0.20x (0.20 to 0.21) |  | The hash: plain Rust has SipHash, which is slow for short keys. `hashbrown` and Nozomi have a faster one that protects less against an attack. The tuned one also makes room for all keys first. |
| [`map_remove`](#map_remove) | 11.8 ms | 24.0 ms |  | - | - | - | 0.49x (0.48 to 0.49) |  | The hash: plain Rust has SipHash, which is slow for short keys. `hashbrown` and Nozomi have a faster one that protects less against an attack. The tuned one also makes room for all keys first. |
| [`map_small`](#map_small) | 15.2 ms | 79.3 ms |  | - | - | - | 0.19x (0.19 to 0.20) |  | The hash, as in the others, and the memory: each of the many maps needs small pieces. Nozomi uses them again, and so does `mimalloc`. The tuned one also makes room for the eight keys first. |
| [`map_text`](#map_text) | 20.0 ms | 45.5 ms |  | - | - | - | 0.44x (0.44 to 0.44) |  | The hash: plain Rust has SipHash, which is slow for short keys. `hashbrown` and Nozomi have a faster one that protects less against an attack. The tuned one also makes room for all keys first. |
| [`sorted_get`](#sorted_get) | 184.9 ms | 217.4 ms | - | - | - | - | 0.85x (0.84 to 0.86) | - | No tuned Rust: we know no usual crate with a sorted map that would be faster than Rust's own. |
| [`sorted_insert`](#sorted_insert) | 125.8 ms | 138.6 ms | - | - | - | - | 0.91x (0.90 to 0.91) | - | No tuned Rust: we know no usual crate with a sorted map that would be faster than Rust's own. |
| [`sorted_loop`](#sorted_loop) | 23.9 ms | 31.9 ms | - | - | - | - | 0.75x (0.74 to 0.75) | - | No tuned Rust: we know no usual crate with a sorted map that would be faster than Rust's own. |
| [`sorted_remove`](#sorted_remove) | 125.4 ms | 139.5 ms | - | - | - | - | 0.90x (0.90 to 0.90) | - | No tuned Rust: we know no usual crate with a sorted map that would be faster than Rust's own. |
| [`sorted_text`](#sorted_text) | 136.9 ms | 133.5 ms | - | - | - | - | 1.03x (1.02 to 1.03) | - | No tuned Rust: we know no usual crate with a sorted map that would be faster than Rust's own. |
| [`verify`](#verify) | 48.8 ms | 73.6 ms |  | - | - | - | 0.66x (0.66 to 0.67) |  | The hash: plain Rust has SipHash, which is slow for short keys. `hashbrown` and Nozomi have a faster one that protects less against an attack. |

### k_nucleotide

Count the short parts of a DNA. From the Benchmarks Game, with a smaller input. All pack a part into one number, count with the map that their language comes with, and use one thread. Rust has a hash function of its own in the program, since the one it comes with takes about three times as long here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/k_nucleotide-dark.svg">
  <img src="charts/k_nucleotide.svg" width="640" alt="Count the short parts of a DNA: Nozomi 37.7 ms, Rust 30.5 ms, Go 130.0 ms, Python 1113.6 ms, C++ 88.4 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 37.7 ms | 38.2 ms | - | 14.7 MB | 694 KB |
| Nozomi, the same program again | - | 37.7 ms | 38.0 ms | 1.00x (1.00 to 1.01) | 14.7 MB | 694 KB |
| Nozomi, tuned for this processor | - | 37.7 ms | 38.0 ms | 1.00x (1.00 to 1.01) | 14.6 MB | 570 KB |
| Rust | same steps | 30.5 ms | 30.7 ms | 1.24x (1.23 to 1.24) | 18.9 MB | 516 KB |
| Rust (LTO) | same steps | 30.7 ms | 31.0 ms | 1.23x (1.22 to 1.24) | 18.8 MB | 450 KB |
| Go | same steps | 130.0 ms | 134.6 ms | 0.29x (0.29 to 0.29) | 21.7 MB | 2.5 MB |
| Python | same steps | 1113.6 ms | 1127.2 ms | 0.03x (0.03 to 0.03) | 39.3 MB | - |
| C++ | without checks | 88.4 ms | 89.1 ms | 0.43x (0.42 to 0.43) | 18.1 MB | 56 KB |

</details>

### map_big

Use a map with 3 million keys.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_big-dark.svg">
  <img src="charts/map_big.svg" width="640" alt="Use a map with 3 million keys: Nozomi 65.3 ms, Rust 152.4 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 65.3 ms | 65.8 ms | - | 92.8 MB | 559 KB |
| Nozomi, the same program again | - | 65.5 ms | 66.2 ms | 1.00x (0.99 to 1.00) | 92.8 MB | 559 KB |
| Nozomi, tuned for this processor | - | 65.7 ms | 66.3 ms | 0.99x (0.99 to 1.00) | 92.7 MB | 486 KB |
| Rust (LTO) | same steps | 152.4 ms | 154.1 ms | 0.43x (0.43 to 0.43) | 144.9 MB | 409 KB |
| Rust | same steps | 153.2 ms | 154.0 ms | 0.43x (0.42 to 0.43) | 145.0 MB | 489 KB |

</details>

### map_get

Look up keys that are in a map.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_get-dark.svg">
  <img src="charts/map_get.svg" width="640" alt="Look up keys that are in a map: Nozomi 17.3 ms, Rust 36.7 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 17.3 ms | 17.6 ms | - | 9.5 MB | 580 KB |
| Nozomi, the same program again | - | 17.3 ms | 17.5 ms | 1.00x (1.00 to 1.02) | 9.5 MB | 580 KB |
| Nozomi, tuned for this processor | - | 17.1 ms | 17.4 ms | 1.01x (1.00 to 1.02) | 9.5 MB | 488 KB |
| Rust (LTO) | same steps | 36.7 ms | 37.3 ms | 0.47x (0.47 to 0.48) | 6.6 MB | 411 KB |
| Rust | same steps | 36.9 ms | 37.3 ms | 0.47x (0.47 to 0.48) | 6.7 MB | 490 KB |

</details>

### map_insert

Fill a map with 100,000 keys.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_insert-dark.svg">
  <img src="charts/map_insert.svg" width="640" alt="Fill a map with 100,000 keys: Nozomi 31.9 ms, Rust 61.7 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 31.9 ms | 32.1 ms | - | 6.4 MB | 558 KB |
| Nozomi, the same program again | - | 31.9 ms | 32.1 ms | 1.00x (1.00 to 1.00) | 6.4 MB | 558 KB |
| Nozomi, tuned for this processor | - | 31.8 ms | 32.1 ms | 1.00x (1.00 to 1.00) | 6.3 MB | 486 KB |
| Rust (LTO) | same steps | 61.7 ms | 62.3 ms | 0.52x (0.51 to 0.52) | 6.7 MB | 409 KB |
| Rust | same steps | 61.9 ms | 62.6 ms | 0.51x (0.51 to 0.52) | 6.8 MB | 473 KB |

</details>

### map_loop

Walk over all of a map.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_loop-dark.svg">
  <img src="charts/map_loop.svg" width="640" alt="Walk over all of a map: Nozomi 17.5 ms, Rust 124.1 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 17.5 ms | 17.7 ms | - | 6.2 MB | 558 KB |
| Nozomi, the same program again | - | 17.5 ms | 18.3 ms | 1.00x (0.99 to 1.01) | 6.2 MB | 558 KB |
| Nozomi, tuned for this processor | - | 51.3 ms | 51.7 ms | 0.34x (0.34 to 0.34) | 6.1 MB | 486 KB |
| Rust (LTO) | same steps | 124.1 ms | 125.1 ms | 0.14x (0.14 to 0.14) | 6.6 MB | 409 KB |
| Rust | same steps | 126.2 ms | 127.2 ms | 0.14x (0.14 to 0.14) | 6.7 MB | 473 KB |

</details>

### map_missing

Look up keys that aren't in a map.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_missing-dark.svg">
  <img src="charts/map_missing.svg" width="640" alt="Look up keys that aren't in a map: Nozomi 10.7 ms, Rust 52.2 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 10.7 ms | 10.9 ms | - | 9.5 MB | 580 KB |
| Nozomi, the same program again | - | 10.7 ms | 11.0 ms | 1.00x (0.99 to 1.01) | 9.5 MB | 580 KB |
| Nozomi, tuned for this processor | - | 10.5 ms | 10.8 ms | 1.01x (1.00 to 1.02) | 9.5 MB | 488 KB |
| Rust (LTO) | same steps | 52.2 ms | 53.7 ms | 0.20x (0.20 to 0.21) | 6.6 MB | 411 KB |
| Rust | same steps | 53.5 ms | 54.6 ms | 0.20x (0.20 to 0.20) | 6.7 MB | 490 KB |

</details>

### map_remove

Add a key and remove the oldest, again and again.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_remove-dark.svg">
  <img src="charts/map_remove.svg" width="640" alt="Add a key and remove the oldest, again and again: Nozomi 11.8 ms, Rust 24.0 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 11.8 ms | 12.0 ms | - | 12.4 MB | 559 KB |
| Nozomi, the same program again | - | 11.7 ms | 11.9 ms | 1.01x (0.99 to 1.01) | 12.4 MB | 559 KB |
| Nozomi, tuned for this processor | - | 11.7 ms | 12.1 ms | 1.01x (0.98 to 1.01) | 12.3 MB | 486 KB |
| Rust | same steps | 24.0 ms | 24.5 ms | 0.49x (0.48 to 0.49) | 10.3 MB | 473 KB |
| Rust (LTO) | same steps | 24.0 ms | 24.3 ms | 0.49x (0.48 to 0.49) | 10.2 MB | 409 KB |

</details>

### map_small

Make many maps with eight keys.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_small-dark.svg">
  <img src="charts/map_small.svg" width="640" alt="Make many maps with eight keys: Nozomi 15.2 ms, Rust 79.3 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 15.2 ms | 16.8 ms | - | 2.4 MB | 558 KB |
| Nozomi, the same program again | - | 15.1 ms | 15.9 ms | 1.01x (0.98 to 1.04) | 2.4 MB | 558 KB |
| Nozomi, tuned for this processor | - | 17.7 ms | 18.9 ms | 0.86x (0.83 to 0.89) | 2.3 MB | 486 KB |
| Rust (LTO) | same steps | 79.3 ms | 80.8 ms | 0.19x (0.19 to 0.20) | 2.0 MB | 409 KB |
| Rust | same steps | 80.0 ms | 81.7 ms | 0.19x (0.19 to 0.20) | 2.1 MB | 473 KB |

</details>

### map_text

Use a map whose keys are texts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/map_text-dark.svg">
  <img src="charts/map_text.svg" width="640" alt="Use a map whose keys are texts: Nozomi 20.0 ms, Rust 45.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 20.0 ms | 20.2 ms | - | 11.1 MB | 577 KB |
| Nozomi, the same program again | - | 20.0 ms | 20.4 ms | 1.00x (0.99 to 1.01) | 11.1 MB | 577 KB |
| Nozomi, tuned for this processor | - | 21.8 ms | 22.1 ms | 0.92x (0.91 to 0.92) | 11.0 MB | 486 KB |
| Rust (LTO) | same steps | 45.5 ms | 46.3 ms | 0.44x (0.44 to 0.44) | 12.4 MB | 411 KB |
| Rust | same steps | 46.7 ms | 47.3 ms | 0.43x (0.42 to 0.43) | 12.5 MB | 491 KB |

</details>

### sorted_get

Look up keys in a sorted map, and the ones after them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sorted_get-dark.svg">
  <img src="charts/sorted_get.svg" width="640" alt="Look up keys in a sorted map, and the ones after them: Nozomi 184.9 ms, Rust 217.4 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 184.9 ms | 185.8 ms | - | 7.6 MB | 560 KB |
| Nozomi, the same program again | - | 184.7 ms | 186.5 ms | 1.00x (1.00 to 1.00) | 7.6 MB | 560 KB |
| Nozomi, tuned for this processor | - | 183.7 ms | 185.0 ms | 1.01x (1.00 to 1.01) | 7.5 MB | 487 KB |
| Rust | same steps | 217.4 ms | 220.4 ms | 0.85x (0.84 to 0.86) | 5.7 MB | 488 KB |
| Rust (LTO) | same steps | 220.4 ms | 221.9 ms | 0.84x (0.84 to 0.84) | 5.6 MB | 409 KB |

</details>

### sorted_insert

Fill a sorted map with 100,000 keys.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sorted_insert-dark.svg">
  <img src="charts/sorted_insert.svg" width="640" alt="Fill a sorted map with 100,000 keys: Nozomi 125.8 ms, Rust 138.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 125.8 ms | 127.1 ms | - | 6.9 MB | 559 KB |
| Nozomi, the same program again | - | 126.6 ms | 128.0 ms | 0.99x (0.99 to 1.00) | 6.9 MB | 559 KB |
| Nozomi, tuned for this processor | - | 133.0 ms | 133.5 ms | 0.95x (0.94 to 0.95) | 6.8 MB | 486 KB |
| Rust | same steps | 138.6 ms | 140.2 ms | 0.91x (0.90 to 0.91) | 4.9 MB | 471 KB |
| Rust (LTO) | same steps | 141.5 ms | 142.7 ms | 0.89x (0.89 to 0.90) | 4.8 MB | 408 KB |

</details>

### sorted_loop

Walk over a sorted map, and over parts of it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sorted_loop-dark.svg">
  <img src="charts/sorted_loop.svg" width="640" alt="Walk over a sorted map, and over parts of it: Nozomi 23.9 ms, Rust 31.9 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 23.9 ms | 24.2 ms | - | 6.5 MB | 559 KB |
| Nozomi, the same program again | - | 23.9 ms | 24.1 ms | 1.00x (1.00 to 1.01) | 6.5 MB | 559 KB |
| Nozomi, tuned for this processor | - | 23.8 ms | 24.2 ms | 1.00x (1.00 to 1.01) | 6.4 MB | 486 KB |
| Rust (LTO) | same steps | 31.9 ms | 32.5 ms | 0.75x (0.74 to 0.75) | 4.7 MB | 408 KB |
| Rust | same steps | 32.0 ms | 32.5 ms | 0.75x (0.74 to 0.75) | 4.8 MB | 487 KB |

</details>

### sorted_remove

Take the first out of a sorted map, and add a later one.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sorted_remove-dark.svg">
  <img src="charts/sorted_remove.svg" width="640" alt="Take the first out of a sorted map, and add a later one: Nozomi 125.4 ms, Rust 139.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 125.4 ms | 126.4 ms | - | 2.8 MB | 578 KB |
| Nozomi, the same program again | - | 125.5 ms | 126.4 ms | 1.00x (1.00 to 1.00) | 2.8 MB | 578 KB |
| Nozomi, tuned for this processor | - | 136.4 ms | 137.3 ms | 0.92x (0.92 to 0.92) | 2.7 MB | 487 KB |
| Rust (LTO) | same steps | 139.5 ms | 141.0 ms | 0.90x (0.90 to 0.90) | 2.2 MB | 410 KB |
| Rust | same steps | 139.9 ms | 142.1 ms | 0.90x (0.89 to 0.90) | 2.4 MB | 489 KB |

</details>

### sorted_text

Use a sorted map whose keys are texts.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sorted_text-dark.svg">
  <img src="charts/sorted_text.svg" width="640" alt="Use a sorted map whose keys are texts: Nozomi 136.9 ms, Rust 133.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 136.9 ms | 137.6 ms | - | 34.3 MB | 577 KB |
| Nozomi, the same program again | - | 137.2 ms | 137.8 ms | 1.00x (0.99 to 1.00) | 34.3 MB | 577 KB |
| Nozomi, tuned for this processor | - | 137.0 ms | 138.2 ms | 1.00x (0.99 to 1.00) | 34.3 MB | 487 KB |
| Rust (LTO) | same steps | 133.5 ms | 134.5 ms | 1.03x (1.02 to 1.03) | 30.0 MB | 409 KB |
| Rust | same steps | 135.6 ms | 137.1 ms | 1.01x (1.00 to 1.01) | 30.1 MB | 489 KB |

</details>

### verify

Find all million states of a model.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/verify-dark.svg">
  <img src="charts/verify.svg" width="640" alt="Find all million states of a model: Nozomi 48.8 ms, Rust 73.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 48.8 ms | 49.9 ms | - | 52.2 MB | 596 KB |
| Nozomi, the same program again | - | 48.8 ms | 49.6 ms | 1.00x (1.00 to 1.01) | 48.0 MB | 596 KB |
| Nozomi, tuned for this processor | - | 48.9 ms | 50.1 ms | 1.00x (0.99 to 1.01) | 47.9 MB | 505 KB |
| Rust (LTO) | same steps | 73.6 ms | 74.3 ms | 0.66x (0.66 to 0.67) | 73.4 MB | 411 KB |
| Rust | same steps | 75.5 ms | 76.2 ms | 0.65x (0.64 to 0.65) | 73.5 MB | 490 KB |

</details>

## Trees

| Program | Nozomi | Plain Rust | Tuned Rust | C++ | Go | Python | Nozomi / plain Rust | Nozomi / tuned Rust | What makes the difference |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| [`graph_arena`](#graph_arena) | 9.38 ms | 14.4 ms |  | 10.4 ms | 14.5 ms | 301.2 ms | 0.65x (0.64 to 0.66) |  | Numbers in a text: `itoa` and Nozomi write the digits directly, and plain Rust has `format!`, which can do more and is slower. |
| [`pool`](#pool) | 13.2 ms | 13.4 ms | - | - | - | - | 0.99x (0.97 to 1.00) | - | No tuned Rust: nothing that Rust comes with slows it down, so one would write nearly the same. |
| [`tree_in_vector`](#tree_in_vector) | 16.2 ms | 16.6 ms | - | - | - | - | 0.97x (0.96 to 0.98) | - | No tuned Rust: nothing that Rust comes with slows it down, so one would write nearly the same. |
| [`trees`](#trees) | 6.61 ms | 26.5 ms |  | - | - | - | 0.25x (0.24 to 0.25) |  | The memory: plain Rust asks the system for every node. Nozomi uses small pieces again, and `bumpalo` has all nodes of a tree in a few large ones. |

### graph_arena

Walk through 300,000 things that depend on each other. All keep the 300,000 things in one list, and take the same walks. All but Python keep the names in one text.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/graph_arena-dark.svg">
  <img src="charts/graph_arena.svg" width="640" alt="Walk through 300,000 things that depend on each other: Nozomi 9.38 ms, Rust 14.4 ms, Go 14.5 ms, Python 301.2 ms, C++ 10.4 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 9.38 ms | 9.58 ms | - | 28.2 MB | 576 KB |
| Nozomi, the same program again | - | 9.40 ms | 9.59 ms | 1.00x (0.99 to 1.01) | 28.2 MB | 576 KB |
| Nozomi, tuned for this processor | - | 9.21 ms | 9.45 ms | 1.02x (1.01 to 1.03) | 31.6 MB | 486 KB |
| Nozomi, without overflow checks | - | 9.36 ms | 9.56 ms | 1.00x (0.99 to 1.01) | 28.1 MB | 576 KB |
| Rust | same steps | 14.4 ms | 14.8 ms | 0.65x (0.64 to 0.66) | 24.3 MB | 472 KB |
| Rust (LTO) | same steps | 14.5 ms | 14.8 ms | 0.65x (0.64 to 0.66) | 24.2 MB | 410 KB |
| Go | same steps | 14.5 ms | 15.6 ms | 0.65x (0.63 to 0.66) | 58.5 MB | 2.4 MB |
| Python | same steps | 301.2 ms | 303.4 ms | 0.03x (0.03 to 0.03) | 152.4 MB | - |
| C++ | without checks | 10.4 ms | 10.7 ms | 0.90x (0.89 to 0.92) | 23.3 MB | 36 KB |

</details>

### pool

Build and drop many trees, in a pool of memory.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/pool-dark.svg">
  <img src="charts/pool.svg" width="640" alt="Build and drop many trees, in a pool of memory: Nozomi 13.2 ms, Rust 13.4 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 13.2 ms | 13.6 ms | - | 54.1 MB | 556 KB |
| Nozomi, the same program again | - | 13.3 ms | 13.6 ms | 1.00x (0.99 to 1.01) | 54.1 MB | 556 KB |
| Nozomi, tuned for this processor | - | 13.3 ms | 13.6 ms | 0.99x (0.99 to 1.01) | 54.0 MB | 486 KB |
| Rust (LTO) | same steps | 13.4 ms | 13.9 ms | 0.99x (0.97 to 1.00) | 53.9 MB | 409 KB |
| Rust | same steps | 13.5 ms | 13.9 ms | 0.98x (0.97 to 1.00) | 54.0 MB | 471 KB |

</details>

### tree_in_vector

Build one large tree inside a list.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/tree_in_vector-dark.svg">
  <img src="charts/tree_in_vector.svg" width="640" alt="Build one large tree inside a list: Nozomi 16.2 ms, Rust 16.6 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 16.2 ms | 16.5 ms | - | 54.1 MB | 556 KB |
| Nozomi, the same program again | - | 16.0 ms | 16.3 ms | 1.01x (1.00 to 1.01) | 54.1 MB | 556 KB |
| Nozomi, tuned for this processor | - | 16.3 ms | 16.8 ms | 0.99x (0.98 to 1.00) | 54.0 MB | 486 KB |
| Rust (LTO) | same steps | 16.6 ms | 17.0 ms | 0.97x (0.96 to 0.98) | 53.9 MB | 409 KB |
| Rust | same steps | 16.7 ms | 17.4 ms | 0.97x (0.96 to 0.98) | 54.0 MB | 471 KB |

</details>

### trees

Build and drop many trees.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/trees-dark.svg">
  <img src="charts/trees.svg" width="640" alt="Build and drop many trees: Nozomi 6.61 ms, Rust 26.5 ms">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Time | 95 of 100 runs took at most | Nozomi / this | Most memory | Size of the program |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Nozomi | - | 6.61 ms | 6.98 ms | - | 6.9 MB | 557 KB |
| Nozomi, the same program again | - | 6.66 ms | 6.79 ms | 0.99x (0.98 to 1.01) | 6.9 MB | 557 KB |
| Nozomi, tuned for this processor | - | 6.18 ms | 6.52 ms | 1.07x (1.05 to 1.08) | 6.8 MB | 486 KB |
| Rust (LTO) | same steps | 26.5 ms | 28.6 ms | 0.25x (0.24 to 0.25) | 10.9 MB | 409 KB |
| Rust | same steps | 29.3 ms | 34.2 ms | 0.23x (0.22 to 0.23) | 11.0 MB | 471 KB |

</details>

## Size

| Program | Nozomi | Rust | C++ | Go | Nozomi / Rust | Nozomi / C++ |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [`size_binary_hash`](#size_binary_hash) | 603 KB | 410 KB | 37 KB | 2.4 MB | 1.47x | 16.24x |
| [`size_csv_stats`](#size_csv_stats) | 670 KB | 433 KB | 40 KB | 2.5 MB | 1.55x | 16.76x |
| [`size_fasta`](#size_fasta) | 559 KB | 409 KB | 35 KB | 2.1 MB | 1.37x | 15.75x |
| [`size_graph_arena`](#size_graph_arena) | 576 KB | 410 KB | 36 KB | 2.4 MB | 1.41x | 15.93x |
| [`size_hello`](#size_hello) | 555 KB | 408 KB | 36 KB | 2.4 MB | 1.36x | 15.46x |
| [`size_http_echo`](#size_http_echo) | 736 KB | 457 KB | 40 KB | 3.4 MB | 1.61x | 18.38x |
| [`size_json_filter`](#size_json_filter) | 681 KB | - | - | 3.8 MB | - | - |
| [`size_k_nucleotide`](#size_k_nucleotide) | 694 KB | 450 KB | 56 KB | 2.5 MB | 1.54x | 12.33x |
| [`size_log_search`](#size_log_search) | 603 KB | 411 KB | 37 KB | 2.2 MB | 1.47x | 16.45x |
| [`size_mandelbrot`](#size_mandelbrot) | 608 KB | 435 KB | 35 KB | 2.4 MB | 1.40x | 17.22x |
| [`size_read_floats`](#size_read_floats) | 646 KB | 428 KB | 37 KB | 2.4 MB | 1.51x | 17.30x |
| [`size_reverse_complement`](#size_reverse_complement) | 603 KB | 409 KB | 37 KB | 2.1 MB | 1.48x | 16.44x |
| [`size_spectral_norm`](#size_spectral_norm) | 596 KB | 429 KB | 35 KB | 2.4 MB | 1.39x | 17.21x |
| [`size_word_freq`](#size_word_freq) | 674 KB | 433 KB | 39 KB | 2.5 MB | 1.56x | 17.11x |
| [`size_write_floats`](#size_write_floats) | 560 KB | 431 KB | 36 KB | 2.1 MB | 1.30x | 15.70x |

### size_binary_hash

How big the program `binary_hash` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_binary_hash-dark.svg">
  <img src="charts/size_binary_hash.svg" width="640" alt="How big the program `binary_hash` is: Nozomi 603 KB, Rust 410 KB, Go 2.4 MB, C++ 37 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 603 KB | 429 KB | 195 KB | - |
| Rust (LTO) | same steps | 410 KB | 303 KB | 141 KB | 1.47x |
| Rust | same steps | 491 KB | 360 KB | 157 KB | 1.23x |
| Go | same steps | 2.4 MB | 2.3 MB | 1.4 MB | 0.25x |
| C++ | without checks | 37 KB | 36 KB | 4 KB | 16.24x |

</details>

### size_csv_stats

How big the program `csv_stats` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_csv_stats-dark.svg">
  <img src="charts/size_csv_stats.svg" width="640" alt="How big the program `csv_stats` is: Nozomi 670 KB, Rust 433 KB, Go 2.5 MB, C++ 40 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 670 KB | 479 KB | 216 KB | - |
| Rust (LTO) | own style | 433 KB | 319 KB | 151 KB | 1.55x |
| Rust | own style | 514 KB | 377 KB | 167 KB | 1.30x |
| Go | own style | 2.5 MB | 2.4 MB | 1.4 MB | 0.27x |
| C++ | without checks | 40 KB | 37 KB | 9 KB | 16.76x |

</details>

### size_fasta

How big the program `fasta` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_fasta-dark.svg">
  <img src="charts/size_fasta.svg" width="640" alt="How big the program `fasta` is: Nozomi 559 KB, Rust 409 KB, Go 2.1 MB, C++ 35 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 559 KB | 395 KB | 181 KB | - |
| Rust (LTO) | same steps | 409 KB | 303 KB | 141 KB | 1.37x |
| Rust | same steps | 489 KB | 359 KB | 156 KB | 1.14x |
| Go | same steps | 2.1 MB | 2.1 MB | 1.2 MB | 0.26x |
| C++ | without checks | 35 KB | 35 KB | 4 KB | 15.75x |

</details>

### size_graph_arena

How big the program `graph_arena` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_graph_arena-dark.svg">
  <img src="charts/size_graph_arena.svg" width="640" alt="How big the program `graph_arena` is: Nozomi 576 KB, Rust 410 KB, Go 2.4 MB, C++ 36 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 576 KB | 412 KB | 181 KB | - |
| Rust (LTO) | same steps | 410 KB | 303 KB | 140 KB | 1.41x |
| Rust | same steps | 472 KB | 343 KB | 155 KB | 1.22x |
| Go | same steps | 2.4 MB | 2.3 MB | 1.4 MB | 0.24x |
| C++ | without checks | 36 KB | 35 KB | 5 KB | 15.93x |

</details>

### size_hello

How big the program `hello` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_hello-dark.svg">
  <img src="charts/size_hello.svg" width="640" alt="How big the program `hello` is: Nozomi 555 KB, Rust 408 KB, Go 2.4 MB, C++ 36 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 555 KB | 395 KB | 176 KB | - |
| Rust (LTO) | same steps | 408 KB | 303 KB | 138 KB | 1.36x |
| Rust | same steps | 471 KB | 343 KB | 153 KB | 1.18x |
| Go | same steps | 2.4 MB | 2.3 MB | 1.4 MB | 0.23x |
| C++ | without checks | 36 KB | 35 KB | 2 KB | 15.46x |

</details>

### size_http_echo

How big the program `http_echo` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_http_echo-dark.svg">
  <img src="charts/size_http_echo.svg" width="640" alt="How big the program `http_echo` is: Nozomi 736 KB, Rust 457 KB, Go 3.4 MB, C++ 40 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 736 KB | 516 KB | 231 KB | - |
| Rust (LTO) | own style | 457 KB | 337 KB | 154 KB | 1.61x |
| Rust | own style | 544 KB | 396 KB | 173 KB | 1.35x |
| Go | own style | 3.4 MB | 3.2 MB | 1.9 MB | 0.22x |
| C++ | without checks | 40 KB | 37 KB | 7 KB | 18.38x |

</details>

### size_json_filter

How big the program `json_filter` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_json_filter-dark.svg">
  <img src="charts/size_json_filter.svg" width="640" alt="How big the program `json_filter` is: Nozomi 681 KB, Go 3.8 MB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 681 KB | 496 KB | 233 KB | - |
| Go | own style | 3.8 MB | 3.6 MB | 2.2 MB | 0.18x |

</details>

### size_k_nucleotide

How big the program `k_nucleotide` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_k_nucleotide-dark.svg">
  <img src="charts/size_k_nucleotide.svg" width="640" alt="How big the program `k_nucleotide` is: Nozomi 694 KB, Rust 450 KB, Go 2.5 MB, C++ 56 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 694 KB | 496 KB | 230 KB | - |
| Rust (LTO) | same steps | 450 KB | 336 KB | 158 KB | 1.54x |
| Rust | same steps | 516 KB | 377 KB | 175 KB | 1.34x |
| Go | same steps | 2.5 MB | 2.4 MB | 1.4 MB | 0.28x |
| C++ | without checks | 56 KB | 53 KB | 11 KB | 12.33x |

</details>

### size_log_search

How big the program `log_search` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_log_search-dark.svg">
  <img src="charts/size_log_search.svg" width="640" alt="How big the program `log_search` is: Nozomi 603 KB, Rust 411 KB, Go 2.2 MB, C++ 37 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 603 KB | 429 KB | 194 KB | - |
| Rust (LTO) | same steps | 411 KB | 303 KB | 142 KB | 1.47x |
| Rust | same steps | 492 KB | 360 KB | 158 KB | 1.23x |
| Go | same steps | 2.2 MB | 2.1 MB | 1.2 MB | 0.28x |
| C++ | without checks | 37 KB | 36 KB | 3 KB | 16.45x |

</details>

### size_mandelbrot

How big the program `mandelbrot` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_mandelbrot-dark.svg">
  <img src="charts/size_mandelbrot.svg" width="640" alt="How big the program `mandelbrot` is: Nozomi 608 KB, Rust 435 KB, Go 2.4 MB, C++ 35 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 608 KB | 430 KB | 197 KB | - |
| Rust (LTO) | same steps | 435 KB | 319 KB | 147 KB | 1.40x |
| Rust | same steps | 501 KB | 361 KB | 163 KB | 1.21x |
| Go | same steps | 2.4 MB | 2.3 MB | 1.4 MB | 0.25x |
| C++ | without checks | 35 KB | 35 KB | 3 KB | 17.22x |

</details>

### size_read_floats

How big the program `read_floats` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_read_floats-dark.svg">
  <img src="charts/size_read_floats.svg" width="640" alt="How big the program `read_floats` is: Nozomi 646 KB, Rust 428 KB, Go 2.4 MB, C++ 37 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 646 KB | 463 KB | 223 KB | - |
| Rust (LTO) | same steps | 428 KB | 319 KB | 158 KB | 1.51x |
| Rust | same steps | 510 KB | 377 KB | 173 KB | 1.27x |
| Go | same steps | 2.4 MB | 2.3 MB | 1.4 MB | 0.26x |
| C++ | without checks | 37 KB | 37 KB | 3 KB | 17.30x |

</details>

### size_reverse_complement

How big the program `reverse_complement` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_reverse_complement-dark.svg">
  <img src="charts/size_reverse_complement.svg" width="640" alt="How big the program `reverse_complement` is: Nozomi 603 KB, Rust 409 KB, Go 2.1 MB, C++ 37 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 603 KB | 429 KB | 195 KB | - |
| Rust (LTO) | same steps | 409 KB | 303 KB | 142 KB | 1.48x |
| Rust | same steps | 490 KB | 360 KB | 157 KB | 1.23x |
| Go | same steps | 2.1 MB | 2.1 MB | 1.2 MB | 0.28x |
| C++ | without checks | 37 KB | 36 KB | 5 KB | 16.44x |

</details>

### size_spectral_norm

How big the program `spectral_norm` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_spectral_norm-dark.svg">
  <img src="charts/size_spectral_norm.svg" width="640" alt="How big the program `spectral_norm` is: Nozomi 596 KB, Rust 429 KB, Go 2.4 MB, C++ 35 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 596 KB | 429 KB | 193 KB | - |
| Rust (LTO) | same steps | 429 KB | 319 KB | 150 KB | 1.39x |
| Rust | same steps | 492 KB | 360 KB | 165 KB | 1.21x |
| Go | same steps | 2.4 MB | 2.3 MB | 1.4 MB | 0.25x |
| C++ | without checks | 35 KB | 34 KB | 2 KB | 17.21x |

</details>

### size_word_freq

How big the program `word_freq` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_word_freq-dark.svg">
  <img src="charts/size_word_freq.svg" width="640" alt="How big the program `word_freq` is: Nozomi 674 KB, Rust 433 KB, Go 2.5 MB, C++ 39 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 674 KB | 479 KB | 220 KB | - |
| Rust (LTO) | own style | 433 KB | 319 KB | 152 KB | 1.56x |
| Rust | own style | 515 KB | 377 KB | 168 KB | 1.31x |
| Go | own style | 2.5 MB | 2.4 MB | 1.4 MB | 0.27x |
| C++ | without checks | 39 KB | 37 KB | 9 KB | 17.11x |

</details>

### size_write_floats

How big the program `write_floats` is. This is the file as it is built, with the command at the end of the page. `strip` then takes out the names of the functions. Go brings along what runs its tasks and cleans up its memory, and Nozomi what shows the lines of a crash. C++ uses the library of the system, which isn't counted here.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/size_write_floats-dark.svg">
  <img src="charts/size_write_floats.svg" width="640" alt="How big the program `write_floats` is: Nozomi 560 KB, Rust 431 KB, Go 2.1 MB, C++ 36 KB">
</picture>

<details><summary>All the numbers</summary>

| Program | Race | Size | Without symbols | Then packed with `gzip` | Nozomi / this |
| --- | --- | ---: | ---: | ---: | ---: |
| Nozomi | - | 560 KB | 395 KB | 181 KB | - |
| Rust (LTO) | same steps | 431 KB | 319 KB | 150 KB | 1.30x |
| Rust | same steps | 510 KB | 376 KB | 166 KB | 1.10x |
| Go | same steps | 2.1 MB | 2.0 MB | 1.2 MB | 0.26x |
| C++ | without checks | 36 KB | 35 KB | 3 KB | 15.70x |

</details>

## The Computer and the Run

| | |
| --- | --- |
| Processor | Apple M4 Max, 14 cores (aarch64) |
| Memory | 36 GiB |
| System | macOS 27.2.1 |
| Day | 2026-12-27 |
| Commit | `411ef15ccd1163b786ab0f623969f0f0fb9c62d3` |
| Used by other programs | at most 7% of the processors |
| Measured again | never |
| Nozomi against itself | no clear difference, at most 1.9% apart |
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
