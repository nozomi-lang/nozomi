All tasks of a program run on one thread. A function of a crate that waits for a task, such as
`block_on` of `futures`, keeps that thread until the task is done. In an `async` function, nothing
could go on with the task then, and the program would wait forever.

Wrong:

    use Rust.futures.executor.block_on

    let async main () =
      print (block_on (work ()))

Right, with `await`, so that other tasks go on meanwhile:

    let async main () =
      print (await work ())

A function that isn't `async` can use `block_on`, if no `async` function calls it. So a program
without a `let async main` can wait for a single task that way.

`check` doesn't see that an `async` function calls such a function, or a `fun` with a `block_on`. If
the task has to wait there, the program stops with the same message after a second.
