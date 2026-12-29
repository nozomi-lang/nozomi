// ---- What a library for C has besides `library.rs`: C can't catch a panic, so an error that
// stops ends the process.

fn stop(message: &str, at: &str, more: &str) -> ! {
    let place = if at.is_empty() { std::string::String::new() } else { format!("\n --> {at}") };
    flush();
    // Without a place to write to, it still ends.
    _ = writeln!(std::io::stderr(), "error: {message}{place}{more}");
    std::process::abort()
}

/// Nobody writes out what waits when a program in C ends.
pub fn print_bytes(bytes: &[u8]) {
    _ = std::io::stdout().write_all(bytes);
    flush();
}

pub fn c_borrow<'a, T>(p: *const T, or: &str) -> &'a T {
    // SAFETY: the header says what C has to give.
    unsafe { p.as_ref() }.unwrap_or_else(|| trap(or, ""))
}
pub fn c_borrow_mut<'a, T>(p: *mut T, or: &str) -> &'a mut T {
    // SAFETY: the same.
    unsafe { p.as_mut() }.unwrap_or_else(|| trap(or, ""))
}
