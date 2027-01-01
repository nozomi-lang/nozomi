Nothing with this name is in scope here. It may be misspelled, private to
another module, or bound in a block that has ended.

```nozomi
let main () =
  let total = 1.0
  print "#{totl}"
```

Write this instead:

```nozomi
let main () =
  let total = 1.0
  print "#{total}"
```

A name of another module is written with its path, `Order.total`, and the file
that has the module in its folder needs `mod Order`.

If the name has moved to another module of the package, the error says which one,
and `nozomi fix` writes the `use` line.
