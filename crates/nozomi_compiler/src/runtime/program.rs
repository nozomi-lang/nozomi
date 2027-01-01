// ---- What only a program has: its output, its end and its command line

struct Out {
    text: Vec<u8>,
    terminal: Option<bool>,
}
/// Shared by all threads, so that lines stay whole.
static OUT: Mutex<Out> = Mutex::new(Out { text: Vec::new(), terminal: None });
fn flush_out(o: &mut Out) {
    write_out(o, b"", b"");
}
/// Writes what waits, and then a text that is too large to copy it there first.
fn write_out(o: &mut Out, text: &[u8], line_end: &[u8]) {
    let mut parts = [&o.text, text, line_end].map(std::io::IoSlice::new);
    let ok = write_parts(&mut parts).and_then(|_| std::io::stdout().flush());
    o.text.clear();

    if ok.is_err() {
        std::process::exit(1);
    }
}
/// All of them with one call of the system, if it takes that much at once.
fn write_parts(mut parts: &mut [std::io::IoSlice]) -> std::io::Result<()> {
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
pub fn flush() {
    let o = &mut *OUT.lock().unwrap();

    // Tasks do this each time they have to wait, and all threads need the lock. A Rust crate
    // or a C library prints without telling us.
    if crate::HAS_OTHERS || !o.text.is_empty() {
        flush_out(o);
    }
}
pub fn line() -> String {
    super::string_with_capacity(64)
}
pub fn print(text: String) {
    print_text(&text)
}
pub fn print_text(text: &str) {
    add_out(text.as_bytes(), b"\n")
}
pub fn print_bytes(bytes: &[u8]) {
    add_out(bytes, b"")
}
fn add_out(text: &[u8], line_end: &[u8]) {
    // As much as a pipe holds. For a little more, a program would wait for the reader twice.
    const FULL: usize = 1 << 16;
    let o = &mut *OUT.lock().unwrap();
    let length = text.len() + line_end.len();

    // Another one as long would not fit, so this one goes out without a copy. What is kept goes out
    // before it if only the two together are too long.
    while o.text.len() + 2 * length > FULL {
        if length > FULL || o.text.len() + length <= FULL {
            return write_out(o, text, line_end);
        }

        flush_out(o);
    }

    o.text.extend_from_slice(text);
    o.text.extend_from_slice(line_end);

    if *o.terminal.get_or_insert_with(|| cfg!(miri) || std::io::IsTerminal::is_terminal(&std::io::stdout())) {
        flush_out(o);
    }
}
pub fn eprint(text: String) {
    flush();
    eprintln!("{}", &*text);
}
/// How many times `Test.check` was called, and what it says about its input.
static CHECKS: Mutex<(usize, std::string::String)> = Mutex::new((0, std::string::String::new()));
/// `nozomi test` asks for something with the argument after the number of the test.
pub fn test_given() -> String {
    let mut checks = CHECKS.lock().unwrap();
    checks.0 += 1;

    match std::env::args().nth(2) {
        Some(asked) if crate::HIDDEN_ARGUMENTS == 3 => format!("{} {asked}", checks.0 - 1).into(),
        _ => String::new(),
    }
}
pub fn test_note(line: Str<'_>) {
    let note = &mut CHECKS.lock().unwrap().1;
    if line.0.is_empty() {
        note.clear()
    } else {
        note.push_str(line.0)
    }
}
struct Record {
    at: std::string::String,
    value: std::string::String,
    changed: bool,
    conflict: bool,
}
static RECORDS: Mutex<Vec<Record>> = Mutex::new(Vec::new());
fn is_promoting() -> bool {
    crate::HIDDEN_ARGUMENTS == 3 && std::env::args().nth(2).is_some_and(|a| a.split(' ').any(|w| w == "promote"))
}
fn flush_records() {
    // Only `nozomi test` asks for them, so other programs don't get this function.
    if crate::HIDDEN_ARGUMENTS != 3 {
        return;
    }
    let Ok(mut records) = RECORDS.try_lock() else { return };
    if records.is_empty() {
        return;
    }
    let mut err = std::io::stderr();
    let _ = writeln!(err, "\u{1}records {}", records.len());
    for r in records.drain(..) {
        let flag = if r.conflict {
            'X'
        } else if r.changed {
            '!'
        } else {
            '='
        };
        let _ = write!(err, "{flag} {} {}\n{}{}", r.at.len(), r.value.len(), r.at, r.value);
    }
}
pub fn test_record(value: Str<'_>, expected: Str<'_>, at: &str) {
    if is_promoting() {
        let mut records = RECORDS.lock().unwrap();
        let changed = value.0 != expected.0;
        if let Some(existing) = records.iter_mut().find(|r| r.at == at) {
            if existing.value != value.0 {
                existing.conflict = true;
            }
            if changed {
                existing.changed = true;
            }
        } else {
            records.push(Record { at: at.to_string(), value: value.0.to_string(), changed, conflict: false });
        }
        return;
    }
    if value.0 == expected.0 {
        return;
    }
    if crate::HIDDEN_ARGUMENTS == 3 {
        flush();
        let _ = write!(
            std::io::stderr(),
            "\u{1}record-diff {} {} {}\n{}{}{}",
            at.len(),
            expected.0.len(),
            value.0.len(),
            at,
            expected.0,
            value.0
        );
        if let Ok(checks) = CHECKS.try_lock() {
            let _ = write!(std::io::stderr(), "{}", checks.1);
        }
        std::process::exit(1)
    }
    stop(&format!("the recorded output changed\n  expected: {:?}\n  got:      {:?}", expected.0, value.0), at, "")
}
fn tables() -> crash::Tables {
    crash::Tables { names: crate::NAMES, files: crate::FILES, calls: crate::CALLS, from_rust: crate::FROM_RUST }
}
/// `more` is what a Rust crate adds, before the calls.
fn stop(message: &str, at: &str, more: &str) -> ! {
    // When several threads trap at once, only the first reports it.
    static FIRST: Mutex<()> = Mutex::new(());
    let _first = FIRST.lock().unwrap();
    flush();

    let checks = CHECKS.try_lock();
    let note = checks.as_ref().map_or("", |checks| &checks.1);
    crash::show_error(message, at, more, note, &tables());
    drop(checks);
    flush_records();
    std::process::exit(1)
}
pub fn fail(e: &impl Show) -> ! {
    let mut s = String::new();
    e.display(&mut s);
    fail_with_causes(&&*s)
}
/// `{:#}` of an error of `anyhow` has the causes too.
pub fn fail_with_causes(e: &impl std::fmt::Display) -> ! {
    flush();
    eprintln!("error: {e:#}");
    flush_records();
    std::process::exit(1)
}
/// `Process.exit`. What is printed so far comes out first.
pub fn exit(code: u8) -> ! {
    flush();
    flush_records();
    std::process::exit(code.into())
}
pub fn test_exit(at: &str, code: u8) -> ! {
    stop(&format!("this ends the program with code {code}, before the test is over"), at, "")
}
pub fn start(main: impl FnOnce() + Send + 'static) {
    on_large_stack(|| {
        keep_blocks();

        if !cfg!(miri) {
            crash::show_panics(stop, tables);
        }

        main();
        flush();
        flush_records();
    })
}

// ---- the command line

/// For `Env.args`.
fn command_line() -> Vec<std::string::String> {
    std::env::args().skip(crate::HIDDEN_ARGUMENTS).collect()
}
/// A program without parameters does no more with its arguments, and is smaller
/// for it.
pub fn check_arguments() {
    crash::check_arguments()
}
pub struct Args {
    usage: std::string::String,
    positional: std::vec::IntoIter<std::string::String>,
    flags: Vec<(std::string::String, Option<std::string::String>)>,
}
impl Args {
    pub fn read<const HAS_FLAGS: bool>(texts: &arguments::Texts<'static>, flags: &[arguments::Flag]) -> Args {
        check_arguments();

        let mut arguments = std::env::args();
        let program = arguments.next().unwrap_or_default();
        let program = std::path::Path::new(&program).file_name().unwrap_or_default().to_string_lossy();
        let program = program.strip_suffix(".exe").unwrap_or(&program);

        let given = match arguments::read::<HAS_FLAGS>(program, texts, flags, arguments.collect()) {
            Ok(given) => given,
            Err(stop) if stop.is_help => {
                write_out(&mut OUT.lock().unwrap(), stop.text.as_bytes(), b"\n");
                std::process::exit(0)
            }
            Err(stop) => {
                eprintln!("{}", stop.text);
                std::process::exit(2)
            }
        };

        Args { usage: texts.usage(program), positional: given.positional.into_iter(), flags: given.flags }
    }
    fn stop(&self, message: &str) -> ! {
        if !message.is_empty() {
            eprintln!("{message}");
        }

        eprintln!("{}", self.usage);
        std::process::exit(2)
    }
    fn parse<T: FromArg>(&self, text: &str) -> T {
        T::from_arg(text).unwrap_or_else(|| self.stop(&format!("`{text}` is not {}", T::WHAT)))
    }
    pub fn positional<T: FromArg>(&mut self) -> T {
        match self.positional.next() {
            Some(x) => self.parse(&x),
            None => self.stop(""),
        }
    }
    /// Every argument that is left, for a `Vector` parameter.
    pub fn rest<T: FromArg>(&mut self) -> Vector<T> {
        let texts: Vec<_> = self.positional.by_ref().collect();
        texts.iter().map(|x| self.parse(x)).collect()
    }
    pub fn flag<T: FromArg>(&mut self, name: &str) -> Option<T> {
        let (_, v) = self.flags.iter().rev().find(|f| f.0 == name)?;
        Some(self.parse(v.as_deref().unwrap_or("true")))
    }
    pub fn required<T: FromArg>(&mut self, name: &str) -> T {
        self.flag(name).unwrap_or_else(|| self.stop(""))
    }
}
pub trait FromArg: Sized {
    const WHAT: &'static str;
    fn from_arg(s: &str) -> Option<Self>;
}
macro_rules! from_arg { ($what:literal: $($t:ty)*) => { $(impl FromArg for $t {
    const WHAT: &'static str = $what;
    fn from_arg(s: &str) -> Option<Self> { s.parse().ok() }
})* } }
from_arg!("a whole number": i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 usize isize);
from_arg!("a character": char);
from_arg!("a number": f32 f64);
from_arg!("`true` or `false`": bool);
impl FromArg for String {
    const WHAT: &'static str = "text";
    fn from_arg(s: &str) -> Option<Self> {
        Some(std::string::String::from(s).into())
    }
}

/// See `library.rs`. An error ends a program, so nothing has to catch it.
struct EndsHere;
fn with_panics(job: &(dyn Fn() + Sync), run: impl FnOnce(&(dyn Fn() + Sync))) {
    run(job)
}
