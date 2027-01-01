Some functions change something and give nothing back, which is a `()`. A name
for that is of no use:

```nozomi
let main () =
  let mut ages = [31u32, 27]
  let sorted = ages.sort
  print "#{ages:?}"
```

`sort` changes the list that is there, and `sorted` gives a new one:

```nozomi
let main () =
  let ages = [31u32, 27]
  let sorted = ages.sorted
  print "#{sorted:?}"
```

If the `()` is meant, as in a test, write its type: `let done: () = f x`.
