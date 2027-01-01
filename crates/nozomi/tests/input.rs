//! What programs read and write, interpreted and built.

use nozomi_compiler::disk::for_test;
use std::io::Write;
use std::process::{Command, Stdio};

const READS: &str = "\
let main () =
  let Some first = Io.read_line else return
  let rest = Io.read_all
  print \"#{first} #{rest.lines:?} #{Io.read_line:?}\"
";

const READS_ALL: &str = "\
let main () =
  while true
    let Some line = Io.read_line else break
    print \"#{line:?}\"
";

/// The bytes in the middle aren't UTF-8.
const WRITES: &str = "\
let main () =
  print \"one\"
  Io.write_bytes [255, 0, 195]
  Io.write_bytes [169, 10]
  print \"two\"
";

/// It with `nozomi run`, and built.
fn both(name: &str, program: &str) -> [Command; 2] {
    let folder = for_test(name);
    let (source, built) = (folder.join("main.nz"), folder.join("main"));
    std::fs::write(&source, program).unwrap();
    let mut build = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    assert!(build.arg("build").arg(&source).arg("-o").arg(&built).status().unwrap().success());
    let mut run = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    run.arg("run").arg(&source);
    [run, Command::new(&built)]
}

#[test]
fn reads_a_line_and_then_the_rest() {
    for mut program in both("reads", READS) {
        let mut child = program.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(b"one\ntwo\n\nthree").unwrap();
        let out = child.wait_with_output().unwrap().stdout;
        assert_eq!(String::from_utf8_lossy(&out), "one [\"two\", \"\", \"three\"] None\n");
    }
}

/// As for `lines`, only one `\r` belongs to the end, and only before a `\n`.
#[test]
fn a_line_keeps_a_carriage_return_that_ends_nothing() {
    for mut program in both("returns", READS_ALL) {
        let mut child = program.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(b"a\r\r\nb\r\n\n\r\nc\r").unwrap();
        let out = child.wait_with_output().unwrap().stdout;
        assert_eq!(String::from_utf8_lossy(&out), "\"a\\r\"\n\"b\"\n\"\"\n\"\"\n\"c\\r\"\n");
    }
}

#[test]
fn writes_bytes_that_are_no_text() {
    for mut program in both("writes", WRITES) {
        assert_eq!(program.output().unwrap().stdout, b"one\n\xff\0\xc3\xa9\ntwo\n");
    }
}
