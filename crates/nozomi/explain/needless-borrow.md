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

It does say something for a parameter that takes any type, as in
`let wrap<T> (x: T) : T? = Some x`: `wrap &name` lends the name, and `wrap name` gives it
away.
