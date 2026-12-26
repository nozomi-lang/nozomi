//! Fixtures: every `.nz` file in `tests/fixtures/` must parse with no
//! errors and reconstruct its source byte-for-byte. There is one
//! fixture for each part of the language.

use nozomi_syntax::{parse, tree};

/// Fixtures that don't parse yet. The test fails if a listed fixture starts
/// passing, so the list only shrinks.
/// `cargo run --example fixture_status` shows the current state.
const KNOWN_FAILING: &[&str] = &[];

/// Parse every fixture file and check it is error-free and lossless.
/// The assertion names the failing file so a new fixture points straight at
/// the problem.
#[test]
fn doc_fixtures_parse_losslessly() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir))
        .filter_map(|entry| {
            let path = entry.expect("bad dir entry").path();
            path.extension().is_some_and(|ext| ext == "nz").then_some(path)
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no .nz fixtures found in {}", dir);

    for path in &paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let source = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {name}: {e}"));
        let parsed = parse(&source);

        if KNOWN_FAILING.contains(&name.as_str()) {
            assert!(
                !(parsed.errors.is_empty() && parsed.tree.to_text() == source),
                "{name} now parses: remove it from KNOWN_FAILING"
            );
            continue;
        }

        assert!(parsed.errors.is_empty(), "{name}: parse errors:\n{source}\n{:?}", parsed.errors);
        assert_eq!(parsed.tree.to_text(), source, "{name}: tree is not lossless");
        let root = parsed.tree.root;
        assert!(
            matches!(parsed.tree.node(root).kind, tree::NodeKind::File),
            "{name}: root node is {:?}, expected File",
            parsed.tree.node(root).kind
        );
    }
}
