# Memory Safety Without Lifetimes

Nozomi has no garbage collector and no reference counting behind your back. It has
Rust's idea instead: every value has one owner, and the compiler proves that no borrow
outlives what it points to. The difference is that you never write that proof down. This
page shows what the compiler finds by itself, what it refuses, and what that costs.

The tests run every program here, and the output below each is what it prints.

## One owner

A value goes away when its owner does, in a fixed order: the last one made goes first.

```fsharp door.nz
struct Door
  name: String

impl Drop for Door
  let drop &mut self = print "#{self.name} closes"

let main () =
  let front = Door { name: "front" }
  let back = Door { name: "back" }
  print "#{front.name} and #{back.name} are open"
```

```text
front and back are open
back closes
front closes
```

`drop front` ends a value before that. It needs the value itself, so `drop` of a borrow is an error.

Giving a value to something that keeps it moves it there. Using it afterwards is an
error, and the compiler follows every path to find out whether it was moved:

```fsharp moved.nz
let send (name: String) = print "sent #{name}"

let main () =
  let name = "Nozomi 1"
  if name.len > 3 then send name
  print name
```

```text
error[use-after-move]: `name` was moved, so it can't be used here
 --> moved.nz:6:9
  |
5 |   if name.len > 3 then send name
  |                             ---- it was moved here
6 |   print name
  |         ^^^^
  |
  = help: `send` only reads `name`: let it take a `&`, or copy the value here with `.clone`
  |
1 - let send (name: String) = print "sent #{name}"
1 + let send (name: &String) = print "sent #{name}"
  |
```

A borrow lets others look at a value without owning it. Many can read at the same time,
or one can change it, never both. That is what makes this an error and not a crash, as
`push` may move the whole list to a bigger place:

```fsharp stops.nz
let main () =
  let mut stops = ["Tokyo", "Nagoya"]
  let first = &stops[0]
  stops.push "Kyoto"
  print first
```

```text
error[borrow-conflict]: `stops` is still borrowed, so it can't be changed or moved here
 --> stops.nz:4:3
  |
3 |   let first = &stops[0]
  |                -------- it is borrowed here
4 |   stops.push "Kyoto"
  |   ^^^^^
5 |   print first
  |         ----- `first` is still used here
  |
  = help: finish using `first` before this, or copy what it borrows with `.clone`
  |
3 -   let first = &stops[0]
3 +   let first = stops[0].clone
  |
```

A borrow ends at its last use, not at the end of the block. Without the last line, the
program is fine.

## How a parameter is passed

None of these three functions says how it takes its `train`:

```fsharp train.nz
struct Train
  name: String
  stops: Vector<String>

let label train = "#{train.name}, #{train.stops.len} stops"

let extend train stop = train.stops.push stop

let retire train = train.name

let main () =
  let mut train = Train { name: "Nozomi 1", stops: ["Tokyo"] }
  extend &mut train "Nagoya"
  print (label train)
  print (retire train)
```

```text
Nozomi 1, 2 stops
Nozomi 1
```

The compiler reads what each body does. A parameter starts as a borrow. If the body
changes it, it is a `&mut`. If the body keeps it or gives a part of it away, the function
owns it. `nozomi types train.nz` shows what it found:

```fsharp
let label (train: &Train) : String = "#{train.name}, #{train.stops.len} stops"

let extend (train: &mut Train) (stop: String) : () = train.stops.push stop

let retire (train: Train) : String = train.name
```

A caller still sees that `extend` changes its train, because a `&mut` is always written
at the call.

## What a result borrows from

This is where Rust asks for lifetimes. `longer` returns one of two borrows, so its result
is good only while both texts are there. `osaka` is gone after the `if`:

```fsharp longer.nz
let longer (a: &String) (b: &String) : &String = if a.len >= b.len then a else b

let main () =
  let tokyo = "Tokyo"
  let mut best = &tokyo
  if tokyo.len > 3 then
    let osaka = "Shin-Osaka"
    best = longer tokyo osaka
  print best
```

```text
error[borrow-outlives-value]: `osaka` doesn't live long enough for this borrow
 --> longer.nz:8:25
  |
8 |     best = longer tokyo osaka
  |                         ^^^^^
9 |   print best
  |         ---- `best` is still used here
  |
  = help: `best` lasts longer than `osaka`: make `osaka` before `best`, or let `best` have a value of its own instead of a borrow
```

Here is the same `main` with a function of the same type. This one always returns `a`,
so the program is right, and it compiles:

```fsharp first.nz
let first (a: &String) (b: &String) : &String =
  print "not #{b}"
  a

let main () =
  let tokyo = "Tokyo"
  let mut best = &tokyo
  if tokyo.len > 3 then
    let osaka = "Shin-Osaka"
    best = first tokyo osaka
  print best
```

```text
not Shin-Osaka
Tokyo
```

In Rust the two need different signatures, `'a` on both parameters or only on the first.
Nozomi reads the bodies: it follows each borrow through a function to its result, and each
caller uses what it found. Functions that call each other are read again until nothing
new turns up.

The same goes for a borrow that a function stores. `offer` returns nothing, but it keeps
`name` inside `self`, and the caller is told so:

