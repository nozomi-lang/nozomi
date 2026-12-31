fn clock(until: Instant) -> ::nozomi_tokio::time::Sleep {
    let _entered = TOKIO.enter();
    ::nozomi_tokio::time::sleep_until(until.into())
}
