//! When Nozomi itself crashes, it says so and where to report it. It sends nothing. When nobody
//! reads its output any more, it ends without a word.

use crate::VERSION;
use nozomi_compiler::report::BUG_FORM;
use std::env::consts::{ARCH, OS};
use std::io::Write;
use std::panic::{set_hook, take_hook, PanicHookInfo};
use std::process::exit;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, PoisonError};

const WHAT: &str = "Nozomi itself crashed. This is not a mistake in your program.";
const SENT: &str = "Nothing was sent. What to write there, next to the program:";

/// One crash often leads to others.
static IS_SAID: AtomicBool = AtomicBool::new(false);
/// What the editor doesn't know yet.
static FOR_EDITOR: Mutex<Option<String>> = Mutex::new(None);

/// From now on, a crash looks like this.
pub fn explain() {
    #[cfg(unix)]
    full_stack::explain();
    let usual = take_hook();

    set_hook(Box::new(move |panic| {
        let what = panic.payload_as_str().unwrap_or("unknown");

        // `println!` can't go on then. A built program ends with 1 too.
        if let Some(why) = what.strip_prefix("failed printing to ") {
            if !why.ends_with("(os error 32)") {
                _ = writeln!(std::io::stderr(), "error: can't print to {why}");
            }

            exit(1)
        }

        if !IS_SAID.swap(true, SeqCst) {
            let text = text(panic, what);
            _ = writeln!(std::io::stderr(), "error: {text}");
            *FOR_EDITOR.lock().unwrap_or_else(PoisonError::into_inner) = Some(text);
        }

        // With the calls that led there.
        if std::env::var_os("RUST_BACKTRACE").is_some() {
            usual(panic);
        }
    }));
}

/// The first crash, if the editor wasn't told yet.
pub fn for_editor() -> Option<String> {
    FOR_EDITOR.lock().unwrap_or_else(PoisonError::into_inner).take()
}

fn text(panic: &PanicHookInfo, what: &str) -> String {
    let place = panic.location().map_or("unknown".into(), |at| at.to_string());
    let rustc = nozomi_compiler::toolchain::version().unwrap_or("no rustc".into());

    format!(
        "{WHAT}\nPlease report it at {BUG_FORM}\n{SENT}\n\n  command: {}\n  version: nozomi {VERSION}, {rustc}, {OS} {ARCH}\n  place:   {place}\n  \
         message: {}",
        command(),
        what.replace('\n', "\n           ")
    )
}

/// As a shell takes it.
fn command() -> String {
    let is_plain = |c: char| c.is_alphanumeric() || "-_./=:,+@%".contains(c);

    let words = std::env::args_os().skip(1).map(|word| {
        let word = word.to_string_lossy().into_owned();

        if !word.is_empty() && word.chars().all(is_plain) {
            word
        } else {
            format!("'{}'", word.replace('\'', r"'\''"))
        }
    });
    ["nozomi".to_string()].into_iter().chain(words).collect::<Vec<_>>().join(" ")
}

/// Rust's library says that a stack is full, and then stops the process with a signal. No panic
/// comes before that.
#[cfg(unix)]
mod full_stack {
    use super::{command, ARCH, BUG_FORM, IS_SAID, OS, SENT, VERSION, WHAT};
    use std::ffi::c_void;
    use std::sync::atomic::Ordering::SeqCst;
    use std::sync::OnceLock;

    const ABORTED: i32 = 6;
    const ERROR_OUTPUT: i32 = 2;

    /// Made before, as the signal may take no memory.
    static TEXT: OnceLock<String> = OnceLock::new();

    unsafe extern "C" {
        fn signal(number: i32, handler: usize) -> usize;
        fn write(file: i32, text: *const c_void, length: usize) -> isize;
    }

    pub fn explain() {
        let command = command();
        TEXT.get_or_init(|| {
            format!(
                "\nerror: {WHAT}\nPlease report it at {BUG_FORM}\n{SENT}\n\n  command: {command}\n  version: nozomi {VERSION}, {OS} {ARCH}\n  \
                 message: the lines above\n"
            )
        });
        // SAFETY: `on_abort` only does what a handler may do.
        unsafe { signal(ABORTED, on_abort as *const () as usize) };
    }

    /// The process ends when this returns.
    extern "C" fn on_abort(_: i32) {
        if IS_SAID.swap(true, SeqCst) {
            return;
        }

        if let Some(text) = TEXT.get() {
            // SAFETY: the text stays for ever.
            unsafe { write(ERROR_OUTPUT, text.as_ptr().cast(), text.len()) };
        }
    }
}

/// The tests need a crash, and only their builds have this.
pub fn on_request(place: &str) {
    #[cfg(debug_assertions)]
    if std::env::var_os("NOZOMI_CRASH").is_some_and(|asked| asked == place) {
        assert!(place != "stack" || deeper(1) == 0);
        panic!("a crash on request");
    }

    _ = place;
}

#[cfg(debug_assertions)]
#[allow(unconditional_recursion)]
fn deeper(depth: u64) -> u64 {
    std::hint::black_box(deeper(std::hint::black_box(depth + 1))) + depth
}
