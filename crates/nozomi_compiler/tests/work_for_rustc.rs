//! How much code a program gives to `rustc`, which is what `nozomi build` takes its time for.

use nozomi_compiler::build::to_rust;
use nozomi_compiler::disk::for_test;
use nozomi_compiler::toolchain::{find, Needs};

/// The names of all functions that `rustc` makes machine code for.
fn functions(name: &str, source: &str) -> Vec<String> {
    let folder = for_test(name);
    let Ok(rust) = to_rust("main.nz", source) else { panic!("`{name}` has an error") };
    let (main, out) = (folder.join("main.rs"), folder.join("main.ll"));
    std::fs::write(&main, rust.source).unwrap();
    let mut rustc = find(Needs::Rustc).unwrap().rustc();
    rustc.args(["--edition=2024", "-Cpanic=abort", "-Copt-level=3", "-Ccodegen-units=1", "--emit=llvm-ir"]);
    // Before LLVM leaves any of them out.
    rustc.args(["-Cno-prepopulate-passes", "-Csymbol-mangling-version=v0", "-Awarnings", "-o"]).arg(&out).arg(&main);
    assert!(rustc.status().unwrap().success());
    let code = std::fs::read_to_string(out).unwrap();
    // LLVM's text has the whole name above each function.
    let lines: Vec<&str> = code.lines().collect();
    let names = lines.windows(3).filter(|l| l[2].starts_with("define ") || l[1].starts_with("define "));
    names.map(|l| l[0].trim_start_matches("; ").to_string()).collect()
}

/// A stable sort of Rust's library is 65 functions for each type and order.
#[test]
fn a_program_that_sorts_has_one_sort() {
    let source = include_str!("../../../comparisons/word_count/main.nz");
    let all = functions("sort", source);
    let sorts: Vec<_> = all.iter().filter(|name| name.contains("driftsort_main")).collect();
    assert_eq!(sorts.len(), 1, "{sorts:#?}");
}

#[test]
fn a_program_that_sorts_by_a_function_has_one_sort() {
    let source = "let main path =\n  let mut words = (try Fs.read path).lines.map String.from |> .collect\n  words.sort_with fun a b -> b.cmp a\n  print words.len\n";
    let all = functions("sort_with", source);
    let sorts: Vec<_> = all.iter().filter(|name| name.contains("driftsort_main")).collect();
    assert_eq!(sorts.len(), 1, "{sorts:#?}");
}
