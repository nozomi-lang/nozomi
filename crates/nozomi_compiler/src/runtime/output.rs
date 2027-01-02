// What a program prints waits here until there is enough of it, or a terminal shows it.

use std::io::Write;
use std::sync::Mutex;

pub struct Out {
    pub text: Vec<u8>,
    terminal: Option<bool>,
}
/// Shared by all threads, so that lines stay whole.
pub static OUT: Mutex<Out> = Mutex::new(Out { text: Vec::new(), terminal: None });
pub fn flush_out(o: &mut Out) {
    write_out(o, b"", b"");
}
/// Writes what waits, and then a text that is too large to copy it there first. If nobody takes it,
/// the program ends.
pub fn write_out(o: &mut Out, text: &[u8], line_end: &[u8]) {
    if !is_written(o, text, line_end) {
        std::process::exit(1);
    }
}
/// The same, and says whether all of it went out.
pub fn is_written(o: &mut Out, text: &[u8], line_end: &[u8]) -> bool {
    let mut parts = [&o.text, text, line_end].map(std::io::IoSlice::new);
    let done = write_parts(&mut parts).and_then(|_| std::io::stdout().flush());
    o.text.clear();
    let Err(e) = done else { return true };

    // `| head -1` has all that it wants.
    if e.kind() != std::io::ErrorKind::BrokenPipe {
        _ = writeln!(std::io::stderr(), "error: cannot write the output: {e}");
    }

    false
}
/// All of them with one call of the system, if it takes that much at once.
pub fn write_parts(mut parts: &mut [std::io::IoSlice]) -> std::io::Result<()> {
    std::io::IoSlice::advance_slices(&mut parts, 0);

    while !parts.is_empty() {
        match std::io::stdout().write_vectored(parts) {
            Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
            Ok(count) => std::io::IoSlice::advance_slices(&mut parts, count),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }

    Ok(())
}
pub fn add_out(text: &[u8], is_line: bool) {
    // As much as a pipe holds. For a little more, a program would wait for the reader twice.
    const FULL: usize = 1 << 16;
    let o = &mut *OUT.lock().unwrap();
    let length = text.len() + is_line as usize;

    // Another one as long would not fit, so this one goes out without a copy. What is kept goes out
    // before it if only the two together are too long.
    while o.text.len() + 2 * length > FULL {
        if length > FULL || o.text.len() + length <= FULL {
            return write_out(o, text, if is_line { b"\n" } else { b"" });
        }

        flush_out(o);
    }

    o.text.extend_from_slice(text);

    // A copy of a text with one byte would be a call.
    if is_line {
        o.text.push(b'\n');
    }

    if *o.terminal.get_or_insert_with(|| cfg!(miri) || std::io::IsTerminal::is_terminal(&std::io::stdout())) {
        flush_out(o);
    }
}
