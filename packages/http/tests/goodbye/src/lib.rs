/// Tells the client that this was all. Nozomi can't call this method itself yet.
pub fn say_goodbye(tls: &mut rustls::ServerConnection) {
    tls.send_close_notify();
}
