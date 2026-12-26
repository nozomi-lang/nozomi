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

Then `use` what you need. A name like `my-shop` is `MyShop` in code:

```text
use Shop.Order
use Words.shout
```

There is no registry of packages yet. A `git` package can say which `tag`,
`branch` or `rev` it wants, and is otherwise the newest commit. `package.lock`
keeps the commit that was found, so everyone who works on the program gets the
same one. To move to a newer one, remove its lines from `package.lock`.

## Writing a Package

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

`nozomi check` and `nozomi test` work in the folder of a package, and `nozomi
interface src/order.nz` writes a draft of an interface. The tests of a package
run there, and not in the programs that use it. The same goes for its warnings.

## Rust Crates

A package lists the Rust crates it needs under its own `[rust]`. If two packages
ask for the same crate in different ways, the program decides, with a line for
that crate in its own `[rust]`.
