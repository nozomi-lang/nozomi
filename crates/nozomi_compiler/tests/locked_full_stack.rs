//! When the stack of a program is full, it may hold a lock that the message needs. It ends all the
//! same, and says why.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

mod runtime {
    include!("../src/runtime/large_stack.rs");

    mod crash {
        pub const FULL_STACK: &str = "the stack";
    }

    /// Hangs as `malloc` could, while this thread has the lock of `stderr`.
    fn stop(_: &str, _: &str, _: &str) -> ! {
        let _errors = std::io::stderr().lock();

        loop {
            std::thread::park();
        }
    }
}

fn fill(n: u64) -> u64 {
    std::hint::black_box(if n == 0 { 0 } else { fill(std::hint::black_box(n + 1)) + n })
}

/// What the other test starts, each time as a process of its own.
#[test]
fn child() {
    let Ok(way) = std::env::var("LOCKED_FULL_STACK") else { return };

    if way == "another" {
        std::thread::spawn(|| {
            let _errors = std::io::stderr().lock();
            std::thread::sleep(Duration::MAX);
        });
        std::thread::sleep(Duration::from_millis(100));
    }

    match way.as_str() {
        "rust" => runtime::on_rust_thread(|| _ = fill(1)),
        _ => runtime::on_own_thread(|| _ = fill(1)),
    }
}

#[test]
fn a_full_stack_ends_the_program_while_something_is_locked() {
    for way in ["own", "rust", "another"] {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child", "--nocapture"])
            .env("LOCKED_FULL_STACK", way)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();

        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(30) {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("{way}: it hangs");
            }

            std::thread::sleep(Duration::from_millis(50));
        }

        let out = child.wait_with_output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stderr), "error: the call stack is too deep\n", "{way}");
        assert_eq!(out.status.code(), Some(1), "{way}");
    }
}
