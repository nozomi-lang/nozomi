Two things in the same place have the same name, so the name doesn't say which
one is meant.

```nozomi
struct Point
  x: f64
  x: f64

let main () = print "#{(Point { x: 1.0 }).x}"
```

Write this instead:

```nozomi
struct Point
  x: f64
  y: f64

let main () = print "#{(Point { x: 1.0, y: 2.0 }).x}"
```

`assert` is part of the language, so a function of your own needs another name.

A `let` in a function may use a name again: `let rows = rows.len` hides the old
one.

If two `use` lines with a `*` have the name, say which one you mean:

```text
use Rust.std.time.*
use Rust.std.time.Duration
```
