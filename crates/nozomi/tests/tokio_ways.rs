//! A program with `tokio` looks after it on its own thread, or leaves that to Tokio's threads, as
//! `drives_tokio` in `rust.rs` says. Nobody may see a difference, so each program here is built
//! both ways.

use nozomi_compiler::disk::kept_for_test;
use std::fs;
#[cfg(unix)]
use std::io::{BufRead, BufReader};
#[cfg(unix)]
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Stdio;
use std::process::{Command, Output};

const PROGRAMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/rust-crates");
/// What `NOZOMI_TOKIO` is for each way.
const WAYS: [&str; 2] = ["here", "threads"];

/// Builds a program of a package with `args`, one of the two ways.
fn nozomi(package: &Path, way: &str, args: &[&str]) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    let out = command.arg("build").args(args).current_dir(package).env("NOZOMI_TOKIO", way).output().unwrap();
    assert!(out.status.success(), "{way} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// Does the Rust code of a program have Tokio on its own thread?
fn is_here(rust: &str) -> bool {
    let [here, threads] = ["new_current_thread()", "new_multi_thread()"].map(|name| rust.contains(name));
    assert!(here != threads);
    here
}

/// Builds a file of a package both ways, and looks that each one is what was asked for.
fn both(package: &Path, file: &str) -> [PathBuf; 2] {
    WAYS.map(|way| {
        assert_eq!(is_here(&nozomi(package, way, &["--rust", file])), way == "here", "{file}");
        let program = package.join("target").join(format!("{}-{way}", file.replace(['/', '.'], "-")));
        nozomi(package, way, &[file, "-o", program.to_str().unwrap()]);
        program
    })
}

fn printed(out: &Output) -> (String, String) {
    [&out.stdout, &out.stderr].map(|text| String::from_utf8_lossy(text).into_owned()).into()
}

fn package(name: &str, crates: &str) -> PathBuf {
    let folder = kept_for_test(name);
    fs::write(folder.join("package.toml"), format!("[package]\nname = \"ways\"\n\n[rust]\n{crates}")).unwrap();
    folder
}

#[test]
fn programs_do_the_same_both_ways() {
    let desk = Path::new(PROGRAMS).join("desk").canonicalize().unwrap();
    let crates = format!(
        "desk = {{ path = {desk:?} }}\nfutures = \"0.3\"\ntokio-util = \"0.7\"\n\
         tokio = {{ version = \"1\", features = [\"io-util\", \"net\", \"rt\", \"sync\", \"time\"] }}\n"
    );
    let package = package("tokio-ways", &crates);

    // From some lines on, two of them need threads.
    let programs = [
        ("one_thread", None),
        ("events", None),
        ("futures", Some("  // A stream that is dropped half way.")),
        ("race_keeps", Some("  // On a thread of the crate.")),
        ("select", None),
    ];

    for (name, end) in programs {
        let from = Path::new(PROGRAMS).join(name);
        let file = format!("{name}.nz");
        let mut source = fs::read_to_string(from.join("main.nz")).unwrap();
        let expected = fs::read_to_string(from.join("main.out")).unwrap();
        end.inspect(|end| source.truncate(source.find(end).unwrap()));
        fs::write(package.join(&file), source).unwrap();

        for program in both(&package, &file) {
            let out = Command::new(&program).output().unwrap();
            let (text, errors) = printed(&out);
            let is_right =
                if end.is_some() { !text.is_empty() && expected.starts_with(&text) } else { text == expected };
            assert!(is_right && errors.is_empty() && out.status.success(), "{program:?}: {text}{errors}");
        }
    }
}

const TOKIO: &str = "tokio = { version = \"1\", features = [\"net\", \"rt\", \"sync\", \"time\"] }\n";

/// Tasks that wait for both, while something ends the program.
const WAITS: &str = r#"use Rust.tokio.net.TcpListener
use Rust.tokio.sync.Notify
use Rust.tokio.time.sleep

let async nap () = await sleep (secs 60)

let async accept () =
  let listener = await TcpListener.bind "127.0.0.1:0" |> .unwrap
  _ = await listener.accept

let async our_accept () =
  let listener = Net.listen "127.0.0.1:0" |> .unwrap
  _ = await listener.accept

let async wait_forever () = await Notify.new.notified

let async say (text: &String) = print text

let async main () : Result<u8, String> =
  await Task.scope fun tasks ->
    tasks.spawn nap
    tasks.spawn accept
    tasks.spawn our_accept
    tasks.spawn wait_forever
"#;

#[test]
fn a_program_ends_the_same_both_ways() {
    let package = package("tokio-ways-ends", TOKIO);
    let ends = [
        ("exit", "    await sleep (millis 5)\n    print \"stops\"\n    Process.exit 7\n    Ok 0\n", 7, ""),
        (
            "fails",
            "    await sleep (millis 5)\n    print \"stops\"\n    Err \"it is over\"\n",
            1,
            "error: it is over\n",
        ),
        (
            "crash",
            "    await sleep (millis 5)\n    print \"stops\"\n    let all = [1u8, 2]\n    \
             tasks.spawn (say \"#{all[all.len]}\")\n    Ok 0\n",
            1,
            "error: index 2 is out of bounds",
        ),
    ];

    for (name, end, code, error) in ends {
        let file = format!("{name}.nz");
        fs::write(package.join(&file), format!("{WAITS}{end}")).unwrap();
        let [here, threads] = both(&package, &file).map(|program| {
            let out = Command::new(program).output().unwrap();
            (printed(&out), out.status.code())
        });
        assert_eq!(here, threads, "{name}");
        assert_eq!((here.0 .0.as_str(), here.1), ("stops\n", Some(code)), "{name}");
        assert!(here.0 .1.starts_with(error), "{name}: {}", here.0 .1);
    }
}

#[cfg(unix)]
unsafe extern "C" {
    /// Tests that a shell runs with `&` ignore Ctrl-C, and so would the programs they start.
    fn signal(number: i32, handler: usize) -> usize;
}

/// Sends a signal to a program after its first line.
#[cfg(unix)]
fn signalled(program: &Path, signal_name: &str) -> (Vec<String>, Option<i32>, Option<i32>) {
    let mut command = Command::new(program);
    // SAFETY: `signal` may be called there, and it only takes numbers.
    let command = unsafe { command.stdout(Stdio::piped()).pre_exec(|| Ok(_ = signal(2, 0))) };
    let mut child = command.spawn().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap);
    let mut lines: Vec<String> = out.by_ref().take(1).collect();
    assert!(Command::new("kill").args([signal_name, &child.id().to_string()]).status().unwrap().success());
    lines.extend(out);
    let status = child.wait().unwrap();
    (lines, status.code(), status.signal())
}

