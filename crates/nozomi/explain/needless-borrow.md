A call borrows by itself where the function only borrows, so the `&` says
nothing.

```nozomi
let longer (a: &String) (b: &String) = a.len > b.len

let main () =
  let name = "ann"
  print (longer &name "bo")
```

Leave out the `&`, which `nozomi fix` does:

```nozomi
let longer (a: &String) (b: &String) = a.len > b.len

let main () =
  let name = "ann"
  print (longer name "bo")
```

A call also looks inside a pointer of a Rust crate by itself, so a `&*` says nothing either:
`count shared` does the same as `count &*shared` if `shared` is an `Arc<Vector<String>>` and
`count` takes a `&Vector<String>`.

A `&` does say something for a parameter that takes any type, as in
`let wrap<T> (x: T) : T? = Some x`: `wrap &name` lends the name, and `wrap name` gives it
away.
