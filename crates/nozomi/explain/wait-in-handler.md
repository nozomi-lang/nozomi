Some Rust crates call an `async` function and await it themselves, as `axum` does with its
handlers. They do so on their own threads, where Nozomi's tasks aren't. So what needs those can't
be awaited in such a function, and in the ones that it calls: `join_all`, `Task.scope`, and
everything of `Net`, `Http` and `Channel`. The same goes for an `async` function in a crate for
Rust, which `nozomi build --crate` makes.

Wrong:

    let async prices () : String =
      await Http.read "http://prices.example" |> .unwrap_or "?"

    let app = Router.new |> .route "/prices" (get prices)

Right, with what a crate has for it:

    let async prices () : String =
      match await Rust.reqwest.get "http://prices.example" with
        | Ok answer -> await answer.text |> .unwrap_or "?"
        | Err _ -> "?"

    let app = Router.new |> .route "/prices" (get prices)

A function of any Rust crate can be awaited, and so can `join`, `try_join`, `race`, `within`,
`Time.sleep`, `Process.asked_to_stop` and your own functions that wait for these. `within` and
`Time.sleep` need the clock of Tokio there: a program without a crate that is built on it needs
`tokio = "1"` below `[rust]`.
`docs/rust-crates.md` says more about it.
