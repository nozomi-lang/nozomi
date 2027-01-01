//! Calls and their arguments: `f(x)` is `f x`, and what the language does by
//! itself (`.iter()`, a borrow, needless parentheses) goes.

use crate::table::{HashMap, HashSet, New};

use super::view::{gives_name, has_type};
use super::*;
use crate::tree::Tree;

/// A read-only borrow is not written at the call, where this file says that it is one:
/// after `let report (order: &Order) = …`, `report &order` is `report order`. The gap
/// between the `&` and what it borrows goes too, and stays if it has a comment or a line
/// break.
///
/// Every other `&` stays as it is written. It can be what a value holds, as in `Some &x`,
/// or lend something to a `(x: T)` that would otherwise take it, and only the types say
/// so for a method or a function of another file. There `nozomi lint` finds the ones
/// that aren't needed.
pub(super) fn call_borrow_removal(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];
    let mut edits: Vec<(usize, usize, &str)> = Vec::new();

    let lexed = lex(source);
    let functions = own_functions(tree);
    // The flag says that the node is an argument that the function only borrows.
    let mut stack: Vec<(u32, bool)> = vec![(tree.root, false)];

    while let Some((id, in_arg)) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        let mut borrows: &[bool] = &[];
        let mut is_step = false;

        for &c in &children {
            match tree.node(c).kind {
                NodeKind::Trivia(_) => {}
                NodeKind::Arg if text(&tree.node(c).range).trim_start().starts_with('~') => stack.push((c, false)),
                NodeKind::Arg => {
                    let (first, rest) = borrows.split_first().unwrap_or((&false, &[]));
                    stack.push((c, *first));
                    borrows = rest;
                }
                _ => {
                    let head = text(&tree.node(c).range).trim();
                    borrows = functions.get(head).map_or(&[], |all| &all[(is_step as usize).min(all.len())..]);
                    is_step = head == "|>";
                    stack.push((
                        c,
                        in_arg && matches!(tree.node(id).kind, NodeKind::Arg | NodeKind::Path | NodeKind::Parens),
                    ));
                }
            }
        }

        if !in_arg || tree.node(id).kind != NodeKind::Prefix {
            continue;
        }

        // The operator token must be `&`.
        let Some(op) = children.iter().copied().find(|&c| {
            let child = tree.node(c);
            child.kind == NodeKind::Token && text(&child.range) == "&"
        }) else {
            continue;
        };
        // The operand is the next non-trivia child; `mut` after the `&` is
        // the mutable borrow, which is always written.
        let Some(operand) = children
            .iter()
            .copied()
            .skip_while(|&c| c != op)
            .skip(1)
            .find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
        else {
            continue;
        };

        // `&*x` is one spelling: only the types say whether `x` alone would do. `&dyn x` is a
        // mistake, and the error says more with the `&`.
        let operand_range = &tree.node(operand).range;
        let mut tokens = lexed.tokens.iter().skip_while(|t| t.range.start < operand_range.start);
        let first = tokens.find(|t| t.text(source) != "(");

        if first.is_some_and(|t| matches!(t.text(source), "mut" | "*" | "dyn")) {
            continue;
        }

        // Drop the `&` and, when the gap between it and the operand is
        // whitespace-only (one line, no comment), the gap too. A comment or
        // a line break in the gap keeps its bytes. Note: the whitespace
        // between `&` and the operand is a Trivia child *inside* the
        // operand's node, so the operand's range starts at the whitespace —
        // the effective start is the operand's first non-trivia child's
        // start (`& order` must become `order`, never leave ` order`).
        let op_range = tree.node(op).range.clone();
        let operand_start = tree
            .child_ids(operand)
            .iter()
            .copied()
            .find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
            .map(|c| tree.node(c).range.start)
            .unwrap_or(tree.node(operand).range.start);
        let mut end = op_range.end;

        if source[op_range.end..operand_start].chars().all(|c| c == ' ' || c == '\t') {
            end = operand_start;
        }

        edits.push((op_range.start, end, ""));
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// The functions of this file, and which of their parameters only borrow: `(x: &T)`, and an
/// `x` without a type, where `&x` is right only if the function borrows it. Where a name can
/// mean something else too, nothing is known.
fn own_functions(tree: &Tree) -> HashMap<&str, Vec<bool>> {
    let text = |id: u32| tree.source[tree.node(id).range.clone()].trim();
    let mut functions = HashMap::new();
    let mut others = HashSet::new();
    // Each node, and whether it is in an `impl` or a `trait`.
    let mut stack = vec![(tree.root, false)];

    while let Some((id, is_method)) = stack.pop() {
        let kind = tree.node(id).kind;
        let is_method = is_method || matches!(kind, NodeKind::ImplItem | NodeKind::TraitItem);
        stack.extend(tree.child_ids(id).iter().map(|&c| (c, is_method)));

        if matches!(kind, NodeKind::Pattern | NodeKind::Param | NodeKind::Params | NodeKind::LabeledParam) {
            others.extend(text(id).split(|c: char| !c.is_alphanumeric() && c != '_'));
        }

        let children = tree.child_ids(id);
        let Some(&name) = children.iter().find(|&&c| tree.node(c).kind == NodeKind::DefName) else { continue };
        let name = text(name).split('<').next().unwrap_or("").trim_end();

        if is_method {
            continue;
        }

        let borrows = children.iter().filter_map(|&c| match tree.node(c).kind {
            NodeKind::Param => Some(true),
            NodeKind::Params if text(c).starts_with("(~") => None,
            NodeKind::Params => Some(text(c).split_once(':').is_none_or(|(_, ty)| ty.trim_start().starts_with('&'))),
            _ => None,
        });

        if functions.insert(name, borrows.collect()).is_some() {
            others.insert(name);
        }
    }

    functions.retain(|name, _| !others.contains(name));
    functions
}

