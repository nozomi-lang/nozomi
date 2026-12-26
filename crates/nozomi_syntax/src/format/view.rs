//! Reading the tree: parents, and children without spaces and comments.

use super::*;
use crate::tree::{Node, Parse, Tree};

pub(super) struct View {
    parse: Parse,
    parents: Vec<Option<u32>>,
}

impl View {
    pub(super) fn new(source: &str) -> View {
        let parse = crate::parse(source);
        let mut parents = vec![None; parse.tree.nodes.len()];

        for id in 0..parse.tree.nodes.len() as u32 {
            for &child in parse.tree.child_ids(id) {
                parents[child as usize] = Some(id);
            }
        }

        View { parse, parents }
    }

    pub(super) fn tree(&self) -> &Tree {
        &self.parse.tree
    }

    pub(super) fn node(&self, id: u32) -> &Node {
        self.tree().node(id)
    }

    /// Every node of this kind that is in the tree.
    pub(super) fn all(&self, kind: NodeKind) -> impl Iterator<Item = u32> + '_ {
        let root = self.tree().root;
        (0..self.parents.len() as u32)
            .filter(move |&id| self.node(id).kind == kind && (id == root || self.parents[id as usize].is_some()))
    }

    pub(super) fn errors(&self) -> usize {
        self.parse.errors.len()
    }

    /// Is this what an `assert` asserts?
    pub(super) fn is_asserted(&self, id: u32) -> bool {
        let Some(parent) = self.parent(id).filter(|_| self.is(id, NodeKind::Arg)) else { return false };
        let kids = self.kids(parent);
        let at = kids.iter().position(|&c| c == id).unwrap_or(0);
        at > 0 && self.is(kids[at - 1], NodeKind::Path) && self.tokens(&self.kids(kids[at - 1])) == ["assert"]
    }

    pub(super) fn parent(&self, id: u32) -> Option<u32> {
        self.parents[id as usize]
    }

    pub(super) fn is(&self, id: u32, kind: NodeKind) -> bool {
        self.node(id).kind == kind
    }

    /// The children, without spaces and comments.
    pub(super) fn kids(&self, id: u32) -> Vec<u32> {
        let is_trivia = |&c: &u32| matches!(self.node(c).kind, NodeKind::Trivia(_));
        self.tree().child_ids(id).iter().copied().filter(|c| !is_trivia(c)).collect()
    }

    /// The children beside `id`, after it.
    pub(super) fn after(&self, id: u32) -> Vec<u32> {
        let Some(parent) = self.parent(id) else { return Vec::new() };
        self.kids(parent).into_iter().skip_while(|&c| c != id).skip(1).collect()
    }

    /// The text of a token; nothing for a node.
    pub(super) fn token(&self, id: u32) -> &str {
        if self.is(id, NodeKind::Token) {
            &self.tree().source[self.node(id).range.clone()]
        } else {
            ""
        }
    }

    pub(super) fn tokens(&self, ids: &[u32]) -> Vec<&str> {
        ids.iter().map(|&id| self.token(id)).collect()
    }

    /// From the first token to the end of the last one.
    pub(super) fn span(&self, id: u32) -> Option<(usize, usize)> {
        token_span(self.tree(), id)
    }

    pub(super) fn text(&self, id: u32) -> &str {
        self.span(id).map_or("", |(start, end)| &self.tree().source[start..end])
    }
}

/// Does this file give the name to something of its own? Then a `.name` can
/// mean that, and isn't an old spelling.
pub(super) fn gives_name(source: &str, name: &str) -> bool {
    if !source.contains(name) {
        return false;
    }

    let view = View::new(source);
    let is_given = view.all(NodeKind::Token).any(|id| {
        let parent = view.parent(id).map(|p| view.node(p).kind);
        view.token(id) == name && !matches!(parent, Some(NodeKind::Path | NodeKind::Member | NodeKind::Error))
    });
    is_given
}

/// Does this file have a type of this name?
pub(super) fn has_type(source: &str, name: &str) -> bool {
    if !source.contains(name) {
        return false;
    }

    let view = View::new(source);
    let kinds = [NodeKind::StructItem, NodeKind::EnumItem, NodeKind::TypeAlias];
    let is_declared = kinds.into_iter().any(|k| view.all(k).any(|item| view.tokens(&view.kids(item)).contains(&name)));
    is_declared
}
