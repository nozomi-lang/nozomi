# Using Rust Crates

This page starts with what most programs need: a crate, [JSON and the command
line](#json-the-command-line-and-errors), and [crates of your own](#your-own-crates). The rest is
for looking up: [async crates](#async-crates), [what to write instead of a
macro](#instead-of-a-macro), [a crate in Nozomi for a Rust project](#calling-nozomi-from-rust), and
[what is missing](#what-is-missing).

List a crate in `package.toml`, next to your program:

```toml
[package]
name = "ids"

[rust]
regex = "1"
```

`nozomi add regex` does that too, with the newest version, and `nozomi add clap --features derive`
chooses features.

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

A `use` can also name a whole module, or a whole crate. Then the names in it have a short path, for
types too:

```fsharp
use Rust.crossterm.event

let is_escape (what: &event.Event) : bool =
  match what with
    | event.Event.Key key -> key.code == event.KeyCode.Esc
    | _ -> false
```

After a dot, a word of the language is a name as any other: `Ordering.Equal.then .Less`,
`parsed |> .type` and `use Rust.syn.token.type.Kind`.

What goes under `[rust]` is what Cargo has under `[dependencies]`. A
`package.lock` keeps the versions. Types, borrows and errors are checked as in
the rest of the program.

## JSON, the Command Line and Errors

A struct or an enum gets a Rust derive by its path. Here is JSON, after
`nozomi add serde --features derive` and `nozomi add serde_json`:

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

This prints:

```text
{"name":"bob","tags":[],"boss":{"name":"ada","tags":["math"],"boss":null}}
ada
```

The attributes of a derive go above the type, a field or a variant, one to a line.
Rust gets them as they are, and the `///` comments too, which `clap` shows for `--help`.
This reads the command line, after `nozomi add clap --features derive`:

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

A derive can also write the text of a value. With `thiserror = "2"`, `print` and `#{…}` show
what the attribute says:

```fsharp
enum StoreError deriving Rust.thiserror.Error, Debug
  #[error("no key `{0}`")]
  | Missing String

let main () = print (StoreError.Missing "tea")
```

[More about derives](#more-about-derives) has the rest.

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
- If two crates share a type, such as a `Price` that `orders` gives back, list both to write
  its name. Its values work without that: you can keep them and call their methods.
- Only a library can be used. A crate with only a `src/main.rs` needs a `src/lib.rs` too.

The first `nozomi check`, `run` or `build` takes longest: it builds the crates, and reads what is
in those that the program uses. In a terminal it says so, as in `reading serde, serde_json`.
After that, it only does this for what changed. To build a crate also runs its `build.rs` and its
macros, with `check` and in the editor too, so look at a project that you don't trust
[before you open it](../SECURITY.md).

In an editor, hover shows the first paragraph that a crate's author wrote about a name, and go to
definition opens the crate's source.

Nozomi builds the crates in `target/nozomi`, next to `package.toml`. It changes nothing
in the workspace, neither its `Cargo.lock` nor its `target`. So three things are separate:

- The versions of other crates. Nozomi picks its own, and keeps them in `package.lock`.
  To start with those of the workspace, copy its `Cargo.lock` to `package.lock`.
- `[profile]` in the `Cargo.toml` of the workspace, and a `[build] target` in its
  `.cargo/config.toml`. They don't count here, but its `[patch]` tables do. If a patch doesn't
  fit the version that a crate needs, a warning says so.
- The members. Cargo wants a `Cargo.toml` in each folder that `members = ["crates/*"]`
  finds, so put the Nozomi program somewhere else, or name it under `exclude`.

## Traits

A Rust trait brings its methods to Nozomi's own types: after
`use Rust.rand.seq.SliceRandom`, a Vector can `cards.shuffle &mut rng`, and
`cards[1..].shuffle &mut rng` leaves the first card where it is. A trait can be there for a tuple
too: `(StatusCode.NOT_FOUND, "no tea").into_response` with the `IntoResponse` of `axum`.

As in Rust, these methods are only there in a file with the `use`. A method that Nozomi's type has
itself comes first: with `use Rust.itertools.Itertools`, `names.sorted` is still the one of the
Vector. The name of the trait calls the other one, as in Rust: `FileExt.lock &file` where a `File` has
a `lock` too.

Two traits can give a Rust type a method of the same name. The file of the call says which one it
means: where `Heat` and `Water` both have a `level`, a file with a `use` of `Water` gets the one of
`Water`, whatever other files name. A file that names both traits, or neither, gets an error with
their names. There, `Heat.level kettle` says which one. A method that only the trait writes, such as
the `read_exact` of `Rust.std.io.Read`, is there in the files that name the trait.

A Rust type can have a field and a method of one name. As in Rust, `style.fg` is the
field, and `style.fg Color.Green` calls the method.

A function of yours can take any type with a trait of a crate, and call its methods:
`let quotes<D: Dialect> (d: &D) = d.is_identifier_start 'a'`. The trait can have no types in its
brackets, and a method that is generic itself can't be called this way.

With `rayon = "1"`, a Vector can give its items to a parallel iterator:

```fsharp
use Rust.rayon.prelude.*

let main () =
  let xs: Vector<i32> = [1, 2, 3]
  let squares: Vector<i32> = xs.par_iter.map (fun x -> x * x) |> .collect
  let total: i32 = squares.into_par_iter.filter (fun x -> x > 1) |> .sum
  print total
```

`names.par_iter.filter (fun n -> n.len > 4) |> .collect` can give a `Vector<&String>`, if its type is
written: these are the texts of `names`, not copies. For a `Vector<String>`, `.cloned` goes before
`collect`.

`filter_map`, `flat_map`, `for_each`, `reduce` and others work too. A callback that can run on
several threads can't change a captured variable or share an `Rc` or `Cell`.

A step such as `xs.par_iter.map f` can have a name, but it can't leave the function that makes
it: it holds the type of a `fun`, which has no name. So no function of yours can take or return
it, and no struct can keep it. Each `fun` has a type of its own in Rust, so the two sides of an
`if` can't give different steps. Put the `if` into the `fun`.

Where a crate wants a `fn(&str) -> bool`, also as the default of a type, a `fun` can use only its
parameters, functions and each `const`, and `nozomi check` says so:

```fsharp
use Rust.zip.read.ExtractOptions

const INSIDE = "release"

let options () : ExtractOptions =
  ExtractOptions.default.with_root_dir_filter (fun path -> path.ends_with INSIDE)
```

The threads of a `par for`, and a Rust function that starts threads, can share a value of a
Rust crate if Rust allows it, also in a `Mutex` or a Map. An `Rc` stays on its thread, and a
`Cell` needs a `Mutex` around it: `nozomi check` says so. Any thread can call a function that a
struct or a Vector of yours keeps, so it can't use an `Rc` either.

## Rust Traits for Your Types

A crate often asks for a type of yours that can do what a trait says. Write an `impl` for
it, as for a trait of your own. Here for the trait `System` of a crate `my_engine`:

```rust
pub trait System {
    fn step(&mut self, dt: f32);
    fn name(&self) -> &str;
    fn is_done(&self) -> bool { false }
}
```

```fsharp
use Rust.my_engine.{World, System}

struct Physics
  speed: f32
  height: f32

impl System for Physics
  let step &mut self (dt: f32) =
    self.speed += 9.81 * dt
    self.height -= self.speed * dt

  let name &self = "physics"

let main () =
  let mut world = World.new
  world.add (Physics { speed: 0.0, height: 20.0 })
  world.tick 0.1
```

- Leave out a method that Rust has a body for, or write your own.
- For a trait with an associated type, write `type Item = String`.
- The types are Nozomi's: a `&str` is a `&String`, and a `&[u32]` is a `&Vector<u32>`. They
  aren't copied. What a method changes in a `&mut String` or a `&mut Vector<String>` is given
  back to Rust when it ends.
- A method can return a `Result` with `Error` where Rust has a `Box<dyn Error>` or an
  `io::Result`.
- If a method doesn't fit, the error shows the one of the trait, and the first line to write.
- `Rust.std.io.Read` can't be implemented yet: its `read` changes a part of a list. Give Rust a
  `Cursor` with the bytes instead.
- Rust lends an argument only for the call. If a method keeps it, `nozomi check` says so, and
  a copy made with `.clone` helps.
- For a trait that needs `'static`, a type can't have a borrow in it. For one that needs `Send`
  or `Sync`, everything in it must be allowed on other threads, as for `par`.

An `impl Display` or `impl Iterator` of yours counts in Rust too, and so do `Clone`, `Debug`,
`Default`, `Eq`, `Ord` and `Hash`: `Rust.std.mem.take` leaves your `default` behind. For an
error type, write `impl Rust.std.error.Error for TooLong` next to its `Display`.

A function that takes an `impl Iterator` or an `impl IntoIterator` gets the iterator itself, and
asks for one item after the other. So this one needs no end:

```rust
pub fn first_of(count: usize, numbers: impl Iterator<Item = u32>) -> Vec<u32> {
    numbers.take(count).collect()
}
```

```fsharp
use Rust.my_engine.first_of

struct Powers
  at: u32

impl Iterator for Powers
  type Item = u32

  let next &mut self =
    let power = self.at
    self.at *= 2
    Some power

let main () =
  print "#{first_of 3 (Powers { at: 1 }):?}"
  print "#{first_of 3 ((Powers { at: 1 }).map fun n -> n + 1):?}"
```

- A Vector and a Range work too. For a type with only an `iter`, write `.collect`.
- The function takes the iterator, as `for` does. `&names` only lends it the items of a Vector.
  For numbers that the result keeps, as a stream does, write `.clone`.
- Rust can ask for the items after steps such as `.map` only if it doesn't keep them, and if
  the other arguments are plain values. Otherwise they are all made before the call.
- Write `.collect` for a function that wants more than the next item, such as a
  `DoubleEndedIterator` or an iterator with `Clone`, and for a `Box<dyn Iterator>` or a `&mut`
  to an iterator.

A loop borrows from a type of a crate too, and takes its items only with `move`. In a few types
these are others: `for (name, value) in headers` gives each name of a `HeaderMap`, and after
`move headers`, `name` is an Option that is `None` if the name is the same as before.

An `impl Iterator` that a crate gives makes one item after the other in a `for` and in a chain.
With a name, it is a Vector of all items. `.lazy` keeps the iterator itself, for one use, so it
can have no end:

```rust
pub fn numbers_from(first: u32) -> impl Iterator<Item = u32> {
    first..
}
```

```fsharp
use Rust.my_engine.numbers_from

let main () =
  let numbers = (numbers_from 5).lazy
  for n in numbers
    if n > 7 then break
    print n
```

In an `Option` or a `Result`, take it out first, as in `(try numbers_after text).lazy`. With an
`if let`, it has a name and is a Vector.

What can't be implemented yet: a trait with lifetimes in its brackets, or with types that have
no usual one there, as `T` has in `ApplicationHandler<T = ()>`; an `unsafe trait`; one that
needs a constant; and one with a method that is generic, or takes or returns a function or an
`impl Trait`. A method can't return a `&u32` or another borrow of a type that
is `Copy`, and one of a type with a Rust derive can't return a borrow at all.

## Functions That Rust Keeps

Some Rust functions keep the function they get, and call it later. Give them a `move fun`,
which takes what it uses along. It can change what it has, and the next call sees that:

```rust
impl Game {
    pub fn on_frame(&mut self, f: impl FnMut(u64) -> bool + 'static) { … }
}
```

```fsharp
use Rust.my_engine.Game

struct Clock
  frames: u32

let main () =
  let mut game = Game.new
  let mut clock = Clock { frames: 0 }

  game.on_frame move fun frame ->
    clock.frames += 1
    clock.frames < 100

  game.run
```

If the crate opens a window, `package.toml` also needs
[`main-thread = true`](commands.md#on-the-main-thread).

`nozomi check` finds what can't work:

- It can't borrow, so a text or a list that is a borrow needs a `.clone` before it. It can't
  use a function value either. A function of a module is fine.
- It can't change a number of its own: a `move fun` has only a copy of that, so keep the number
  in a struct, as here.
- For an `Fn`, it can't change anything. For an `FnMut`, it can't give away what it has,
  since it can be called again.
- If Rust can call it on another thread, what it has must be allowed there: an `Arc` and not
  an `Rc`.

## Functions That Change What Rust Lends

A function can change what Rust lends it with a `&mut`, also a part of it, such as the rows that
`rayon` gives to all cores. It needs no `mut`:

```fsharp
use Rust.rayon.prelude.{IndexedParallelIterator, ParallelIterator, ParallelSliceMut}

let main () =
  let mut picture = Vector.filled 6 0u8

  picture.par_chunks_mut 3 |> .enumerate |> .for_each fun (y, row) ->
    row[0] = u8.truncate_from y + 7

  print "#{picture:?}"
```

This prints `[7, 0, 0, 8, 0, 0]`. The function has a Vector or a String of its own, and it goes back
to its place when the function ends. For a slice, as here, that copies the items twice. A list that
holds borrows can only be read.

Rust lends it only as long as the function runs. So a function that gives a part of it back, such as
`&a[0]`, has to give a copy: `a[0].clone`.

Text, lists and types with a derive have another form in Rust. A list of those goes back when the
statement ends, so use `names.par_iter_mut` in the statement that makes it: `nozomi check` refuses
a name for it.

## Examples

These programs run in the crate tests. The versions are the ones tried. [Rust Crates We
Tried](rust-crates-tried.md) has 40 more examples, and what to do where one needs another way. For
a whole program with six crates, see [examples/purse](../examples/purse).

| Crate | Example |
| --- | --- |
| ureq 3.6 | [Send a GET and read the body](../tests/rust-crates/http/main.nz) over HTTP on the same machine, with default features off |
| blake3 1.8 | [Hash bytes and get the hex text](../tests/rust-crates/digest/main.nz) as a String |
| rayon 1.12 | [Change, choose and collect items on all cores](../tests/rust-crates/parallel_map.nz) |
| itertools 0.14 | [Interleave two Vectors](../tests/rust-crates/interleave/main.nz), [take items in pairs](../tests/rust-crates/tuples/main.nz) |
| serde 1, serde_json 1 | [Turn a struct into JSON and back](../tests/rust-crates/attributes/main.nz) |
| clap 4 | [Read the command line](../tests/rust-crates/attributes/cli.nz) into a struct |
| rusqlite 0.37 | [Keep notes in an SQLite database](../tests/rust-crates/database/main.nz), with the `bundled` feature |
| ratatui 0.29 | [Draw a box with text](../tests/rust-crates/screen/main.nz), and [a widget of your own](../tests/rust-crates/screen/widget.nz) |
| nalgebra 0.34 | [Calculate with vectors and a matrix](../tests/rust-crates/vectors/main.nz) |
| rand 0.9 | [Roll dice and shuffle cards](../tests/rust-crates/dice/main.nz) |
| indexmap 2 | [Fill a set that keeps its order](../tests/rust-crates/ordered/main.nz) |
| ignore 0.4 | [Find the rule that ignores a file](../tests/rust-crates/ignored/main.nz) |
| url 2 | [Take a URL apart](../tests/rust-crates/links/main.nz) |

rusqlite takes the values of a query as a list that is written out, `[id, count]`,
or as a tuple when their types differ, `(name, 2.5)`. For a list whose length isn't
known, use its `params_from_iter`. Values with a name are pairs in a list that is lent:
`&[(":id", &id), (":count", &count)]`. If their types differ, make each value
[a `dyn`](#values-of-different-types) first.

Other examples tried include `chrono` 0.4 (`Utc.now`), `uuid` 1.30 (`new_v4`
with the `v4` feature), `walkdir` 2.5 (iterating over paths), `base64` 0.22 (`STANDARD.encode`) and `tempfile` 3.27 (write, seek and read). For the
last one, import `Rust.std.io.Write`, `Read`, `Seek` and `SeekFrom`.

In a generic Rust call such as `Rust.serde_json.to_string`, a Map becomes a
`HashMap` and a Set becomes a `HashSet`. Their order can change. A Rust
function that takes either of them by mutable reference is unsupported, and so is one of yours
that Rust calls with such a reference.

A function of yours that Rust calls with a `&HashMap` or a `&HashSet` gets a Map or a Set of its
own, with a copy of everything in it, for each call. A filter of `tera` is such a function:

```fsharp
use Rust.tera.{Context, Tera, Value}

let shout (value: &Value) (_args: &Map<String, Value>) : Result<Value, Rust.tera.Error> =
  Ok value.clone

let main () =
  let mut tera = Tera.default
  tera.register_filter "shout" shout
  print (try tera.render_str "{{ 1 | shout }}" &Context.new)
```

## Values of Different Types

A Rust function can take values of different types in one list, as long as they all have a trait:
`postgres` has a `&[&(dyn ToSql + Sync)]` for the values of a query. In Rust `&[&name, &price]` is
enough. Here you write `dyn` before each one:

```fsharp
let add (db: &mut Client) (name: &String) (price: i32) : Result<u64, Error> =
  Ok (try db.execute "INSERT INTO tea VALUES ($1, $2)" &[dyn &*name, dyn &price])
```

A `dyn` can have a name too, whose type says which trait it is for. It has the methods of that trait:

```fsharp
let name: &dyn ToSql = dyn &tea.name
```

Rust can't look into a text of Nozomi. So the `dyn` of a text, or of a value with one in it such as
a `String?`, leads to something that is made for Rust and is gone at the end of the block. It can't
be returned or put into a list that has a name. The `dyn` of a number, of your own type or of a
Rust type lasts as long as the value itself. A `&mut dyn` of a text or a list isn't supported.

A struct or a list can keep a `Box<dyn Rule>` that a crate gives. Only Rust can put a value in one, so a
crate of yours needs a function for your types, such as
`pub fn boxed(rule: impl Rule + 'static) -> Box<dyn Rule> { Box::new(rule) }`:

```fsharp
struct Desk
  rules: Vector<Box<dyn Rule>>

impl Desk
  let add &mut self (limit: Limit) = self.rules.push (boxed limit)
```

## Paths and Other Texts

Rust has many types for text. A `PathBuf`, an `OsString` and a `Cow<str>` are each a `String`
in Nozomi, and so are borrows of them, also in an Option, a Result, a tuple or a Vector.
An `impl AsRef<str>` or an `impl Into<String>` that a function gives is one too.
Functions and structs of yours can take, keep and return them. Here with `url = "2"` and
`walkdir = "2"`:

```fsharp
use Rust.url.Url
use Rust.walkdir.DirEntry

struct Page
  url: Url
  pairs: Vector<(String, String)>

let path_of (entry: DirEntry) : String = entry.into_path
let file_of (page: &Page) : Result<String, ()> = page.url.to_file_path
let page (url: Url) = Page { pairs: url.query_pairs.collect, url }
```

- What Rust gives away isn't copied: a `PathBuf`, an `OsString`, a `String`, and a `Cow`
  that owns its text. Given away to Rust again, it isn't copied either, so a path can go
  through your functions from one crate to another.
- What Rust only lends is copied: a `&Path`, a `&OsStr`, and a `Cow` that borrows its text.
  [`nozomi why alloc`](commands.md#what-gets-memory) shows where. A `&str` and a list of
  numbers are copied only if they are kept. A function can lend them too, as in
  `let text (url: &Url) : &String = url.as_str`.
- A function that only carries a value gets your own one as it is, also a `Vector<String>` or a
  Map, whose items would have to become Rust's one by one. In `join` of `rayon`, that is what
  the two functions give: Rust asks only that it is `Send`. They can give borrows too, as in
  `join (fun () -> &names[..5]) (fun () -> words_of text)`. Where Rust makes a value of its own
  from what your function gives, it can't be a borrow: give a copy, made with `.clone`.
- A path doesn't have to be UTF-8, and a `String` does. Each part of a path that isn't
  becomes a `�`, without an error, so that `String` is no longer the name of the file. If you
  need such files, give Rust the value that has the path, such as the `DirEntry`.

What is in the brackets of a value's type is found from how the program uses the value, or from
what the crate asks of it. If neither says it, as for a `BTreeMap.new` in which nobody puts
anything, write it: `let all: BTreeMap<String, u32> = BTreeMap.new`.

`parse` makes a value of a Rust type that has `FromStr`, if something says which type it is.
As for numbers, the error is a text. `T.from_str` gives the error of the crate:

```fsharp
use Rust.std.net.IpAddr

let read (text: &String) : Result<IpAddr, String> = text.parse
```

`==` compares a Rust value with one of another type if its crate can do that, such as the
`Bytes` of `bytes` with a text: `name == "tea"`.

## Durations

Rust's `Duration` is the one of Nozomi. `secs 5` goes to every crate, and what a crate gives
works with `Time.sleep`, `within`, `+`, `==` and `print`, also in an Option, a list, a field or
a function:

```fsharp
use Rust.reqwest.Client

let client () : Result<Client, Error> = Ok (try (Client.builder |> .timeout (secs 5) |> .build))
```

- Rust's own functions are there by its name: `Rust.std.time.Duration.from_secs_f64 2.5`. So
  are its methods, such as `time.as_secs_f64`, in a program that uses this name. `as_secs` is
  the one of Nozomi, which gives 1.5 for `millis 1500`, where Rust's gives 1.
- Nozomi's holds up to 584 years, and Rust's more. A longer one from a crate, such as
  `Duration.MAX`, stops the program with an error.
- Rust's has no `Display`, so a function that wants one takes the text instead: `"#{time}"`.

## Ranges and Lists of Fixed Length

A range that is written out in the call can also be one of floats, which Nozomi doesn't have
elsewhere. With `rand = "0.10"`:

```fsharp
use Rust.rand.RngExt

let main () =
  let mut rng = Rust.rand.rng
  let part: f64 = rng.random_range (0.0..1.0)
  print (part < 1.0)
```

The same goes for a range of texts, such as the keys of a database: `items.range ("a"..="c")`.

A list that is written out can be an array, such as Rust's `[i32; 4]`. So
`SmallVec.from [1i32, 2, 3, 4]` works, and `SmallVec.from &numbers` copies from a list of any
length. In a tuple it can be one too: `SocketAddr.from ([127u8, 0, 0, 1], 80u16)`.

Such an array can also come back. A pattern with as many items always matches, so it needs no
`else`, and it says how many you want where the function leaves that open. With
`ratatui = "0.30"`:

```fsharp
use Rust.ratatui.layout.{Constraint, Layout, Rect}

let parts (area: Rect) =
  let [top, rest] = (Layout.vertical [Constraint.Length 1, Constraint.Fill 1]).areas area
  (top, rest)
```

The array can also be a field, `let [r, g, b, _] = pixel.0` with `image`, or a part of a tuple,
`let (_, [key, value]) = found.extract` with `regex`.

What Rust compares with an array can be compared with a list of any length, as in
`hash == expected` with `sha2`. A longer or shorter list isn't equal.

## Constants

A `const` can use the constants of a crate, and call what Rust marks as `const`:

```fsharp
use Rust.std.net.Ipv4Addr
use Rust.std.num.NonZeroU32
use Rust.std.time.Duration

const HOME = Ipv4Addr.new 127 0 0 1
const PAUSE: Duration = Duration.from_secs 5
const TRIES = NonZeroU32.new 3 |> .unwrap

let main () = print "#{HOME} #{PAUSE:?} #{TRIES}"
```

`rustc` works them out before the program runs, so a use costs nothing. If one stops, as with
`NonZeroU32.new 0`, `nozomi check` says so. They can get numbers, texts, lists of them and other
values of Rust. Something that changes, such as a `Mutex`, can't be a constant.

A constant of a crate lasts as long as the program if you lend it: a value can keep the `&STANDARD`
of `base64`. If something in it can change, each use is a value of its own, which needs a name.

Nothing that the whole program shares is made at its first use, as a `LazyLock` does in Rust. Make
a `Regex` in `main` and pass it along:

```fsharp
use Rust.regex.Regex

let count (word: &Regex) (text: &String) = (word.find_iter text).count

let main () =
  let word = Regex.new "[a-z]+" |> .unwrap
  print (count word "green tea")
```

## What Rust Writes in Another Way

A call takes no types in brackets. What Rust says with them, as in `world.get::<&Place>(one)`,
follows from the type of the result. With `hecs = "0.10"`:

```fsharp
let place: Ref<Place> = (world.get one).unwrap
let (place, count): (&mut Place, &u32) = (world.query_one_mut one).unwrap
```

Some types aren't in the result, as in `bytes.read_u16::<BigEndian>()` with `byteorder`. Then
start from the type, if its trait has a function for that: `BigEndian.read_u16 &bytes`.

`a.cmp b` gives a number in Nozomi. Where a crate wants the `Ordering` of Rust, take the `cmp` of
its `Ord`:

```fsharp
use Rust.rayon.prelude.*
use Rust.std.cmp.Ord

let main () =
  let mut teas = [("mint", 3u32), ("green", 5)]
  teas.par_sort_by fun a b -> Ord.cmp &b.1 &a.1
  print teas.len
```

A struct whose fields have no names has them one after the other in a pattern, as in Rust. If
the value is an enum with a variant of that name, it is the variant:

```fsharp
use Rust.std.cmp.Reverse
use Rust.std.collections.BinaryHeap

let main () =
  let mut heap: BinaryHeap<Reverse<u32>> = BinaryHeap.new
  heap.push (Reverse 3)
  heap.push (Reverse 1)

  while true
    let Some (Reverse n) = heap.pop else break
    print n
```

In a text, the width and the precision are up to the crate, as in Rust: `#{price:>9.2}` works for a
`BigDecimal`, and `#{"tea".blue:9}` of `colored` doesn't count its color as part of the text.

## Types That Lead to Another

A guard of a lock, an `Arc`, a `Box` or a `State` of `axum` has another value in it. As in Rust,
its fields and methods are there directly, and a call looks inside it by itself:

```fsharp
use Rust.std.sync.{Arc, Mutex}

struct Board
  names: Vector<String>

let size (board: &Board) = board.names.len
let add (board: &mut Board) name = board.names.push name

let main () =
  let shared = Arc.new (Mutex.new (Board { names: [] }))
  let mut board = shared.lock.unwrap
  add &mut board "Ada"
  print (size board)
```

This follows the `Deref` of Rust, as often as it takes, and only for an argument that doesn't
fit already. A struct of yours is never looked into. The `Deref` of a crate can run code, so
editors show the `&*` that you didn't write, and `nozomi types` writes it. Elsewhere it is up to
you: `let board: &Board = &*shared`, or `(*shared).clone` for a copy. A guard has no copy of its
own, so `shared.lock.unwrap.clone` is one of the `Board`. `.clone` of an `Arc` is another `Arc`.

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
is a `&[T]`.

Rust has more kinds of text. In the brackets of a Rust type, each has its Rust path:

```nozomi
use Rust.std.collections.VecDeque
use Rust.std.path.PathBuf

struct Folders
  waiting: VecDeque<PathBuf>

let next (folders: &mut Folders) : String? = folders.waiting.pop_front

let main () =
  let mut folders = Folders { waiting: VecDeque.new }
  folders.waiting.push_back "a/b"
  folders.waiting.push_back "c"
  print "#{next &mut folders:?} #{folders.waiting.len}"
```

```text
Some "a/b" 1
```

| In Rust | In the brackets of a Rust type |
|---|---|
| `PathBuf`, `&Path` | `Rust.std.path.PathBuf`, `&Rust.std.path.Path` |
| `OsString`, `&OsStr` | `Rust.std.ffi.OsString`, `&Rust.std.ffi.OsStr` |
| `Cow<str>` | `Rust.std.borrow.Cow<str>` |
| `&String` | `&Rust.std.string.String` |

Everywhere else each of them is a `String`, also when you take it out of such a value.
Rust has more kinds of lists too, such as `[u32; 2]`. Nozomi has no name for a type with one of
those in its brackets: use such a value in the function that gets it, or take out what is in it.

A Rust function that takes any type can also take a borrow, if you write the `&` or
`&mut`. The value stays yours, and you can use it again once Rust is done with it:

```fsharp
use Rust.std.io.BufWriter
use Rust.std.io.prelude.*

let main () =
  let mut out: Vector<u8> = []
  let mut w = BufWriter.new &mut out
  w.write_all "tea".bytes |> .unwrap
  drop w
  print out.len
```

This prints 3. Without the `&mut`, the list would belong to `w`. As in Rust, a value that
does something at its end, such as a `BufWriter`, keeps the borrow until then: `drop w`
ends it earlier.

A function with a `&mut &str` or a `&mut &[u8]`, as parsers have, moves that borrow on. Give the
borrow a name of its own. With a `fn word<'a>(input: &mut &'a str) -> &'a str` of your crate `cuts`:

```fsharp
use Rust.cuts.word

let main () =
  let text = "hello big world"
  let mut rest = &text
  let first = word &mut rest
  print "#{first}, then `#{rest}`"
```

This prints ``hello, then ` big world` ``. A function of yours can take such a `&mut &String` too.

Some Rust values keep a borrow that they get through a `&`, such as the `Sender` of a channel.
What they borrow has to stay as it is while they are used, too.

A type parameter with a default is written only if a field or a variant has it, or if the default
is a number or a box and every method is for any type there: the `S` of `url`'s `Host<S = String>`
and the `T` of `geo`'s `Polygon<T = f64>`, but not the hasher of an `IndexMap`. Even that can be
left out where the default is meant, as in Rust: `Host` is a `Host<String>`. If a crate has a name
for the type with another default, that is a type too: `petgraph`'s `UnGraph<N, E>` is a
`Graph<N, E>` without directions, and neither can be used as the other.

For another default, name the type in the program with all that is in its brackets. An
`IndexMap` with the hasher of `rustc-hash`:

```fsharp
use Rust.indexmap.IndexMap
use Rust.rustc_hash.FxBuildHasher

type FastMap<K, V> = IndexMap<K, V, FxBuildHasher>

let main () =
  let mut prices: FastMap<String, u32> = FastMap.default
  _ = prices.insert "tea" 3
  print "#{prices:?}"
```

`FastMap.default` and `FastMap.with_hasher` make one, and `IndexMap.with_hasher` still wants the
usual hasher. A `let` can say it too: with `bitvec`, `let mut bits: BitVec<u8, Msb0> = BitVec.new`
makes one with that order.

### Parsers

A parser of `winnow` is a function that changes its input, and such a function goes to Rust in a
`fun` that calls it. Texts, functions of the crate and tuples of parsers work as in Rust:

```fsharp
use Rust.winnow.ascii.dec_uint
use Rust.winnow.combinator.{alt, separated}
use Rust.winnow.{ModalResult, Parser}

let number (input: &mut &String) : ModalResult<u32> =
  dec_uint input

let dozen (input: &mut &String) : ModalResult<u32> =
  let _: String = try ("dozen" |> .parse_next input)
  Ok 12

let main () =
  let mut rest = &"3,dozen,5!"
  let one = alt ((fun input -> number &mut input), (fun input -> dozen &mut input))
  let numbers: ModalResult<Vector<u32>> = separated (1..100) one "," |> .parse_next &mut rest
  print "#{numbers.unwrap:?} #{rest}"
```

This prints `[3, 12, 5] !`. The `fun` can't use a borrow, a text or a list from around it, and
where Rust has `1..`, name an end, as in `1..100`.

## Async Crates

`await` an `async` function of a crate like one of your own. Crates that are built on Tokio, such
as `reqwest` and `sqlx`, work too:

```toml
[rust]
reqwest = "0.12"
```

```fsharp
use Rust.reqwest.{Client, Error}

/// The text of a page.
let async load (url: String) : Result<String, Error> =
  let client = Client.new
  let answer = try await (client.get url).send
  await answer.text
```

A value of a crate that is a future, or becomes one in an `await` (Rust's `IntoFuture`), can be
awaited as it is: `await serve listener app` in `axum`, or `await handle` for the `JoinHandle` of
a task. Where a function wants a future, write `handle.into_future`, as in
`await join first.into_future second.into_future`.

### Stopping Them

This is a request that may take 5 seconds:

```fsharp
use Rust.reqwest.Client

/// The text of a page.
let async load (client: &Client) (url: String) : Result<String, Error> =
  let answer = try try await within (secs 5) (client.get url).send
  Ok (try await answer.text)
```

`send` gives a Result with the error of `reqwest`, which can't say that the time was over. So
`within` puts a second one around it, a `Result<Result<Response, Rust.reqwest.Error>, Stopped>`. The
first `try` that runs is for the time, and the other one for the request. An `async` function of
your own whose error is an `Error`, or an `enum` with a variant such as `| Late Stopped from`, needs
only one: `try await within (secs 20) (load client url)`.

What has no error at all gets one Result, so "too late" and "nothing came" are two answers:

```fsharp
match await within (secs 5) messages.next with
  | Ok (Some message) -> print message
  | Ok None -> print "that was the last one"
  | Err _ -> print "nothing for 5 seconds"
```

What stops a task, such as a `within`, a `race` or a scope that fails, drops the future of a crate,
as in Rust. That future can't say so to the function that awaits it, so the function ends right
there, and the ones that wait for it too, up to the `within`, `race` or scope. What they hold is
dropped, as at a `return`, but nothing after the `await` runs.

If a function of yours that waits for a crate gives a `u32`, a `within` around it can't say that it
was stopped, so `nozomi check` refuses that. Let it give a `Result<u32, Stopped>`.

### The Runtime

You don't have to list or start Tokio: a program with such a crate has one, with the usual number
of threads. Your own tasks stay on their thread, next to `Time.sleep` and `Net`, so a future of a
crate may borrow and doesn't have to be `Send`. Every core of a `par for` can use the same `Client`.

If only your program uses `tokio`, with its feature `net`, and nothing needs other threads, such as
a `par`, a `tokio.spawn`, a handler or a `block_on`, then your thread looks after Tokio's sockets
and times itself, which saves a switch between two threads for each message. There, `Time.sleep`
counts in whole milliseconds, as Tokio does, so it can end one or two later.

A crate can also run your tasks. This asks 16 addresses at a time:

```fsharp
use Rust.futures.StreamExt
use Rust.futures.stream.iter

let mut answers = iter urls |> .map (fun url -> load client url) |> .buffer_unordered 16
```

`await answers.next` gives the next one that is done. If such a crate drops a task before it is
done, what the task holds is dropped, and so are the tasks of its `Task.scope`.

A task that a crate gives back before it is done, as `select_all` does, goes on where you await it.
What stops it then is a `within` around that `await`.

A crate can also wait for a task, as `block_on` of `futures` does. That is for a program without a
`let async main`, and for a thread that the program has started. In an `async` function use `await`:
`block_on` would keep the thread that all tasks run on, so `check` refuses it there. In a
function or a `fun` that an `async` one calls, the program stops if the task has to wait for
anything.

A crate that calls `spawn_local` needs a Tokio with one thread, and stops the program.

### Futures of a `fun`

A crate can also ask for a `fun` that gives a future, to try something again for one. It may keep
that future after the `fun` is gone, or run two of them at once. So `nozomi check` refuses a future
that borrows what the `fun` owns or changes, if the crate can call the `fun` more than once:

```fsharp
let async fetch (url: &String) : Result<String, Error> = …
let async fetch_own (url: String) : Result<String, Error> = …

retry fun () -> fetch url                    // borrows `url`, which stays outside
retry (move fun () -> fetch url)             // an error: the `fun` owns `url`
retry (move fun () -> fetch_own url.clone)   // each future has a text of its own
```

Share what they change in an `Atomic` or a `Mutex`. If the crate asks for an `AsyncFn` or an
`AsyncFnMut`, none of this is needed: its type says that a future can borrow from the `fun`.

### Handlers

A crate such as `axum` calls your `async` functions itself, once for each request:

```fsharp
use Rust.axum.{Router, serve}
use Rust.axum.extract.{Path, State}
use Rust.axum.routing.get
use Rust.std.sync.Arc
use Rust.tokio.net.TcpListener

struct Shop
  name: String
  visits: Atomic<u32>

let async hello () : String = "hello"

let async visit (shop: State<Arc<Shop>>) (who: Path<String>) : String =
  _ = shop.visits.fetch_add 1 .Relaxed
  "Welcome to #{shop.name}, #{who.0}!"

let async main () : Result<(), Error> =
  let shop = Arc.new (Shop { name: "The Green Tea", visits: Atomic.new 0 })
  let app = Router.new |> .route "/" (get hello) |> .route "/{who}" (get visit) |> .with_state shop
  let listener = try await TcpListener.bind "127.0.0.1:8080"
  try await serve listener app
  Ok ()
```

Tokio runs these functions, as in a program in Rust. That is not how your other tasks run:

- **They run on several threads at once, without a `par` in your program.** `nozomi check` refuses
  what they share if it can change without a `Mutex` or an `Atomic`.
- **If the client leaves, the function ends at its `await`, and nothing after that runs.** What it
  holds is dropped, as at a `return`. What has to be done in one piece needs a function without an
  `await`, or a transaction.
- They can await functions of crates, `join`, `try_join`, `race`, `within`, `Time.sleep`,
  `Process.asked_to_stop`, and your own functions that wait for these. `join_all`, `Task.scope`,
  `Net`, `Http` and `Channel` need Nozomi's own tasks, so `nozomi check` refuses them there. Wait
  for a few things at once with `join` or `try_join`, for many in a loop, and use what a crate has
  for the network.
- `within` and `Time.sleep` use the clock of Tokio there. If none of your crates is built on it, add
  `tokio = "1"` to `[rust]`.
- What has to stay on its thread, such as an `Rc`, can't be held during an `await`.
- What stops a program, such as a place outside a list, stops it here too. In Rust only that
  request would fail.
- They can't call themselves again, and a future has to be awaited right where it is made.

The same goes for a middleware, and for a function that a crate awaits without a trait of its own.
It can be a `fun` that calls an `async` function of yours. Here `follow` and `count` are two:

```fsharp
let async count (request: Request) (next: Next) : Response =
  print request.uri.path
  await next.run request

let async live (upgrade: WebSocketUpgrade) : Response =
  upgrade.on_upgrade move fun socket -> follow socket

let router () : Router =
  Router.new |> .route "/live" (get live) |> .layer (from_fn count)
```

To answer open requests before the service ends, give `with_graceful_shutdown` an `async` function of
yours. When it is over, the service takes no new requests and answers the ones it has:

```fsharp
let async stops () =
  await Process.asked_to_stop
  print "answering the open requests"

let async main () : Result<(), Error> =
  let app = Router.new |> .route "/" (get hello)
  let listener = try await TcpListener.bind "127.0.0.1:8080"
  try await (serve listener app |> .with_graceful_shutdown stops)
  Ok ()
```

`Process.asked_to_stop` waits for `Ctrl-C` and for the signal of `kill`. A `race` with it would cut
the requests off. Tokio runs this function too, so the same goes for it as for a handler: what it
gets has to be its own, and nothing in it can stay on one thread. Other functions of crates that take
a future, such as `tokio.spawn` and the `spawn` of a `JoinSet`, take none of yours: for tasks, there
is `Task.scope`. Its `spawn` takes a server that ends like this if a function of your own awaits it.

[`examples/teas`](../examples/teas) is a small service with JSON that ends like this, and
[`examples/room`](../examples/room) one with a WebSocket, middleware and a background task.

## More About Derives

A derive works with Nozomi's own String, Vector and Map: Rust gets a twin of the type, with its own
ones in it. The derived trait's functions are there too, as `Args.parse` is.

The twin also has what the type itself has: how it is shown, its `Eq`, `Ord`, `Hash` and `Default`.
An `impl Eq` or an `impl Ord` of your own gets a copy of both values for each comparison, and an
`impl Display` one of its value. If a part can't be copied, the twin has none of these. So it can't be
a key of a SortedMap that Rust gets.

With `serde`, a field can borrow its text: a `&String` is a `&str` there, and a `&Vector<u8>` is a
`&[u8]`. The value lasts as long as the text that it is read from, and no text is copied:

```fsharp
struct Order deriving Rust.serde.Deserialize
  name: &String
  tags: Vector<&String>

let first (text: &String) : Result<&String, Rust.serde_json.Error> =
  let order: Order = try Rust.serde_json.from_str text
  Ok order.name
```

`#[serde(borrow)]` isn't needed. A function that has nothing to lend, such as `from_reader`, can't
make an `Order`: that is an error here too. A text with an escape such as `\n` in it can't be
borrowed either, so reading that one gives an `Err`.

Some traits have another name than their derive. Then a `use` of the trait gives its functions,
and a derive itself is never in a `use`:

```fsharp
use Rust.strum.IntoEnumIterator

enum Size deriving Debug, Rust.strum.EnumIter
  | Small
  | Large

let main () =
  for size in Size.iter
    print "#{size:?}"
```

A function of your own can ask for such a trait too, as in
`let save<T: Rust.serde.Serialize> (x: &T) = …`. It takes all that has the trait in
Rust: `User` here, but also a `u32` or a `Vector<User>`.

A field can have a type of yours too, as `amount: Money`. It needs a `Clone` and an
`impl Rust.std.str.FromStr`, whose error is a `String` or has an `impl Rust.std.error.Error`. An enum
can derive `Rust.clap.ValueEnum` instead: [both in one program](../tests/rust-crates/attributes/own_types.nz).

In the text of an [`#[error]`](#json-the-command-line-and-errors), `{0:?}` shows a value, and a crate that reports the error shows it as Nozomi prints it:
`Missing "tea"`. Only an Option that is a field of its own, as in `{name:?}`, is a `Some("tea")`.

The `from` of a variant also tells Rust what the error comes from: with
`| Json Rust.serde_json.Error from`, `anyhow` prints that one below `Caused by`. For a field with a
name, write `#[source]` above it, or call it `source`.

Most errors of crates have no `Clone`. Such a value can be a part of yours, as in
`| Database Rust.rusqlite.Error from`, and a text shows it without a copy. For any other call,
Rust gets a copy of what you lend it with a derive, so there a value without `Clone` is an error.

What Rust lends of a type with a derive is a copy too, so it can only be read. A change of a part
behind a lock takes that part out and gives it back when it is done:

```fsharp
let mut state = all.lock.unwrap
state.sites[0].hits += 1
state.best.count_a_hit

if let Some site = state.sites.last_mut then site.count_a_hit

for mut site in state.sites
  site.count_a_hit
```

A `let` can't keep a borrow of such a part. Use `if let` or `match`, as above.

To read copies no more than it needs. `state.sites.len` and `state.sites[2].hits` copy nothing else,
whatever the length of the list. A loop, `any`, `map` and `filter` read the fields of an item where it
is: `state.sites.any fun s -> s.hits > 9` copies nothing, and `filter` and `find` copy only the items
that they give. An item is copied when the loop or the `fun` gets to it if that uses the whole item, as
in `show s`, or takes the same field twice. The whole list is copied by:

- `let sites = state.sites`, and a call of your own function with it.
- A chain that a name keeps, as in `let late = state.sites.lazy.map .hits`.
- A loop, or a function in a chain, that changes something behind the same lock.

In a Map behind a lock of Rust, `get`, `insert`, `remove`, `clear` and `map[key] = value` find their
place where it is. Any other change, such as `map[key] += 1`, takes the whole Map out and gives it
back, item by item, and has the warning `whole-map`. A Map in the [`Mutex` of the
library](language.md#every-core) always stays where it is.

With a derive for Rust's `FromStr`, `parse` reads a text into your type. The one of `strum` is
called `EnumString`:

```fsharp
enum Kind deriving Debug, Rust.strum.EnumString
  | Food
  | Rent

let read (text: &String) : Result<Kind, String> = text.parse
```

A `Copy` struct also gets the operators that its derives give: `+`, `-`, `*` and the others, with
`=` too, `-x` and `!x`. With `derive_more = { version = "2", features = ["add"] }`:

```fsharp
struct Meters deriving Debug, Copy, Rust.derive_more.Add
  value: f64

let main () = print "#{Meters { value: 2.5 } + Meters { value: 4.5 }:?}"
```

An operator never moves or allocates. So a struct without `Copy`, such as one with a `String` in
it, needs a method instead. A derived `*`, `/`, `%`, `<<` or `>>` takes a number, so all fields need
the same number type.

A derive that needs the `Default` of a type, as `#[serde(default)]` does, takes the one that
your own `impl Default` gives. An attribute can also name a variant of the field's type:
`#[arg(long, value_enum, default_value_t = Format::Text)]`.

A type can only have the attributes that its own derives know. `version`, `about` and
`author` of `clap` come from `[package]` in `package.toml`.

An attribute can name a function of the program, and Rust calls it:

```fsharp
struct Settings deriving Rust.serde.Serialize, Rust.serde.Deserialize
  #[serde(default = "usual_port")]
  port: u16
  #[serde(default, skip_serializing_if = "has_none")]
  names: Vector<String>

let usual_port () : u16 = 8080
let has_none (names: &Vector<String>) = names.is_empty
```

| Attribute | The function |
| --- | --- |
| `#[serde(default = "f")]`, `#[arg(default_value_t = f())]` | `()` to the value |
| `#[serde(skip_serializing_if = "f")]` | `&T` to `bool` |
| `#[arg(value_parser = f)]` | `&String` to `Result<T, E>`, where the error has a `Display` |
| `#[validate(custom(function = "f"))]` | `&T` to `Result<(), ValidationError>` |

The function of a type is `"Settings::usual_port"`, as Rust writes it. Rust lends `f` a copy of a
list of texts or of a type with a Rust derive, so for a long list prefer Rust's own
`"Vec::is_empty"`. Anything else that an attribute names is Rust's, such as `"Option::is_none"`.
`serialize_with` and `deserialize_with` can't have a function of the program. A named field of a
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

## Instead of a Macro

Nozomi can't call the macros of a crate. For the common ones there is another way, and each
program here runs in the crate tests:

| Macro | Instead |
| --- | --- |
| `json!` of `serde_json` | [A struct with a derive, or a `Value`](../tests/rust-crates/attributes/json.nz) if only the running program knows the names |
| `params!` of `rusqlite` | [A tuple](../tests/rust-crates/database/main.nz), as in `(name, 2.5)` |
| `select!` of `tokio` | [`select`](../tests/rust-crates/select/main.nz), and [`race` with an enum of events](../tests/rust-crates/events/main.nz) for what a `select` can't wait for |
| `query!` of `sqlx` | [`query_as` and a struct with `FromRow`](../tests/rust-crates/people/main.nz). Nothing checks the SQL before the program runs |
| `info!` and the others of `log` and `tracing` | A function for each in [a crate of your own](#your-own-crates): `pub fn info(text: &str) { tracing::info!("{text}") }` |

A [`select`](language.md#channels) drops the futures that lose, as `select!` does. So it waits only
for functions whose documentation says that nothing is lost then, which Tokio calls "cancel safe",
and `nozomi check` refuses the others:

- of `tokio` 1: `recv` of the channels, `changed` and `wait_for` of a `watch`,
  `closed`, `accept`, `sleep`, `sleep_until`, `tick`, `join_next`, `next_line`, `read`, `write`,
  `flush`, `send` and `send_to` of a `UdpSocket`, `peek`, `readable`, `writable`, the `wait` of a
  `Child` or a `SetOnce`, and a few more like these;
- of `tokio-stream` 0.1: `next` and `try_next`;
- of `tokio-util` 0.7: `cancelled`, `cancelled_owned`, `join_next`, and the `wait` of a `TaskTracker`.

`read_exact` and `read_line` aren't there: they can have read a part already. Nor are `lock` and
`notified`, which lose their place in the queue. `race` takes any function, and drops the one that
loses too. There you have to know yourself that this is fine.

For any other macro, write a function around it in [a crate of your own](#your-own-crates). The
[whole program](../tests/rust-crates/json_macro/main.nz) has this in `answers/src/lib.rs`:

```rust
use serde_json::json;

pub fn answer(name: &str, count: u32, tags: &[String]) -> String {
    json!({ "name": name, "count": count, "tags": tags }).to_string()
}
```

With `answers = { path = "answers" }` in `package.toml`, Nozomi calls it like any function:

```fsharp
use Rust.answers.answer

let main () = print (answer "tea" 3 ["green", "black"])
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

What only another system has isn't there: `Rust.std.os.unix.fs.FileExt` works on macOS and
Linux, and not on Windows.

An error of this library keeps its type, with all that Rust gives it, such as the `kind` of an
`io::Error`. `try` makes an `Error` of it in a function that returns one:

```nozomi
use Rust.std.fs.File
use Rust.std.fs.read_to_string
use Rust.std.io.ErrorKind

let open (path: &String) : Result<File, Error> = Ok (try File.open path)

let notes () : Result<String, Error> =
  match read_to_string "notes.txt" with
    | Err e when e.kind == ErrorKind.NotFound -> Ok "no notes yet"
    | Err e -> fail "notes.txt: #{e}"
    | Ok text -> Ok text

let main () =
  print (try notes)
  print "#{(open "notes.txt").is_err}"
```

```text
no notes yet
true
```

To keep the type, write it: `Result<File, Rust.std.io.Error>`, or a variant
`| Io Rust.std.io.Error from` in an enum of your own. A `Vector<Error>` takes the error of
`open` above, and not that of `File.open`.

## From One Error to Another

A crate can say how the error of another one becomes its own, with an `impl From`. `try` uses
it, as `?` does in Rust. `tera` has one for the error of `serde_json`:

```fsharp
let read (text: &String) : Result<Rust.serde_json.Value, Rust.tera.Error> =
  let value = try Rust.serde_json.from_str text
  Ok value
```

Only `try` does this, and your editor shows it there: `try into Rust.tera.Error`. An `impl` with
conditions doesn't count, and neither does one for a text. There, write what makes the error:
`try (read text).map_err Rust.tera.Error.json`.

The `Error` of `anyhow` takes any error. `try` makes one if the function's result is written:

```fsharp
let load (path: &String) : Result<Rust.serde_json.Value, Rust.anyhow.Error> =
  let text = try Fs.read path
  let value = try Rust.serde_json.from_str text
  Ok value
```

It takes what Rust takes as an error. An error of yours needs a derive for that, such as
`Rust.thiserror.Error`, or an `impl Rust.std.error.Error for TooLong` next to its `Display`. The
errors of Nozomi's library and of other packages, such as `Http.Error`, go over as their text if they
have none of these. A `String` is no error: `fail (Rust.anyhow.Error.msg "no tea")` makes one of it.

Some crates want more of an error, as the `Report` of `miette` does: derive their trait for it, here
`Rust.miette.Diagnostic`.

An `Error` of `anyhow` that ends the program is printed with its causes, on one line, as `{:#}` does
in Rust. One that becomes an `Error` of Nozomi has them in its text too. `#{error}` has only the first
part of that line, and there is no `#{error:#}`. This is the whole of it:
`error.chain.map (fun e -> "#{e}") |> .join ": "`.

## Calling Nozomi From Rust

A Rust project can use code in Nozomi as a crate. Write a `.nzi` file next to the `.nz`,
which lists what Rust can use:

```fsharp
/// Prices for a shop.

struct Item
  name: String
  cents: u64

/// The price of all of them.
val total : &Vector<Item> -> u64
val find : &Vector<Item> -> &String -> Item?
```

Then make a crate of it, in a folder that gives it its name:

```sh
nozomi build --crate pricing.nz -o ../pricing
```

A Cargo project lists it like any other, `pricing = { path = "../pricing" }`, and calls it:

```rust
let items = vec![pricing::Item { name: "tea".into(), cents: 250 }];
let sum = pricing::total(&items);
```

These are the functions that Rust sees, with the comments of the `.nzi`:

```rust
/// The price of all of them.
pub fn total(items: &[Item]) -> u64
pub fn find(items: &[Item], name: &str) -> Option<Item>
```

The crate is ordinary Rust, so who uses it needs no Nozomi. [examples/shop](../examples/shop)
has one in a Cargo workspace, next to a Rust program that uses it.

- **Commit the crate** if others build the project. The files are the same each time, and
  have no path of your computer in them. Changes in them are lost, so change the `.nz`.
- **Read `src/lib.rs` and `src/nozomi.rs`** in a review. The first has what Rust sees, and the
  second your own functions. `src/runtime.rs` has what they need of Nozomi's library, and mostly
  changes with a new version of Nozomi. This line in `.gitattributes` makes GitHub fold it:
  `crates/pricing/src/runtime.rs linguist-generated`.
- **In CI**, add `--check` to the same command. It writes nothing, and fails when the crate is
  older than the `.nz`. A new version of Nozomi can write other files too, and `--check` says
  so if another one made the crate: make it again after an update.
- **Its `Cargo.toml`** has the `version` of the `package.toml`, or `0.1.0` without one, and its
  `description`, `license` and `repository`, which `cargo publish` asks for. Crates under
  `[rust]` that the code uses are there too.
- **To rebuild automatically in Cargo** when you edit Nozomi and Rust side by side, generate
  the crate once and put a `build.rs` in the crate's folder. `--depfile <path>` writes a
  Makefile-style list of every `.nz`, `.nzi` and `package.toml` that was read, of the
  `package.lock`, and of the files of the crates that `[rust]` has with a `path` (also when the
  build fails, so Cargo runs again after a fix). Unchanged files aren't rewritten:

```rust
use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let nozomi = env::var_os("NOZOMI").unwrap_or_else(|| "nozomi".into());
    let depfile = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("pricing.d");
    println!("cargo::rerun-if-env-changed=NOZOMI");

    let status = Command::new(&nozomi)
        .args(["build", "--crate", "../../pricing/pricing.nz", "-o", ".", "--depfile"])
        .arg(&depfile)
        .status()
        .unwrap_or_else(|e| {
            panic!(
                "cannot run `{}` ({e}): install Nozomi or set NOZOMI to its path",
                PathBuf::from(&nozomi).display()
            )
        });

    if let Ok(deps) = std::fs::read_to_string(&depfile) {
        emit_deps(&deps);
    }
    if !status.success() {
        panic!("`nozomi build --crate` failed");
    }
}

fn emit_deps(deps: &str) {
    let Some((_, list)) = deps.split_once(": ") else { return };
    let mut path = String::new();
    let mut chars = list.trim_end().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if matches!(chars.peek(), Some(' ' | '#')) => path.push(chars.next().unwrap()),
            '$' if chars.peek() == Some(&'$') => {
                chars.next();
                path.push('$');
            }
            ' ' => {
                if !path.is_empty() {
                    println!("cargo::rerun-if-changed={path}");
                    path.clear();
                }
            }
            c => path.push(c),
        }
    }
    if !path.is_empty() {
        println!("cargo::rerun-if-changed={path}");
    }
}
```

### What Rust Can Use

| In the `.nzi` | In Rust |
| --- | --- |
| Numbers, `bool`, `char`, `()`, tuples | The same |
| `String`, `Vector<T>`, `T?`, `Result<T, E>` | `String`, `Vec<T>`, `Option<T>`, `Result<T, E>` |
| `Map<K, V>`, `Set<T>` | `HashMap<K, V>`, `HashSet<T>` of `std::collections` |
| `SortedMap<K, V>` | `BTreeMap<K, V>` of `std::collections`, keeping its key order |
| `Duration` | `std::time::Duration`. One of more than 584 years is a panic, as Nozomi has no longer one |
| `Error`, `Io.Error` | A type `Error` of the crate, for `?`, `Box<dyn Error>`, and `std::io::Error` (via `From`). `Error::new("no tea")` makes one |
| `Net.Error`, `Json.Problem`, `Process.Error`, `Channel.Error`, `Time.Stopped`, `Verify.Problem` | Opaque error types (`NetError`, `JsonProblem`, `ProcessError`, `ChannelError`, `Stopped`, `VerifyProblem`) with `Display` and `std::error::Error` (`NetError` and `ProcessError` also implement `From` for `std::io::Error`) |
| `&String`, `&Vector<T>`, `&Item` | `&str`, `&[T]`, `&Item`. A small type with `deriving Copy` is given by value |
| `&mut Vector<T>`, `&mut Item` | `&mut Vec<T>`, `&mut Item` |
| `(&Item -> bool)`, a function as an argument | `impl Fn(&Item) -> bool + Sync` |
| `&mut (&Item -> ())`, one that may change things | `impl FnMut(&Item)`. A `par for` can't call it |
| A struct or an enum that the `.nzi` shows, also generic (`struct Grid<T>`) | The same, with public fields. `deriving Eq` is `PartialEq` and `Eq`, and so on. All have `Debug` |
| `struct Counter`, without its fields | A struct with private fields. Rust has the value that Nozomi works with, so `&Counter` and `&mut Counter` copy nothing. It can hold what Rust can't have, such as functions |
| `impl Order` or `impl Grid<T>` with `val` methods (`&self`, `&mut self`, `self`, or associated) | `impl Order { pub fn … }` (generic methods get a trait for each matching type combination) |
| `val price : &String -> async Result<u64, Error>`, also as a method | [`pub async fn price(name: &str) -> Result<u64, Error>`](#async-functions-for-rust) |
| `impl Display for Problem` | `Display`, with the same text. If a function can fail with it, `std::error::Error` too |
| `impl Eq for Word`, and `Ord` or `Default` | `PartialEq` and `Eq`, `PartialOrd` and `Ord`, or `Default`, which call yours. A struct that shows its fields is copied for each `==`, and one that hides them isn't |
| `impl Rule for Limit`, where `Rule` is a trait of a Rust crate | The [`impl` of that trait](#a-rust-trait-for-rust), which calls yours |
| `val largest<T: Ord> : &Vector<T> -> &T?`, or `val pair<A, B> : A -> B -> (A, B)` | `pub fn largest<T: Largest>(xs: &[T]) -> Option<T>`, or `pub fn pair<A: Pair<B>, B>(a: A, b: B) -> (A, B)`. The trait comes with it, and has code for each matching type combination |
| `val LIMIT : u32`, a constant | `pub const LIMIT: u32`, with text as a `&str` and a Vector as a `&[T]`. One that Rust can't have as a constant, such as a Map, is a function: `ages()` for `AGES` |
| `type Id = distinct u32` | `pub struct Id(pub u32)` |
| A type from a Rust crate, such as `Rust.orders.Order` | That type, `orders::Order` |

A result is always a value of its own. If a function gives back a borrow, Rust gets a copy.

Text and lists of numbers go in without a copy, and so do lists of types from Rust crates.
A `String` or a `Vec` of these that is given away, or that comes back, isn't copied either.
Your own structs are copied, one by one, and so is a list of them or of texts, in each call.
For a long list, one call for all of it is better than a call for each item. A Map or a Set
is copied each time too, and as Rust's own type it has no order: if the order matters, give
Rust a `Vector<(K, V)>`, which `to_vector` makes.

### More Than One File

The code can have modules, as in a program. Rust sees only what the `.nzi` next to the main file lists,
here `pricing.nzi`:

- All types for Rust are written in it. A type of a module, such as `Config.Config`, can't be there. Write
  it in `pricing.nzi`, and the module takes it with `use Crate.Config`.
- The functions it lists are in `pricing.nz`. One line there is enough to show one of a module:
  `let sums orders = Report.sums orders`.
- An `impl` that Rust calls is listed too. With `#[serde(default)]` above a struct, that is
  `impl Default for Config`.

When a function changes, its line has to change with it. `nozomi check` shows the line that is right now,
such as `val price : &String -> async Result<u64, Error>` for one that became `async`.

### A Rust Trait for Rust

A type of the crate can have a trait of another Rust crate, so a Rust program can take a rule, a
plugin or a handler that is written in Nozomi:

```fsharp
use Rust.tally_core.Rule

struct Limit
  most: i64

impl Limit
  val new : i64 -> Limit

impl Rule for Limit
```

```rust
ledger.add_rule(rules::Limit::new(5));
```

The code is the same as [in a program](#rust-traits-for-your-types), and so are the traits that work. The
Rust program and the `package.toml` have to name the same `tally_core`.

- Without its fields in the `.nzi`, as `struct Limit`, Rust has the value that Nozomi works with. With
  them, each call of a method copies it, and a `&mut self` copies it back. Then a method can't return a
  borrow, such as a `&String`.
- If the trait needs another one, such as `Display`, list that `impl` too.
- A type with type parameters can't be listed with a trait yet.
- A function can take a `Box<dyn Rule>`, so that Rust can [give you rules of its own](#values-of-different-types):
  `val add_rule : &mut self -> Box<dyn Rule> -> ()`.
- Rust has the `impl` also if the `.nzi` lists only the type.

### Errors That Stop

What stops a program in Nozomi, such as a place outside a list, is a panic in Rust. It has
the message and the line in the `.nz`, and `catch_unwind` can catch it.

- What a function was changing through a `&mut` keeps the changes up to there.
- If it happens on a thread of a `par for`, the others finish their work, and then the panic
  goes on in the thread that called.
- If it happens while tasks run, in a `par for` with an `await`, it can't be caught: the
  process ends with the message.
- If you write `unsafe` yourself, it has to be right when an error leaves the function halfway.

### Async Functions for Rust

Rust awaits an `async` function of the crate like one of its own, and can start a task with it:

```rust
let cents = teas::price("mint").await?;
let task = tokio::spawn(async move { teas::price(&name).await });
```

It borrows its arguments until it is done, and runs on the threads of the Rust program. So the
[rules for handlers](#handlers) hold for it and for what it awaits. `nozomi build --crate` says where
one is broken, and `nozomi check` and `nozomi test` don't, so build early. Besides:

- A limit in time is `within`, not the `timeout` of `tokio`. What runs many futures at once, such as
  `join_all`, goes into the Rust program, which can call one function of the crate in many tasks.
- `Time.sleep` and `within` use the clock of the Tokio that awaits the function. Without one, they
  are a panic that says so. Your `package.toml` needs `tokio = "1"` for them.
- If Rust drops the future, the function ends at its `await`, and nothing after that runs. What it
  changed through a `&mut` up to there stays changed.
- [What stops it](#errors-that-stop) is a panic in the task that awaits it. With `tokio::spawn`,
  that is a `JoinError`.
- It can't have type parameters.

### What a Crate Can't Have

Not yet: hidden generic types, your own traits, generic `async` functions, and functions that are kept
or given back. Nor SIMD types, which Rust has only in its nightly version. `nozomi build` says
where one is, and what to do instead. A function can use all of them inside.

The crate works on computers with 64 bits. With 32 it doesn't build, and the error says why: in
Nozomi a `usize` has 64 bits everywhere, and a program may count on that.

A function that calls itself very often needs a thread with a large stack: a program in Nozomi
has one, and here it is the thread that calls. The crate uses the memory allocator of the
program that it is in, and two crates from Nozomi know nothing of each other: an `Item` of one
isn't an `Item` of the other, unless both take it from the same Rust crate.

## What a Crate Prints

Nozomi collects what a program prints, and writes it in large parts. What a crate prints with
`println!` doesn't wait for that, and neither do the logs of `tracing_subscriber`. So in a file or
a pipe their lines can come before earlier ones of the program. On a terminal each line is written
at once, and the order is right. Writing before each call of a crate would make loops with small
Rust functions much slower.

Nothing is lost if a crate ends the program with `std::process::exit`. Only
`std::process::abort`, or a signal that kills the program, leaves no time to write the rest.

## What Is Missing

- [Macros](#instead-of-a-macro), and types that a macro makes, such as the `Rule` of `pest`.
- A derived operator of an enum, and derives for other traits of Rust's library, such as
  `Index` and `Deref` of `derive_more`.
- A type of yours that a derive adds something to that only its macro knows, such as the
  `Source` of a `logos` token.
- A [parser](#parsers) of `winnow` whose parts are a tuple that is itself a parser, and a choice
  between a text and a function that gives text.
- A function that takes an `Option` with a `&mut str`, a `&mut String` or a `&mut Vec`, or
  functions in an `Option` or a list.
- [Some things in the functions that an async crate calls](#handlers).
- Some associated types of Rust's own traits, such as the `Target` of the pointer in a
  `SubImage` of `image`, or the `Owned` in `into_owned` of `winnow`. `J::Item` and
  `J::IntoIter` work if all that a function wants of `J` is that a `for` can go over it.
  A Map needs `.to_vector` first.
- A type with another default than the usual one that isn't a type of a crate, a number or a text,
  as in `Table<K, V, Box<Quick>>`.
- Another writer for the `fmt.with_writer` of `tracing-subscriber`. For logs to stderr,
  [start them in a crate of your own](rust-crates-tried.md#tracing).
- Functions that may take a task to another thread, as `spawn` of `tokio` and of a `JoinSet` do. For
  your own functions, there are `Task.scope`, `race` and `within`. Only
  [`with_graceful_shutdown`](#handlers) takes one.
- A type that is private in its crate, such as the `ServiceFn` that `service_fn` of `hyper` gives.
  It works if the crate has a public name for the whole, as `CounterVec` of `prometheus` is one.
  The value of a constant, such as `STORED` of `tantivy`, and what a trait makes of another type,
  as its `.filter` does, can be used in the function where they are made.
- Functions that take lists of texts more than one borrow deep, as in `&[&[&[String]]]`.
  `&[&[String]]` works.
- A value whose type has no name, such as one with a closure or a `Box<dyn Error>` in its
  brackets, or the `impl Collector` that `order_by_score` of `tantivy` gives, can be used only
  where it is made. It can't be shown, stored or given to a
  function of yours, and what is in it can't be taken out.
- `check` doesn't know everything that a Rust function wants of its arguments. It finds
  a value of Nozomi's own type, or of a type of Rust's library, that lacks a trait of the
  crate, or one of `Clone`, `Copy`, `Debug`, `Default`, `Display`, `ToString`, `Eq`, `Ord`,
  `Hash`, `Iterator`, `IntoIterator`, `Extend` and `Fn`. This
  also goes for what a method wants of its type, such as the `Ord` keys of a `BTreeMap`,
  and of the items in a list, such as `Ord` in `par_sort`. It knows what the types of a
  crate can be made from, as with `Into<Text>`, what has bytes, what text can be written into,
  that only numbers add up, and that a key is looked up by its own type.
  The rest is found by `run` and `build`:
  - other traits of Rust's library, and most with a type in their brackets, such as `Borrow<T>`;
  - a trait of one crate for a type of another, or for one with a Rust derive. If the crate has
    just a macro for that derive, and no trait, this goes for `Default` too;
  - text inside another type, where only one of `&str` and `String` will do.
