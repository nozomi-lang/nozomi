// ---- What only a crate for Rust code has: an error is a panic, which Rust can catch.

fn stop(message: &str, at: &str, more: &str) -> ! {
    let place = if at.is_empty() { std::string::String::new() } else { format!("\n --> {at}") };
    panic!("{message}{place}{more}")
}

pub fn print_bytes(bytes: &[u8]) {
    _ = std::io::stdout().write_all(bytes);
}
