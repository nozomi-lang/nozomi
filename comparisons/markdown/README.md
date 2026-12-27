# Markdown to HTML, Raced Against `pulldown-cmark`, `comrak` and `md4c`

This program turns [CommonMark](https://commonmark.org) into HTML, and passes all 652
examples of its specification. It has about 1,100 lines, without empty ones and comments, and a
table of the 2,125 names that HTML has for characters.

```sh
cd comparisons/markdown
nozomi build
target/release/markdown README.md > readme.html
```

Without a file it reads what is piped in, and several files become one HTML text.
`nozomi test` runs the [examples](spec).

## How It Works

- [line.nz](src/line.nz) knows how far a line is indented, and [blocks.nz](src/blocks.nz)
  goes through the text line by line and finds the quotes, lists, code and paragraphs. The
  result is a flat list in which a quote has a start and an end, and no tree. So there is no
  recursion, and a text that is nested a million deep can't fill the stack.
- [inlines.nz](src/inlines.nz) finds what is in one paragraph: emphasis, links, code and
  tags. It gives a list of marks, each with its place in the text.
- [page.nz](src/page.nz) writes both as HTML.
- [links.nz](src/links.nz), [tags.nz](src/tags.nz), [raw_html.nz](src/raw_html.nz) and
  [entities.nz](src/entities.nz) read one kind of thing each.

The parts of the text are lent and not copied. Only a paragraph is put together from its
lines, always in the same `String`.

A long text takes as long as its length says, whatever is in it. A million `[`, or quotes in
quotes in quotes, are no exception. A search that finds nothing isn't made twice, and
[the tests](../../crates/nozomi/tests/comparisons.rs) check that eight times as much text
takes about eight times as long.

## The Race

```sh
cargo build --release
python3 comparisons/markdown/race.py
```

This builds all four programs, fetches the documents, compares the HTML, and measures. The
Rust crates run in [two small programs](race) that do nothing else, and `md4c`, which is in C,
in its own `md2html`. All have only what is in CommonMark, without tables and other extensions.

|  | size | Nozomi | pulldown-cmark | comrak | md4c | against pulldown-cmark | against comrak | against md4c |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| the documentation of Node.js | 3,706 KB | 19.3 ms | 17.3 ms | 31.5 ms | 17.8 ms | 1.11x slower | 1.63x faster | 1.08x slower |
| the Rust book | 1,221 KB | 7.5 ms | 7.1 ms | 10.4 ms | 6.7 ms | no clear difference | 1.40x faster | 1.12x slower |
| the Rust book in Japanese | 2,394 KB | 8.9 ms | 8.8 ms | 13.2 ms | 8.1 ms | no clear difference | 1.48x faster | 1.10x slower |
| the specification of CommonMark | 205 KB | 3.6 ms | 3.5 ms | 4.3 ms | 3.4 ms | no clear difference | 1.18x faster | no clear difference |
| a note of ten lines | 1 KB | 2.7 ms | 2.7 ms | 2.6 ms | 2.5 ms | no clear difference | no clear difference | 1.09x slower |

Medians of 6 to 30 runs in turns: an Apple M4 Max with 14 cores, macOS 27.2, pulldown-cmark
0.13.6, comrak 1.4.0 and md4c 0.6.0. The computer had a little other work, with a load of
about 4. A difference that is smaller than the noise isn't called one. About 2.5 ms of each
time is the start of the program.

- **`md4c` is the fastest** in most rows. It builds no list and no tree, and calls a function for
  each part that it finds. It needs the least memory too: 12 MB, next to 21 MB for Nozomi,
  25 MB for `pulldown-cmark` and 45 MB for `comrak`.
- **`pulldown-cmark` is 1.11x faster** on the longest document. It uses SIMD to look for the
  characters that mean something, and the Nozomi program goes through them one by one.
- **`comrak` is slower**, and can do more: it makes a whole tree, which a program can change.
  This one can only write HTML.
- **The HTML is the same** as that of both crates in all five documents. `md4c` differs in 22
  places. If an HTML comment goes over the end of a line, it writes the comment as text, and a
  tab at the start of a line of code becomes spaces. For the comparison, `&quot;` counts as `"`,
  and outside of code a line break as a space.

The documents are the [API documentation of Node.js](https://github.com/nodejs/node), which has
the MIT license, and the [Rust book](https://github.com/rust-lang/book) and its
[Japanese translation](https://github.com/rust-lang-ja/book-ja), which have MIT and Apache 2.0.
The script fetches them, always the same commits, and they aren't in this repository.

## What It Can't Do

It knows CommonMark and nothing else: no tables, no footnotes and no `~~struck out~~` text. It
writes the HTML that is in a text as it is, also a `<script>`. So don't show the result of a
text that you don't trust without cleaning it first.
