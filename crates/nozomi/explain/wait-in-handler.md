Some Rust crates call an `async` function and await it themselves, as `axum` does with its
handlers. They do so on their own threads. Nozomi's tasks aren't there, so nothing of Nozomi
can be awaited in such a function yet, and in the ones that it calls: no `Time.sleep`, no
`within`, `join` or `Task.scope`, and nothing of `Net`, `Http` or `Channel`.

Wrong:

    let async slow () : String =
      _ = await Time.sleep (secs 1)
      "done"

    let app = Router.new |> .route "/slow" (get slow)

Right, with what the crate has for it:

    let async slow () : String =
      await Rust.tokio.time.sleep (Rust.std.time.Duration.from_secs 1)
      "done"

    let app = Router.new |> .route "/slow" (get slow)

A function of any Rust crate can be awaited, and so can your own functions that only wait for
those. `docs/rust-crates.md` says more about it.
