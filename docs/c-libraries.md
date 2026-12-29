# Using C Libraries

A program can call the functions of a C library. An `extern` block names the library and lists
what the program uses of it:

```fsharp length.nz
extern "c" as LibC
  /// How many bytes stand before the first 0.
  val strlen : *const u8 -> usize

let length (bytes: &Vector<u8>) : usize =
  assert bytes.contains 0
  // SAFETY: there is a 0 in `bytes`, so C stops before their end.
  unsafe LibC.strlen (Ptr.from_ref &bytes[0])

let main () = print (length (Vector.from b"nozomi\0"))
```

```text
6
```

The functions keep the names that they have in C. Every call is `unsafe`, because nobody can
check what C does with a pointer: write a function around it that can't be used wrongly, with a
comment that says why it is right.

Only the file with the block can use it, so the rest of a program calls your functions. A file can
have several blocks.

`nozomi run` builds such a program and starts it, as it does with Rust crates. In a release build a
call costs the same as in C.

## Where a Library Is

Every program has `c`, and `m` with the mathematics of C. Any other library needs a line under
`[c]` in `package.toml`, with the name that stands after `extern`:

```toml
[c]
sqlite3 = "3.40"
z = { lib = "z" }
mine = { lib = "mine", path = "lib" }
"glib-2.0" = "2.70"      # a name with a dot has quotes
```

- With a version, `pkg-config` says where the library is. This version or a newer one has to be
  installed, with what is there to build programs: on Linux its package often ends in `-dev`.
- With a `lib`, the linker looks for it where the system has its libraries, as with `-lz`.
- With a `path` too, it is in that folder: `lib/libmine.a`, or a shared one, `libmine.so` or
  `libmine.dylib`. The path starts at the folder of `package.toml`. A program finds a shared
  library there again when it starts, so that one has to stay.

Only a build needs the library. `nozomi check` works on a computer without it.

A program is linked again when its library changes. Only a static one (`libz.a`) that has a `lib`
and no `path` can change unseen: write the `path` too.

## Types

| C | Nozomi |
| --- | --- |
| `int`, `unsigned int` | `i32`, `u32` |
| `short`, `long long` | `i16`, `i64` |
| `long`, `unsigned long` | `i64`, `u64`: on Windows they have only 32 bits |
| `size_t`, `ptrdiff_t` | `usize`, `isize` |
| `char` | `u8`, or `i8` where it can be negative |
| `float`, `double` | `f32`, `f64` |
| `bool` | `bool` |
| `const char *`, `char *` | `*const u8`, `*mut u8` |
| `sqlite3 *`, `const sqlite3 *` | `*mut sqlite3`, `*const sqlite3` |
| `sqlite3 **` | `*mut *mut sqlite3` |
| `void` as a result, or no parameters | `()` |

The compiler can't read the header of the library, so it can't see whether a line is right.
Compare each one with the header.

A struct that only C looks into gets a line with its name, and is used behind a pointer:

```fsharp
extern "sqlite3" as Sqlite
  struct sqlite3
  val sqlite3_open : *const u8 -> *mut *mut sqlite3 -> i32
  ignorable val sqlite3_close : *mut sqlite3 -> i32

struct Db
  handle: *mut Sqlite.sqlite3

impl Drop for Db
  let drop &mut self =
    // SAFETY: the handle came from `sqlite3_open`, and nobody uses it after this.
    unsafe Sqlite.sqlite3_close self.handle
```

A call has to use the result of a function, unless its line says `ignorable val`. `///` above a
line is its documentation.

`Ptr.from_ref` and `Ptr.from_mut` give the address of a value, and `Ptr.null_mut` a pointer to
nothing. `p.is_null` asks for one, and `p.read`, `p.write` and `p.add` work with the memory there.

- Whoever made memory gives it back: what C made goes to the function that the library has for
  that, and never the other way around.
- A pointer to a value of Nozomi is right only as long as the value stays where it is. A Vector
  moves its items when it grows.

## What Is Missing

- Texts, structs with fields, and functions that C calls.
- Functions with any number of arguments such as `printf`, unions, and macros. Write a `const` for
  a number that a header gives with `#define`.
- `nozomi run --check-unsafe` can't look into C.
- A [crate for Rust](rust-crates.md#calling-nozomi-from-rust) can't use a C library.
- C has its own buffer for what it prints. In a file or a pipe, its lines can come at another place
  than on a terminal.
