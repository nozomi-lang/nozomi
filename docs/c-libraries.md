# Using C Libraries

A program can call the functions of a C library. An `extern` block names the library and lists
what the program uses of it:

```fsharp length.nz
use Nozomi.C

extern "c" as LibC
  /// How many bytes stand before the first 0.
  val strlen : *const u8 -> usize

let length (text: &String) : Result<usize, String> =
  let in_c = try C.Text.from text
  // SAFETY: `in_c` ends in 0, and is there during the call.
  Ok (unsafe LibC.strlen in_c.start)

let main () = print (try length "nozomi")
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
| `struct point`, `struct point *` | `Point`, `*mut Point`, with the struct in the block |
| `enum color` | `i32` |
| `void` as a result, or no parameters | `()` |
| `int (*)(void *, int)` | `(*mut () -> i32 -> i32)`, or `(*mut () -> i32 -> i32)?` if it can be null |

The compiler can't read the header of the library, so it can't see whether a line is right.
Compare each one with the header.

A struct that only C looks into gets a line with its name, and is used behind a pointer:

```fsharp
extern "sqlite3" as Sqlite
  struct sqlite3
  val sqlite3_open : *const u8 -> *mut *mut sqlite3 -> i32
  val sqlite3_close : *mut sqlite3 -> i32

struct Db
  handle: *mut Sqlite.sqlite3

impl Drop for Db
  let drop &mut self =
    // SAFETY: the handle came from `sqlite3_open`, and nobody uses it after this.
    _ = unsafe Sqlite.sqlite3_close self.handle
```

With fields, a struct has the layout of C. It can be given and returned as it is, or behind a
pointer:

```fsharp halves.nz
extern "c" as LibC
  struct Halves
    quotient: i32
    rest: i32
  val div : i32 -> i32 -> Halves

let main () =
  // SAFETY: it looks at nothing but its numbers, and neither is 0.
  let halves = unsafe LibC.div 17 5
  print "#{halves.quotient}, and #{halves.rest} is left"
```

```text
3, and 2 is left
```

C only sees the order and the types of the fields. The names are yours, and the one of the struct
starts with a capital letter. A field can be a number, a `bool`, a pointer, or another struct of the
block. As anywhere, `deriving Copy, Clone` lets you use a value again after you gave it away.

A call has to use the result of a function, unless its line says `ignorable val`. `///` above a
line is its documentation.

## Texts, Lists and Values

The module `C` changes values into what C takes, and back. It needs `use Nozomi.C`:

| | |
| --- | --- |
| `C.Text.from text` | A copy with a 0 at its end, or an error if there is a 0 in the text. Its `.start` is the `const char *` |
| `C.read_text p` | A copy of the text at `p` as an Option. It is `None` for a null pointer, and if it isn't UTF-8. `unsafe` |
| `C.start numbers` | Where the items of a Vector start, without a copy. `C.start_mut &mut numbers` is for a function that writes to them |
| `C.list p count` | So many items at `p` as a `&Vector<T>`, without a copy. `unsafe` |
| `C.pointer &mut value` | The address of a value as a `void *` |
| `C.value p` | The value that such a `void *` leads to, as a `&mut T`. `unsafe` |
| `C.pointer_to p` | Any pointer as a `void *` |

`Ptr.from_mut &mut place` is for a parameter through which C gives a result, and `Ptr.null_mut` is a
pointer to nothing. `p.is_null` asks for one. `p.read`, `p.write` and `p.add` work with the memory
at `p`.

```fsharp numbers.nz
use Nozomi.C

extern "c" as LibC
  val strtol : *const u8 -> *mut *mut u8 -> i32 -> i64

/// The number at the start of a text, and what follows it.
let number (text: &String) : Result<(i64, String), String> =
  let in_c = try C.Text.from text
  let mut rest = Ptr.null_mut
  // SAFETY: `in_c` ends in 0, and `rest` leads to a part of it.
  let (found, rest) = unsafe
    let found = LibC.strtol in_c.start (Ptr.from_mut &mut rest) 10
    (found, C.read_text rest.as_const)
  Ok (found, rest.unwrap_or "")

let main () =
  let (found, rest) = try number "42 apples"
  print "#{found} and '#{rest}'"
```

```text
42 and ' apples'
```

- A `C.Text` needs a name: `let in_c = try C.Text.from text`. Without one it ends with its line, and
  a pointer to it leads nowhere.
- Whoever made memory gives it back: what C made goes to the function that the library has for
  that, and never the other way around.
- A pointer to a value of Nozomi is right only as long as the value stays where it is. A Vector
  moves its items when it grows.

## Functions That C Calls

A parameter of a C function can be a function too. Write a `fun` there, or the name of a function of
yours. Where the type ends in `?`, it is `Some by_size` or `None`:

