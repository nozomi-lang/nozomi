A value of this type always holds another value of the same type, which holds
another one, and so on. There can't be one.

```nozomi
struct Folder
  name: String
  inside: Folder

let main () = print "never"
```

Say where it can end. An Option can be `None`, and a Vector or a Map can be empty:

```nozomi
struct Folder
  name: String
  inside: Vector<Folder>

let main () =
  let music = Folder { name: "music", inside: [] }
  let home = Folder { name: "home", inside: [music] }
  print "#{home.inside.len}"
```

A type can also get larger each time. If a `Tree<T>` holds a `Tree<(T, T)>`, a `Tree<u32>` needs
a `Tree<(u32, u32)>`, which needs an even larger one. The same goes for a function that calls
itself with a larger type, as in `grow (Some x)` inside `grow x`. Nozomi makes a function for
each type, and would never be done.

Let the type stay the same, and keep what gets more in a Vector:

```nozomi
enum Tree<T>
  | End
  | More (Vector<T>) (Tree<T>)

let main () =
  let all = Tree.More [1u32] (Tree.More [2, 3] Tree.End)

  match all with
    | Tree.More first _ -> print first.len
    | Tree.End -> print "empty"
```
