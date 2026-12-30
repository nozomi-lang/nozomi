A value is shown in a text with `#{…}`. Braces without the `#` are printed as
they stand, and here there is a value with that name.

```nozomi
let main () =
  let name = "Ada"
  print "hello {name}"
```

Write a `#` before them:

```nozomi
let main () =
  let name = "Ada"
  print "hello #{name}"
```

If the braces are meant, write `#[expect(plain-braces)]` above the line. A template,
as in `text.replace "{name}" name`, gives no warning.
