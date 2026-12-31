//! `nozomi run` and `nozomi check` read and check only the parts of `std/core` that a program needs.

use nozomi_compiler::check::{check_file_typed, check_to_lower};
use nozomi_compiler::link::{link_with_core, Core, Linked};
use nozomi_compiler::lower::{lower_all, LACKS_CORE};
use nozomi_compiler::rust_crates::CratesFor;

fn linked(path: &str, source: &str, core: Core) -> Linked {
    link_with_core(path, source, false, None, CratesFor::Run, core)
}

/// The files of `std/core` that a program reads.
fn read(source: &str) -> Vec<String> {
    let linked = linked("main.nz", source, Core::Guessed);
    assert!(linked.errors.is_empty(), "{:?}", linked.errors);
    let mut files: Vec<String> =
        linked.sources.files().filter_map(|f| f.0.strip_prefix("std/core/").map(String::from)).collect();
    files.sort();
    files
}

#[test]
fn a_program_reads_only_the_files_it_needs() {
    assert!(read("let main () = print \"Hello!\"\n").is_empty());
    assert!(read("let main () =\n  for i in 0..3\n    print \"#{i}\"\n").is_empty());
    assert_eq!(read("let main () = print \"a b\".words\n"), ["eight.nz", "string.nz", "vector.nz"]);

    let map = "let main () =\n  let mut ages = Map.new\n  ages[\"Ana\"] = 7u32\n  print \"#{ages:?}\"\n";
    assert!(read(map).contains(&"map.nz".to_string()));
}

#[test]
fn only_what_lowering_asks_for_is_checked() {
    let source = "let main () =\n  let mut all = Vector.new\n  all.push 1u32\n  print \"#{all:?}\"\n";
    let linked = linked("main.nz", source, Core::All);
    let (errors, _, all, _) = check_file_typed(&linked.file);
    assert!(errors.is_empty(), "{errors:?}");
    let (errors, _, some, _) = check_to_lower(&linked.file);
    assert!(errors.is_empty(), "{errors:?}");

    assert!(some.exprs.len() * 10 < all.exprs.len(), "{} of {}", some.exprs.len(), all.exprs.len());
    assert!(lower_all(&linked.file, some, &linked.crates).is_ok());
}

/// The guess can be too small, so without any file of `std/core` lowering has to say so.
#[test]
fn lowering_says_that_a_file_is_missing() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/programs");
    let entries = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());
    let mut paths: Vec<_> = entries.filter(|p| p.extension().is_some_and(|e| e == "nz")).collect();
    paths.sort();
    let step = std::env::var("EVERY").map_or(9, |n| n.parse().unwrap());
    let mut missing = 0;

    for path in paths.iter().step_by(step) {
        let source = std::fs::read_to_string(path).unwrap();
        let linked = linked(&path.to_string_lossy(), &source, Core::None);
        let (errors, _, typed, _) = check_to_lower(&linked.file);
        assert!(linked.errors.is_empty() && errors.is_empty(), "{}: {errors:?}", path.display());

        if let Err(errors) = lower_all(&linked.file, typed, &linked.crates) {
            let codes: Vec<_> = errors.iter().map(|e| e.code).collect();
            assert_eq!(codes, [LACKS_CORE], "{}", path.display());
            missing += 1;
        }
    }

    assert!(missing > 0);
}