/// Pass 0: `Box::new` around a recursive enum's payload is removed.
/// A recursive enum writes its allocation once, in the
/// declaration: a payload declared `Box<Expr>` is built as
/// `.Add left right` with no `Box::new`. The guard is
/// file-local, like `variant_path_removal`'s: the file must declare a
/// recursive enum — an `EnumItem` whose `EnumVariant` carries the tokens
/// `Box`, `<`, the enum's own name, `>` in a row (payloads are flat
/// tokens inside the `EnumVariant`, no `Type` node) — and then every
/// `Box::new` call in the file loses its `Box::new`, because the
/// formatter cannot see which values are payloads (like other passes,
/// the rule is syntactic). A comment or a line break in the gap between
/// `new` and the argument keeps the author's spelling (the rewrite would
/// eat it).
/// The pass runs after `call_parens` (so a touching
/// `Box::new(x)` is already the juxtaposed `Box::new x`) and after
/// `call_borrow_removal` (so `Box::new &x` is already `Box::new x`),
/// and before `atom_paren_removal`, so `Box::new (5)` becomes `(5)` and
/// then `5` (parens around an atom go).
pub(super) fn box_new_removal(source: &str) -> String {
    if has_type(source, "Box") {
        return source.to_string();
    }

    let parse = crate::parse(source);
    let tree = &parse.tree;
    let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];

    // Pass 1: does the file declare a recursive enum? An enum's name is
    // the token after the `enum` keyword; a variant is recursive when its
    // payload tokens hold `Box`, `<`, that name, `>` in a row.
    let mut recursive = false;
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());

        if tree.node(id).kind != NodeKind::EnumItem {
            continue;
        }

        let tokens: Vec<u32> = children.iter().copied().filter(|&c| tree.node(c).kind == NodeKind::Token).collect();
        let Some(&name_id) = tokens.get(1) else {
            continue;
        };
        let name = text(&tree.node(name_id).range).to_string();
        let mut vstack: Vec<u32> = vec![id];

        while let Some(vid) = vstack.pop() {
            let vchildren = tree.child_ids(vid).to_vec();
            vstack.extend(vchildren.iter().copied());

            if tree.node(vid).kind != NodeKind::EnumVariant {
                continue;
            }

            let vtokens: Vec<String> = vchildren
                .iter()
                .copied()
                .filter(|&c| tree.node(c).kind == NodeKind::Token)
                .map(|c| text(&tree.node(c).range).to_string())
                .collect();
            for window in vtokens.windows(4) {
                if window[0] == "Box" && window[1] == "<" && window[2] == name && window[3] == ">" {
                    recursive = true;
                }
            }
        }
    }

    if !recursive {
        return source.to_string();
    }

    // Pass 2: every `Box::new` Path whose next non-trivia sibling is an
    // `Arg` loses the `Box::new` (and the whitespace-only gap before the
    // argument). The argument's effective start is its first non-trivia
    // child (the `Arg` range starts at its leading
    // trivia).
    let mut parent_of: Vec<u32> = vec![u32::MAX; tree.nodes.len()];
    let mut stack: Vec<(u32, u32)> = vec![(tree.root, u32::MAX)];

    while let Some((id, parent)) = stack.pop() {
        if parent != u32::MAX {
            parent_of[id as usize] = parent;
        }

        for &c in tree.child_ids(id) {
            stack.push((c, id));
        }
    }

    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());

        if tree.node(id).kind != NodeKind::Path {
            continue;
        }

        // Exactly the three tokens `Box`, `::`, `new` and no other
        // non-trivia child: a generics list or a member chain keeps the
        // author's spelling (the same guard as `variant_path_removal`).
        let sig: Vec<u32> =
            children.iter().copied().filter(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_))).collect();
        if sig.len() != 3
            || !sig.iter().all(|&c| tree.node(c).kind == NodeKind::Token)
            || text(&tree.node(sig[0]).range) != "Box"
            || text(&tree.node(sig[1]).range) != "::"
            || text(&tree.node(sig[2]).range) != "new"
        {
            continue;
        }

        // The argument is the next non-trivia sibling of the Path.
        let parent = parent_of[id as usize];

        if parent == u32::MAX {
            continue;
        }

        let siblings = tree.child_ids(parent).to_vec();
        let Some(pos) = siblings.iter().position(|&c| c == id) else {
            continue;
        };
        let Some(arg) = siblings[pos + 1..]
            .iter()
            .copied()
            .find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
            .filter(|&c| tree.node(c).kind == NodeKind::Arg)
        else {
            continue;
        };
        let Some(content) =
            tree.child_ids(arg).iter().copied().find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
        else {
            continue;
        };
        let content_start = tree.node(content).range.start;
        // The gap between `new` and the argument is whitespace on one
        // line; a comment or a line break keeps the author's spelling.
        let gap = &source[tree.node(sig[2]).range.end..content_start];

        if !gap.chars().all(|c| c == ' ' || c == '\t') {
            continue;
        }

        edits.push((tree.node(id).range.start, content_start, ""));
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Pass 0: parentheses around an atom are removed (they are
/// `non-canonical`): `let n = (42)` becomes
/// `let n = 42`, `(a.b)` becomes `a.b` and `(pool.share())` becomes
/// `pool.share()`.
///
/// The atom shape is the one `call_parens` already owns for a
/// parenthesised argument: a single non-trivia child that is a `Path`
/// starting with a name token and carrying no struct literal, or a
/// literal token. A juxtaposed call inside the parens (`(foo x)`,
/// `(Time::now ())`) has two children — the callee `Path` and its `Arg` —
/// so it keeps them, as does every non-atom (`(-1)`, `(w + 1)`), empty
/// `()` and `(+)`.
///
/// Callee position keeps the parens too (`(self.on_click) event`
/// calls the closure in the field, and without the parens the dot would
/// bind `on_click` as a method call). The guard is syntactic: the
/// `Parens` sits inside a `Path` whose siblings include an `Arg` (the
/// juxtaposed argument). The two gaps around the atom must hold only
/// whitespace, so a comment inside the parens keeps them (the deletion
/// would eat the comment).
pub(super) fn atom_paren_removal(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;

    // Parent of every node, for the callee-position guard.
    let mut parent_of: Vec<u32> = vec![u32::MAX; tree.nodes.len()];
    let mut stack: Vec<(u32, u32)> = vec![(tree.root, u32::MAX)];

    while let Some((id, parent)) = stack.pop() {
        if parent != u32::MAX {
            parent_of[id as usize] = parent;
        }

        for &c in tree.child_ids(id) {
            stack.push((c, id));
        }
    }

    let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];
    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());
        let node = tree.node(id);

        if node.kind != NodeKind::Parens {
            continue;
        }

        let open = children.iter().position(|&c| {
            let child = tree.node(c);
            child.kind == NodeKind::Token && text(&child.range) == "("
        });
        let close = children.iter().rposition(|&c| {
            let child = tree.node(c);
            child.kind == NodeKind::Token && text(&child.range) == ")"
        });
        let (Some(open), Some(close)) = (open, close) else {
            continue;
        };
        let open_node = tree.node(children[open]);
        let close_node = tree.node(children[close]);
        let content: Vec<u32> = children[open + 1..close]
            .iter()
            .copied()
            .filter(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
            .collect();
        if content.len() != 1 {
            continue;
        }

        let atom = content[0];
        let child = tree.node(atom);

        // The atom check: a `Path` starting with a name token and no
        // struct literal, or a literal token (the same predicate
        // `call_parens` applies to a parenthesised argument).
        let is_atom = if child.kind == NodeKind::Path {
            let mut first = None;
            let mut has_struct_lit = false;

            for &c in tree.child_ids(atom) {
                let kind = tree.node(c).kind;

                if matches!(kind, NodeKind::Trivia(_)) {
                    continue;
                }

                if first.is_none() {
                    first = Some(kind);
                }

                if kind == NodeKind::StructLit {
                    has_struct_lit = true;
                }
            }

            first == Some(NodeKind::Token) && !has_struct_lit
        } else if child.kind == NodeKind::Token {
            let t = text(&child.range);
            t.starts_with('"')
                || t.starts_with('\'')
                || t.starts_with(|c: char| c.is_ascii_digit())
                || t.starts_with("b\"")
                || t == "true"
                || t == "false"
        } else if child.kind == NodeKind::Prefix {
            // `f (&x) ~by:(&y)` is `f &x ~by:&y`, but `(&x).len` needs them.
            let whole = text(&node.range).trim();
            let mut around = std::iter::successors(Some(parent_of[id as usize]), |&p| Some(parent_of[p as usize]))
                .take_while(|&p| p != u32::MAX)
                .map(|p| tree.node(p));
            let arg = around.find(|n| n.kind == NodeKind::Arg || text(&n.range).trim() != whole);
            let before =
                arg.filter(|n| n.kind == NodeKind::Arg).and_then(|n| text(&n.range).trim().strip_suffix(whole));
            let is_whole_arg = before.is_some_and(|label| label.is_empty() || label.starts_with('~'));
            text(&child.range).trim_start().starts_with('&') && is_whole_arg
        } else {
            false
        };

        // The parentheses of `(_.len)` say where its closure starts.
        let has_hole = || lex(text(&child.range)).tokens.iter().any(|t| t.text(text(&child.range)) == "_");

        if !is_atom || has_hole() {
            continue;
        }

        // Callee position keeps the parens: a `Path` that holds the
        // `Parens` has a sibling `Arg` (as in `(self.on_click) event` —
        // the parser wraps the parens in a `Path`, and the juxtaposed
        // argument is a sibling of that wrapper). The `Parens` itself may
        // also sit beside an `Arg` when its parent is not a `Path`.
        let parent = parent_of[id as usize];
        let has_arg_sibling = |node: u32| {
            let p = parent_of[node as usize];
            p != u32::MAX && tree.child_ids(p).iter().any(|&c| c != node && tree.node(c).kind == NodeKind::Arg)
        };

        if (parent != u32::MAX && tree.node(parent).kind == NodeKind::Path && has_arg_sibling(parent))
            || has_arg_sibling(id)
        {
            continue;
        }

        // A comment keeps the parens (the deletion would eat it). They also
        // hold an atom of several lines together.
        let inside = lex(text(&(open_node.range.end..close_node.range.start)));
        let (Some(first), Some(last)) = (inside.tokens.first(), inside.tokens.last()) else { continue };
        let is_long = first.line != 1 || last.line != first.line;

        if is_long || inside.trivia.iter().any(|t| t.kind.is_comment()) {
            continue;
        }

        let atom_start = open_node.range.end + first.range.start;
        let atom_end = open_node.range.end + last.range.end;

        // `fail"x"` would be a text with a tag.
        let is_after_word = source[..open_node.range.start].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        edits.push((open_node.range.start, atom_start, if is_after_word { " " } else { "" }));
        edits.push((atom_end, close_node.range.end, ""));
    }

    apply_edits(source, edits)
}

