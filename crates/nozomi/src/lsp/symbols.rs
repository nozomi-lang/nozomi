//! `textDocument/documentSymbol`: the outline of a file.
//!
//! It comes from the tree that keeps every byte, so an item stays in it while its code is
//! broken, and nothing is checked.

use crate::lsp::position::{LineIndex, PositionEncoding};
use nozomi_compiler::ast::Span;
use nozomi_compiler::json::Json;
use nozomi_syntax::lexer::{lex, Keyword, Punct, TokenKind};
use nozomi_syntax::tree::{NodeKind, Tree};

// The numbers of `SymbolKind`.
const MODULE: i64 = 2;
const METHOD: i64 = 6;
const FIELD: i64 = 8;
const ENUM: i64 = 10;
const TRAIT: i64 = 11;
const FUNCTION: i64 = 12;
const CONSTANT: i64 = 14;
const IMPL: i64 = 19;
const VARIANT: i64 = 22;
const STRUCT: i64 = 23;

pub fn symbols(text: &str, encoding: PositionEncoding) -> Json {
    let tree = nozomi_syntax::parse(&without_open_brackets(text)).tree;
    let outline = Outline { lines: LineIndex::new(text), tree, encoding };
    Json::Array(outline.items(outline.tree.root, FUNCTION))
}

/// The text with a space for each bracket that nothing closes. Such a bracket is common while
/// someone writes a call, and all that follows would be inside it.
pub fn without_open_brackets(text: &str) -> String {
    let lexed = lex(text);
    let mut source = text.to_string();
    let mut open = Vec::new();
    let mut line = 0;
    let mut indent = 0;

    for token in &lexed.tokens {
        if token.line != line {
            line = token.line;
            indent = lexed.line_indent(token);

            // What is in a bracket is deeper than the line that opens it.
            while starts_item(token.kind) && open.last().is_some_and(|&(_, outer)| indent <= outer) {
                let (at, _) = open.pop().unwrap();
                source.replace_range(at..at + 1, " ");
            }
        }

        match token.kind {
            TokenKind::Punct(Punct::LParen | Punct::LBracket | Punct::LBrace) => {
                open.push((token.range.start, indent));
            }
            TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace) => _ = open.pop(),
            _ => {}
        }
    }

    source
}

fn starts_item(kind: TokenKind) -> bool {
    use Keyword::*;
    matches!(kind, TokenKind::Keyword(Let | And | Struct | Enum | Trait | Impl | Const | Type | Val | Unsafe))
}

struct Outline<'a> {
    tree: Tree,
    lines: LineIndex<'a>,
    encoding: PositionEncoding,
}