/// They come while the thread waits for nothing but these events.
#[test]
#[cfg(unix)]
fn signals_reach_a_program_both_ways() {
    let package = package("tokio-ways-signals", TOKIO);
    let asks = "    await sleep (millis 5)\n    _ = await join Process.asked_to_stop (say \"ready\")\n    \
                await sleep (millis 5)\n    print \"stops\"\n    Process.exit 0\n    Ok 0\n";
    let silent = "    print \"ready\"\n    Ok 0\n";

    for (name, end) in [("asks", asks), ("silent", silent)] {
        let file = format!("{name}.nz");
        fs::write(package.join(&file), format!("{WAITS}{end}")).unwrap();

        for program in both(&package, &file) {
            for (signal, number) in [("-TERM", 15), ("-INT", 2)] {
                let (lines, code, by) = signalled(&program, signal);
                let expected = match name {
                    "asks" => (vec!["ready", "stops"], Some(0), None),
                    _ => (vec!["ready"], None, Some(number)),
                };
                assert_eq!((lines.iter().map(String::as_str).collect(), code, by), expected, "{program:?} {signal}");
            }
        }
    }
}

/// Which way a program gets if nobody asks.
#[test]
fn tokio_has_threads_if_something_needs_them() {
    let desk = Path::new(PROGRAMS).join("desk").canonicalize().unwrap();
    let crates = format!("desk = {{ path = {desk:?} }}\n{TOKIO}");
    let plain = package("tokio-ways-plain", &crates);
    let no_net = package("tokio-ways-no-net", &crates.replace("\"net\", ", ""));
    let beside = package("tokio-ways-beside", &format!("{crates}tokio-util = \"0.7\"\n"));
    let sleeps = "use Rust.tokio.time.sleep\n\nlet async main () =\n  await sleep (millis 1)\n";
    let programs = [
        ("only-waits", &plain, sleeps, "", true),
        ("sends", &plain, "use Rust.tokio.sync.mpsc.unbounded_channel\n\nlet async main () =\n  let (send, _) = unbounded_channel\n  _ = send.send 1u8\n", "", true),
        ("no-sockets", &no_net, sleeps, "", false),
        ("other-crate", &beside, sleeps, "", false),
        ("gives-work", &plain, sleeps, "  _ = await Rust.tokio.spawn (sleep (millis 1))\n", false),
        ("own-runtime", &plain, sleeps, "  _ = Rust.tokio.runtime.Handle.current\n", false),
        ("par", &plain, sleeps, "  par for _ in 0..2u8\n    await sleep (millis 1)\n", false),
        ("thread", &plain, sleeps, "  _ = Rust.std.thread.spawn (fun () -> 1u8) |> .join\n", false),
        (
            "handler",
            &plain,
            sleeps,
            "  _ = Rust.desk.on_line [1] (fun line -> later line) |> .join\n\n\
             let async later (_: Rust.desk.Line) = await sleep (millis 1)\n",
            false,
        ),
    ];

    for (name, package, source, more, here) in programs {
        let file = format!("{name}.nz");
        fs::write(package.join(&file), format!("{source}{more}")).unwrap();
        assert_eq!(is_here(&nozomi(package, "", &["--rust", &file])), here, "{name}");
        assert!(!is_here(&nozomi(package, "threads", &["--rust", &file])), "{name}");
    }
}

