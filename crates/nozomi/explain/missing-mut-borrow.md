This function changes the argument, so the call says it too. You can then see
in the calling code what may change.

```nozomi
let add_bob (names: &mut Vector<String>) = names.push "bob"

let main () =
  let mut names = ["ann"]
  add_bob names
  print "#{names.len}"
```

Write this instead:

```nozomi
let add_bob (names: &mut Vector<String>) = names.push "bob"

let main () =
  let mut names = ["ann"]
  add_bob &mut names
  print "#{names.len}"
```

A value that keeps a `&mut` says so where it is made, also for a name that is a `&mut`
already. The same goes for a variant, a tuple and a list:

```nozomi
struct Log
  lines: &mut Vector<String>

let start (lines: &mut Vector<String>) : Log = Log { lines: &mut lines }

let main () =
  let mut lines: Vector<String> = []
  let log = start &mut lines
  log.lines.push "started"
  print "#{lines.len}"
```
