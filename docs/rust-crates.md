# Using Rust Crates

List a crate in `package.toml`, next to your program:

```toml
[package]
name = "ids"

[rust]
regex = "1"
```

Then use it as if it were written in Nozomi:

```fsharp
use Rust.regex.Regex

/// Finds every `id=…` in a text, with the `regex` crate.
let find_ids (text: &String) : Result<Vector<String>, Error> =
  let pattern = try Regex.new r"id=(\d+)"
  let mut ids = Vector.new

  for found in pattern.captures_iter text
    if let Some id = found.get 1 then ids.push id.as_str

  Ok ids
```

What goes under `[rust]` is what Cargo has under `[dependencies]`. A
`package.lock` keeps the versions. Types, borrows and errors are checked as in
the rest of the program.

## Your Own Crates

A crate doesn't have to be on crates.io. Give the folder of one that you or your team
wrote, starting from `package.toml`:

```toml
[rust]
orders = { path = "../crates/orders" }
prices = { path = "../crates/prices", features = ["euro"] }
```

[examples/shop](../examples/shop) is a Cargo workspace with a crate, and next to it a
command-line tool in Nozomi that uses the crate's struct, enum and errors.

- After a change in the crate, `nozomi run`, `build` and `check` use the new one, and
  editors show what no longer fits. What didn't change isn't built again.
- The crate can take its version, edition and dependencies from its workspace, and
  have features and a build script.
- If two crates share a type, such as a `Price` that `orders` gives back, list both.
- Only a library can be used. A crate with only a `src/main.rs` needs a `src/lib.rs` too.

Nozomi builds the crates in `target/nozomi`, next to `package.toml`. It changes nothing
in the workspace, neither its `Cargo.lock` nor its `target`. So three things are separate:

- The versions of other crates. Nozomi picks its own, and keeps them in `package.lock`.
  To start with those of the workspace, copy its `Cargo.lock` to `package.lock`.
- `[profile]` and `[patch]` in the `Cargo.toml` of the workspace. They don't count here.
- The members. Cargo wants a `Cargo.toml` in each folder that `members = ["crates/*"]`
  finds, so put the Nozomi program somewhere else, or name it under `exclude`.

## Traits

A Rust trait brings its methods to Nozomi's own types: after
`use Rust.rand.seq.SliceRandom`, a Vector can `cards.shuffle &mut rng`.

With `rayon = "1"`, a Vector can give its items to a parallel iterator:

```fsharp
use Rust.rayon.prelude.*

let main () =
  let xs: Vector<i32> = [1, 2, 3]
  let total: i32 = xs.into_par_iter.sum
  print total
```

`for_each` and `reduce` work too. A callback that can run on several threads
can't change a captured variable or share an `Rc` or `Cell`. Some of these
errors are found only when the program is built. A parallel `map` that stores
its callback in the iterator is still unsupported.

## Examples

These programs run in the crate tests. The versions are the ones tried.

| Crate | Example |
| --- | --- |
| ureq 3.6 | [Send a GET and read the body](../tests/rust-crates/http/main.nz) over HTTP on the same machine, with default features off |
| blake3 1.8 | [Hash bytes and get the hex text](../tests/rust-crates/digest/main.nz) as a String |
| rayon 1.12 | [Sum a Vector and call a function for each item](../tests/rust-crates/parallel.nz) |
| itertools 0.14 | [Interleave two Vectors](../tests/rust-crates/interleave/main.nz) |
| serde 1, serde_json 1 | [Turn a struct into JSON and back](../tests/rust-crates/attributes/main.nz) |
| clap 4 | [Read the command line](../tests/rust-crates/attributes/cli.nz) into a struct |
| rusqlite 0.37 | [Keep notes in an SQLite database](../tests/rust-crates/database/main.nz), with the `bundled` feature |
| ratatui 0.29 | [Draw a box with text](../tests/rust-crates/screen/main.nz) |
| nalgebra 0.34 | [Calculate with vectors and a matrix](../tests/rust-crates/vectors/main.nz) |
| rand 0.9 | [Roll dice and shuffle cards](../tests/rust-crates/dice/main.nz) |
| indexmap 2 | [Fill a set that keeps its order](../tests/rust-crates/ordered/main.nz) |
| ignore 0.4 | [Find the rule that ignores a file](../tests/rust-crates/ignored/main.nz) |
| url 2 | [Take a URL apart](../tests/rust-crates/links/main.nz) |

rusqlite takes the values of a query as a list that is written out, `[id, count]`,
or as a tuple when their types differ, `(name, 2.5)`. For a list whose length isn't
known, use its `params_from_iter`.