/// A crate without Tokio. Some of its functions wait on the thread that calls them, and the others
/// give back something to wait for.
const WAITER: &str = r#"use std::future::Future;
use std::pin::{pin, Pin};
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

struct Thread(std::thread::Thread);
impl Wake for Thread {
    fn wake(self: Arc<Self>) { self.0.unpark() }
}

pub fn wait_for<F: Future>(work: F) -> F::Output {
    let waker = Waker::from(Arc::new(Thread(std::thread::current())));
    let mut work = pin!(work);
    loop {
        match work.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(done) => return done,
            Poll::Pending => std::thread::park(),
        }
    }
}
pub fn wait_for_made<T, F: Future<Output = T>>(make: impl Fn() -> F) -> u32 { wait_for(make()); 3 }

/// Each step of the loop waits.
pub struct Each<F>(std::vec::IntoIter<F>);
impl<F: Future> Iterator for Each<F> {
    type Item = F::Output;
    fn next(&mut self) -> Option<F::Output> { self.0.next().map(wait_for) }
}
pub fn each<F: Future>(all: Vec<F>) -> Each<F> { Each(all.into_iter()) }
pub fn wait_for_all<F: Future>(all: Vec<F>) -> usize { all.into_iter().map(wait_for).count() }

pub trait WaitHere: Future + Sized {
    fn wait_here(self) -> u32 { wait_for(self); 5 }
}
impl<F: Future> WaitHere for F {}

/// It keeps the work, and waits later.
pub struct Job<F>(F);
impl<F: Future> Job<F> {
    pub fn new(work: F) -> Job<F> { Job(work) }
    pub fn finish(self) -> u32 { wait_for(self.0); 6 }
}

pub struct Same<F>(Pin<Box<F>>);
impl<F: Future> Future for Same<F> {
    type Output = F::Output;
    fn poll(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<F::Output> { self.0.as_mut().poll(context) }
}
pub fn same<F: Future>(work: F) -> Same<F> { Same(Box::pin(work)) }
pub async fn later<F: Future>(work: F) -> F::Output { work.await }
pub fn add(a: u32, b: u32) -> u32 { a + b }
"#;

const WAITS_FOR: &str = r#"use Rust.futures.future.join_all
use Rust.tokio.time.sleep

let async nap (n: u32) : u32 =
  await sleep (millis (u64.from n))
  n

let async main () =
"#;

/// Whatever such a function is called. Nobody would look after Tokio while it waits.
#[test]
fn a_crate_can_wait_on_the_thread_of_the_program() {
    let package = package(
        "tokio-ways-waits",
        "futures = \"0.3\"\nwaiter = { path = \"waiter\" }\ntokio = { version = \"1\", features = [\"net\", \"time\"] }\n",
    );
    fs::create_dir_all(package.join("waiter/src")).unwrap();
    fs::write(
        package.join("waiter/Cargo.toml"),
        "[package]\nname = \"waiter\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(package.join("waiter/src/lib.rs"), WAITER).unwrap();

    let waits = [
        ("wait_for", "wait_for (sleep (millis 5))\n  print \"1\"", "1"),
        ("{same, wait_for}", "wait_for (same (sleep (millis 5)))\n  print \"1\"", "1"),
        ("wait_for_made", "wait_for_made (fun () -> sleep (millis 5)) |> print", "3"),
        ("wait_for_all", "wait_for_all [sleep (millis 5), sleep (millis 2)] |> print", "2"),
        ("each", "for _ in each [sleep (millis 5), sleep (millis 2)]\n    print \"1\"", "1\n1"),
        ("WaitHere", "sleep (millis 5) |> .wait_here |> print", "5"),
        ("Job", "Job.new (sleep (millis 5)) |> .finish |> print", "6"),
        ("wait_for", "wait_for (join_all [sleep (millis 1), sleep (millis 2)]) |> .len |> print", "2"),
    ];
    let gives = [
        ("{add, same}", "await same (sleep (millis 5))\n  print (add 1 2)", "3"),
        ("later", "print (await later (nap 5))", "5"),
        ("add", "print (await join_all [nap 1, nap 2]).len", "2"),
    ];
    let all = waits.iter().map(|w| (w, false)).chain(gives.iter().map(|g| (g, true)));

    for (number, ((names, work, prints), here)) in all.enumerate() {
        let file = format!("waits{number}.nz");
        let source = format!("use Rust.waiter.{names}\n{WAITS_FOR}  {work}\n");
        fs::write(package.join(&file), &source).unwrap();
        assert_eq!(is_here(&nozomi(&package, "", &["--rust", &file])), here, "{work}");
        let program = package.join(format!("target/waits{number}"));
        nozomi(&package, "", &[&file, "-o", program.to_str().unwrap()]);
        let out = Command::new(program).output().unwrap();
        assert_eq!(printed(&out), (format!("{prints}\n"), String::new()), "{work}");
    }
}
