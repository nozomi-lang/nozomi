The `drop` of an `impl Drop` runs by itself when the owner of the value goes
away. A call by hand would be the first of two, and the second would free
memory that is already free.

```nozomi
struct Bell
  name: String

impl Drop for Bell
  let drop &mut self = print "#{self.name} is gone"

let main () =
  let mut bell = Bell { name: "west" }
  bell.drop
  print "after"
```

Write this instead:

```nozomi
struct Bell
  name: String

impl Drop for Bell
  let drop &mut self = print "#{self.name} is gone"

let main () =
  let bell = Bell { name: "west" }
  drop bell
  print "after"
```

`drop bell` takes the value, so nothing can use it later. It needs the variable
that owns the value: `drop` of a borrow would end nothing, and is an error. A method
called `drop` that isn't in an `impl Drop` is a method like any other.
