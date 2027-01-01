Every value this arm is for already goes to one of the arms above it. Arms are
tried from the top, so either this one stands too low, or it isn't needed.

```nozomi
let price (age: u32?) =
  match age with
    | Some _ -> 10.0
    | Some 0 -> 0.0
    | None -> 10.0

let main () = print "#{price (Some 0)}"
```

Put the special case first:

```nozomi
let price (age: u32?) =
  match age with
    | Some 0 -> 0.0
    | Some _ -> 10.0
    | None -> 10.0

let main () = print "#{price (Some 0)}"
```

The same goes for a side of a `|`: in `| 0..=3 | 0 -> 0.0` the `0` is in `0..=3`
already, so leave it out.