impl Outline<'_> {
    /// The items right inside a node, where a `let` with parameters is a `function`.
    fn items(&self, of: u32, function: i64) -> Vec<Json> {
        self.tree.child_ids(of).iter().flat_map(|&id| self.item(id, function)).collect()
    }

    fn item(&self, id: u32, function: i64) -> Vec<Json> {
        let of_kind = |kind| self.tree.child_ids(id).iter().copied().filter(move |&c| self.tree.node(c).kind == kind);
        let inside = |function| of_kind(NodeKind::Block).flat_map(|block| self.items(block, function)).collect();

        let (name, kind, children) = match self.tree.node(id).kind {
            NodeKind::StructItem => (self.word(id, 1), STRUCT, inside(FUNCTION)),
            NodeKind::EnumItem => (self.word(id, 1), ENUM, inside(FUNCTION)),
            NodeKind::TraitItem => (self.word(id, 1), TRAIT, inside(METHOD)),
            // `extern "sqlite3" as Sqlite`
            NodeKind::ExternItem => (self.word(id, 3), MODULE, inside(FUNCTION)),
            NodeKind::ImplItem => (self.header(id), IMPL, inside(METHOD)),
            NodeKind::TypeAlias => (self.word(id, 1), STRUCT, Vec::new()),
            NodeKind::ConstItem => (self.word(id, 1), CONSTANT, Vec::new()),
            NodeKind::Field => (self.word(id, 0), FIELD, Vec::new()),
            NodeKind::EnumVariant => (self.word(id, 0).or_else(|| self.word(id, 1)), VARIANT, Vec::new()),
            // `val`, `default val`
            NodeKind::ValLine => {
                let val = self.tokens(id).position(|t| &self.tree.source[t] == "val");
                (val.and_then(|val| self.word(id, val + 1)), function, Vec::new())
            }
            NodeKind::Def | NodeKind::Binding => {
                let name = of_kind(NodeKind::DefName).next().and_then(|name| self.word(name, 0));
                let mut all: Vec<Json> =
                    name.and_then(|name| self.symbol(id, name, function, Vec::new())).into_iter().collect();
                // `let rec even … and odd …`
                all.extend(of_kind(NodeKind::Binding).flat_map(|and| self.item(and, function)));
                return all;
            }
            _ => return Vec::new(),
        };

        name.and_then(|name| self.symbol(id, name, kind, children)).into_iter().collect()
    }

    fn symbol(&self, id: u32, name: Span, kind: i64, children: Vec<Json>) -> Option<Json> {
        let written: Vec<&str> = self.tree.source[name.clone()].split_whitespace().collect();
        let range = self.with_comment(first_token(&self.tree, id)?)..self.end(id)?;
        let place = |span: &Span| self.lines.span_to_range(span, self.encoding).to_json();

        let mut fields = vec![
            ("name".into(), Json::Str(written.join(" "))),
            ("kind".into(), Json::Int(kind)),
            ("range".into(), place(&range)),
            ("selectionRange".into(), place(&name)),
        ];

        if !children.is_empty() {
            fields.push(("children".into(), Json::Array(children)));
        }

        Some(Json::Object(fields))
    }

    /// The tokens right in a node, and not in a node inside it.
    fn tokens(&self, id: u32) -> impl Iterator<Item = Span> + '_ {
        let nodes = self.tree.child_ids(id).iter().map(|&c| self.tree.node(c));
        nodes.filter(|n| n.kind == NodeKind::Token).map(|n| n.range.clone())
    }

    /// The token at this place in a node, if it can be a name.
    fn word(&self, id: u32, at: usize) -> Option<Span> {
        let starts_name = |c: char| c.is_alphabetic() || c == '_';
        self.tokens(id).nth(at).filter(|t| self.tree.source[t.clone()].starts_with(starts_name))
    }

    /// `impl Display for Order`
    fn header(&self, id: u32) -> Option<Span> {
        let ids = self.tree.child_ids(id);
        let head = ids.iter().map(|&c| self.tree.node(c)).take_while(|part| part.kind != NodeKind::Block);
        Some(first_token(&self.tree, id)?..head.last()?.range.end)
    }

    /// Where a node ends, without a function that `and` adds to it.
    fn end(&self, id: u32) -> Option<usize> {
        let mut parts = self.tree.child_ids(id).iter().map(|&c| self.tree.node(c));
        parts.rfind(|part| part.kind != NodeKind::Binding).map(|part| part.range.end)
    }

    /// Where the `unsafe` of an item is, or its doc comment and attributes.
    fn with_comment(&self, start: usize) -> usize {
        let before = &self.tree.source[..start];
        let mut start = before.trim_end().strip_suffix("unsafe").map_or(start, str::len);
        let mut line = before.rfind('\n').map_or(0, |i| i + 1);

        while let Some(above) = self.tree.source[..line].strip_suffix('\n') {
            let above = above.rsplit('\n').next().unwrap_or(above);
            let written = above.trim_start();

            if !written.starts_with("///") && !written.starts_with("#[") {
                break;
            }

            line -= above.len() + 1;
            start = line + above.len() - written.len();
        }

        start
    }
}

/// Where a node starts, without the space and the comments that are in front of it.
pub fn first_token(tree: &Tree, id: u32) -> Option<usize> {
    let node = tree.node(id);

    match node.kind {
        NodeKind::Token => Some(node.range.start),
        _ => tree.child_ids(id).iter().find_map(|&c| first_token(tree, c)),
    }
}
