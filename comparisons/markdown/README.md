# Markdown to HTML

This program turns [CommonMark](https://commonmark.org) into HTML, and passes all 652
examples of its specification.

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
