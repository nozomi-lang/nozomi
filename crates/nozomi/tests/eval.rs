//! `nozomi eval`: an expression from the command line.

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn eval(args: &[&str]) -> Output {
    let mut nozomi = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    nozomi.arg("eval").args(args).output().unwrap()
}

fn prints(expression: &str, expected: &str) {
    let out = eval(&[expression]);
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{expression}: {errors}");
    assert_eq!(errors, "", "{expression}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "{expression}");
}

/// The first two lines of the message, and nothing on the standard output.
fn fails(expression: &str, expected: &str) -> String {
    let out = eval(&[expression]);
    let message = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!((out.status.code(), out.stdout.as_slice()), (Some(1), &b""[..]), "{expression}: {message}");
    assert_eq!(message.lines().take(2).collect::<Vec<_>>().join("\n"), expected, "{expression}");
    message
}

#[test]
fn prints_the_value() {
    prints("1 + 2 * 3", "7\n");
    prints("-5", "-5\n");
    prints("\"hello, world\".words.map .upper |> .join \"-\"", "HELLO,-WORLD\n");
    prints("if true then \"a\" else \"b\"", "a\n");
    prints("3 // a comment", "3\n");
}

#[test]
fn a_value_without_display_is_printed_as_in_code() {
    prints("[1, 2, 3].filter (_ > 1)", "[2, 3]\n");
    prints("(\"a\", 1, None)", "(\"a\", 1, None)\n");
    prints("struct P\n  x: u32\n\nP { x: 1 }", "P { x: 1 }\n");
}

#[test]
fn nothing_is_printed_without_a_value() {
    prints("print \"a\"", "a\n");
    prints("let y = 1", "");
    prints("", "");
    prints("for i in 0..2\n  print i", "0\n1\n");
}

#[test]
fn whole_numbers_are_i64() {
    prints("3.pow 4", "81\n");
    prints("3_000_000_000 * 2", "6000000000\n");
    prints("(1..4).map (fun x -> x * x) |> .sum", "14\n");
    // Not where something else says what they are.
    prints("let x: u8 = 200\nx +% 100", "44\n");
}

#[test]
fn several_lines_print_the_last_one() {
    prints("let x = 2\nx * x", "4\n");
    prints("use Nozomi.Json\nJson.parse \"[1]\" |> .is_ok", "true\n");
}

#[test]
fn a_program_that_the_interpreter_cant_run_is_built() {
    prints("use Nozomi.Time\n_ = await Time.sleep (millis 1)\n\"slept\"", "slept\n");
}

#[test]
fn mistakes_point_at_the_expression() {
    fails("1 +", "error[syntax]: expected an expression, found the end of the line\n --> <eval>:1:4");
    fails("1 + \"a\"", "error[type-mismatch]: expected a whole number, found `String`\n --> <eval>:1:5");
    let message =
        fails("4.0 * 2", "error[type-mismatch]: expected a number with a point, found a whole number\n --> <eval>:1:7");
    assert!(message.contains("1 + 4.0 * 2.0\n"), "{message}");
    fails("let x = 2\ny", "error[unknown-name]: `y` is not defined\n --> <eval>:2:1");
    fails("[1][3]", "error: index 3 is out of bounds for length 1\n --> <eval>:1:5");

    let message = fails(
        "use Nozomi.Fs\ntry Fs.read \"no such file\"",
        "error: no such file: No such file or directory (os error 2)",
    );
    assert_eq!(message.lines().count(), 1);

    // There is no file that `nozomi fix` could change.
    let message = fails("[1, 2].len()", "error[type-mismatch]: a `usize` can't be called\n --> <eval>:1:1");
    assert!(message.contains("1 + [1, 2].len\n") && !message.contains("nozomi fix"), "{message}");
}

#[test]
fn reads_the_standard_input() {
    let mut nozomi = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    let mut child = nozomi.args(["eval", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"let x = 2\n\nx + 1\n").unwrap();
    assert_eq!(child.wait_with_output().unwrap().stdout, b"3\n");
}

#[test]
fn takes_one_expression() {
    for args in [&[][..], &["1", "+", "2"]] {
        let out = eval(args);
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).starts_with("usage: nozomi eval"));
    }

    assert!(String::from_utf8_lossy(&eval(&["--help"]).stdout).contains("nozomi eval <expression>"));
}
