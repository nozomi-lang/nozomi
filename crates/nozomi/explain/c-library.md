An `extern` block, or what `package.toml` says about its library, is wrong. C and Nozomi
share numbers, `bool`, pointers, and the structs in the block, so a function can't take or
give anything else.

```nozomi
extern "c" as LibC
  val strlen : &String -> usize

let main () = print (unsafe LibC.strlen "tea")
```

Write the types as the header of the library has them. A `const char *` is the address of
the first byte, and the text ends at a 0:

```nozomi
use Nozomi.C

extern "c" as LibC
  val strlen : *const u8 -> usize

let main () =
  let tea = try C.Text.from "tea"
  // SAFETY: there is a 0 at the end, where C stops.
  print (unsafe LibC.strlen tea.start)
```

Any library but `c` and `m` needs a line under `[c]` in `package.toml`: `z = { lib = "z" }`, or
`sqlite3 = "3.40"` if `pkg-config` knows it.

A function that C calls can't use a variable from outside, since C only gets its address. Give the
value through the `void *` that such a library hands on, with `C.pointer &mut value`, and take it
with `C.value` in the function.
