// ---- where the thread waits for its own events

fn wait_for_events(time: Option<Duration>) { EVENTS.with(|events| events.look(time)); }
fn end_wait() {}
