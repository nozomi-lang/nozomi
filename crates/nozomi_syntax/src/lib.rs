//! Nozomi's front end: tokens (`lexer`), lines and blocks (`layout`), the
//! grammar (`parser`) and the formatter (`format`).
//!
//! The parser gives the compiler a program (`ast`) and the formatter a tree
//! that keeps every byte (`tree`).

pub mod ast;
pub mod format;
pub mod layout;
pub mod lexer;
pub mod parser;
pub mod table;
pub mod templates;
pub mod tree;
pub mod whole;

/// Parse `source` into a lossless syntax tree, collecting errors instead of
/// stopping at the first one.
pub fn parse(source: &str) -> tree::Parse {
    let lexed = lexer::lex(source);
    let mut builder = tree::Builder::new(source, &lexed);
    parser::build_tree(source, &lexed, &mut builder);
    builder.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every fixture must parse with no errors and reconstruct byte-for-byte.
    fn check(source: &str) {
        let parse = parse(source);
        assert!(parse.errors.is_empty(), "errors in fixture:\n{source}\n{:?}", parse.errors);
        assert_eq!(parse.tree.to_text(), source, "not lossless:\n{source}");
    }

    fn has_kind(tree: &tree::Tree, id: u32, kind: tree::NodeKind) -> bool {
        tree.node(id).kind == kind || tree.child_ids(id).iter().any(|&c| has_kind(tree, c, kind))
    }

    #[test]
    fn word_counter() {
        let source = r##"let main () =
  let text = try fs::read (try args::get 1)
  for (n, word) in text.lower().words().enumerate().top(10)
    print "#{n}  #{word}"
  Ok ()
"##;
        let parsed = parse(source);
        check(source);
        // End to end: the fixture must shape a real program, not just
        // reconstruct its bytes. Layout plus the parser.
        let root = parsed.tree.root;
        assert!(has_kind(&parsed.tree, root, tree::NodeKind::File));
        assert!(has_kind(&parsed.tree, root, tree::NodeKind::Def));
        assert!(has_kind(&parsed.tree, root, tree::NodeKind::LetStmt));
        assert!(has_kind(&parsed.tree, root, tree::NodeKind::ForStmt));
        assert!(has_kind(&parsed.tree, root, tree::NodeKind::TuplePattern));
    }

    #[test]
    fn empty_file() {
        check("");
    }

    #[test]
    fn comments_only() {
        check("// nothing here\n");
    }
}
