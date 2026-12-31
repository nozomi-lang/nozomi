/// The clock of the Tokio that awaits a function of this crate.
fn clock(until: Instant) -> ::nozomi_tokio::time::Sleep {
    if ::nozomi_tokio::runtime::Handle::try_current().is_err() {
        let needs = "`Time.sleep` and `within` need the clock of Tokio here, and none runs";
        stop(&format!("{needs}: await this in a task of Tokio"), "", "");
    }

    ::nozomi_tokio::time::sleep_until(until.into())
}
