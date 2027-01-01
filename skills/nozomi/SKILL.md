---
name: nozomi
description: Write, fix or review code in Nozomi (`.nz` files), a language that compiles to native code. It has Rust's ownership and OCaml's syntax. Read this before writing any Nozomi, because habits from Rust and OCaml give errors.
---

# Writing Nozomi

Run `nozomi guide` and read all of it before you write any Nozomi: it is the whole
language, with programs and what they print. In a checkout of Nozomi it is
`docs/language.md`. `nozomi guide Json` shows one module of the library.

Then:

1. Write the program.
2. Run `nozomi fix file.nz` before you read any error. It repairs what needs no decision, formats
   the file, and shows what is left. It may change a file that you name, committed or not.
3. Read what is left, change it, and go back to step 2, until `nozomi check file.nz` finds nothing.
