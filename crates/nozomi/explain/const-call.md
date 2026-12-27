A `const` is a value that is there from the start, so it can't call a function of
the program or of a library module. It can use numbers, texts, lists, structs,
other constants, and the `from` of a `distinct` type.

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
