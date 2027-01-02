# Rust Crates We Tried

We took 250 popular Rust crates and wrote programs with them in Nozomi, many of them after an
example in the documentation of the crate. This page says how that went: 224 work, 24 work if you
write something in another way, and 2 don't work.

This was tried from 29 December 2026 to 1 January 2027, on macOS 27.2 with an Apple processor and
Rust 1.100.1. Each program was checked, run with `nozomi run` and built with `nozomi build`, and
both printed the same.

We keep a program for 105 of them in [`tests/popular-crates`](../tests/popular-crates), so that we
see it when one stops working:

`ahash`, `aho-corasick`, `anyhow`, `arrayvec`, `async-channel`, `async-trait`, `axum`, `backon`,
`base64`, `bitflags`, `bitvec`, `bumpalo`, `bytemuck`, `bytes`, `chrono`, `clap`, `crc`,
`crc32fast`, `crossbeam`, `dyn-clone`, `either`, `fastrand`, `flate2`, `futures`, `getopts`,
`getrandom`, `glob`, `hashbrown`, `heck`, `hex`, `hmac`, `http`, `httparse`, `httpdate`, `hyper`,
`image`, `indexmap`, `infer`, `ipnet`, `itertools`, `itoa`, `json-patch`, `jsonschema`, `log`,
`lz4_flex`, `memchr`, `miette`, `mime`, `minijinja`, `nix`, `nom`, `num-bigint`, `num_cpus`,
`once_cell`, `palette`, `parking_lot`, `percent-encoding`, `phf`, `prost`, `rand`, `rand_chacha`,
`rayon`, `regex`, `reqwest`, `ring`, `rsa`, `ryu`, `schemars`, `scopeguard`, `semver`, `serde`,
`serde_json`, `serde_path_to_error`, `serde_repr`, `serde_urlencoded`, `serde_with`, `sha1`,
`sha2`, `sha3`, `shell-words`, `signal-hook`, `slab`, `smallvec`, `socket2`, `strsim`, `strum`,
`tempfile`, `thiserror`, `time`, `tokio`, `tokio-stream`, `tokio-util`, `toml`, `toml_edit`,
`tower`, `tracing`, `tracing-subscriber`, `unicase`, `unicode-width`, `url`, `urlencoding`,
`uuid`, `walkdir`, `whoami`, `winnow`.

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
| ammonia 4.2.8 | Take scripts out of HTML |
| anyhow 1.0.105 | Say more about an error with `with_context` |
| arc-swap 1.9.5 | Change the settings while threads read them |
| argon2 0.5.3 | Hash a password and verify it |
| arrayvec 0.7.9 | Fill a fixed-capacity list on the stack |
| async-channel 2.5.0 | Send numbers through a channel with room for one |
| axum 0.8.9 | Answer requests with a path, a query and JSON |
| backon 1.7.1 | Wait longer before each new try. `.retry` for an `async` function, and its `.sleep`, don't work yet: go over the times of `ExponentialBuilder.default.build` and wait with `Time.sleep` |
| base64 0.23.1 | Turn a text into Base64 and back |
| bcrypt 0.19.3 | Hash a password and verify it |
| bigdecimal 0.4.11 | Work out the square root of 2 to 100 digits |
| bincode 2.0.1 | Turn a struct into bytes and back |
| bitvec 1.1.1 | Fill a list of single bits |
| blake3 1.8.9 | Hash bytes with BLAKE3 |
| brotli 9.1.6 | Compress the standard input and read it back |
| bstr 1.14.0 | Find lines of bytes that have a word |
| bumpalo 3.20.4 | Put values and texts into an arena |
| bytemuck 1.25.2 | See a list of `u16` as `u32` |
| bytes 1.12.2 | Cut a block of bytes without a copy, and fill a buffer |
| bytesize 1.3.3 | Print and read sizes like `1.5 MB` |
| bzip2 0.6.1 | Compress a text and read it back |
| calamine 0.30.1 | Read the cells of an Excel file |
| camino 1.2.6 | Take apart paths that are always UTF-8 |
| chacha20poly1305 0.11.0 | Encrypt bytes and decrypt them |
| chrono 0.4.46 | Get the time now, and make and format a date |
| chrono-humanize 0.2.3 | Say `in a month` for a date |
| chrono-tz 0.10.4 | Show a time in the time zones of several cities |
| ciborium 0.2.2 | Turn a struct into CBOR and back |
| clap 4.6.10 | Read the command line into a struct |
| codespan-reporting 0.12.0 | Show errors with the lines of a source text |
| colored 3.1.1 | Print in color and in styles, with a width too |
| comfy-table 7.2.2 | Format a text table with borders |
| comrak 1.5.0 | Render Markdown to HTML |
| config 0.15.27 | Read settings from a text and the environment into a struct |
| console 0.16.8 | Measure styled text without its escape codes |
| convert_case 0.12.0 | Change a name into snake, kebab and title case |
| cookie 0.18.4 | Read and write cookies |
| crc 3.4.0 | Compute the checksum of a text |
| crc32fast 1.5.6 | Compute a checksum at once and in parts |
| cron 0.15.0 | List the next times of a schedule |
| crossbeam 0.8.5 | Start threads that borrow a list |
| crossbeam-channel 0.5.17 | Send a message across an unbounded channel |
| crossterm 0.29.0 | Print in color |
| csv 1.4.0 | Read records from the standard input |
| ctrlc 3.5.4 | Do something when Ctrl-C is pressed |
| dashmap 6.2.1 | Insert and read entries in a concurrent map |
| data-encoding 2.12.0 | Turn bytes into Base64 and hex text |
| derive_builder 0.20.2 | Make a struct in steps |
| derive_more 2.1.1 | Derive `Display`, `+` and `*` for a struct |
| dialoguer 0.12.1 | Ask for a text, a choice and a yes or no |
| directories 6.0.0 | Look up where a program keeps its settings |
| dirs 6.0.0 | Look up the user's home folder |
| dotenvy 0.15.7 | Read `KEY=value` lines |
| dyn-clone 1.0.20 | Copy a value with a function of the crate. `clone_box` with a trait of yours doesn't work yet, because a `dyn` is always borrowed: use an enum with all kinds |
| ed25519-dalek 3.0.0 | Sign a message, and verify it with the public key |
| encoding_rs 0.8.44 | Read a Japanese text from Shift_JIS |
| env_logger 0.11.13 | Choose which log messages to show |
| evalexpr 11.3.1 | Work out formulas with variables and functions |
| eyre 0.6.14 | Say more about an error, and go through its causes |
| fancy-regex 0.16.2 | Find a word that is there twice in a row |
| fastrand 2.5.0 | Pick a random number in a range |
| filetime 0.2.30 | Read when a file was changed |
| fixedbitset 0.5.9 | Mark numbers in a set of bits, and count a range of them |
| flate2 1.2.0 | Compress bytes with zlib and read them back |
| flume 0.11.1 | Send jobs to threads, and wait for answers for some time |
| fs_extra 1.3.0 | Measure the size of a folder |
| fs4 1.1.1 | Lock a file, and see how much space is left |
| futures 0.3.34 | Collect streams, stop at the first error, and send through a channel |
| geo 0.31.0 | Measure an area and a distance |
| getopts 0.2.24 | Read the options of a command |
| getrandom 0.4.4 | Fill a buffer with random bytes |
| gif 0.14.2 | Read the frames of an animation |
| glam 0.29.3 | Move and turn vectors with matrices and quaternions |
| glob 0.3.4 | Find files with `**/*.txt` |
| globset 0.4.22 | Match paths against a glob pattern |
| goblin 0.10.7 | See what kind of program a file is |
| half 2.7.1 | Calculate with 16-bit floats |
| handlebars 6.4.4 | Fill a page template from a struct |
| hashbrown 0.17.2 | Fill a map, and look something up in it |
| heck 0.5.0 | Change a text between snake_case and UpperCamelCase |
| hecs 0.10.5 | Store entities with components, and query them |
| hex 0.4.3 | Turn bytes into hex text and back |
| hmac 0.12.1 | Sign a message and verify it |
| http 1.6.0 | Build a request and a response with headers |
| httparse 1.10.1 | Take the head of a request apart |
| httpdate 1.0.4 | Write and read a date as HTTP does |
| humansize 2.1.3 | Format a file size |
| humantime 2.4.0 | Parse and format a duration like `2h 37min` |
| ignore 0.4.35 | Go through a folder as `.gitignore` says |
| indexmap 2.15.0 | Fill a map that keeps its order |
| indicatif 0.18.6 | Show a progress bar |
| infer 0.22.0 | Say what kind of file this is by its first bytes |
| ipnet 2.12.3 | Put a network into a `const` |
| itertools 0.16.0 | Mix the items of two lists |
| itoa 1.0.19 | Format an integer into a stack buffer |
| jiff 0.2.46 | Plan dates across time zones |
| json-patch 6.0.0 | Change a JSON value with a patch |
| json5 1.3.9 | Read settings with comments into a struct |
| jsonschema 0.68.0 | Check a JSON value against a schema |
| jsonwebtoken 12.0.0 | Make a token, and read it with the right and a wrong key |
| lettre 0.11.27 | Write an email with an attachment |
| lexopt 0.3.2 | Read the command line one argument at a time |
| log 0.4.35 | Write messages of several levels |
| lru 0.16.4 | Keep recent items in an LRU cache |
| lz4_flex 1.0.1 | Compress bytes and decompress them |
| mailparse 0.16.1 | Read an email and its parts |
| md-5 0.11.0 | Compute an MD5 digest |
| memchr 2.8.4 | Find a byte, from either end |
| memmap2 0.9.12 | Look at a file as bytes in memory |
| miette 7.6.0 | Show an error with the line that it is about |
| mime 0.3.18 | Match on the parts of a media type |
| mime_guess 2.0.5 | Guess a MIME type from a file name |
| moka 0.12.16 | Keep values in a cache for a while |
| nalgebra 0.35.0 | Turn something around an axis |
| nix 0.32.0 | Ask for the name of the computer |
| nom 8.0.0 | Take numbers and marks from the start of a text, also with `tag` and `separated_pair`. `alt (tag "a", tag "b")` doesn't work yet, and a parser of yours that gives a part of the text can't go into one of `nom` |
| notify 9.0.1 | Hear about a new file in a folder |
| num-bigint 0.5.1 | Work out the 1000th Fibonacci number |
| num-complex 0.4.6 | Calculate with complex numbers |
| num_cpus 1.17.0 | Count the processors |
| num-rational 0.4.2 | Calculate with fractions |
| once_cell 1.21.4 | Initialize a cell once and read it |
| ordered-float 5.5.1 | Sort numbers, with a NaN between them |
| owo-colors 4.4.2 | Color a text with ANSI codes |
| palette 0.7.7 | Turn and darken a color |
| parking_lot 0.12.5 | Share and update a value behind a `Mutex` |
| percent-encoding 2.3.2 | Percent-encode a text and decode it back |
| petgraph 0.8.3 | Find the smallest tree that joins all places |
| plist 1.11.1 | Read a property list into a struct |
| plotters 0.3.7 | Draw a chart as an SVG file |
| png 0.18.1 | Write a small picture and read it back |
| postcard 1.2.0 | Encode a struct into compact bytes and decode it |
| priority-queue 2.7.0 | Find the shortest way, and change the priority of a job |
| prometheus 0.14.0 | Count things by label, and write the numbers as text |
| prost 0.14.6 | Turn a struct into Protocol Buffers and back |
| pulldown-cmark 0.13.6 | Render Markdown to HTML |
| qrcode 0.14.1 | Print a QR code in the terminal |
| quick-xml 0.39.4 | Read events from an XML document |
| rand 0.10.5 | Get random numbers of several kinds, and one in a range |
| rand_chacha 0.10.1 | Get the same random numbers from the same seed |
| rand_distr 0.5.1 | Get random numbers of a normal distribution |
| ratatui 0.30.2 | Draw a paragraph and a gauge |
| rayon 1.12.0 | Square numbers and add them up on all cores |
| redb 2.6.4 | Store a table in a file, and change it in transactions |
| regex 1.13.2 | Take a date apart |
| reqwest 0.13.6 | Build a request with headers, and read the answers of a server |
| rhai 1.28.0 | Run a script that calls functions of the program |
| ring 0.17.14 | Agree on a key with somebody |
| rmp-serde 1.3.1 | Turn a struct into MessagePack and back |
| roaring 0.10.12 | Join and cut large sets of numbers |
| ron 0.12.3 | Read a struct from RON text |
| ropey 1.6.1 | Change lines in a long text |
| roxmltree 0.21.3 | Parse an XML tree and inspect its root |
| rust_decimal 1.43.0 | Add decimal numbers without binary rounding |
| rust-ini 0.21.3 | Read and write an INI file |
| rust_xlsxwriter 0.90.2 | Write an Excel file with formats and formulas |
| rustfft 6.4.1 | Compute a Fourier transform |
| rustyline 17.0.2 | Read lines from the user, with a history |
| ryu 1.0.23 | Format a floating-point number into a buffer |
| scopeguard 1.2.0 | Run a function at the end of a scope |
| scraper 0.25.0 | Query an HTML document with a CSS selector |
| semver 1.0.28 | See if a version fits `>=1.2.3, <1.8.0` |
| serde 1.0.230 | Read and write structs and enums with renamed and missing fields |
| serde_json 1.0.157 | Read JSON into a value and into a struct |
| serde_path_to_error 0.1.20 | Say where in a JSON text the wrong value is |
| serde_urlencoded 0.7.1 | Read the fields of a form |
| serde_with 3.25.0 | Write a number as a text in JSON |
| serde_yaml_ng 0.10.0 | Write a struct as YAML and read it back |
| sha1 0.11.0 | Hash a text, and compare the hash with a list |
| sha2 0.11.3 | Hash bytes at once and in parts |
| sha3 0.12.0 | Hash a text, and compare the hash with a list |
| shell-words 1.1.1 | Split the arguments in a variable, and start a program with them |
| signal-hook 0.4.7 | Work until a signal comes |
| similar 3.3.0 | Show which lines of two texts are different |
| slab 0.4.12 | Keep values under numbers |
| sled 0.34.7 | Store notes in a database, and scan them by a prefix |
| slotmap 1.1.1 | Store values in a generational arena and look them up |
| slug 0.1.6 | Turn a title into a part of an address |
| sqlparser 0.64.0 | Parse a query |
| sqlx 0.9.1 | Read rows into a struct, with a transaction |
| statrs 0.18.0 | Compute the mean of a list of numbers |
| strsim 0.11.1 | Measure edit distance and similarity between two texts |
| strum 0.27.2 | Go through all variants of an enum, and read one from a text |
| svg 0.18.0 | Draw a picture, and read it back |
| sysinfo 0.37.2 | Look at the memory and the processes |
| tabled 0.20.0 | Print a list of structs as a table |
| tar 0.4.47 | Write a tar archive in memory and count its entries |
| tempfile 3.27.0 | Write a file for a short time and read it |
| tera 1.20.1 | Fill a page template with a loop |
| terminal_size 0.4.4 | Ask how wide the terminal is |
| textwrap 0.16.4 | Wrap a line of text to a given width |
| thiserror 2.0.27 | Give each error of an enum its text |
| time 0.3.55 | Get the time now, and make a date |
| tiny_http 0.12.2 | Answer requests with a small web server |
| tiny-skia 0.11.4 | Draw a shape and look at one pixel |
| tokio-stream 0.1.19 | Go through a stream |
| tokio-tungstenite 0.30.0 | Talk through a WebSocket, both sides |
| tokio-util 0.7.20 | Send lines, cancel a token and wait for tasks |
| toml 1.2.3 | Read a table, and print it |
| toml_edit 0.25.22 | Change a TOML file and keep its comments |
| tower 0.5.3 | Put a buffer and a limit around a service |
| tower-http 0.7.1 | Add headers and CORS to a service |
| tracing-subscriber 0.3.24 | Choose what to show with a filter |
| unicase 2.10.0 | Compare texts without their case |
| unicode-normalization 0.1.26 | Put a letter and its accent together |
| unicode-segmentation 1.14.0 | Split a text into words and visible characters |
| unicode-width 0.2.3 | Measure the display width of a text |
| ureq 3.6.1 | Get a page from a web server |
| url 2.5.9 | Take a URL apart |
| urlencoding 2.1.3 | Encode a text for a URL |
| uuid 1.30.0 | Make a random id and read one |
| walkdir 3.1.1 | Go through a folder |
| which 8.0.7 | Find a program on `PATH` |
| whoami 2.1.3 | Show the user and the computer |
| winnow 0.7.15 | Read settings and lists in lists with parsers of your own |
| x25519-dalek 3.0.0 | Agree on a key from two sides |
| xxhash-rust 0.8.21 | Hash bytes with XXH3 |
| yaml-rust2 0.13.2 | Read YAML and write it |
| yansi 1.0.1 | Print in color and in styles |
| zip 9.10.1 | Write a ZIP file and read it |
| zstd 0.14.6 | Compress and decompress bytes |

