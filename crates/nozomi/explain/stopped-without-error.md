A future of a Rust crate has no way to say that something stopped it. It is dropped instead,
and the functions that wait for it end right there. A `within` that stops one has to give
something else then, so its result needs a place for `Stopped`.

Wrong, because a `u32` can't say that the time was over:

    let async price (shop: &Shop) : u32 = await shop.price_of "tea"

    let n = await within (secs 5) (price shop)

Right:

    let async price (shop: &Shop) : Result<u32, Stopped> = Ok (await shop.price_of "tea")

    let n = try await within (secs 5) (price shop)

The error can also be an `Error`, or an `enum` of your own with a variant such as
`| Late Stopped from`. If it is one of a Rust crate, nothing has to change: `within` then puts a
second Result around it, and `try try await within …` takes both apart. Around a future of a crate
itself, nothing has to change either: `within (secs 5) (shop.price_of "tea")` gives a
`Result<u32, Stopped>`.