/// Pass 0: `.iter()` removal. Collections offer every
/// iterator method directly, so `.iter()` before them is
/// non-canonical — `orders.iter().map(f)` becomes `orders.map(f)` — and
/// `for … in` already borrows its place, so `.iter()` before a `for`
/// collection comes off too: `for x in xs.iter()` becomes `for x in xs`.
///
/// The method-call shape carries both cases: a `Member` node holds the
/// `.` and the name token, and a touching `()` opens an `Arg` inside that
/// `Member`. The pass removes the whole `.iter()` when
/// - the next token after the `()` is a `.` (the chain continues with an
///   iterator method), or
/// - the `.iter()` call is the last element of a `Path` that is a direct
///   child of a `ForStmt` (the `for`'s collection).
///
/// A bare `xs.iter()` bound to a name or used as a value elsewhere stays
/// as the author wrote it: only the two removals above are part of the one
/// spelling. `.iter_mut()` and `.into_iter()` before `for` have their own
/// rewrites below.
pub(super) fn iter_removal(source: &str) -> String {
    if gives_name(source, "iter") {
        return source.to_string();
    }

    let parse = crate::parse(source);
    let tree = &parse.tree;

    // Parent of every node, for the `for`-collection shape check.
    let mut parent_of: Vec<u32> = vec![u32::MAX; tree.nodes.len()];
    let mut stack: Vec<(u32, u32)> = vec![(tree.root, u32::MAX)];

    while let Some((id, parent)) = stack.pop() {
        if parent != u32::MAX {
            parent_of[id as usize] = parent;
        }

        for &c in tree.child_ids(id) {
            stack.push((c, id));
        }
    }

    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());
        let node = tree.node(id);

        if node.kind != NodeKind::Member {
            continue;
        }

        let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];
        // The member's tokens: `.` then the name `iter`.
        let tokens: Vec<u32> = children.iter().copied().filter(|&c| tree.node(c).kind == NodeKind::Token).collect();

        if tokens.len() < 2 || text(&tree.node(tokens[0]).range) != "." || text(&tree.node(tokens[1]).range) != "iter" {
            continue;
        }

        // The empty `()` argument list inside the member.
        let Some(&arg) = children.iter().find(|&&c| tree.node(c).kind == NodeKind::Arg) else {
            continue;
        };
        let arg_children = tree.child_ids(arg).to_vec();
        let has_open = arg_children.iter().any(|&c| {
            let child = tree.node(c);
            child.kind == NodeKind::Token && text(&child.range) == "("
        });
        let only_parens = arg_children.iter().all(|&c| {
            let child = tree.node(c);
            matches!(child.kind, NodeKind::Trivia(_)) && text(&child.range).trim().is_empty()
                || (child.kind == NodeKind::Token && (text(&child.range) == "(" || text(&child.range) == ")"))
        });

        if !has_open || !only_parens {
            continue;
        }

        let close = arg_children.iter().rev().find(|&&c| {
            let child = tree.node(c);
            child.kind == NodeKind::Token && text(&child.range) == ")"
        });
        let Some(close) = close else { continue }; // unbalanced soup
        let close = tree.node(*close);

        // Case 1: the chain continues with an iterator method — the next
        // token after the `()` is a `.` (chains may cross lines).
        let chain_continues = source[close.range.end..].chars().find(|c| !c.is_whitespace()) == Some('.');

        // Case 2: the `.iter()` call is the whole `for` collection — the
        // member is the last non-trivia child of its `Path`, and that
        // `Path` is a direct child of a `ForStmt`.
        let mut for_collection = false;
        let parent = parent_of[id as usize];

        if parent != u32::MAX && tree.node(parent).kind == NodeKind::Path {
            let last = tree
                .child_ids(parent)
                .iter()
                .copied()
                .rev()
                .find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)));
            for_collection = last == Some(id)
                && parent_of[parent as usize] != u32::MAX
                && tree.node(parent_of[parent as usize]).kind == NodeKind::ForStmt;
        }

        if chain_continues || for_collection {
            let dot = tree.node(tokens[0]).range.start;
            let before = source[..dot].trim_end_matches([' ', '\t']);
            let has_own_line = before.ends_with('\n') && source[close.range.end..].starts_with('\n');
            let start = if has_own_line { before.len() - 1 } else { dot };
            edits.push((start, close.range.end, ""));
        }
    }

    apply_edits(source, edits)
}

