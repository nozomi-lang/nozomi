The code wants to own a value that it has only borrowed. Taking it would leave a
hole in the thing it is a part of.

```nozomi
let main () =
  let names = ["ann", "bob"]
  let mut kept: Vector<String> = []
  kept.push names[0]
  print "#{kept.len} #{names.len}"
```

Write this instead:

```nozomi
let main () =
  let names = ["ann", "bob"]
  let mut kept: Vector<String> = []
  kept.push names[0].clone
  print "#{kept.len} #{names.len}"
```

Where a borrow is enough, `&names[0]` copies nothing. To take the items instead of
copying them, loop with `for name in move names`.

A function that borrows a value with `&mut` can take a part out and leave another in
its place. `replace` gives the old value, and `.take` does the same for an Option and
leaves `None`:

```nozomi
struct Queue
  waiting: Vector<String>
  next: String?

let take_all (q: &mut Queue) : Vector<String> =
  replace &mut q.waiting []

let main () =
  let mut q = Queue { waiting: ["ann", "bob"], next: Some "cy" }
  let first = q.next.take
  let all = take_all &mut q
  print "#{first:?} #{all:?} #{q.waiting.len}"
```
