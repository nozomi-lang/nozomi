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
    flush_out(&mut OUT.lock().unwrap());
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
    const FULL: usize = 1 << 16;
    let o = &mut *OUT.lock().unwrap();

    if o.text.len() + text.len() > FULL {
        return write_out(o, text, line_end);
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
pub fn log(text: String) {
    flush();
    eprintln!("[log] {}", &*text);
}
/// `more` is what a Rust crate adds, before the calls.
fn stop(message: &str, at: &str, more: &str) -> ! {
    // When several threads trap at once, only the first reports it.
    static FIRST: Mutex<()> = Mutex::new(());
    let _first = FIRST.lock().unwrap();
    flush();

    let place = if at.is_empty() { std::string::String::new() } else { format!("\n --> {at}") };
    // A panic here would call stop again while we hold FIRST.
    let _ = writeln!(std::io::stderr(), "error: {message}{place}{more}{}", calls::show(&calls::lines()));

    std::process::exit(1)
}
pub fn fail(e: &impl Show) -> ! {
    flush();
    let mut s = String::new();
    e.display(&mut s);
    eprintln!("error: {}", &*s);
    std::process::exit(1)
}
/// Run the program on a thread with a large stack, for deep recursion.
pub fn start(main: impl FnOnce() + Send + 'static) {
    let t = std::thread::Builder::new().name("main".into()).stack_size(1 << 30).spawn(move || {
        keep_blocks();

        if !cfg!(miri) {
            show_panics();
        }

        main();
        flush();
    });

    if t.expect("cannot start the program's thread").join().is_err() {
        std::process::exit(101);
    }
}

// ---- the command line

/// For `Env.args`.
fn command_line() -> Vec<std::string::String> { std::env::args().skip(crate::HIDDEN_ARGUMENTS).collect() }
/// A program without parameters does no more with its arguments, and is smaller
/// for it.
pub fn check_arguments() {
    if let Some(arg) = std::env::args_os().skip(1).find(|arg| arg.to_str().is_none()) {
        eprintln!("error: the argument {arg:?} isn't valid UTF-8");
        std::process::exit(2)
    }
}
pub struct Args {
    usage: &'static str,
    positional: std::vec::IntoIter<std::string::String>,
    flags: Vec<(std::string::String, Option<std::string::String>)>,
}
impl Args {
    pub fn read<const HAS_FLAGS: bool>(texts: &arguments::Texts<'static>, flags: &[arguments::Flag]) -> Args {
        check_arguments();

        let given = match arguments::read::<HAS_FLAGS>(texts, flags, std::env::args().skip(1).collect()) {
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

        Args { usage: texts.usage, positional: given.positional.into_iter(), flags: given.flags }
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
    fn from_arg(s: &str) -> Option<Self> { Some(std::string::String::from(s).into()) }
}

/// See `library.rs`. An error ends a program, so nothing has to catch it.
struct EndsHere;
fn with_panics(job: &(dyn Fn() + Sync), run: impl FnOnce(&(dyn Fn() + Sync))) { run(job) }
