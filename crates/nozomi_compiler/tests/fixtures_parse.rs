//! Every doc fixture parses to an AST with no errors.

use nozomi_compiler::line_col;
use nozomi_syntax::parser::parse_file;

#[test]
fn doc_fixtures_parse_to_ast() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../nozomi_syntax/tests/fixtures");
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "nz"))
        .collect();
    paths.sort();
    let mut failures = Vec::new();

    for path in &paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();

        // This one keeps old syntax on purpose.
        if name == "doc-decisions.nz" {
            continue;
        }

        let source = std::fs::read_to_string(path).unwrap();
        let (_, errors) = parse_file(&source);

        for e in errors {
            let (l, c) = line_col(&source, e.range.start);
            failures.push(format!("{name}:{l}:{c}: {}", e.message));
        }
    }

    assert!(failures.is_empty(), "{} parse errors:\n{}", failures.len(), failures.join("\n"));
}
