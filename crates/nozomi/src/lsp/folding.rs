//! `textDocument/foldingRange`: the parts of a file that an editor can fold.
//!
//! It comes from the same tree as the outline, so a file with a syntax error still folds the
//! items that are whole. Comment lines and `use` lines that follow each other fold as one.

use crate::lsp::position::{LineIndex, PositionEncoding};
use crate::lsp::symbols::{first_token, without_open_brackets};
use nozomi_compiler::json::Json;
use nozomi_syntax::tree::{NodeKind, Tree};

/// A part of the file: its first and last line, and the kind that an editor shows for it.
struct Fold {
    first: usize,
    last: usize,
    kind: Option<&'static str>,
}

/// What is found in the tree, before the lines of it are known.
#[derive(Default)]
struct Found {
    /// Items and match arms, from their first token to their last one.
    nodes: Vec<u32>,
    comments: Vec<(usize, usize)>,
    uses: Vec<u32>,
}

pub fn folds(text: &str) -> Json {
    let tree = nozomi_syntax::parse(&without_open_brackets(text)).tree;
    let lines = LineIndex::new(text);
    let line = |offset: usize| lines.offset_to_position(offset, PositionEncoding::Utf16).line;

    let mut found = Found::default();
    visit(&tree, tree.root, &mut found);

    let mut folds = Vec::new();

    for id in found.nodes {
        if let (Some(start), Some(end)) = (first_token(&tree, id), last_token_end(&tree, id)) {
            folds.push(Fold { first: line(start), last: line(end.saturating_sub(1).max(start)), kind: None });
        }
    }

    let mut comments = found.comments;
    comments.sort_unstable();
    // A comment after code on its line (`let x = 1 // note`) starts on the code line, so it is
    // left out: a block that follows it must not fold from that code line.
    let comments: Vec<(usize, usize)> = comments
        .into_iter()
        .filter(|&(s, _)| text[..s].rsplit('\n').next().unwrap_or("").trim().is_empty())
        .map(|(s, e)| (line(s), line(e.saturating_sub(1).max(s))))
        .collect();
    folds.extend(runs(&comments, "comment"));

    let mut uses: Vec<(usize, usize)> = Vec::new();

    for id in found.uses {
        if let (Some(start), Some(end)) = (first_token(&tree, id), last_token_end(&tree, id)) {
            uses.push((line(start), line(end.saturating_sub(1).max(start))));
        }
    }

    uses.sort_unstable();
    folds.extend(runs(&uses, "imports"));

    folds.retain(|fold| fold.first < fold.last);
    folds.sort_by_key(|fold| (fold.first, fold.last));
    folds.dedup_by_key(|fold| (fold.first, fold.last));

    Json::Array(folds.into_iter().map(fold_json).collect())
}

/// Joins the lines that follow each other, `(first, last)` sorted, into one fold each.
fn runs(lines: &[(usize, usize)], kind: &'static str) -> Vec<Fold> {
    let mut folds: Vec<Fold> = Vec::new();

    for &(first, last) in lines {
        match folds.last_mut() {
            Some(prev) if first <= prev.last + 1 => prev.last = prev.last.max(last),
            _ => folds.push(Fold { first, last, kind: Some(kind) }),
        }
    }

    folds
}

fn fold_json(fold: Fold) -> Json {
    let mut fields =
        vec![("startLine".into(), Json::Int(fold.first as i64)), ("endLine".into(), Json::Int(fold.last as i64))];

    if let Some(kind) = fold.kind {
        fields.push(("kind".into(), Json::Str(kind.into())));
    }

    Json::Object(fields)
}

fn visit(tree: &Tree, id: u32, found: &mut Found) {
    let node = tree.node(id);

    match node.kind {
        NodeKind::Trivia(kind) if kind.is_comment() => found.comments.push((node.range.start, node.range.end)),
        NodeKind::UseItem => found.uses.push(id),
        NodeKind::StructItem
        | NodeKind::EnumItem
        | NodeKind::TraitItem
        | NodeKind::ImplItem
        | NodeKind::Def
        | NodeKind::Arm => found.nodes.push(id),
        _ => {}
    }

    for &child in tree.child_ids(id) {
        visit(tree, child, found);
    }
}

/// Where the last token of a node ends, without the comments and spaces after it.
fn last_token_end(tree: &Tree, id: u32) -> Option<usize> {
    let node = tree.node(id);

    match node.kind {
        NodeKind::Token => Some(node.range.end),
        _ => tree.child_ids(id).iter().rev().find_map(|&c| last_token_end(tree, c)),
    }
}
