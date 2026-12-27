//! `xs.extend` adds the items of a chain one by one. That it gives the right
//! items is in `tests/programs/extend_steps.nz`.

use nozomi_compiler::build::to_rust;

#[test]
fn a_chain_makes_no_vector() {
    let program = "let main () =
  let mut all: Vector<usize> = []
  let more: Vector<usize> = [1, 2]
  all.extend (more.map fun n -> n + 1)
  all.extend ((0..3).filter fun n -> n > 1)
  print all.len";
    let rust = to_rust("main.nz", program).unwrap_or_else(|_| panic!("it has an error")).source;
    let main = rust.split("\nfn main_").nth(1).unwrap().split("\n}\n").next().unwrap();
    assert_eq!(main.matches("nz::vector_extend(").count(), 2, "{main}");
    assert!(!main.contains("nz::items_collect("), "{main}");
}
