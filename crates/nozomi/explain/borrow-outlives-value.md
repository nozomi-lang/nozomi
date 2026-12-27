A borrow would live longer than the value it leads to. What a function makes is
gone when the function ends.

```nozomi
let shout (name: &String) : &String =
  let loud = "#{name}!"
  &loud

let main () = print (shout "hey")
```

Write this instead:

```nozomi
let shout (name: &String) = "#{name}!"

let main () = print (shout "hey")
```

Return the value itself: that moves it out and copies nothing.

A part of a text, such as `line.trim`, is gone when the text is. Copy it with `.clone`
where it has to last longer:

```nozomi
let main () =
  let mut kept = []
  for word in "one two".words
    let line = " #{word}! "
    kept.push line.trim.clone
  print "#{kept:?}"
```

Without the `.clone`, `kept` would have parts of texts that are gone after each round.
A function can give parts of a text that it is called with: `let name (line: &String) :
&String = line.trim`.