/// `.iter_mut()` before a `for` collection.
///
/// `for x in xs` borrows the place, `for x in &mut xs` borrows it mutably,
/// so `.iter_mut()` before a `for` collection becomes `&mut place`:
/// `for item in items.iter_mut()` → `for item in &mut items`. The pass
/// removes the whole `.iter_mut()` (the `.` token, the name token and the
/// empty `()` argument list — the same shape `iter_removal` checks) and
/// inserts `&mut ` touching the place's first token, so `&mut cart.items`
/// keeps one touching spelling.
///
/// Only the `for`-collection spelling is rewritten: there is no chain case
/// (unlike `.iter()`), so `xs.iter_mut().map(f)` and a
/// bare `xs.iter_mut()` keep their spelling.
pub(super) fn iter_mut_removal(source: &str) -> String {
    member_call_removal(source, "iter_mut", "&mut ")
}

/// `.into_iter()` before a `for` collection.
///
/// `move place` consumes the place, so `.into_iter()` before a `for`
/// collection becomes `move place`: `for item in orders.into_iter()` →
/// `for item in move orders`. Same shape and the same `for`-only
/// restriction as `iter_mut_removal`, so `orders.into_iter().map(f)` and a bare
/// `orders.into_iter()` keep their spelling.
pub(super) fn into_iter_removal(source: &str) -> String {
    member_call_removal(source, "into_iter", "move ")
}

