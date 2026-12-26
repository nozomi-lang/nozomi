//! The type-error corpus in `tests/type-errors/`: every `x.nz` must fail
//! to type-check with exactly the errors in `x.expect`, one
//! `error[code]: message` per line, in source order.

use nozomi_compiler::check::check_file;
use nozomi_compiler::link::link;

#[test]
fn bad_programs_get_the_right_errors() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/type-errors");
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "nz"))
        .collect();
    // A program in several files is a folder with a `main.nz`.
    let modules = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/module-errors");
    paths.extend(std::fs::read_dir(modules).unwrap().map(|e| e.unwrap().path().join("main.nz")));
    paths.sort();
    assert!(!paths.is_empty());
    let mut failures = Vec::new();

    for p in &paths {
        let source = std::fs::read_to_string(p).unwrap();
        let linked = link(&p.to_string_lossy(), &source);
        let name = p.display();
        // Names that aren't found while joining the files stop it there.
        let errors = if linked.errors.is_empty() { check_file(&linked.file) } else { linked.errors };
        let got: Vec<String> = errors.iter().map(|e| format!("error[{}]: {}", e.code, e.message)).collect();
        let expected: Vec<String> = std::fs::read_to_string(p.with_extension("expect"))
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(String::from)
            .collect();
        if got != expected {
            failures.push(format!("== {name}\n--- expected\n{}\n--- got\n{}", expected.join("\n"), got.join("\n")));
        }
    }

    assert!(failures.is_empty(), "{} of {} files failed:\n{}", failures.len(), paths.len(), failures.join("\n"));
}
