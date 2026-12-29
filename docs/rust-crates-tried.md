# Rust Crates We Tried

We took 40 popular Rust crates and wrote a short program for each in Nozomi, most of them after
an example in the documentation of the crate. This page says how that went: 29 work, 10 work if
you write something in another way, and one doesn't work yet.

This was tried on 29 December 2026, on macOS 27.2 with an Apple processor and Rust 1.100.1. Each
program was checked, run with `nozomi run` and built with `nozomi build`, and both printed the
same.

It is one short example for each crate. Another part of a crate that works can still be
missing something, and a new version can change things. [What Is
Missing](rust-crates.md#what-is-missing) has what Nozomi can't do yet with any crate. If a crate
doesn't work for you, please [tell us](https://github.com/nozomi-lang/nozomi/issues).

## These Work

| Crate | What the example does |
| --- | --- |
| anyhow 1.0.105 | Say more about an error with `with_context` |
| base64 0.23.1 | Turn a text into Base64 and back |
| bytes 1.12.2 | Cut a block of bytes without a copy, and fill a buffer |
| chrono 0.4.46 | Get the time now, and make and format a date |
| clap 4.6.10 | Read the command line into a struct |
| crossterm 0.29.0 | Print in color |
| csv 1.4.0 | Read records from the standard input |
| glob 0.3.4 | Find files with `**/*.txt` |
| hex 0.4.3 | Turn bytes into hex text and back |
| ignore 0.4.35 | Go through a folder as `.gitignore` says |
| indexmap 2.15.0 | Fill a map that keeps its order |
| indicatif 0.18.6 | Show a progress bar |
| itertools 0.16.0 | Mix the items of two lists |
| memchr 2.8.4 | Find a byte, from either end |
| nalgebra 0.35.0 | Turn something around an axis |
| num-bigint 0.5.1 | Work out the 1000th Fibonacci number |
| rand 0.10.5 | Get random numbers of several kinds, and one in a range |
| regex 1.13.2 | Take a date apart |
| semver 1.0.28 | See if a version fits `>=1.2.3, <1.8.0` |
| serde_json 1.0.157 | Read JSON into a value and into a struct |
| sha2 0.11.3 | Hash bytes at once and in parts |
| tempfile 3.27.0 | Write a file for a short time and read it |
| thiserror 2.0.27 | Give each error of an enum its text |
| time 0.3.55 | Get the time now, and make a date |
| unicode-segmentation 1.14.0 | Split a text into words and visible characters |
| url 2.5.9 | Take a URL apart |
| uuid 1.30.0 | Make a random id and read one |
| walkdir 3.1.1 | Go through a folder |
| zip 9.10.1 | Write a ZIP file and read it |

A few things are written differently for all crates:

- A path from Rust is a `String`, so leave out `.display`: `print entry.path`.
- A list of bytes that is only borrowed needs a `&`: `Sha256.digest &"tea".bytes`. A text
  doesn't: `Sha256.digest "tea"`.

## These Work in Another Way

| Crate | What doesn't work | What to do |
| --- | --- | --- |
| flate2 1.2.0 | `ZlibEncoder.new Vector.new …`, because nothing says what is in the Vector | [Write its type](#flate2) |
| image 0.25.10 | Writing a picture through `Cursor.new (&mut out)` ([#433](https://github.com/nozomi-lang/nozomi/issues/433)) | [Give the `Cursor` the list](#image) |
| minijinja 3.1.0 | The macro `context!` | [Use a Map](#minijinja) |
| ndarray 0.17.2 | `arr2` with lists in a list ([#432](https://github.com/nozomi-lang/nozomi/issues/432)) | [Say how many rows and columns](#ndarray) |
| ordered-float 5.5.1 | `f64::NAN`, which Nozomi has no name for | [Write `0.0 / 0.0`](#ordered-float) |
| petgraph 0.8.3 | Giving the result of `min_spanning_tree` straight to `from_elements` | [Collect it first](#petgraph) |
| rayon 1.12.0 | `map` on a parallel iterator ([#108](https://github.com/nozomi-lang/nozomi/issues/108)) | [Use `par for`, or `map` first](#rayon) |
| rusqlite 0.44.0 | The macro `params!` | [Use a tuple](#rusqlite) |
| smallvec 2.0.0 | The macro `smallvec!`, `sort` ([#402](https://github.com/nozomi-lang/nozomi/issues/402)), and `v[0] = v[1] + v[2]` ([#431](https://github.com/nozomi-lang/nozomi/issues/431)) | [Use `from`, and a name for the value](#smallvec) |
| toml 1.2.3 | `print` of a whole table ([#429](https://github.com/nozomi-lang/nozomi/issues/429)) | [Use `to_string` of the crate](#toml) |

Somebody is already working on `sort` for smallvec.

### flate2

```fsharp
use Rust.flate2.Compression
use Rust.flate2.write.ZlibEncoder
use Rust.std.io.prelude.*

let main () =
  let out: Vector<u8> = []
  let mut encoder = ZlibEncoder.new out Compression.default
  try encoder.write_all "tea".bytes
  print (try encoder.finish).len
```

### image

```fsharp
use Rust.image.{ImageFormat, ImageReader}
use Rust.std.io.Cursor

let main () =
  let picture = try (try ImageReader.open "small.png").decode
  let out: Vector<u8> = []
  let mut written = Cursor.new out
  try picture.write_to &mut written ImageFormat.Png
  print written.into_inner.len
```

`picture.save "copy.png"` writes a file, without a `Cursor`.

### minijinja

```fsharp
let main () =
  let mut names: Map<String, String> = Map.new
  names["name"] = "World"
  let mut env = Rust.minijinja.Environment.new
  try env.add_template "hello.txt" "Hello {{ name }}!"
  let template = try env.get_template "hello.txt"
  print (try template.render names)
```

### ndarray

```fsharp
use Rust.ndarray.Array2

let main () =
  let a: Array2<f64> = try Array2.from_shape_vec (2usize, 3usize) [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
  print a.sum
```

`arr1` and `Array2.zeros (2usize, 3usize)` work as in Rust.

### ordered-float

```fsharp
use Rust.ordered_float.OrderedFloat

let main () =
  let mut all = [OrderedFloat (0.0 / 0.0), OrderedFloat 2.0, OrderedFloat 1.0]
  all.sort
  print "#{all:?}"
```

### petgraph

```fsharp
use Rust.petgraph.algo.min_spanning_tree
use Rust.petgraph.data.FromElements
use Rust.petgraph.graph.UnGraph

let main () =
  let mut graph: UnGraph<String, u32> = UnGraph.new_undirected
  let home = graph.add_node "home"
  let sea = graph.add_node "sea"
  _ = graph.add_edge home sea 4
  let tree: UnGraph<String, u32> = UnGraph.from_elements (min_spanning_tree &graph).collect
  print tree.edge_count
```

### rayon

`sum`, `for_each` and `par_sort` work. For a `map`, make the list first, or let a `par for` do
the work:

```fsharp
use Rust.rayon.prelude.*

let main () =
  let numbers: Vector<i32> = [1, 2, 3]
  let squares = numbers.map fun x -> x * x
  let total: i32 = squares.par_iter.sum
  print total
```

### rusqlite

```fsharp
use Rust.rusqlite.Connection

let main () =
  let db = try Connection.open_in_memory
  _ = try db.execute "CREATE TABLE person (name TEXT, age INTEGER)" ()
  let name = "Steven"
  _ = try db.execute "INSERT INTO person VALUES (?1, ?2)" (&name, 41i32)
  let count: i64 = try db.query_row "SELECT count(*) FROM person" () fun row -> row.get 0
  print count
```

### smallvec

```fsharp
use Rust.smallvec.SmallVec

let main () =
  let mut v: SmallVec<i32, 4> = SmallVec.from [3i32, 1, 2]
  let sum = v[1] + v[2]
  v[0] = sum
  let mut sorted = v.into_vec
  sorted.sort
  print "#{sorted:?}"
```

### toml

```fsharp
use Rust.toml.Table

let main () =
  let config: Table = try "name = 'tea'".parse
  print (try Rust.toml.to_string &config)
```

## This Doesn't Work Yet

| Crate | What doesn't work |
| --- | --- |
| similar 3.3.0 | Comparing two texts with `TextDiff.from_lines`: `check` accepts it, but it doesn't build ([#430](https://github.com/nozomi-lang/nozomi/issues/430)). Comparing two lists works, with `capture_diff_slices` |
