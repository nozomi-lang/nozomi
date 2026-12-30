Something is changed or moved while a borrow of it is still used later. The
borrow could then lead to a value that is gone.

```nozomi
let main () =
  let mut names = ["ann", "bob"]
  let first = &names[0]
  names.push "cy"
  print first
```

Write this instead:

```nozomi
let main () =
  let mut names = ["ann", "bob"]
  let first = &names[0]
  print first
  names.push "cy"
```

Use the borrow for the last time before the change, or copy what you need with
`.clone`.

A loop over the keys of a map borrows the map until the last round. It can change the map if
it goes over copies:

```nozomi
let main () =
  let mut ages: Map<String, u32> = Map.new
  ages["ann"] = 30

  for name in ages.keys |> .map .clone
    _ = ages.remove name

  print ages.len
```

A part of a text, such as `text.trim` or a word of `text.words`, borrows that text. So the
text can't change while the part is in use, unless the part is a copy:

```nozomi
let main () =
  let mut text = " ann "
  let name = text.trim.clone
  text.push_str "and bob"
  print "#{name} #{text}"
```

What got a borrow from a variable counts for every borrow that is ever put in that variable.
Here `first` would keep `b` borrowed until the `print` too, if it wasn't a copy:

```nozomi
let main () =
  let (a, mut b) = ("ann", "bob")
  let mut names = [&a]
  let first = names[0].clone
  names.push b
  b.push '!'
  print first
```

A method borrows only the fields of `self` that it uses, so a loop over
`self.orders` can call one that changes `self.log`. One that a `.nzi` file lists
borrows all of them, unless its line names them:
`val note : &mut self { log } -> String -> ()`.

Two parts of one call can clash too. Nothing may change `total` while `add` has it, and an
index can't change the Vector that it is for. Work such a value out first:

```nozomi
let add (n: &mut u32) (more: u32) =
  n += more

let take (n: &mut u32) : u32 = replace &mut n 0

let main () =
  let mut total: u32 = 5
  let old = take &mut total
  add &mut total old
  print total
```

`add &mut total (take &mut total)` is the error. Arguments that only read are fine, as in
`xs.push xs.len`.
