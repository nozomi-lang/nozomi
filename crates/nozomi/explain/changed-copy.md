A `move fun` has its own copy of the numbers it uses. A change inside it wouldn't
be seen outside, which is hardly ever what you want.

```nozomi
let main () =
  let mut count: u32 = 0
  let add = move fun () ->
    count += 1
  add ()
  print "#{count}"
```

Write this instead:

```nozomi
let main () =
  let mut count: u32 = 0
  let add () =
    count += 1
  add
  print "#{count}"
```

A loop over a chain, such as `xs.zip ys` or `xs.skip 1`, gets copies of numbers too, also
with `for mut`. To change the items, go over their places:

```nozomi
let main () =
  let mut totals: Vector<u32> = [1, 2]
  let more: Vector<u32> = [10, 20]
  for i in 0..totals.len
    totals[i] += more[i]
  print "#{totals:?}"
```
