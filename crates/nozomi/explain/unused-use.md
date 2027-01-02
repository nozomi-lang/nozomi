Nothing in this file needs this `use`.

```text
use Nozomi.Json
use Nozomi.Block
```

Or the file has the same `use` already. Remove the line, or the name if the line
has several, as `nozomi fix` does. The `use` of something from a Rust crate only
gets this warning if it is a whole module, because the methods of a Rust trait
need the others.