```fsharp longest.nz
struct Longest
  name: &String

impl Longest
  let offer &mut self (name: &String) = if name.len > self.name.len then self.name = name

let main () =
  let tokyo = "Tokyo"
  let mut longest = Longest { name: &tokyo }
  if tokyo.len > 3 then
    let osaka = "Shin-Osaka"
    longest.offer osaka
  print longest.name
```

```text
error[borrow-outlives-value]: `osaka` doesn't live long enough for this borrow
  --> longest.nz:12:19
   |
12 |     longest.offer osaka
   |                   ^^^^^
13 |   print longest.name
   |         ------------ `longest` is still used here
   |
   = help: `longest` lasts longer than `osaka`: make `osaka` before `longest`, or let `longest` have values of its own instead of borrows
```

Borrows can go into structs and enums, and still nobody names a lifetime.
[`calculator.nz`](../examples/calculator.nz) keeps the names of a small language in a
chain of scopes on the stack, where each one borrows the one around it.

## Methods borrow only what they touch

`announce` reads `self.trains` while `note` changes `self.log`. Rust refuses this, because
the type of `note` says that it borrows all of `self`. Nozomi knows that it touches one
field:

```fsharp board.nz
struct Board
  trains: Vector<String>
  log: Vector<String>

impl Board
  let note &mut self (text: String) = self.log.push text

  let announce &mut self =
    for train in self.trains
      self.note "#{train} is here"

let main () =
  let mut board = Board { trains: ["Nozomi 1", "Hikari 5"], log: [] }
  board.announce
  print "#{board.log:?}"
```

```text
["Nozomi 1 is here", "Hikari 5 is here"]
```

## Threads

A data race needs two threads and one value that at least one of them changes. The rule
about borrows already forbids that, so a `par for` only has to apply it:

```fsharp race.nz
let main () =
  let mut total: u32 = 0
  par for n in 0..1000
    total += n
  print total
```

```text
error[data-race]: `total` is shared by every thread of this `par for`, so it can't be changed here
 --> race.nz:4:5
  |
4 |     total += n
  |     ^^^^^
  |
  = help: count in an `Atomic`, or change the item itself with `par for mut`
```

## What it costs

**The body of a function is part of its promise.** If `first` one day returns `b`, a caller
elsewhere can stop compiling, though the type of `first` is the same. Rust wants lifetimes
in signatures to rule that out. We think that inside one program, an error that points at
the line is worth more than writing the proof everywhere. For a library it is a real
price: such a change can break its users.

**The compiler needs the whole program.** A function can't be checked without the ones it
calls, so a library comes as source code.

**Some right programs are refused.** Every checker of this kind has some. This one returns
a borrow in one branch and changes the list in the other. Rust's borrow checker is known
for refusing it, and so does ours:

```fsharp names.nz
let find_or_add (names: &mut Vector<String>) (name: String) : &String =
  for known in names
    return known if known == &name
  names.push name
  &names[names.len - 1]

let main () =
  let mut names = ["Nozomi"]
  print (find_or_add &mut names "Hikari")
```

```text
error[borrow-conflict]: `names` is still borrowed, so it can't be changed or moved here
 --> names.nz:4:3
  |
2 |   for known in names
  |                ----- it is borrowed here
...
4 |   names.push name
  |   ^^^^^
  |
  = help: another branch keeps the borrow: make it only there, or copy what you need with `.clone`
```

**One owner doesn't fit every shape.** In a graph, many nodes point at one. Keep the nodes
in a [`Pool`](../std/pool.nzi) and let them hold each other's `Id`, which is a number and
borrows nothing.

## How far to trust it

There is no formal proof of these rules. There are three other nets:

- `nozomi build` writes ordinary Rust, with the lifetimes filled in, and `rustc` checks
  the borrows once more. A program that we accept and `rustc` refuses is a bug in Nozomi.
  It can't see every borrow: [a short list](../ARCHITECTURE.md#where-rustc-cant-see-a-borrow)
  says where only Nozomi looks.
- [`tests/ownership-errors`](../tests/ownership-errors) has the programs that must be
  refused, and random changes to good programs look for more.
- Raw memory is only for `unsafe` code, which is mostly in the library.
  `nozomi run --check-unsafe` runs a program in [Miri](https://github.com/rust-lang/miri),
  which stops at the first wrong use of memory.

One limit is Rust's own. The tasks of a `Task.scope` can borrow what is around it, because the
scope waits for them. A Rust crate that starts such a future and then forgets it with
`mem::forget`, without dropping it, would leave them with borrows that have ended. We know of
no crate that does this, and Nozomi can't notice it.

## Where the code is

It is all in [`crates/nozomi_compiler/src`](../crates/nozomi_compiler/src):

| Question | File |
| --- | --- |
| How is each parameter passed? | `lower/` |
| Which steps does a function take, and in which order? | `ownership/graph.rs` |
| What is moved or borrowed at each step? | `ownership/flow.rs` |
| What does a result borrow from, and what does a function keep? | `ownership/lending.rs` |
| Which lifetimes does `rustc` get? | `rust/lifetimes.rs` |

[ARCHITECTURE.md](../ARCHITECTURE.md) shows where these steps are in the whole compiler.
