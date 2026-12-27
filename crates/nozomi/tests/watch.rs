//! `--watch`: `check`, `test` and `build` run again when a file changes.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

/// Long, for a computer that is busy.
const SOON: Duration = Duration::from_secs(60);
/// More than two looks at the files.
const A_WHILE: Duration = Duration::from_millis(700);

/// An empty folder.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("nozomi-watch-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn write(folder: &Path, file: &str, text: &str) {
    let path = folder.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A command that watches, stopped at the end of the test.
struct Watching {
    nozomi: Child,
    lines: Receiver<String>,
}

impl Watching {
    fn start(folder: &Path, args: &[&str]) -> Watching {
        let mut nozomi = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        nozomi.args(args).current_dir(folder).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut nozomi = nozomi.spawn().unwrap();
        let errors = BufReader::new(nozomi.stderr.take().unwrap());
        let (send, lines) = channel();
        std::thread::spawn(move || errors.lines().map_while(Result::ok).all(|line| send.send(line).is_ok()));
        Watching { nozomi, lines }
    }

    /// What the next run says, up to its last line, and whether that is `ok`.
    fn next(&self) -> (bool, String) {
        let mut said = String::new();

        loop {
            let line = self.lines.recv_timeout(SOON).expect("another run");

            if let Some((result, _)) = line.split_once(" s, waiting for a change") {
                return (result.starts_with("ok after "), said);
            }

            said += &(line + "\n");
        }
    }

    fn is_quiet(&self) -> bool {
        self.lines.recv_timeout(A_WHILE).is_err()
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        let _ = self.nozomi.kill();
        let _ = self.nozomi.wait();
    }
}

#[test]
fn checks_a_project_again_after_each_change() {
    let folder = folder("check").join("shop");
    write(&folder, "package.toml", "[package]\nname = \"shop\"\n\n[dependencies]\nprices = { path = \"../prices\" }\n");
    write(&folder, "../prices/package.toml", "[package]\nname = \"prices\"\n");
    write(&folder, "../prices/src/lib.nz", "let price (): i64 = 3\n");
    write(&folder, "../prices/src/lib.nzi", "val price: () -> i64\n");
    write(&folder, "src/main.nz", "mod Order\nuse Prices.price\n\nlet main () = print (Order.total + price)\n");
    write(&folder, "src/order.nz", "let total (): i64 = 1\n");

    let watching = Watching::start(&folder, &["check", "--watch"]);
    assert_eq!(watching.next(), (true, String::new()));

    write(&folder, "src/order.nz", "let total (): i64 = \"one\"\n");
    let (is_ok, said) = watching.next();
    assert!(!is_ok && said.contains("src/order.nz:1:21"), "{said}");

    write(&folder, "src/order.nz", "let total (): i64 = 12\n");
    assert_eq!(watching.next(), (true, String::new()));

    // A package in another folder.
    write(&folder, "../prices/src/lib.nz", "let price () = \"three\"\n");
    assert!(!watching.next().0);

    // Not a part of the program.
    write(&folder, "target/made.nz", "1");
    write(&folder, ".git/old.nz", "1");
    write(&folder, "notes.txt", "1");
    assert!(watching.is_quiet());
}

#[test]
fn a_file_without_a_project_is_watched_with_its_modules() {
    let folder = folder("file");
    write(&folder, "main.nz", "mod Order\n\nlet main () = print Order.total\n");

    let watching = Watching::start(&folder, &["check", "main.nz", "--watch", "--no-clear"]);
    assert!(!watching.next().0);

    write(&folder, "order.nz", "mod Price\n\nlet total (): i64 = Price.one\n");
    assert!(!watching.next().0);

    write(&folder, "order/price.nz", "let one (): i64 = 1\n");
    assert_eq!(watching.next(), (true, String::new()));

    // The folder of a file can have a lot of others in it.
    write(&folder, "other/main.nz", "1");
    assert!(watching.is_quiet());
}

#[test]
fn tests_run_again() {
    let folder = folder("test");
    write(&folder, "sums.nz", "#[test]\nlet adds () = assert \"a\".len == 2\n");

    let watching = Watching::start(&folder, &["test", "--watch"]);
    assert!(!watching.next().0);

    write(&folder, "sums.nz", "#[test]\nlet adds () = assert \"a\".len == 1 // fixed\n");
    assert_eq!(watching.next(), (true, String::new()));
}

#[test]
fn builds_again_and_what_it_makes_is_no_change() {
    let folder = folder("build");
    write(&folder, "main.nz", "print \"one\"\n");
    let says = || Command::new(folder.join("program")).output().unwrap().stdout;

    // It is there from an earlier build.
    write(&folder, "program", "");
    let watching = Watching::start(&folder, &["build", "--debug", "--watch", "main.nz", "-o", "program"]);
    assert_eq!(watching.next(), (true, String::new()));
    assert_eq!(says(), b"one\n");
    assert!(watching.is_quiet());

    write(&folder, "main.nz", "print \"three\"\n");
    assert_eq!(watching.next(), (true, String::new()));
    assert_eq!(says(), b"three\n");
}

#[test]
fn ends_when_there_is_nothing_to_watch() {
    let folder = folder("nothing");
    let says = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).current_dir(&folder).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        String::from_utf8_lossy(&out.stderr).into_owned()
    };

    assert!(says(&["check", "--watch"]).starts_with("error: there is no file to check"));
    assert!(says(&["test", "--no-clear"]).starts_with("error: `--no-clear` is for `--watch`"));
}
