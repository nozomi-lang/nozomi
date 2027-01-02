//! When Nozomi itself crashes, it says so and where to report it. It ends without a word when
//! nobody reads its output any more.

use nozomi_compiler::disk::for_test;
use std::process::{Command, Output};

const LINK: &str = "https://github.com/nozomi-lang/nozomi/issues/new/choose";

/// Builds for tests crash on request.
fn crashed(how: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nozomi")).args(args).env("NOZOMI_CRASH", how).output().unwrap()
}

#[test]
fn a_crash_says_what_it_is_and_where_to_report_it() {
    let out = crashed("panic", &["check", "my file.nz"]);
    let said = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(101), "{said}");
    assert!(said.starts_with("error: Nozomi itself crashed. This is not a mistake in your program.\n"), "{said}");

    let version = format!("nozomi {}", env!("CARGO_PKG_VERSION"));
    let all = [LINK, "Nothing was sent", &version, "rustc 1.", "nozomi check 'my file.nz'", "crash.rs:", "on request"];

    for part in all {
        assert!(said.contains(part), "`{part}` is missing:\n{said}");
    }

    assert!(!said.contains("RUST_BACKTRACE"), "{said}");
}

#[cfg(unix)]
#[test]
fn a_full_stack_is_a_crash_too() {
    let out = crashed("stack", &["check", "a.nz"]);
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(!out.status.success());

    for part in ["Nozomi itself crashed", LINK, "nozomi check a.nz"] {
        assert!(said.contains(part), "`{part}` is missing:\n{said}");
    }
}

/// As in `nozomi … | head -1`.
#[cfg(unix)]
#[test]
fn nobody_reads_the_output() {
    let folder = for_test("nobody_reads");
    let mistakes: String = (0..900).map(|i| format!("let x{i}: i64 = \"a\"\n")).collect();
    std::fs::write(folder.join("mistakes.nz"), mistakes).unwrap();
    std::fs::write(folder.join("long.nz"), "for i in 0i64..100000\n  print i\n\nFs.write \"end\" \"\"\n").unwrap();

    std::fs::write(folder.join("loop.nz"), "for i in 0i64..100000\n  print i\n").unwrap();

    for args in [&["check", "--json", "mistakes.nz"][..], &["--help"], &["run", "long.nz"], &["run", "loop.nz"]] {
        // Closed before Nozomi starts, or a quick one is through before anybody is gone.
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);

        let mut nozomi = Command::new(env!("CARGO_BIN_EXE_nozomi"));
        let out = nozomi.args(args).current_dir(&folder).stdout(writer).output().unwrap();
        let said = String::from_utf8(out.stderr).unwrap();
        assert_eq!((out.status.code(), &*said), (Some(1), ""), "{args:?}");
    }

    // A built program stops there too.
    assert!(!folder.join("end").exists());
}