/// The shared walk for the two `for`-collection member removals: a
/// `Member` named `method` whose only argument is an empty `()` and which is
/// the last non-trivia child of a `Path` that is a direct child of a
/// `ForStmt` gets the `.method()` removed and `insert` put touching the
/// place's first token.
pub(super) fn member_call_removal(source: &str, method: &str, insert: &str) -> String {
    if gives_name(source, method) {
        return source.to_string();
    }

    let parse = crate::parse(source);
    let tree = &parse.tree;

    let mut edits: Vec<(usize, usize, &str)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());
        let node = tree.node(id);

        if node.kind != NodeKind::Member {
            continue;
        }

        let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];
        let tokens: Vec<u32> = children.iter().copied().filter(|&c| tree.node(c).kind == NodeKind::Token).collect();

        if tokens.len() < 2 || text(&tree.node(tokens[0]).range) != "." || text(&tree.node(tokens[1]).range) != method {
            continue;
        }

        let Some(&arg) = children.iter().find(|&&c| tree.node(c).kind == NodeKind::Arg) else {
            continue;
        };
        let arg_children = tree.child_ids(arg).to_vec();
        let has_open = arg_children.iter().any(|&c| {
            let child = tree.node(c);
            child.kind == NodeKind::Token && text(&child.range) == "("
        });
        let only_parens = arg_children.iter().all(|&c| {
            let child = tree.node(c);
            matches!(child.kind, NodeKind::Trivia(_)) && text(&child.range).trim().is_empty()
                || (child.kind == NodeKind::Token && (text(&child.range) == "(" || text(&child.range) == ")"))
        });

        if !has_open || !only_parens {
            continue;
        }

        let close = arg_children.iter().rev().find(|&&c| {
            let child = tree.node(c);
            child.kind == NodeKind::Token && text(&child.range) == ")"
        });
        let Some(close) = close else { continue }; // unbalanced soup
        let close = tree.node(*close);

        // The member is the last non-trivia child of a `Path` that is a
        // direct child of a `ForStmt` (the `for`'s collection).
        let parent = parent_of_node(tree, id);

        if parent == u32::MAX || tree.node(parent).kind != NodeKind::Path {
            continue;
        }

        let path_children = tree.child_ids(parent).to_vec();
        let last = path_children.iter().copied().rev().find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)));
        let grandparent = parent_of_node(tree, parent);
        let is_for_collection =
            last == Some(id) && grandparent != u32::MAX && tree.node(grandparent).kind == NodeKind::ForStmt;
        if !is_for_collection {
            continue;
        }

        // The place's first token: the insert point for `insert`.
        let Some(&place) = path_children.iter().find(|&&c| tree.node(c).kind == NodeKind::Token) else {
            continue; // no real tokens (soup)
        };
        let place_start = tree.node(place).range.start;

        edits.push((place_start, place_start, insert));
        edits.push((tree.node(tokens[0]).range.start, close.range.end, ""));
    }

    apply_edits(source, edits)
}

