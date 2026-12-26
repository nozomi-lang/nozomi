//! Prints, for each doc fixture, whether it parses cleanly and whether it
//! formats to itself. Used to keep the KNOWN_FAILING lists in
//! `tests/fixtures.rs` and `format.rs` up to date.
//!
//! `cargo run --example fixture_status`

fn main() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "nz"))
        .collect();
    paths.sort();

    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let source = std::fs::read_to_string(&path).unwrap();
        let parsed = nozomi_syntax::parse(&source);
        let parse_ok = parsed.errors.is_empty() && parsed.tree.to_text() == source;
        let format_ok = nozomi_syntax::format::format(&source) == source;
        let first = parsed.errors.first().map(|e| {
            let line = source[..e.range.start].matches('\n').count() + 1;
            format!("line {line}: {}", e.message)
        });
        println!(
            "{:<40} parse {:<4} format {:<4} {}",
            name,
            if parse_ok { "ok" } else { "FAIL" },
            if format_ok { "ok" } else { "FAIL" },
            first.unwrap_or_default()
        );
    }
}
