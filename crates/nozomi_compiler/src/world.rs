//! What is around a program that `nozomi run` runs, and how it ends.

use crate::ast::Span;
use std::io::{Cursor, IsTerminal};

const SHOWN_CALLS: usize = 8;

#[derive(Debug, Clone)]
pub struct RtError {
    pub msg: String,
    pub span: Span,
    /// The functions of the program that it is in, the innermost first, and
    /// where each was called. The number counts equal ones in a row.
    pub calls: Vec<(String, Span, usize)>,
    /// How many are left out of `calls`.
    pub more_calls: usize,
    /// Is it the fault of the call that led into the library?
    pub(crate) of_call: bool,
    /// It is no error: `Process.exit` ends the program with this code.
    pub(crate) exit: Option<u8>,
}

impl RtError {
    pub fn new(span: &Span, msg: impl Into<String>) -> RtError {
        RtError { msg: msg.into(), span: span.clone(), calls: Vec::new(), more_calls: 0, of_call: false, exit: None }
    }
    /// The program ends here with this code.
    pub fn exit(span: &Span, code: u8) -> RtError {
        RtError { exit: Some(code), ..RtError::new(span, "") }
    }
    pub fn exit_code(&self) -> Option<u8> {
        self.exit
    }
    /// The rest of a test has to run, so the test can't end the program.
    pub fn in_test(self) -> RtError {
        let Some(code) = self.exit else { return self };
        let msg = format!("this ends the program with code {code}, before the test is over");
        RtError { msg, exit: None, ..self }
    }
    /// It is the fault of whoever called the library.
    pub fn of_call(self) -> RtError {
        RtError { of_call: true, ..self }
    }

    /// Nothing calls `main`.
    pub fn leave_out_main(&mut self) {
        match self.more_calls {
            0 => _ = self.calls.pop(),
            _ => self.more_calls -= 1,
        }
    }

    /// It went through this call. Only calls in the program are shown. Of those of the library's
    /// functions, it is the one that led to an error there.
    pub fn add_call(
        &mut self,
        name: Option<String>,
        span: &Span,
        of_library: bool,
        is_library: impl Fn(&Span) -> bool,
    ) {
        if is_library(span) {
            return;
        }

        if of_library && self.of_call {
            (self.span, self.of_call) = (span.clone(), false);
            return;
        }

        let is_first = self.calls.is_empty() && self.more_calls == 0;
        let Some(name) = name.filter(|_| !of_library || is_first && is_library(&self.span)) else { return };
        let is_full = self.calls.len() == SHOWN_CALLS;

        match self.calls.last_mut() {
            Some((last, at, count)) if self.more_calls == 0 && *last == name && at == span => *count += 1,
            _ if is_full => self.more_calls += 1,
            _ => self.calls.push((name, span.clone(), 1)),
        }
    }
}

pub const PAST_ITS_TYPE: &str = "this range ends past the largest value of its type: only a `for` loop can go that far";

pub fn too_deep(calls: usize) -> String {
    let limit = match (calls / 1000, calls % 1000) {
        (0, calls) => calls.to_string(),
        (thousands, calls) => format!("{thousands},{calls:03}"),
    };
    format!("the call stack is too deep (more than {limit} nested calls)")
}

/// The same, if the calls took all of the stack before that.
pub fn stack_is_full(calls: usize) -> String {
    format!("the call stack is too deep ({calls} nested calls)")
}

pub enum Output {
    Stdout,
    Capture(String),
    /// Whoever wants each text as it comes.
    Live(Box<dyn FnMut(Stream, &str) + Send>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stream {
    Out,
    Errors,
}

/// What is around a program that the interpreter runs.
pub struct World {
    /// What the program calls itself when it shows its usage.
    pub program: String,
    /// The command line.
    pub args: Vec<String>,
    pub out: Output,
    /// How many bytes for `Output::Stdout` wait until they go out together. A person at a terminal
    /// sees each `print` at once, as from a built program.
    pub kept_bytes: usize,
    /// What the program reads, if that isn't the input of this process.
    pub input: Option<Cursor<String>>,
    /// Nanoseconds since any moment, for `Time.now`.
    pub clock: fn() -> i64,
    /// Milliseconds since 1970, for `Time.unix_millis`.
    pub unix_millis: fn() -> i64,
    /// Are there files, other programs and an environment?
    pub has_system: bool,
    /// How many calls can be inside each other.
    pub max_calls: usize,
    /// How much of the stack they can take, with `USUAL_COST` for a small one.
    pub max_nested: usize,
    /// How many bytes of it they can take. A web page can't tell, and has only the other two.
    pub max_stack: usize,
}

/// The stack of a thread that runs a program.
pub const STACK: usize = 1 << 30;
/// What is left of it for the last call, and to free what the program had.
const SPARE_STACK: usize = 1 << 26;
const MAX_CALLS: usize = 100_000;
/// How much of the stack a small function that calls itself takes for each call. See
/// `World::max_nested`.
pub const USUAL_COST: usize = 5;

impl World {
    /// This process, as `nozomi run` has it.
    pub fn new(args: Vec<String>, out: Output) -> World {
        World {
            program: "main".into(),
            args,
            kept_bytes: if std::io::stdout().is_terminal() { 0 } else { 8192 },
            out,
            input: None,
            clock: nanos_since_start,
            unix_millis: unix_millis,
            has_system: true,
            max_calls: MAX_CALLS,
            max_nested: usize::MAX,
            max_stack: STACK - SPARE_STACK,
        }
    }
}

/// An address in the part of the stack that is in use now.
#[inline(always)]
pub fn stack_place() -> usize {
    let here = 0_u8;
    std::ptr::from_ref(&here).addr()
}

/// Prints for a program, and gives whether all of it went out. If not, it says why, as
/// `runtime/output.rs` does in a built one.
pub(crate) fn is_printed(text: &[u8]) -> bool {
    use std::io::Write;
    let mut stdout = std::io::stdout().lock();
    let Err(e) = stdout.write_all(text).and_then(|_| stdout.flush()) else { return true };

    if e.kind() != std::io::ErrorKind::BrokenPipe {
        _ = writeln!(std::io::stderr(), "error: cannot write the output: {e}");
    }

    false
}

/// What `Time.now` counts, from the first time it is asked.
pub fn nanos_since_start() -> i64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as i64
}

/// Below zero for a clock that is before 1970.
pub fn unix_millis() -> i64 {
    match std::time::UNIX_EPOCH.elapsed() {
        Ok(time) => time.as_millis() as i64,
        Err(before) => -(before.duration().as_millis() as i64),
    }
}

/// 32 bits nobody can predict, for seeding `Random`. Where Rust has no random
/// numbers, such as in a browser, they come from the clock.
pub fn entropy(clock: i64) -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_i64(clock);
    hasher.finish() as u32
}
