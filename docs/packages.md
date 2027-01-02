# Using Packages

A program can use code from other folders and Git repositories. List them in
`package.toml`:

```toml
[package]
name = "shop-app"

[dependencies]
shop = { path = "../shop" }
words = { git = "https://example.org/words", tag = "v1" }
```

`nozomi add` writes such a line for you:

```sh
nozomi add --path ../shop
nozomi add --git https://example.org/words --tag v1
```

The package says its name itself. For another one, put it first: `nozomi add my-words --git …`.

A repository can have several packages, each in a folder of its own. Say its name, and
Nozomi finds the folder:

```sh
nozomi add http --git https://example.org/tools
```

If no package there has the name, it is the one at the top. All packages that a program
uses from one repository are at the same commit.

`nozomi test` runs the tests of a package in its own folder, so a test can read a file next to it,
wherever you run the command from.

Then `use` what you need. A name like `my-shop` is `MyShop` in code:

```text
use Shop.Order
use Words.shout
```

Or `use` the whole package, and write its name in front, as with a module of the library:

```text
use Shop

let main () =
  let order = Shop.Order.new 7
```

If a package has a type of its own name, such as a `Shop.Shop`, `Shop` is that type too.

There is no registry of packages yet. A `git` package can say which `tag`,
`branch` or `rev` it wants, and is otherwise the newest commit. `package.lock`
keeps the commit that was found, so everyone who works on the program gets the
same one.

## Packages of Nozomi

| Package | What it does |
| --- | --- |
| [http](../packages/http) | Asks servers on the web, over HTTP and HTTPS, and is a server, over HTTP |

```sh
nozomi add http --git https://github.com/nozomi-lang/nozomi
```

## Changing What a Program Uses

These also work for [Rust crates](rust-crates.md), and keep `package.lock` up to date:

```sh
nozomi add regex       # the newest version, or `regex@1.10`
nozomi remove words
nozomi update          # newer versions of everything
nozomi update regex    # only of this one
```

Each says what it changed. The rest of `package.toml` stays as you wrote it, with its
comments. If something goes wrong, such as a package that isn't there, both files stay as
they were.

`nozomi update` moves a Git package to the newest commit of its branch, and a crate to the
newest version that its line allows: for `regex = "1"`, that is never `2.0`. A package in a
folder is always used as it is there.

## The Same Everywhere

Commit `package.lock`. Then two flags of `run`, `build`, `check` and `test` make sure that a
program is built from exactly that, in CI for example:

- `--locked` fails if there is no `package.lock`, or if it doesn't fit `package.toml`.
- `--offline` never uses the network, and fails if something isn't on this computer yet.

```sh
nozomi build --locked --offline
```

For `nozomi run`, they go before the file: what follows it is for the program.

## Known Holes

[`cargo audit`](https://rustsec.org) and [`cargo deny`](https://embarkstudios.github.io/cargo-deny/)
know the holes that were found in Rust crates, and fail if a version in `package.lock` has one. The
second one needs a `nozomi check` before it. Neither knows packages that are written in Nozomi.

```sh
cargo audit --file package.lock
cargo deny --manifest-path target/nozomi/Cargo.toml check advisories
```

## Writing a Package

`nozomi new --lib pricing` makes one, with a small function, a `#[test]` and the
`src/lib.nzi` that lists it. `nozomi init --lib` does the same in the current folder,
and overwrites nothing. `nozomi check` and `nozomi test` work in it.

A package has a `package.toml` and starts at `src/lib.nz`. Next to it,
`src/lib.nzi` lists what others can use, and nothing else of the package is
public:

```text
package.toml
src/lib.nz        mod Order, mod Prices, and its own functions
src/lib.nzi
src/order.nz
src/order.nzi
src/prices.nz     no .nzi: only for the package itself
```

```text
use Crate.Order.Order

/// How the shop greets.
val greeting : () -> String
```

The `use` line shows the type `Order` of the module `Order`, so that others write
`use Shop.Order`. It brings the methods that `order.nzi` lists. One of them can be
for the package only:

```text
impl Order
  val total : &self -> u32
  package val audit : &self -> usize
```

An [example](language.md#tests) in the docs can use the package by its name, as the
programs of others do. `nozomi test` runs this one in the package itself:

```text
/// The number in a text.
///
///     assert (Shop.parse "12").is_ok
val parse : &String -> Result<u64, String>
```

`nozomi interface --write src/order.nz` makes the interface of a module that has none. The tests of a package
run there, and not in the programs that use it. The same goes for its warnings.

## Rust Crates

A package lists the Rust crates it needs under its own `[rust]`. If two packages
ask for the same crate in different ways, the program decides, with a line for
that crate in its own `[rust]`.
