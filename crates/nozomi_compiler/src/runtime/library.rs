// ---- What a crate for Rust code has instead of `program.rs`: an error is a
// panic, and all else is up to the program that uses it.

pub fn flush() {
    _ = std::io::stdout().flush();
}
pub fn line() -> String {
    super::string_with_capacity(64)
}
pub fn print(text: String) {
    print_text(&text)
}
pub fn print_text(text: &str) {
    println!("{text}")
}
pub fn print_bytes(bytes: &[u8]) {
    _ = std::io::stdout().write_all(bytes);
}
pub fn exit(code: u8) -> ! {
    std::process::exit(code.into())
}
pub fn eprint(text: String) {
    eprintln!("{}", &*text)
}
pub fn log(text: String) {
    eprintln!("[log] {}", &*text)
}

fn stop(message: &str, at: &str, more: &str) -> ! {
    let place = if at.is_empty() { std::string::String::new() } else { format!("\n --> {at}") };
    panic!("{message}{place}{more}")
}

pub fn message(e: Error) -> std::string::String {
    rust_text(e.0)
}

/// `Test.check` in a crate: nobody asks, and a panic has no place for its input.
pub fn test_given() -> String {
    String::new()
}
pub fn test_note(_: Str<'_>) {}
pub fn test_record(value: Str<'_>, expected: Str<'_>, at: &str) {
    if value.0 != expected.0 {
        stop(&format!("the recorded output changed\n  expected: {:?}\n  got:      {:?}", expected.0, value.0), at, "")
    }
}

/// For `Env.args`.
fn command_line() -> Vec<std::string::String> {
    std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect()
}

/// Its threads can end, so they keep no memory.
fn keep_blocks() {}

/// The threads of a `par for` stay, so a panic doesn't end one. It goes on in the
/// thread that waits for all of them: `run` returns when they are done.
fn with_panics(job: &(dyn Fn() + Sync), run: impl FnOnce(&(dyn Fn() + Sync))) {
    use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
    let first = Mutex::new(None);

    run(&|| {
        // What the panic left behind is only seen by who catches it again.
        if let Err(panic) = catch_unwind(AssertUnwindSafe(job)) {
            first.lock().unwrap().get_or_insert(panic);
        }
    });

    if let Some(panic) = first.into_inner().unwrap() {
        resume_unwind(panic)
    }
}

/// Tasks borrow from each other, so a panic can't leave them one by one: with it, the
/// process ends.
struct EndsHere;
impl Drop for EndsHere {
    fn drop(&mut self) {
        eprintln!("error: this can't be caught, because it happened while tasks were running");
        std::process::abort()
    }
}
