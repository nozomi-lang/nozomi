Only a `let mut` can be changed, and only through a `&mut` borrow.

```nozomi
let main () =
  let names = ["ann"]
  names.push "bob"
  print "#{names.len}"
```

Write this instead:

```nozomi
let main () =
  let mut names = ["ann"]
  names.push "bob"
  print "#{names.len}"
```

A loop that changes its items is `for mut item in items`.

The names in a pattern are copies, unless the pattern looks at a `&mut` value:
`match &mut shape with`, or `for mut (name, price) in items`.

A part of a Vector can be sorted, reversed or filled where it is, as in `xs[2..].sort`, and
a Rust function that takes a `&mut [T]` gets it as `&mut xs[2..]`. Nothing else can change
it: loop over the range, or give a function the whole Vector and the range:

```nozomi
let double (xs: &mut Vector<u32>) (part: Range<usize>) =
  for i in part
    xs[i] *= 2

let main () =
  let mut xs = [1, 2, 3, 4]
  double &mut xs (2..4)
  xs[..3].reverse
  print "#{xs:?}"
```

A `mut` list of plain borrows, such as `[&name]`, can get other borrows, but
what they point to can't be changed. For that it has to hold a `&mut`:

```nozomi
let main () =
  let mut name = "ann"
  let names = [&mut name]
  names[0].push '!'
  print name
```
