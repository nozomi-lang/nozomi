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

A pattern only looks at the value that it is for. A `&mut` in that value stays where it
is, and a name in the pattern gets a copy of the number behind it. To change that
number, write `&mut` or `move` before the value:

```nozomi
let main () =
  let mut count: u32 = 0
  let mut waiting: Vector<&mut u32> = [&mut count]
  let last = waiting.pop
  if let Some n = move last then n += 1
  print "#{count}"
```

A function value takes what its type says. In a field, or as an argument, it can be any
function, so a `&mut` for a plain `u32` would only change the copy that it gets. Write the
`&mut` in the type:

```nozomi
struct Button
  press: &mut u32 -> ()

let main () =
  let button = Button { press: fun (count: &mut u32) ->
    count += 1 }
  let mut presses: u32 = 0
  (button.press) &mut presses
  print "#{presses}"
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

In a pattern, a name with a `mut` is a copy too. `for (_, mut age) in ages` with an `age += 1`
in it changes nothing in `ages`, and that is a warning if nothing reads `age`. Write this instead:

```nozomi
let main () =
  let mut ages: Map<String, u32> = Map.new
  ages["ann"] = 1
  for (_, age) in &mut ages
    age += 1
  print "#{ages:?}"
```
