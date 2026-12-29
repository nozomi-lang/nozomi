//! What `Intrinsics.debug_check` looks at costs nothing in a program of `nozomi build`.

use nozomi_compiler::build::{build, BuildError};
use nozomi_compiler::disk::for_test;

const PROGRAM: &str = "use Nozomi.Heap

let main () =
  let mut heap = Heap.new
  let mut words = [\"b\"]
  for i in 0..100u32
    heap.push (i * 7 % 31)
    words.insert 0 \"a#{i}\"
    if i % 3 == 0 then _ = words.remove 1
  let mut text = \"\"
  for word in words
    text.push_str word
  print \"#{heap.pop:?} #{text.len}\"
";

/// The text of a place is in the program if something there can stop it. `source + count` in the
/// check of `Block.shift` could, by an overflow, though nothing used the result.
#[test]
fn nothing_in_them_can_stop_the_program() {
    let work = for_test("unsafe_checks");
    let program = work.join("program");

    if let Err(e) = build("heap.nz", PROGRAM, &work, &program, true) {
        match e {
            BuildError::Program(errors, _) => panic!("{}", errors[0].message),
            BuildError::Tool(m) | BuildError::Elsewhere(m) => panic!("{m}"),
        }
    }

    let program = String::from_utf8_lossy(&std::fs::read(program).unwrap()).into_owned();
    let block = include_str!("../../../std/block.nz");

    for (i, _) in block.lines().enumerate().filter(|(_, line)| line.contains("debug_check")) {
        let place = format!("std/block.nz:{}:", i + 1);
        assert!(!program.contains(&place), "{place}");
    }
}
