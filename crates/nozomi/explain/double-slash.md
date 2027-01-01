`//` starts a comment. In Python it divides, and a line such as this one looks as if it did:

```nozomi
let main () =
  let total = 7i64
  let half = total // 2
  print half
```

Here `half` is 7. Write one `/`. It gives a whole number for two whole numbers, and leaves out
what is behind the point: 3 for `7 / 2`, and -3 for `-7 / 2`, where Python has -4.

```nozomi
let main () =
  let total = 7i64
  let half = total / 2
  print half
```

If it is meant as a comment, say what the number is: `// 2 rows`.
