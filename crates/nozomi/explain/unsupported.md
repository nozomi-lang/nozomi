Nozomi can't compile this yet, although it is correct. `nozomi run` refuses it
too, so that a program never does one thing with `run` and another when it is
built. If there is another way to write it, the message says so.

For a stored function that needs another local function, try putting the
other function's body in the stored one.

A few things can't be done at all, and the message says what to do instead:
`Copy`, `Debug` and `Hash` can't be written by hand, only derived.
