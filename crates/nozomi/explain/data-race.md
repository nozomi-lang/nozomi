The items of a `par for` run on several threads at once. If they all changed the
same variable, some changes would be lost.

```nozomi
let main () =
  let mut sum: u64 = 0
  par for n in 0..100
    sum += n
  print "#{sum}"
```

Write this instead:

```nozomi
let main () =
  let sum: Atomic<u64> = Atomic.new 0
  par for n in 0..100
    _ = sum.fetch_add n .Relaxed
  print "#{sum.load .Relaxed}"
```

For anything else that all threads change, put it in a `Mutex`:

```nozomi
let main () =
  let words = ["tea", "lamp", "oak"]
  let long: Mutex<Vector<String>> = Mutex.new []
  par for word in words
    if word.len > 3 then long.lock.value.push word.clone
  print long.lock.value.len
```

A function that changes a variable can't be called in a `par for` either, nor given to a
function that calls it in one.

A socket, a future or a raw pointer stays on the thread that made it, and so does
everything that holds one. A `par for` can't use them at all.

To change the items themselves, write `par for mut item in items`.
