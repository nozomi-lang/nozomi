`nozomi build` can't compile this yet, although it is correct Nozomi. If the
message says so, `nozomi run` can still run the program.

For a stored function that needs another local function, try putting the
other function's body in the stored one.

A few things can't be done at all, and the message says what to do instead:
`Copy`, `Debug` and `Hash` can't be written by hand, only derived.
