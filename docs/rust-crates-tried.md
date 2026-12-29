# Rust Crates We Tried

We took 119 popular Rust crates and wrote programs with them in Nozomi, many of them after an
example in the documentation of the crate. This page says how that went: 107 work, 9 work if you
write something in another way, and 3 don't work.

This was tried on 29 December 2026, on macOS 27.2 with an Apple processor and Rust 1.100.1. Each
program was checked, run with `nozomi run` and built with `nozomi build`, and both printed the
same.

It is one example for each crate. Another part of a crate that works can still be
missing something, and a new version can change things. [What Is
Missing](rust-crates.md#what-is-missing) has what Nozomi can't do yet with any crate. If a crate
doesn't work for you, please [tell us](https://github.com/nozomi-lang/nozomi/issues).

## These Work

| Crate | What the example does |
| --- | --- |
| aes-gcm 0.10.3 | Encrypt bytes and decrypt them, with a wrong key too |
| ahash 0.8.17 | Hash a map with `AHashMap` |
| aho-corasick 1.1.5 | Find any of several words in a text |
| anyhow 1.0.105 | Say more about an error with `with_context` |
| arc-swap 1.9.5 | Change the settings while threads read them |
| argon2 0.5.3 | Hash a password and verify it |
| arrayvec 0.7.9 | Fill a fixed-capacity list on the stack |
| base64 0.23.1 | Turn a text into Base64 and back |
| bincode 2.0.1 | Turn a struct into bytes and back |
| blake3 1.8.9 | Hash bytes with BLAKE3 |
| bytes 1.12.2 | Cut a block of bytes without a copy, and fill a buffer |
| bytesize 1.3.3 | Print and read sizes like `1.5 MB` |
| calamine 0.30.1 | Read the cells of an Excel file |
| camino 1.2.6 | Take apart paths that are always UTF-8 |
| chrono 0.4.46 | Get the time now, and make and format a date |
| chrono-tz 0.10.4 | Show a time in the time zones of several cities |
| ciborium 0.2.2 | Turn a struct into CBOR and back |
| clap 4.6.10 | Read the command line into a struct |
| codespan-reporting 0.12.0 | Show errors with the lines of a source text |
| comfy-table 7.2.2 | Format a text table with borders |
| console 0.16.8 | Measure styled text without its escape codes |
| crossbeam-channel 0.5.17 | Send a message across an unbounded channel |
| crossterm 0.29.0 | Print in color |
| csv 1.4.0 | Read records from the standard input |
| dashmap 6.2.1 | Insert and read entries in a concurrent map |
| data-encoding 2.12.0 | Turn bytes into Base64 and hex text |
| derive_builder 0.20.2 | Make a struct in steps |
| derive_more 2.1.1 | Derive `Display`, `+` and `*` for a struct |
| dirs 6.0.0 | Look up the user's home folder |
| evalexpr 11.3.1 | Work out formulas with variables and functions |
| fastrand 2.5.0 | Pick a random number in a range |
| fixedbitset 0.5.9 | Mark numbers in a set of bits, and count a range of them |
| flume 0.11.1 | Send jobs to threads, and wait for answers for some time |
| fs_extra 1.3.0 | Measure the size of a folder |
| glam 0.29.3 | Move and turn vectors with matrices and quaternions |
| glob 0.3.4 | Find files with `**/*.txt` |
| globset 0.4.22 | Match paths against a glob pattern |
| handlebars 6.4.4 | Fill a page template from a struct |
| heck 0.5.0 | Change a text between snake_case and UpperCamelCase |
| hecs 0.10.5 | Store entities with components, and query them |
| hex 0.4.3 | Turn bytes into hex text and back |
| humansize 2.1.3 | Format a file size |
| humantime 2.4.0 | Parse and format a duration like `2h 37min` |
| ignore 0.4.35 | Go through a folder as `.gitignore` says |
| indexmap 2.15.0 | Fill a map that keeps its order |
| indicatif 0.18.6 | Show a progress bar |
| itertools 0.16.0 | Mix the items of two lists |
| itoa 1.0.19 | Format an integer into a stack buffer |
| jiff 0.2.46 | Plan dates across time zones |
| lettre 0.11.27 | Write an email with an attachment |
| lru 0.16.4 | Keep recent items in an LRU cache |
| mailparse 0.16.1 | Read an email and its parts |
| md-5 0.11.0 | Compute an MD5 digest |
| memchr 2.8.4 | Find a byte, from either end |
| mime_guess 2.0.5 | Guess a MIME type from a file name |
| nalgebra 0.35.0 | Turn something around an axis |
| num-bigint 0.5.1 | Work out the 1000th Fibonacci number |
| num-complex 0.4.6 | Calculate with complex numbers |
| num-rational 0.4.2 | Calculate with fractions |
| once_cell 1.21.4 | Initialize a cell once and read it |
| owo-colors 4.4.2 | Color a text with ANSI codes |
| parking_lot 0.12.5 | Share and update a value behind a `Mutex` |
| percent-encoding 2.3.2 | Percent-encode a text and decode it back |
| plotters 0.3.7 | Draw a chart as an SVG file |
| postcard 1.2.0 | Encode a struct into compact bytes and decode it |
| priority-queue 2.7.0 | Find the shortest way, and change the priority of a job |
| pulldown-cmark 0.13.6 | Render Markdown to HTML |
| quick-xml 0.39.4 | Read events from an XML document |
| rand 0.10.5 | Get random numbers of several kinds, and one in a range |
| rayon 1.12.0 | Square numbers and add them up on all cores |
| redb 2.6.4 | Store a table in a file, and change it in transactions |
| regex 1.13.2 | Take a date apart |
| rhai 1.28.0 | Run a script that calls functions of the program |
| roaring 0.10.12 | Join and cut large sets of numbers |
| ron 0.12.3 | Read a struct from RON text |
| roxmltree 0.21.3 | Parse an XML tree and inspect its root |
| rust_decimal 1.43.0 | Add decimal numbers without binary rounding |
| rust-ini 0.21.3 | Read and write an INI file |
| rust_xlsxwriter 0.90.2 | Write an Excel file with formats and formulas |
| ryu 1.0.23 | Format a floating-point number into a buffer |
| scraper 0.25.0 | Query an HTML document with a CSS selector |
| semver 1.0.28 | See if a version fits `>=1.2.3, <1.8.0` |
| serde_json 1.0.157 | Read JSON into a value and into a struct |
| sha2 0.11.3 | Hash bytes at once and in parts |
| similar 3.3.0 | Show which lines of two texts are different |
| sled 0.34.7 | Store notes in a database, and scan them by a prefix |
| slotmap 1.1.1 | Store values in a generational arena and look them up |
| slug 0.1.6 | Turn a title into a part of an address |
| statrs 0.18.0 | Compute the mean of a list of numbers |
| strsim 0.11.1 | Measure edit distance and similarity between two texts |
| strum 0.27.2 | Go through all variants of an enum, and read one from a text |
| svg 0.18.0 | Draw a picture, and read it back |
| tabled 0.20.0 | Print a list of structs as a table |
| tar 0.4.47 | Write a tar archive in memory and count its entries |
| tempfile 3.27.0 | Write a file for a short time and read it |
| textwrap 0.16.4 | Wrap a line of text to a given width |
| thiserror 2.0.27 | Give each error of an enum its text |
| time 0.3.55 | Get the time now, and make a date |
| tiny_http 0.12.2 | Answer requests with a small web server |
| toml 1.2.3 | Read a table, and print it |
| unicode-segmentation 1.14.0 | Split a text into words and visible characters |
| unicode-width 0.2.3 | Measure the display width of a text |
| url 2.5.9 | Take a URL apart |
| uuid 1.30.0 | Make a random id and read one |
| walkdir 3.1.1 | Go through a folder |
| which 8.0.7 | Find a program on `PATH` |
| zip 9.10.1 | Write a ZIP file and read it |

A few things are written differently for all crates:

- A path from Rust is a `String`, so leave out `.display`: `print entry.path`.
- A list of bytes that is only borrowed needs a `&`: `Sha256.digest &"tea".bytes`. A text
  doesn't: `Sha256.digest "tea"`. To read from one, as in `ciborium`, it is the same:
  `from_reader &bytes`.

## These Work in Another Way

| Crate | What doesn't work | What to do |
| --- | --- | --- |
| bumpalo 3.20.4 | Binding the `&mut str` from `bump.alloc_str` to a name | [Pass it straight to a function, or use `bump.alloc`](#bumpalo) |
| flate2 1.2.0 | `ZlibEncoder.new Vector.new …`, because nothing says what is in the Vector | [Write its type](#flate2) |
| image 0.25.10 | Writing a picture through `Cursor.new (&mut out)` ([#433](https://github.com/nozomi-lang/nozomi/issues/433)) | [Give the `Cursor` the list](#image) |
| minijinja 3.1.0 | The macro `context!` | [Use a Map](#minijinja) |
| ndarray 0.17.2 | `arr2` with lists in a list ([#432](https://github.com/nozomi-lang/nozomi/issues/432)) | [Say how many rows and columns](#ndarray) |
| ordered-float 5.5.1 | `f64::NAN`, which Nozomi has no name for | [Write `0.0 / 0.0`](#ordered-float) |
| petgraph 0.8.3 | Giving the result of `min_spanning_tree` straight to `from_elements` | [Collect it first](#petgraph) |
| rusqlite 0.44.0 | The macro `params!` | [Use a tuple](#rusqlite) |
| smallvec 2.0.0 | The macro `smallvec!`, `sort` ([#402](https://github.com/nozomi-lang/nozomi/issues/402)), and `v[0] = v[1] + v[2]` ([#431](https://github.com/nozomi-lang/nozomi/issues/431)) | [Use `from`, and a name for the value](#smallvec) |

Somebody is already working on `sort` for smallvec.

### bumpalo

```fsharp
use Rust.bumpalo.Bump

let main () =
  let bump = Bump.new
  print (bump.alloc_str "hello")
```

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

## These Don't Work

| Crate | Why |
| --- | --- |
| logos 0.15.1 | Only its macro says what a `Lexer` of your type reads and what its error is |
| pest 2.9.7 | Its macro makes the enum `Rule`, and Nozomi doesn't see what a macro makes |
| winnow 0.7.15 | Its parsers work for any input, and nothing tells Nozomi which one is meant |
