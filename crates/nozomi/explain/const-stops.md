A `const` is worked out before the program runs, whether the program uses it or
not. This one can't be: a number is too large or too small for its type, a list
has no such item, it needs itself, or something else would stop the program.

```nozomi
const SEATS: u32 = 5
const FREE = SEATS - 6

let main () = print FREE
```

Change the value, or give it a type that it fits in:

```nozomi
const SEATS: i32 = 5
const FREE = SEATS - 6

let main () = print FREE
```