```fsharp sorted.nz
use Nozomi.C

extern "c" as LibC
  val qsort : *mut i32 -> usize -> usize -> (*const i32 -> *const i32 -> i32) -> ()

let by_size (a: *const i32) (b: *const i32) : i32 =
  // SAFETY: `qsort` gives the places of two numbers in the list.
  let (a, b) = unsafe (a.read, b.read)
  if a < b then -1 else if a == b then 0 else 1

let main () =
  let mut numbers = Vector.from [5, -3, 9]
  // SAFETY: there are so many numbers, and each has 4 bytes.
  unsafe LibC.qsort (C.start_mut &mut numbers) numbers.len 4 by_size
  print "#{numbers:?}"
```

```text
[-3, 5, 9]
```

C only gets the address of the function, so it can't use a variable from outside. For that, most
libraries take a `void *` and hand it to the function at each call. `C.pointer` makes one, and
`C.value` gives the value back:

```fsharp
let add_row (data: *mut ()) (count: i32) (texts: *mut *mut u8) (_: *mut *mut u8) : i32 =
  // SAFETY: the call below gives a Vector, and nobody else uses it until the call ends.
  let rows: &mut Vector<String> = unsafe C.value data
  …
  0

let code = unsafe Sqlite.sqlite3_exec db sql.start (Some add_row) (C.pointer &mut rows) Ptr.null_mut
```

- When such a function stops with an error, the program ends with the message, as always.
- If the library calls it from another thread, it can't use anything that this thread changes.

[`examples/cities`](../examples/cities) has a whole program with SQLite: statements that free
themselves, and a function in Nozomi that the SQL calls.

## Calling Nozomi From C

`nozomi build --c` makes a library of a file, with a header. The `.nzi` next to the file lists what
C can use:

```fsharp
// pricing.nzi

/// Prices for a shop.

struct Item deriving Copy, Clone
  id: u32
  cents: u64

/// Adds tax to the price.
val add_tax : &mut Item -> f64 -> ()
val is_cheap : &Item -> bool
val total : &Vector<Item> -> u64
```

```fsharp
// pricing.nz
let add_tax item rate =
  item.cents = u64.truncate_from (f64.from item.cents * (1.0 + rate))

let is_cheap item = item.cents < 100

let total items = items.map .cents |> .sum
```

```sh
nozomi build --c pricing.nz -o pricing
```

The folder then has `pricing.h`, `libpricing.a`, and a shared library, `libpricing.dylib` on a Mac
and `libpricing.so` on Linux. Every name in the header starts with the name of the file, since C has
one space for all names. For the `src/lib.nz` of a package it is the name of the package:

```c
/// Adds tax to the price.
void pricing_add_tax(pricing_Item *item, double rate);

bool pricing_is_cheap(const pricing_Item *item);

uint64_t pricing_total(const pricing_Item *items, size_t items_len);
```

```c
#include "pricing/pricing.h"

int main(void) {
    pricing_Item items[] = { { 1, 250 }, { 2, 100 } };
    pricing_add_tax(&items[0], 0.2);
    return pricing_total(items, 2) == 400 ? 0 : 1;
}
```

```sh
cc main.c pricing/libpricing.a -lm -o main
```

- **Types** are those of the table above: numbers, `bool`, pointers, and structs of these, which
  the `.nzi` shows with their fields. A `&Item` is a `const pricing_Item *`, and a `&mut Item` a
  `pricing_Item *`. Anything else is an error at its line, which says what to write.
- **Texts and lists** are two parameters, where it starts and how many there are, and nothing is
  copied. A `&Vector<Item>` is a `const pricing_Item *items, size_t items_len`. A `&String` is a
  `const char *name, size_t name_len`, the bytes without a 0 at the end: `strlen(name)`. It has to be
  UTF-8, or the call stops. No function can give one, since C couldn't free it: take a `*mut u8` and a
  `usize`, the space that C has for it.
- **A struct without its fields** in the `.nzi`, `struct Basket`, can have anything in it, such as a
  Vector or a Map. C has only a pointer to it, a `pricing_Basket *`, and frees it with
  `pricing_Basket_free`, which also runs its `impl Drop`. A function that takes the `Basket` itself
  frees it too, and the header says so. One that gives a `Basket?` gives `NULL` for `None`.
  Use a `Basket` on one thread at a time.
- **Methods** have the name of their type in front. `val add : &mut self -> Item -> ()` of a `Basket`
  is `void pricing_Basket_add(pricing_Basket *self, pricing_Item item)`.
- **Constants** are a `#define`, if they are a number, a `bool` or a text.
- **When something stops**, such as an index that is too large, the process prints the message with
  its line, and aborts. C can't catch it. Give back a number for what can go wrong.
- **A null pointer** for a `&Item` stops too, and so does one for a list that isn't empty. A
  `*const Item` can be null, and the function asks it `.is_null`.
- A C library that the file uses has to be linked too: `-lsqlite3`. Rust crates are inside already.

## What Is Missing

- A function as the result of a C function, or as a field of a struct.
- Functions with any number of arguments such as `printf`, unions, arrays in a struct, and macros.
  Write a `const` for a number that a header gives with `#define`.
- `nozomi run --check-unsafe` can't look into C.
- A library for C has no functions that take a function of C.
- A [crate for Rust](rust-crates.md#calling-nozomi-from-rust) can't use a C library.
- C has its own buffer for what it prints. In a file or a pipe, its lines can come at another place
  than on a terminal.
