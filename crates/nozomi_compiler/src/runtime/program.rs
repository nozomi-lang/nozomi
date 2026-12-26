// ---- What only a program has: its output, its end and its command line

struct Out {
    text: std::string::String,
    terminal: Option<bool>,
}
/// Shared by all threads, so that lines stay whole.
static OUT: Mutex<Out> = Mutex::new(Out { text: std::string::String::new(), terminal: None });
fn flush_out(o: &mut Out) {
    write_out(&o.text);
    o.text.clear();
}
fn write_out(text: &str) {
    let ok = std::io::stdout().write_all(text.as_bytes()).and_then(|_| std::io::stdout().flush());

    if ok.is_err() {
        std::process::exit(1);
    }
}
pub fn flush() {
    flush_out(&mut OUT.lock().unwrap());
}
pub fn line() -> String {
    super::string_with_capacity(64)
}
pub fn print(text: String) {
    let o = &mut *OUT.lock().unwrap();
    let long = text.len() > 1 << 16;

    // A long text needs no copy.
    if long {
        flush_out(o);
        write_out(&text);
    } else {
        o.text.push_str(&text);
    }

    o.text.push('\n');

    if long || o.text.len() > 1 << 16 || *o.terminal.get_or_insert_with(|| cfg!(miri) || std::io::IsTerminal::is_terminal(&std::io::stdout())) {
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

static GIVEN: std::sync::OnceLock<Vec<std::string::String>> = std::sync::OnceLock::new();
/// For `Env.args`.
fn command_line() -> Vec<std::string::String> { GIVEN.get().cloned().unwrap_or_default() }
pub struct Args {
    spec: &'static [arguments::Parameter<'static>],
    positional: std::vec::IntoIter<std::string::String>,
    flags: Vec<(std::string::String, Option<std::string::String>)>,
}
impl Args {
    pub fn read(spec: &'static [arguments::Parameter<'static>]) -> Args {
        let all: Result<Vec<_>, _> = std::env::args_os().skip(1).map(|arg| arg.into_string()).collect();
        let all = all.unwrap_or_else(|arg| {
            eprintln!("error: the argument {arg:?} isn't valid UTF-8");
            std::process::exit(2)
        });
        _ = GIVEN.set(all.clone());

        let given = match arguments::read(spec, if spec.is_empty() { vec![] } else { all }) {
            Ok(given) => given,
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(2)
            }
        };

        Args { spec, positional: given.positional.into_iter(), flags: given.flags }
    }
    fn stop(&self, message: &str) -> ! {
        if !message.is_empty() {
            eprintln!("{message}");
        }

        eprintln!("{}", arguments::usage(self.spec));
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
