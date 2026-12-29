A `match` must have an arm for every value that can come. The error names one
that is missing.

```nozomi
enum Light
  | Red
  | Green

let main () =
  let light: Light = .Red
  match light with
    | .Red -> print "stop"
```

Write this instead:

```nozomi
enum Light
  | Red
  | Green

let main () =
  let light: Light = .Red
  match light with
    | .Red -> print "stop"
    | .Green -> print "go"
```

`| _ -> …` covers the rest, but then the compiler can't tell you when a new
variant needs an arm.

For a Vector, `| []` and `| [first, ..rest]` together take every length.

A pattern that stands alone has to match every value: in a `let` without `else`,
a parameter and a `for`. The `else` of a `let … else` has to leave the block, with
`return`, `fail`, `continue` or `break` on every way through it, as in
`let Some n = port else return`.
