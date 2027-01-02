//! `nozomi repl`: lines from the standard input.

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn repl(input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_nozomi"))
        .arg("repl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn keeps_the_lines_that_worked() {
    let out = repl("let prices = [3.5, 2.0, 8.25]\nprices.sum\nlet twice (x: f64) = x * 2.0\nprices.map twice\n");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.stderr, b"");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "13.75\n[7.0, 4.0, 16.5]\n");
}

#[test]
fn a_wrong_line_changes_nothing() {
    let out = repl("let x = 2\nx + 1\npricse\nx + 1\n");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "3\n3\n");
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(errors.contains("unknown-name") && errors.contains("pricse"), "{errors}");
}

#[test]
fn a_value_printed_before_is_not_printed_again() {
    let out = repl("let x = 2\nx\nx + 1\n");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.stderr, b"");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "2\n3\n");
}

#[test]
fn print_runs_only_for_the_line_that_prints() {
    let out = repl("print \"a\"\nlet x = 1\nx + 1\n");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "a\n2\n");
}

#[test]
fn a_runtime_error_changes_nothing() {
    let out = repl("let y = [1]\ny[3]\ny\n");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "[1]\n");
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(errors.contains("out of bounds"), "{errors}");
}

#[test]
fn a_line_that_fails_changes_nothing() {
    let out = repl("let x = 1\nfail \"too late\"\nx + 1\n");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "2\n");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "error: too late\n");
}

/// The old engine would have changed a copy here, so it refused the line.
#[test]
fn a_line_keeps_a_mut_borrow() {
    let out = repl("let mut xs = [3, 1]\nlet first = &mut xs[0]\nfirst += 1\nxs\n");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "[4, 1]\n");
}