/// `match &x` becomes `match x`. A place
/// after `match` is borrowed, so the shared borrow `&` is redundant; `&mut`
/// (the mutable borrow) and `move` (the consume) are the canonical spellings
/// and stay. When the first non-trivia child after the `match` token of a
/// `MatchExpr` is a `Prefix` whose operator token is `&` not followed by
/// `mut`, the `&` token and the spaces after it are removed (`match &x` becomes `match x`, never `match  x`). A nested
/// `&&x` loses its outer `&` in this pass and its inner one in the next
/// format round, so the result is idempotent. The rewrite is a token-range
/// edit, so it works on broken code too.
pub(super) fn match_borrow_removal(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];
    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());

        if tree.node(id).kind != NodeKind::MatchExpr {
            continue;
        }

        // The scrutinee: the first non-trivia child after the `match` token.
        let mut seen_match = false;
        let mut scrutinee = None;

        for &c in &children {
            let child = tree.node(c);

            if child.kind == NodeKind::Token {
                if text(&child.range) == "match" {
                    seen_match = true;
                } else if seen_match {
                    break;
                }
            } else if seen_match && !matches!(child.kind, NodeKind::Trivia(_)) {
                scrutinee = Some(c);
                break;
            }
        }

        let Some(scrutinee) = scrutinee else { continue };

        if tree.node(scrutinee).kind != NodeKind::Prefix {
            continue; // no `&` at all (`match x`, `match move x`, …)
        }

        let pre_children = tree.child_ids(scrutinee).to_vec();
        let Some(amp_idx) = pre_children.iter().position(|&c| {
            let child = tree.node(c);
            child.kind == NodeKind::Token && text(&child.range) == "&"
        }) else {
            continue; // a `*`, `-` or `!` prefix, not a borrow
        };
        // `&mut place` borrows the place mutably: the `mut` stays.
        let mut_kept = pre_children
            .iter()
            .skip(amp_idx + 1)
            .find_map(|&c| {
                let child = tree.node(c);

                if matches!(child.kind, NodeKind::Trivia(_)) {
                    None
                } else if child.kind == NodeKind::Token && text(&child.range) == "mut" {
                    Some(true)
                } else {
                    Some(false)
                }
            })
            .unwrap_or(false);
        if mut_kept {
            continue;
        }

        // The gap between `match` and `&` stays, as the one space before the
        // operand.
        let amp = &tree.node(pre_children[amp_idx]).range;
        let after = &source[amp.end..];
        let end = source.len() - after.trim_start_matches([' ', '\t']).len();
        edits.push((amp.start, end, ""));
    }

    apply_edits(source, dedupe_by_range(edits))
}
