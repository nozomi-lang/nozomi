//! What the command says when there is no Rust. Nothing here uses the network:
//! `PATH` has a `curl` that fails. The downloads themselves are tested in
//! `toolchain/tests.rs` of the compiler.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

const LOOP: &str = "\
let main () =
  let found: Atomic<u32> = Atomic.new 0
  let limit: u32 = 3
  par for n in 0..limit
    _ = found.fetch_add n .Relaxed
  print \"done\"
";

/// A computer without Rust.
struct Place(PathBuf);

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn script(file: PathBuf, text: &str) {
    fs::write(&file, format!("#!/bin/sh\n{text}\n")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
}

impl Place {
    fn new(name: &str) -> Place {
        let root = std::env::temp_dir().join(format!("nozomi-no-rust-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).unwrap();

        for tool in ["cc", "tar", "xz"] {
            script(root.join("bin").join(tool), "");
        }

        script(root.join("bin/curl"), "exit 6");
        fs::write(root.join("loop.nz"), LOOP).unwrap();
        Place(root)
    }

    fn nozomi(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        command.args(args).current_dir(&self.0);
        command.env("PATH", self.0.join("bin")).env("HOME", self.0.join("home"));
        command.env_remove("XDG_DATA_HOME").env_remove("CI").env("NO_COLOR", "1").stdin(Stdio::null());
        command
    }

    /// Its exit code, its output and its error output.
    fn run(&self, args: &[&str]) -> (Option<i32>, String, String) {
        let out = self.nozomi(args).output().unwrap();
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
        (out.status.code(), text(out.stdout), text(out.stderr))
    }

    /// The same for a person who types this. The error output has what they
    /// typed in it.
    fn typed(&self, command: &mut Command, answers: &str) -> (Option<i32>, String, String) {
        let (mut person, terminal) = terminal();
        command.stdin(terminal.try_clone().unwrap()).stderr(terminal).stdout(Stdio::piped());
        let mut child = command.spawn().unwrap();
        // The child has the only ones left, so reading ends with it.
        command.stdin(Stdio::null()).stderr(Stdio::null());
        person.write_all(answers.as_bytes()).unwrap();
        let mut said = Vec::new();
        // Linux ends it with an error.
        let _ = person.read_to_end(&mut said);
        let mut out = String::new();
        child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
        (child.wait().unwrap().code(), out, String::from_utf8(said).unwrap().replace("\r\n", "\n"))
    }

    fn installed(&self) -> bool {
        self.0.join("home/.local/share/nozomi").exists()
    }
}

/// Both ends of a new terminal: the person's, and the program's.
fn terminal() -> (File, File) {
    extern "C" {
        fn posix_openpt(flags: i32) -> i32;
        fn grantpt(file: i32) -> i32;
        fn unlockpt(file: i32) -> i32;
        fn ptsname(file: i32) -> *const std::ffi::c_char;
    }
    // `ptsname` gives the same memory to every thread.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    const READ_AND_WRITE: i32 = 2;

    // SAFETY: the file is open until `File` closes it, and the name is copied
    // before another thread can ask for one.
    let (person, name) = unsafe {
        let file = posix_openpt(READ_AND_WRITE);
        assert!(file >= 0 && grantpt(file) == 0 && unlockpt(file) == 0, "{}", std::io::Error::last_os_error());
        (File::from_raw_fd(file), std::ffi::CStr::from_ptr(ptsname(file)).to_str().unwrap().to_string())
    };

    // `try_clone` makes one that the programs of other tests don't get, which
    // would keep it open.
    let person = person.try_clone().unwrap();
    (person, File::options().read(true).write(true).open(name).unwrap())
}

const PROBLEM: &str = "building needs the Rust compiler, which isn't installed: `nozomi toolchain install` downloads";

#[test]
fn a_script_gets_an_error_with_the_command() {
    let place = Place::new("script");

    for command in ["build", "run"] {
        let (code, out, err) = place.run(&[command, "loop.nz"]);
        assert_eq!((code, out.as_str()), (Some(1), ""));
        assert!(err.starts_with(&format!("error: {PROBLEM} Rust for Nozomi only (")), "{err}");
        assert_eq!(err.lines().count(), 1, "{err}");
    }

    assert!(!place.installed());
}

/// Without Rust, everything that doesn't need it works.
#[test]
fn the_rest_works_without_rust() {
    let place = Place::new("rest");
    fs::write(place.0.join("hello.nz"), "let main () = print \"hello\"\n").unwrap();
    assert_eq!(place.run(&["run", "hello.nz"]), (Some(0), "hello\n".into(), "".into()));
    assert_eq!(place.run(&["check", "loop.nz"]).0, Some(0));
    assert_eq!(place.run(&["build", "--rust", "loop.nz"]).0, Some(0));
}

#[test]
fn a_person_can_say_no() {
    let place = Place::new("no");
    let question = "Building needs the Rust compiler, which isn't installed.\nDownload Rust ";

    for (answers, asked) in [("n\n", 1), ("hm\nno\n", 2), ("\u{4}", 1)] {
        let (code, out, said) = place.typed(&mut place.nozomi(&["run", "loop.nz"]), answers);
        assert_eq!((code, out.as_str()), (Some(1), ""), "{said}");
        assert_eq!(said.matches(question).count(), asked, "{said}");
        assert!(said.contains(&format!("error: {PROBLEM}")), "{said}");
    }

    assert!(!place.installed());
}

#[test]
fn a_yes_starts_the_download() {
    let place = Place::new("yes");

    for answer in ["\n", "y\n"] {
        let (code, out, said) = place.typed(&mut place.nozomi(&["build", "loop.nz"]), answer);
        assert_eq!((code, out.as_str()), (Some(1), ""), "{said}");
        assert!(said.contains("[Y/n] ") && said.contains("downloading Rust "), "{said}");
        assert!(said
            .ends_with("error: cannot reach the server: is there a network? If it needs a proxy, set `https_proxy`\n"));
    }

    assert!(!place.installed());
}

#[test]
fn nothing_asks_where_nobody_may_answer() {
    let place = Place::new("ci");
    let (code, _, said) = place.typed(place.nozomi(&["build", "loop.nz"]).env("CI", "true"), "y\n");
    assert!(code == Some(1) && said.contains(PROBLEM) && !said.contains("[Y/n]"), "{said}");
    // Only commands that build something ask.
    fs::write(place.0.join("crate.nz"), "use Rust.std.thread.spawn\n\nlet main () = print \"x\"\n").unwrap();
    let (code, _, said) = place.typed(&mut place.nozomi(&["check", "crate.nz"]), "y\n");
    assert!(code == Some(1) && !said.contains("[Y/n]"), "{said}");
    assert!(said.contains("error[rust-crate]: Rust crates need the Rust compiler, which isn't installed: "), "{said}");
    assert!(said.contains("crate.nz:1:"), "{said}");
    let (_, _, said) = place.typed(&mut place.nozomi(&["run", "crate.nz"]), "n\n");
    assert_eq!(said.matches("[Y/n]").count(), 1, "{said}");
}

#[test]
fn ctrl_c_cleans_up() {
    let place = Place::new("ctrl-c");
    // The terminal sends it to both.
    script(place.0.join("bin/curl"), "kill -INT $PPID\nkill -INT $$");
    let (code, _, err) = place.run(&["toolchain", "install"]);
    assert_eq!(code, Some(1));
    assert!(err.ends_with("\nerror: stopped, and nothing was installed\n"), "{err}");
    assert!(!place.installed());
}

#[test]
fn a_changed_download_is_refused() {
    let place = Place::new("changed");
    let write = "while [ \"$1\" != --output ]; do shift; done\necho 'something else' > \"$2\"";
    script(place.0.join("bin/curl"), write);
    let (code, out, err) = place.run(&["toolchain", "install"]);
    assert_eq!((code, out.as_str()), (Some(1), ""));
    assert!(err.contains("isn't the file that Nozomi knows, so nothing was installed"), "{err}");
    assert!(!place.installed());
}

/// The one of Nozomi builds what the old one on `PATH` can't, and the program
/// runs.
#[test]
fn it_builds_with_its_own_rust() {
    let place = Place::new("own");
    let sysroot = Command::new("rustc").args(["--print", "sysroot"]).output().unwrap().stdout;
    let real = Path::new(String::from_utf8(sysroot).unwrap().trim()).join("bin/rustc");
    script(place.0.join("bin/rustc"), "echo 'rustc 1.70.0 (old)'");
    let version = place.run(&["toolchain"]).1;
    assert!(version.contains("needs `rustc` 1.85 or newer, and this one is 1.70.0\n"), "{version}");
    let number = version.split("downloads Rust ").nth(1).unwrap().split(' ').next().unwrap();
    let own = place.0.join("home/.local/share/nozomi").join(format!("rust-{number}/bin"));
    fs::create_dir_all(&own).unwrap();
    script(own.join("rustc"), &format!("exec '{}' \"$@\"", real.display()));
    fs::remove_file(place.0.join("bin/cc")).unwrap();
    let path = std::env::join_paths([place.0.join("bin"), "/usr/bin".into(), "/bin".into()]).unwrap();
    let built = place.nozomi(&["build", "loop.nz"]).env("PATH", path).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    assert_eq!(Command::new(place.0.join("loop")).output().unwrap().stdout, b"done\n");

    let (code, out, _) = place.run(&["toolchain", "remove"]);
    assert_eq!((code, out), (Some(0), format!("removed {}\n", own.parent().unwrap().display())));
    assert!(!place.installed());
    let nothing = "there is nothing to remove: Nozomi has no Rust of its own\n";
    assert_eq!(place.run(&["toolchain", "remove"]), (Some(0), nothing.into(), "".into()));
}
