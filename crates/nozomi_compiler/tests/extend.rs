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
    assert_eq!(main.matches("nz::vector_extend(").count(), 1, "{main}");
    assert_eq!(main.matches("nz::vector_extend_counted(").count(), 1, "{main}");
    assert!(!main.contains("nz::items_collect"), "{main}");
}

/// Each item goes straight to its place, since the number of items is known before the first one.
#[test]
fn a_chain_of_a_known_length_needs_no_test_for_room() {
    let program = "struct Tea
  name: String

let main () =
  let numbers: Vector<usize> = [1, 2]
  let teas = [Tea { name: \"oolong\" }]
  let mut all: Vector<usize> = []
  all.extend (numbers.take 9)
  all.extend (numbers.map fun n -> n + 1)
  all.extend ((1..=3).reversed.map fun n -> n * 2)
  let pairs = numbers.zip all |> .enumerate |> .skip 1
  let names = teas.map .name.clone
  let kept = (move teas).map fun tea -> tea.name
  print \"#{pairs:?} #{names:?} #{kept:?}\"

  // Only the items themselves can tell how many they are.
  all.extend (numbers.filter fun n -> n > 1)
  let some = numbers.take_while fun n -> n < 2
  print \"#{some:?}\"";
    let rust = to_rust("main.nz", program).unwrap_or_else(|_| panic!("it has an error")).source;
    let main = rust.split("\nfn main_").nth(1).unwrap().split("\n}\n").next().unwrap();
    assert_eq!(main.matches("nz::vector_extend_counted(").count(), 3, "{main}");
    assert_eq!(main.matches("nz::items_collect_counted(").count(), 3, "{main}");
    assert_eq!(main.matches("nz::vector_extend(").count(), 1, "{main}");
    assert_eq!(main.matches("nz::items_collect(").count(), 1, "{main}");
}

/// All that is known about a chain is known about one with a name too, and about one that goes
/// through functions.
#[test]
fn a_lazy_chain_with_a_name_is_as_fast_as_one_in_one_piece() {
    let program = "let whole (xs: &Vector<u32>) =
  let list = xs.map fun x -> x / 2
  let sum: u32 = xs.map (fun x -> x / 2) |> .sum
  list.len + usize.from sum

let kept (xs: &Vector<u32>) =
  let half = xs.lazy.map fun x -> x / 2
  let list = half.clone.collect
  let sum: u32 = half.sum
  list.len + usize.from sum

let halves (xs: &Vector<u32>) = xs.lazy.map fun x -> x / 2
let plus (chain: Lazy<u32>) (n: u32) : Lazy<u32> = chain.map move fun x -> x + n
let sum_of (chain: Lazy<u32>) : u32 = chain.sum

let given (xs: &Vector<u32>) =
  let list = plus (halves xs) 1 |> .collect
  list.len + usize.from (sum_of (halves xs))

let main () = print (whole &[1, 2] + kept &[1, 2] + given &[1, 2])";
    let rust = to_rust("main.nz", program).unwrap_or_else(|_| panic!("it has an error")).source;

    for name in ["whole", "kept", "given"] {
        let start = format!("\nfn {name}_");
        let body = rust.split(&start).nth(1).unwrap().split("\n}\n").next().unwrap();
        assert_eq!(body.matches("nz::items_collect_counted(").count(), 1, "{body}");
        assert_eq!(body.matches("nz::add_all(").count(), 1, "{body}");
    }
}
