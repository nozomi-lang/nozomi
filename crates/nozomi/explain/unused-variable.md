Nothing reads this name. Often another one was meant, or the code that needs it
is gone.

```nozomi
let main () =
  let width = 3.0
  let height = 4.0
  print "#{width * width}"
```

Use it or remove it. If it has to be there, start its name with a `_`:

```nozomi
let area (width: f64) (height: f64) = width * height

let main () =
  let _checked = area 1.0 1.0
  print "#{area 3.0 4.0}"
```

A program starts with the function `main`, and a function has a `()`. Without it, `main` is
only a name for a value:

```nozomi
let main () =
  print "hello"
```
