//! The grammars in `editors/` know the language as the lexer knows it.

use std::collections::HashSet;

fn read(path: &str) -> String {
    let path = format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The part of a file between two texts.
fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let (_, rest) = text.split_once(start).unwrap_or_else(|| panic!("no {start}"));
    rest.split_once(end).unwrap_or_else(|| panic!("no {end}")).0
}

#[test]
fn both_grammars_know_every_keyword() {
    let lexer = read("crates/nozomi_syntax/src/lexer.rs");
    let keywords: Vec<&str> = lexer
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Keyword::")?.split_once(" => \"")?.1.strip_suffix("\","))
        .collect();
    assert!(keywords.contains(&"let") && keywords.contains(&"false"), "found only {keywords:?}");

    let tree_sitter = read("editors/tree-sitter-nozomi/grammar.js");
    let text_mate = read("editors/vscode/syntaxes/nozomi.tmLanguage.json");

    for (file, part) in [
        ("tree-sitter-nozomi/grammar.js", between(&tree_sitter, "const KEYWORDS = [", "]")),
        ("vscode/syntaxes/nozomi.tmLanguage.json", between(&text_mate, "\"constants\": {", "\"declarations\": {")),
    ] {
        let known: HashSet<&str> = part.split(|c: char| !c.is_ascii_alphabetic()).collect();
        let missing: Vec<_> = keywords.iter().filter(|word| !known.contains(*word)).collect();
        assert!(missing.is_empty(), "editors/{file} doesn't know {missing:?}");
    }
}

#[test]
fn zed_has_the_queries_of_tree_sitter() {
    for name in ["highlights.scm", "injections.scm"] {
        let original = format!("editors/tree-sitter-nozomi/queries/{name}");
        let copy = format!("editors/zed/languages/nozomi/{name}");
        assert!(read(&original) == read(&copy), "copy {original} to {copy}");
    }
}
