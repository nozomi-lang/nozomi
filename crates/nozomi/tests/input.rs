//! Programs that read their input, interpreted and built.

use std::io::Write;
use std::process::{Command, Stdio};

const PROGRAM: &str = "\
let main () =
  let Some first = Io.read_line else return
  let rest = Io.read_all
  print \"#{first} #{rest.lines:?} #{Io.read_line:?}\"
";

#[test]
fn reads_a_line_and_then_the_rest() {
    let folder = std::env::temp_dir().join(format!("nozomi-input-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (source, built) = (folder.join("main.nz"), folder.join("main"));
    std::fs::write(&source, PROGRAM).unwrap();
    let mut build = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    assert!(build.arg("build").arg(&source).arg("-o").arg(&built).status().unwrap().success());
    let mut run = Command::new(env!("CARGO_BIN_EXE_nozomi"));
    run.arg("run").arg(&source);

    for mut program in [run, Command::new(&built)] {
        let mut child = program.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(b"one\ntwo\n\nthree").unwrap();
        let out = child.wait_with_output().unwrap().stdout;
        assert_eq!(String::from_utf8_lossy(&out), "one [\"two\", \"\", \"three\"] None\n");
    }
}
