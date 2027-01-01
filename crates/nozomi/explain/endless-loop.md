When a task has to stop, because its `race` is over or a task next to it failed, `Time.sleep` gives
an `Err` at once, and so does everything else that waits. This loop throws that away and goes on
without waiting, so it never ends, and the other tasks never get a turn:

```nozomi
let async tick () =
  while true
    _ = await Time.sleep (millis 10)
    print "tick"

let async main () = await race tick pause

let async pause () =
  _ = await Time.sleep (millis 25)
```

Let the loop end with it:

```nozomi
let async tick () =
  while (await Time.sleep (millis 10)).is_ok
    print "tick"

let async main () = await race tick pause

let async pause () =
  _ = await Time.sleep (millis 25)
```

If the wait is the last line of the loop, `break if (await Time.sleep d).is_err` does the same.
