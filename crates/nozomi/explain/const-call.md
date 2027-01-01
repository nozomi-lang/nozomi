A `const` is a value that is there from the start, so it can't call a function of
the program or of a library module. It can use numbers, texts, lists, structs,
other constants, the `from` of a `distinct` type, and what a Rust crate marks as
`const`.

```nozomi
const LIMIT = double 50

let double (n: u32) : u32 = n * 2

let main () = print LIMIT
```

Write a function in its place:

```nozomi
let limit () = double 50

let double (n: u32) : u32 = n * 2

let main () = print limit
```

Nothing that makes a constant can reach outside the program: it can't print, read
input or files, or ask for the time, a random number or the environment. In place of
`const NAME = Io.read_line`, write a `let` in `main` and pass the value along:

```nozomi
let main () =
  let name = Io.read_line
  print "#{name:?}"
```

A `const` in a function follows the same rules. It can't use a variable or a
parameter, which only the running program knows. `nozomi fix` writes a `let` there:

```nozomi
let area (width: u32) =
  const MARGIN = 4u32
  let inner = width - MARGIN * 2
  inner * inner

let main () = print (area 20)
```

A value of a Rust crate that only a running program can make, such as a `Regex`,
is made in `main` and passed along. Nothing is made at its first use.