Other examples tried include `chrono` 0.4 (`Utc.now`), `uuid` 1.30 (`new_v4`
with the `v4` feature), `walkdir` 2.5 (iterating over paths), `base64` 0.22 (`STANDARD.encode`) and `tempfile` 3.27 (write, seek and read). For the
last one, import `Rust.std.io.Write`, `Read`, `Seek` and `SeekFrom`.

In a generic Rust call such as `Rust.serde_json.to_string`, a Map becomes a
`HashMap` and a Set becomes a `HashSet`. Their order can change. A Rust
function that takes either of them by mutable reference is unsupported.

## Types That Borrow

What a Rust type has in its brackets counts, with the `&`s in it. The
`Match<&Glob>` of `ignore` borrows from the rules it came from, so those have to
stay as they are while it is used:

```fsharp
use Rust.ignore.Match
use Rust.ignore.gitignore.{Gitignore, Glob}

let find (rules: &Gitignore) (name: &String) : Match<&Glob> = rules.matched name false
```

A `Match<Glob>` is another type, and neither can be turned into the other. In such
brackets, `String` is Rust's own `String`, `&String` is a `&str`, and `&Vector<T>`
is a `&[T]`. Rust has more kinds of text and lists, such as `Cow<str>`, `PathBuf` and
`&std::string::String`. Nozomi has no name for a type with one of those in its brackets.
Use such a value in the function that gets it, or take out what is in it.

A type parameter with a default is written only if a field or a variant has it: the
`S` of `url`'s `Host<S = String>`, but not the hasher of an `IndexMap`.

## Derives

A struct or an enum gets a Rust derive by its path. Here is JSON, with
`serde = { version = "1", features = ["derive"] }` and `serde_json = "1"`:

```fsharp
use Rust.serde_json.{from_str, to_string}

struct User deriving Rust.serde.Serialize, Rust.serde.Deserialize
  name: String
  tags: Vector<String>
  boss: User?

let main () =
  let ada = User { name: "ada", tags: ["math"], boss: None }
  let bob = User { name: "bob", tags: [], boss: Some ada }
  let text = try to_string bob
  print text
  let back: User = try from_str text
  print back.boss.unwrap.name
```

It works with Nozomi's own String, Vector and Map: Rust gets a twin of the type,
with its own ones in it. The derived trait's functions are there too, so a struct
that derives `Rust.clap.Parser` can read the command line with `Args.parse`.

The attributes of a derive go above the type, a field or a variant, one to a line.
Rust gets them as they are, and the `///` comments too, which `clap` shows for `--help`:

```fsharp
use Rust.clap.Parser

/// Copies files.
#[command(version)]
struct Args deriving Rust.clap.Parser
  /// Show each file.
  #[arg(short, long)]
  verbose: bool
  /// How many to copy at once.
  #[arg(long, default_value_t = 4)]
  jobs: u32
  files: Vector<String>

let main () =
  let args = Args.parse
  print "#{args.jobs} #{args.files:?}"
```

A type can only have the attributes that its own derives know. `version`, `about` and
`author` of `clap` come from `[package]` in `package.toml`. What an attribute names is
Rust's: `#[serde(skip_serializing_if = "Option::is_none")]` works, and
`#[serde(default = "make")]` can't find a Nozomi function `make`. A named field of a
variant with an attribute has a line of its own:

```fsharp
#[serde(tag = "kind")]
enum Shape deriving Rust.serde.Serialize
  | Circle {
      #[serde(rename = "r")]
      radius: f64,
    }
  | Empty
```

## Rust's Own Library

Rust's own library is there too, without a `package.toml`. Nozomi reads it from
its source, which `rustup component add rust-src` installs, and which the Rust that
Nozomi downloads has:

```fsharp
use Rust.std.thread.spawn

let main () =
  let names = ["ada", "bob"]
  let count = spawn move fun () -> names.len
  print "#{count.join |> .unwrap}"
```

## What Is Missing

- Macros.
- Your own crates under a `.cargo/config.toml` that sets `[build] target`.
- Async functions, so async crates such as `tokio` don't work.
- Some associated types of Rust's own traits. `J::Item` and `J::IntoIter` work
  if all that a function wants of `J` is that a `for` can go over it. Give it a
  Vector: a Map or a Range needs `.to_vector` or `.collect` first.
- Functions that need a type with another default than the usual one, such as an
  `IndexMap` with its own hasher.
- Functions that take borrows of texts or lists inside a list, as in `&[&[String]]`.
- A value whose type has no name, such as one with a closure or a `ParseIntError` in
  its brackets, can be used only where it is made. It can't be shown, stored or
  given to a function of yours, and what is in it can't be taken out.
- `check` doesn't know which traits a Rust function wants of its arguments. If one is
  missing, `run` and `build` say so. A Nozomi range isn't a Rust `RangeBounds`, for
  example, so `get_range` of an `IndexMap` can't be called.
