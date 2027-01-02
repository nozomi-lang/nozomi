A Map in a value of Rust is Rust's own `HashMap`. `get`, `insert`, `remove`, `clear`
and `map[key] = value` use it where it is. For any other change, Nozomi takes all
items out and puts them back, so a change of one item takes as long as the Map is big.

```nozomi
use Rust.std.sync.Mutex

let main () =
  let counts: Mutex<Map<String, u32>> = Mutex.new Map.new
  let mut all = try counts.lock
  all["tea"] += 1
  print all.len
```

The `Mutex` of Nozomi holds a Map of Nozomi, which changes where it is:

```nozomi
let main () =
  let counts: Mutex<Map<String, u32>> = Mutex.new Map.new
  let mut all = counts.lock
  all.value["tea"] += 1
  print all.value.len
```

If the lock has to be the one of Rust, as for a crate, read the item with `get` and
write it with `insert`.
