The compiler can't work out a type. Most often it is a whole number: those have
no default type, because the size matters.

```nozomi
let main () =
  let n = 3
  print "#{n}"
```

Write this instead:

```nozomi
let main () =
  let n = 3u32
  print "#{n}"
```

`let n: u32 = 3` does the same. One type is enough: a number gets its own from the
parameter, the field or the other number that it meets.
