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

/// `name` has the function and its parameter.
fn c_gave(what: &str, name: [&str; 2]) -> ! {
    trap(&format!("`{}` got {what} as its `{}`", name[0], name[1]), "")
}
pub fn c_borrow<'a, T>(p: *const T, name: [&str; 2]) -> &'a T {
    // SAFETY: the header says what C has to give.
    unsafe { p.as_ref() }.unwrap_or_else(|| c_gave("a null pointer", name))
}
pub fn c_borrow_mut<'a, T>(p: *mut T, name: [&str; 2]) -> &'a mut T {
    // SAFETY: the same.
    unsafe { p.as_mut() }.unwrap_or_else(|| c_gave("a null pointer", name))
}
pub fn c_items<'a, T>(start: *const T, count: usize, name: [&str; 2]) -> List<'a, T> {
    if start.is_null() && count > 0 { c_gave("a null pointer", name) }
    c_list(start, count)
}
pub fn c_text<'a>(start: *const u8, count: usize, name: [&str; 2]) -> Str<'a> {
    match std::str::from_utf8(c_items(start, count, name).0) {
        Ok(text) => Str(text),
        Err(_) => c_gave("bytes that aren't UTF-8", name),
    }
}
pub fn c_give<T>(x: T) -> *mut T { Box::into_raw(Box::new(x)) }
pub fn c_take<T>(p: *mut T, name: [&str; 2]) -> T {
    if p.is_null() { c_gave("a null pointer", name) }
    // SAFETY: it is from `c_give`, and the header says that C can't use it after this.
    *unsafe { Box::from_raw(p) }
}
pub fn c_free<T>(p: *mut T) {
    // SAFETY: the same.
    if !p.is_null() { drop(unsafe { Box::from_raw(p) }) }
}