A few things are written differently for all crates:

- A path from Rust is a `String`, so leave out `.display`: `print entry.path`.
- A list of bytes that is only borrowed needs a `&`: `Sha256.digest &"tea".bytes`. A text
  doesn't: `Sha256.digest "tea"`. To read from one, as in `ciborium`, it is the same:
  `from_reader &bytes`.
- A part of a text that Rust gives is a copy, so it is a `String`, if you don't write its type. With
  `nom`, write it: `let (rest, count): (&str, u32) = try u32 text`.

## These Work in Another Way

Often it is only an `.into`, which Nozomi doesn't have: name the type that you want, as in
`SockAddr.from address`.

| Crate | What doesn't work | What to do |
| --- | --- | --- |
| async-trait 0.1.96 | The macro `#[async_trait]` on a trait of yours | A trait of a crate that has it works. Your own needs [a crate of your own](#macros-of-other-crates) |
| bitflags 2.13.4 | The macro `bitflags!` | [Put it into a crate of your own](#macros-of-other-crates) |
| compact_str 0.10.0 | `"sf".into`, and `is_ascii` | `CompactString.from "sf"` |
| either 1.19.0 | The macro `for_both!`, and `Left` without `Either` | A `match` with `Either.Left` and `Either.Right` |
| fjall 3.1.13 | `String.from_utf8_lossy` | `String.from_utf8`, which gives an Option |
| hyper 1.13.1 | `service_fn`, whose result has no public name | [Give the connection a `Router`](#hyper) |
| image 0.25.10 | Writing a picture through `Cursor.new &mut out` ([#433](https://github.com/nozomi-lang/nozomi/issues/433)) | [Give the `Cursor` the list](#image) |
| lopdf 0.48.0 | `48.into` in a list | `Object.from 48i64` |
| minijinja 3.1.0 | The macro `context!` | [Use a Map](#minijinja) |
| ndarray 0.17.2 | `arr2` with lists in a list ([#432](https://github.com/nozomi-lang/nozomi/issues/432)) | [Say how many rows and columns](#ndarray) |
| pathdiff 0.2.3 | Comparing with `"../"`: a path is a text here | Compare with `".."` |
| phf 0.14.0 | The macro `phf_map!` | [Put it into a crate of your own](#macros-of-other-crates) |
| resvg 0.51.0 | `font: &font_resolver`, for a trait | `font: dyn &font_resolver` |
| rsa 0.10.0 | `oaep_encrypt<Sha256>`: a call can't say a type | [Name the type of the key](#rsa) |
| rusqlite 0.44.0 | The macro `params!` | [Use a tuple](#rusqlite) |
| schemars 1.2.3 | `schema_for!`, and `into_root_schema_for<MyStruct>` | `into_root_schema_for_value &example`, which takes a value of your type |
| serde_repr 0.1.21 | `#[repr(u8)]` and the numbers of an enum | [Put the enum into a crate of your own](#macros-of-other-crates) |
| smallvec 2.0.0 | The macro `smallvec!`, and `v[0] = v[1] + v[2]` ([#431](https://github.com/nozomi-lang/nozomi/issues/431)) | [Use `from`, and a name for the value](#smallvec) |
| socket2 0.6.7 | `address.into` and `socket.into` | `SockAddr.from address` and `TcpListener.from socket` |
| tantivy 0.27.0 | `TEXT \| STORED` | `TEXT \|\| STORED`: Rust's `\|` is `\|\|` here |
| termcolor 1.4.1 | The macro `writeln!` | `stdout.write_all "green text!\n".bytes` |
| tokio 1.55.1 | `tokio.spawn` with a function of yours | [Use `Task.scope`](#tokio) |
| tracing 0.1.45 | The macros `info!`, `warn!` and the others | [Put them into a crate of your own](#tracing) |
| tungstenite 0.30.0 | `Message.Text "hi".into` | `Message.Text (Utf8Bytes.from "hi")` |

### hyper

```fsharp
use Rust.axum.Router
use Rust.axum.extract.Request
use Rust.axum.routing.any
use Rust.hyper.server.conn.http1.Builder
use Rust.hyper_util.rt.TokioIo
use Rust.hyper_util.service.TowerToHyperService
use Rust.tokio.net.TcpListener

let async hello (request: Request) : String = "Hello, #{request.uri.path}!"

let async answer_one (listener: TcpListener) : Result<(), Error> =
  let (stream, _) = try await listener.accept
  let service = TowerToHyperService.new (Router.new |> .fallback (any hello))
  try await Builder.new.serve_connection (TokioIo.new stream) service
  Ok ()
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

### Macros of Other Crates

Nozomi calls no macros, and doesn't see what one makes. Put it into a crate of your own, `own`, and
make a function or a type public there:

```rust
bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Flags: u32 {
        const A = 0b001;
        const B = 0b010;
    }
}

static KEYWORDS: phf::Map<&'static str, u32> = phf::phf_map! { "loop" => 1, "break" => 2 };

pub fn keyword(name: &str) -> Option<u32> {
    KEYWORDS.get(name).copied()
}
```

```fsharp
use Rust.own.{Flags, keyword}

let main () =
  let both = Flags.A || Flags.B
  print "#{both.contains Flags.A} #{keyword "loop":?}"
```

It is the same for a trait with `#[async_trait]`, and for an enum with the derives of `serde_repr`.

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

### rsa

```fsharp
use Rust.rsa.{Generate, PrivateKey}
use Rust.rsa.oaep.{DecryptingKey, EncryptingKey}
use Rust.rsa.sha2.Sha256
use Rust.rsa.traits.{Decryptor, RandomizedEncryptor}

let main () =
  let key = PrivateKey.generate
  let public_key: EncryptingKey<Sha256> = EncryptingKey.new key.to_public_key
  let private_key: DecryptingKey<Sha256> = DecryptingKey.new key
  let secret = try public_key.encrypt_with_rng &mut Rust.rand.rng "hello".bytes
  let read = try private_key.decrypt secret
  print read.len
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
  v.sort
  print "#{v:?}"
```

### tokio

Its channels, locks, files, network and `timeout` work as they are. `tokio.spawn` and a `JoinSet` take
no `async` function of yours. What starts one is in the language:

```fsharp
use Rust.tokio.sync.mpsc.{Receiver, Sender, channel}

let async work (n: u32) (to: Sender<u32>) =
  _ = await to.send (n * 10)

let async main () =
  let (sender, mut receiver): (Sender<u32>, Receiver<u32>) = channel 10

  await Task.scope fun tasks ->
    for n in 1..4
      tasks.spawn (work n sender.clone)

  print "#{await receiver.recv:?}"
```

In place of `timeout`, you can also write `within (secs 5) receiver.recv`. A function of yours has to
give a Result there, so that it can say that it was stopped.

### tracing

A crate of your own, `say`, has the macro in a function:

```rust
pub fn sold(name: &str, count: u32) {
    tracing::info!(name, count, "sold");
}
```

```fsharp
use Rust.say.sold

let main () =
  Rust.tracing_subscriber.fmt |> .init
  sold "tea" 3
```

The lines go to stdout. For stderr, give `say` this function too, and call `to_stderr` in place of
`Rust.tracing_subscriber.fmt |> .init`:

```rust
pub fn to_stderr() {
    tracing_subscriber::fmt().with_writer(std::io::stderr).init();
}
```

## These Don't Work

| Crate | Why |
| --- | --- |
| logos 0.15.1 | Only its macro says what a `Lexer` of your type reads and what its error is |
| pest 2.9.7 | Its macro makes the enum `Rule`, and Nozomi doesn't see what a macro makes |
