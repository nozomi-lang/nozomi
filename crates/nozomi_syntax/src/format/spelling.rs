//! Other spellings of a construct become the one canonical spelling.

use super::view::gives_name;
use super::*;
use crate::tree::Tree;

/// `unless` removal. `unless` is not a keyword;
/// `if !` is the one way to negate, so every ident `unless` becomes `if !`.
/// A `.unless` member access (the token after a `.`) is a name, not the
/// removed construct, and stays. The rewrite is a token-range edit, so it
/// works on broken code too; the original gap between `unless` and its
/// condition is kept, giving `if !cond` when the author wrote `unless cond`.
///
/// A file that gives the name `unless` to something of its own keeps it.
pub(super) fn unless_removal(source: &str) -> String {
    if !source.contains("unless") || gives_name(source, "unless") {
        return source.to_string();
    }

    let lexed = lex(source);
    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();

    for (index, token) in lexed.tokens.iter().enumerate() {
        if token.kind != TokenKind::Ident || source[token.range.clone()] != *"unless" || token.multiline {
            continue;
        }

        // `foo.unless` is a member access (a field named `unless`).
        if index > 0 && lexed.tokens[index - 1].kind == TokenKind::Punct(Punct::Dot) {
            continue;
        }

        // `if !` touches its operand: a plain-whitespace gap on the same
        // line between `unless` and the condition is consumed by the
        // rewrite (`if !open`, never `if ! open`).
        let mut end = token.range.end;

        if let Some(next) = lexed.tokens.get(index + 1) {
            if next.line == token.line && !next.multiline {
                let gap = &source[token.range.end..next.range.start];

                if gap.chars().all(|c| c == ' ' || c == '\t') {
                    end = next.range.start;
                }
            }
        }

        edits.push((token.range.start, end, "if !"));
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// `let _ = queue.pop` → `_ = queue.pop`. A `let … in` stays.
pub(super) fn discard_spelling(source: &str) -> String {
    let lexed = lex(source);
    let mut edits = Vec::new();

    for (i, three) in lexed.tokens.windows(3).enumerate() {
        let is_discard = three[0].kind == TokenKind::Keyword(Keyword::Let)
            && source[three[1].range.clone()] == *"_"
            && three[2].kind == TokenKind::Punct(Punct::Assign);
        let mut line = lexed.tokens[i..].iter().take_while(|t| t.line == three[0].line);

        if is_discard && !line.any(|t| t.kind == TokenKind::Keyword(Keyword::In)) {
            edits.push((three[0].range.start, three[1].range.start, ""));
        }
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// The closure rewrites: `function` and `(+)`.
///
/// A closure whose whole body matches on its one parameter is
/// written `function` — `fun slot -> match slot with` → `function`, with
/// the arms following indented below it (the indentation pass owns their
/// width; `function` opens a block). The scrutinee must be the
/// parameter itself (compared by token text, so a tuple or struct pattern
/// matches too), no arm may use its names (`function` has none), the
/// match must be the closure's whole body, and the
/// first arm must start on its own line — the canonical spelling is
/// one arm per line, and `function` opens its block on the break. A
/// `move fun` / `async fun` wraps this Closure in an outer one whose first
/// token is `move` / `async`, so the outer is skipped and the inner still
/// rewrites, to `move function` / `async function`.
///
/// A closure that only applies an operator to its two parameters
/// becomes the operator reference — `fun a b -> a + b` → `(+)`. The body
/// must be exactly `param1 <op> param2`: the operands are the parameters
/// themselves, in parameter order. A swapped pair (`fun a b -> b - a`)
/// keeps its spelling — `(−)` takes its arguments in order and there is no
/// currying to flip them; a one-operand closure (`fun x -> x + 1`)
/// is not a single operator application either.
///
/// A comment inside the rewritten span keeps the author's spelling (the
/// rewrite would eat it). The rewrite is idempotent: the result holds no
/// `fun … -> match …` or `fun a b -> a <op> b` closure.
///
/// A `move fun` or `async fun` can become a `function` too, but not an operator:
/// `move (+)` isn't Nozomi.
pub(super) fn closure_canonicalization(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let text = |r: &std::ops::Range<usize>| tree.source[r.clone()].to_string();

    // The concatenation of every token text below `node`, trivia-free —
    // the comparison of a parameter against its scrutinee/operands.
    let token_text = |node: u32| -> String {
        let mut out = String::new();
        let mut stack = vec![node];

        while let Some(id) = stack.pop() {
            let child = tree.node(id);

            if child.kind == NodeKind::Token {
                out.push_str(&tree.source[child.range.clone()]);
            }

            for &c in tree.child_ids(id) {
                stack.push(c);
            }
        }

        out
    };

    let real_children = |id: u32| -> Vec<u32> {
        tree.child_ids(id).iter().copied().filter(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_))).collect()
    };

    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());

        if tree.node(id).kind != NodeKind::Closure {
            continue;
        }

        let real = real_children(id);
        // The first token must be `fun`: `function` is already canonical,
        // and `move fun` / `async fun` wrap this Closure in an outer one
        // (whose own walk skips it on the `move` / `async` token).
        let Some(&first) = real.first() else { continue };
        let first_node = tree.node(first);

        if first_node.kind != NodeKind::Token || text(&first_node.range) != "fun" {
            continue;
        }

        // The `->` token splits the parameters from the body.
        let Some(arrow_at) = real.iter().position(|&c| {
            let child = tree.node(c);
            child.kind == NodeKind::Token && text(&child.range) == "->"
        }) else {
            continue;
        };
        let params = &real[1..arrow_at];
        let body = &real[arrow_at + 1..];

        // `function`.
        if params.len() == 1
            && matches!(tree.node(params[0]).kind, NodeKind::Param | NodeKind::Params)
            && body.len() == 1
        {
            let body_node = body[0];

            let match_node = match tree.node(body_node).kind {
                NodeKind::MatchExpr => Some(body_node),
                // The parser wraps every atom in a `Path`.
                NodeKind::Path => {
                    let inner = real_children(body_node);

                    if inner.len() == 1 && tree.node(inner[0]).kind == NodeKind::MatchExpr {
                        Some(inner[0])
                    } else {
                        None
                    }
                }
                _ => None,
            };

            let Some(match_node) = match_node else { continue };
            let match_children = real_children(match_node);
            // `match` token, one scrutinee, `with` token, one Block.
            let m0 = tree.node(match_children[0]);

            if m0.kind != NodeKind::Token || text(&m0.range) != "match" {
                continue;
            }

            let Some(with_at) = match_children.iter().position(|&c| {
                let child = tree.node(c);
                child.kind == NodeKind::Token && text(&child.range) == "with"
            }) else {
                continue;
            };

            if with_at < 2 {
                continue;
            }

            let scrutinee = &match_children[1..with_at];

            if scrutinee.len() != 1 {
                continue;
            }

            let block = &match_children[with_at + 1..];

            if block.len() != 1 || tree.node(block[0]).kind != NodeKind::Block {
                continue;
            }

            let arms = real_children(block[0]);

            if arms.is_empty() || !arms.iter().all(|&c| tree.node(c).kind == NodeKind::Arm) {
                continue;
            }

            // The body matches on the parameter itself.
            if token_text(params[0]) != token_text(scrutinee[0]) {
                continue;
            }

            let param = &source[tree.node(params[0]).range.clone()];
            let names: Vec<Token> = lex(param).tokens.into_iter().filter(|t| t.kind == TokenKind::Ident).collect();

            if arms.iter().any(|&arm| names.iter().any(|name| arm_uses(tree, arm, name.text(param)))) {
                continue;
            }

            // One arm per line: the first arm starts below the `with` line.
            let with_tok = tree.node(match_children[with_at]);
            let Some(arm_span) = token_span(tree, arms[0]) else { continue };

            if line_of(source, arm_span.0) == line_of(source, with_tok.range.end) {
                continue;
            }

            let span_start = tree.node(first).range.start;
            let span = &source[span_start..with_tok.range.end];

            if span.contains("//") || span.contains("/*") {
                continue;
            }

            edits.push((span_start, with_tok.range.end, "function".to_string()));
            continue;
        }

        // `(op)`.
        let before = source[..tree.node(id).range.start].trim_end();

        if before.ends_with("move") || before.ends_with("async") {
            continue;
        }

        if params.len() == 2 && body.len() == 2 {
            // Each parameter is one identifier token.
            let single_ident = |p: u32| -> bool {
                let kids = real_children(p);
                kids.len() == 1 && tree.node(kids[0]).kind == NodeKind::Token
            };

            if !single_ident(params[0]) || !single_ident(params[1]) {
                continue;
            }

            // The body is `param1 <op> param2`.
            if tree.node(body[0]).kind != NodeKind::Path {
                continue;
            }

            if tree.node(body[1]).kind != NodeKind::BinOp {
                continue;
            }

            let rhs_children = real_children(body[1]);

            if rhs_children.len() != 2 {
                continue;
            }

            let op_tok = tree.node(rhs_children[0]);

            if op_tok.kind != NodeKind::Token {
                continue;
            }

            if token_text(body[0]) != token_text(params[0]) || token_text(rhs_children[1]) != token_text(params[1]) {
                continue;
            }

            let Some(end) = token_span(tree, body[1]).map(|s| s.1) else {
                continue;
            };
            let span_start = tree.node(first).range.start;
            let span = &source[span_start..end];

            if span.contains("//") || span.contains("/*") {
                continue;
            }

            // `f (fun a b -> a + b)` has the parentheses already.
            let has_parens = (source[..span_start].ends_with(" (") || source[..span_start].ends_with("\n("))
                && source[end..].starts_with(')');
            let around = usize::from(has_parens);
            edits.push((span_start - around, end + around, format!("({})", text(&op_tok.range))));
        }
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Can this arm mean the `name` from outside it? Not if its pattern gives that
/// name to something. Every word counts, also in a string, which can have a
/// `#{name}`.
fn arm_uses(tree: &Tree, arm: u32, name: &str) -> bool {
    let text = |id: u32| &tree.source[tree.node(id).range.clone()];
    let is_new = |id: u32| {
        let tokens = lex(text(id)).tokens;
        let is_punct = |i: usize, punct| tokens.get(i).is_some_and(|t| t.kind == TokenKind::Punct(punct));
        // `{ name: other }` only reads the field.
        let is_field = |i: usize| is_punct(i + 1, Punct::Colon) || (i > 0 && is_punct(i - 1, Punct::Dot));
        tokens.iter().enumerate().any(|(i, t)| t.text(text(id)) == name && !is_field(i))
    };
    let is_used = |id: u32| {
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        text(id).match_indices(name).any(|(at, _)| {
            let (before, after) = (&text(id)[..at], &text(id)[at + name.len()..]);
            let is_field = before.ends_with('.') && !before.ends_with("..");
            !before.ends_with(is_word) && !after.starts_with(is_word) && !is_field
        })
    };
    let (patterns, rest): (Vec<u32>, Vec<u32>) =
        tree.child_ids(arm).iter().partition(|&&c| tree.node(c).kind == NodeKind::Pattern);
    !patterns.into_iter().any(is_new) && rest.into_iter().any(is_used)
}

/// The labelled `?` replaces `.map_err` / `.ok_or`
/// (`.map_err(E::V)?` and `.ok_or(E::V)?` are non-canonical, unlike the
/// other combinators, and `?` still passes on or wraps an error on its
/// own).
///
/// The shape is the method-call one the removal passes already use: a
/// `Member` named `map_err` or `ok_or` whose `Arg` is exactly `( path )`,
/// where the inner path is `ident (:: ident)+` (at least one `::`, so the
/// argument is a variant constructor, not a bare value). When that call
/// ends the operand of a `try` with no label of its own, the
/// `.map_err(…)` is replaced by ` else .V`, with `V` the path's last
/// segment: `try result.map_err(ShipError::Label)` becomes `try result
/// else .Label`. Without a `try`, with an argument that is not an `E::V`
/// path, or where the next `else` belongs to an `if` or a `let`, the call
/// keeps its spelling.
///
/// The rewrite is a token-range edit, so it works on broken code too, and
/// is idempotent: the result holds no `map_err`/`ok_or` member.
pub(super) fn labelled_try_removal(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    // Where each `try` ends.
    let mut tries: Vec<usize> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());
        let node = tree.node(id);

        if node.kind == NodeKind::Try {
            tries.push(source[..node.range.end].trim_end().len());
        }

        if node.kind != NodeKind::Member {
            continue;
        }

        let tokens: Vec<u32> = children.iter().copied().filter(|&c| tree.node(c).kind == NodeKind::Token).collect();

        if tokens.len() < 2
            || text(&tree.node(tokens[0]).range) != "."
            || !matches!(text(&tree.node(tokens[1]).range), "map_err" | "ok_or")
            || gives_name(source, text(&tree.node(tokens[1]).range))
        {
            continue;
        }

        let Some(&arg) = children.iter().find(|&&c| tree.node(c).kind == NodeKind::Arg) else {
            continue;
        };
        // The argument is exactly `( path )`: `(`, one inner Arg, `)`.
        let arg_children: Vec<u32> = tree
            .child_ids(arg)
            .iter()
            .copied()
            .filter(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
            .collect();
        if arg_children.len() != 3 {
            continue;
        }

        let paren = |c: u32| {
            tree.node(c).kind == NodeKind::Token
                && (text(&tree.node(c).range) == "(" || text(&tree.node(c).range) == ")")
        };

        if !paren(arg_children[0]) || !paren(arg_children[2]) || tree.node(arg_children[1]).kind != NodeKind::Arg {
            continue;
        }

        // The inner argument is exactly one Path of `ident (:: ident)+`.
        let inner: Vec<u32> = tree
            .child_ids(arg_children[1])
            .iter()
            .copied()
            .filter(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
            .collect();
        if inner.len() != 1 || tree.node(inner[0]).kind != NodeKind::Path {
            continue;
        }

        let path_tokens: Vec<u32> =
            tree.child_ids(inner[0]).iter().copied().filter(|&c| tree.node(c).kind == NodeKind::Token).collect();
        if path_tokens.is_empty() {
            continue;
        }

        let mut saw_colon_colon = false;
        let mut expect_ident = true;

        for &t in &path_tokens {
            let t_text = text(&tree.node(t).range);
            let ok = if expect_ident { t_text != "::" } else { t_text == "::" };

            if !ok {
                break;
            }

            if t_text == "::" {
                saw_colon_colon = true;
            }

            expect_ident = !expect_ident;
        }

        if !saw_colon_colon || expect_ident {
            continue; // not `ident (:: ident)+`, or unbalanced soup
        }

        let variant = text(&tree.node(*path_tokens.last().unwrap()).range).to_string();
        // A `try` must end with this call, and the next word must not be
        // the `else` of an `if` or a `let`.
        let end = tree.node(arg_children[2]).range.end;

        if !tries.contains(&end) || source[end..].trim_start().starts_with("else") {
            continue;
        }

        edits.push((tree.node(tokens[0]).range.start, end, format!(" else .{variant}")));
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// `*score = 0` on a binding becomes `score = 0`.
///
/// A name bound through `&mut` stands for the place itself, so the `*` of an
/// assignment to a bound name is removed: `*score = 0` and `*score += 1`
/// become `score = 0` and `score += 1`, spaced spellings (`* score = 0`)
/// included. The target must be a single identifier — `*self.score = 0` (a
/// field: an explicit dereference of a reference value) and a
/// parenthesised target keep their `*`, and a `*` that prefixes an
/// expression (`let y = *x`) is never touched: `*` remains for reads.
///
/// A write through a raw pointer keeps its `*`. The formatter cannot
/// see types, but such a write is always inside `unsafe`, so every `*x = …`
/// there stays.
pub(super) fn deref_assign_removal(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let mut edits: Vec<(usize, usize, &str)> = Vec::new();

    let is_unsafe = |kind| kind == NodeKind::Unsafe;
    let unsafe_parts: Vec<_> = tree.nodes.iter().filter(|n| is_unsafe(n.kind)).map(|n| n.range.clone()).collect();

    // Walk with parents; an `AssignStmt`'s left-hand side is the sibling
    // Prefix in front of it (`statement` parses the expression first, then
    // opens the AssignStmt around the operator and the right-hand side).
    let mut stack: Vec<(u32, u32)> = vec![(tree.root, u32::MAX)];

    while let Some((id, parent)) = stack.pop() {
        let children = tree.child_ids(id).to_vec();

        for &c in &children {
            stack.push((c, id));
        }

        // The AssignStmt's left-hand side is a sibling in its parent's
        // children, so the walk needs the parent, not the node's children.
        if tree.node(id).kind != NodeKind::AssignStmt || parent == u32::MAX {
            continue;
        }

        let start = tree.node(id).range.start;

        if unsafe_parts.iter().any(|part| part.contains(&start)) {
            continue;
        }

        // The non-trivia sibling just before the AssignStmt.
        let siblings = tree.child_ids(parent).to_vec();
        let Some(index) = siblings.iter().position(|&c| c == id) else {
            continue;
        };
        let Some(lhs) =
            siblings[..index].iter().copied().rev().find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
        else {
            continue;
        };

        if tree.node(lhs).kind != NodeKind::Prefix {
            continue;
        }

        let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];
        let lhs_children = tree.child_ids(lhs).to_vec();
        // The operator token must be `*` (the only token a Prefix holds).
        let Some(star) = lhs_children.iter().copied().find(|&c| {
            let child = tree.node(c);
            child.kind == NodeKind::Token && text(&child.range) == "*"
        }) else {
            continue;
        };
        let Some(operand) = lhs_children.iter().copied().find(|&c| tree.node(c).kind == NodeKind::Path) else {
            continue;
        };
        // The operand is a single identifier: its Path has exactly one
        // non-trivia child, a Token (`*self.score` holds a Member and
        // keeps its `*`).
        let real: Vec<u32> = tree
            .child_ids(operand)
            .iter()
            .copied()
            .filter(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
            .collect();
        if real.len() != 1 || tree.node(real[0]).kind != NodeKind::Token {
            continue;
        }

        let operand_start = tree.node(real[0]).range.start;
        let star_start = tree.node(star).range.start;
        // Drop the `*` and any space between it and the name; the newline
        // or indentation ahead of the Prefix stays.
        edits.push((star_start, operand_start, ""));
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Pass 0: a literal's type suffix moves to the binding: types go on
/// the binding (`let n: u32 = 0`) or come from context, and suffixes like
/// `0_u32` don't exist canonically. The lexer keeps the suffix inside the Literal token
/// (`0_u32` is one token), so this pass reads it from the token text. The
/// suffix is deleted everywhere;
/// when the literal is the direct value of a `let` binding with no type
/// annotation, `: type` is inserted after the pattern (`let mut count =
/// 0_u32` → `let mut count: u32 = 0`). When the binding already has an
/// annotation, or the literal is not a binding's direct value, the suffix
/// is only deleted (the type comes from context or the annotation).
pub(super) fn literal_suffix_removal(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    // (node, parent, grandparent).
    let mut stack: Vec<(u32, u32, u32)> = vec![(tree.root, u32::MAX, u32::MAX)];

    while let Some((id, parent, grandparent)) = stack.pop() {
        let children = tree.child_ids(id).to_vec();

        for &c in &children {
            stack.push((c, id, parent));
        }

        let node = tree.node(id);

        if node.kind != NodeKind::Token {
            continue;
        }

        let bytes = tree.source.as_bytes();
        let range = node.range.clone();

        // A literal starts with a digit (`0_u32`, `0x_ff`, `1.5`).
        if !bytes.get(range.start).is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }

        let text = &tree.source[range.clone()];
        let Some(suffix) = crate::parser::suffix_start(text) else {
            continue;
        };
        let type_name = &text[suffix + 1..];

        // Move the type onto the binding when this literal is the value of
        // a `let` that has no annotation yet. The parser wraps every atom
        // in a `Path` node (pre-existing shape), so the literal's parent
        // is that Path and the grandparent is the LetStmt.
        if parent != u32::MAX
            && grandparent != u32::MAX
            && tree.node(parent).kind == NodeKind::Path
            && tree.node(grandparent).kind == NodeKind::LetStmt
        {
            let siblings = tree.child_ids(grandparent).to_vec();
            let has_annotation = siblings.iter().any(|&c| tree.node(c).kind == NodeKind::TypeAnnot);
            // The Path must be the binding's value: every other child of the
            // LetStmt is trivia, the pattern, a keyword (`let`/`mut`) or the
            // `=` token — nothing else.
            let is_value = siblings.contains(&parent)
                && siblings.iter().copied().all(|c| {
                    let n = tree.node(c);

                    match n.kind {
                        NodeKind::Trivia(_) | NodeKind::Pattern => true,
                        NodeKind::Path => c == parent,
                        NodeKind::Token => {
                            let t = &tree.source[n.range.clone()];
                            c == parent || t == "let" || t == "mut" || t == "="
                        }
                        _ => false,
                    }
                });
            if !has_annotation && is_value {
                if let Some(pattern) = siblings.iter().copied().find(|&c| tree.node(c).kind == NodeKind::Pattern) {
                    edits.push((tree.node(pattern).range.end, tree.node(pattern).range.end, format!(": {type_name}")));
                }
            }
        }

        // Delete `_suffix`; the digits stay. `1_f64` is `1.0`: a `1` is whole.
        let is_whole = !text[..suffix].contains(['.', 'e', 'E']);
        let point = if type_name.starts_with('f') && is_whole { ".0" } else { "" };
        edits.push((range.start + suffix, range.end, point.to_string()));
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Rewrites **`.into()` → `Target::from x`**: there is no `.into()` and no
/// `as` cast. A conversion always names its target, and the formatter can see
/// the target only where it is written: the type annotation of the binding
/// or definition the `.into()` is the value of (the type goes on the
/// binding). The rewrite replaces the `.into()` member call with
/// `Target::from `, written touching the operand: `let x: String =
/// y.into()` → `let x: String = String::from y`.
///
/// Shapes handled (all verified with `dump_trees`):
/// - the value `Path` is a direct child of its owner — a statement binding
///   (`LetStmt`), a definition or impl binding (`Def`, through its
///   `DefBody`) and a `const` item (`ConstItem`, whose annotation is a
///   `Type` node). A multi-line value — a deeper line after `=` opens a
///   Block — keeps its spelling, like `literal_suffix_removal`.
/// - the touching form (`y.into()`: the empty `()` is an `Arg` inside the
///   `Member`) and the juxtaposed spaced form (`y.into ()`: the `()` is an
///   `Arg` sibling of the `Path` — `call_parens` leaves it alone,
///   because its `Arg` branch wants a `Path` parent).
/// - an operand chain (`self.raw.into()` → `String::from self.raw`): the
///   insert goes before the operand's first non-trivia child (the node's own
///   range starts at its spaces) and the `.into()` `Member` — the last non-trivia child of the
///   `Path` — goes with its leading gap.
///
/// Guards:
/// - the owner's annotation must be exactly one token whose text starts
///   with an ASCII letter (`String`, `u32`): a generics annotation
///   (`Vector<u32>` — a `Generics` node), an optional annotation
///   (`String?` — two tokens) and no annotation at all keep their spelling
///   (see below).
/// - the operand→dot gap and the `into`→`()` gap must be whitespace on one
///   line, and the `()` must hold only whitespace trivia: a comment keeps
///   the author's spelling (the rewrite would eat it).
/// - `.try_from()` has no non-canonical form, so nothing rewrites it here.
///
/// Every other `.into()` keeps its spelling: the formatter cannot see
/// inference (`let x = y.into()`) or the type of a parameter
/// (`push (z.into ())`).
pub(super) fn into_removal(source: &str) -> String {
    if gives_name(source, "into") {
        return source.to_string();
    }

    let parse = crate::parse(source);
    let tree = &parse.tree;
    let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    // An empty `()` argument: every token under the `Arg` is exactly `(`
    // then `)`, and every non-token leaf is whitespace trivia — a comment
    // keeps the author's spelling. The juxtaposed form wraps the `()` in a
    // `Path`/`Parens` (every atom is a Path), so the check walks the `Arg`.
    let empty_arg = |arg: u32| -> bool {
        let mut tokens: Vec<u32> = Vec::new();
        let mut stack = vec![arg];
        let mut ok = true;

        while let Some(id) = stack.pop() {
            for &c in tree.child_ids(id) {
                let node = tree.node(c);

                match node.kind {
                    NodeKind::Token => tokens.push(c),
                    NodeKind::Trivia(TriviaKind::Whitespace) => {}
                    NodeKind::Path | NodeKind::Parens => stack.push(c),
                    _ => ok = false,
                }
            }
        }

        ok && tokens.len() == 2 && text(&tree.node(tokens[0]).range) == "(" && text(&tree.node(tokens[1]).range) == ")"
    };

    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());
        let node = tree.node(id);

        if node.kind != NodeKind::Member {
            continue;
        }

        // A member whose tokens are exactly `.` and `into`.
        let tokens: Vec<u32> = children.iter().copied().filter(|&c| tree.node(c).kind == NodeKind::Token).collect();

        if tokens.len() != 2 || text(&tree.node(tokens[0]).range) != "." || text(&tree.node(tokens[1]).range) != "into"
        {
            continue;
        }

        // The gap before the dot — the `Member`'s leading trivia — must be
        // whitespace on one line; a comment or a line break keeps the
        // author's spelling (the rewrite would eat it).
        let dot = tokens[0];
        if children.iter().copied().take_while(|&c| c != dot).any(|c| {
            let node = tree.node(c);
            !(matches!(node.kind, NodeKind::Trivia(TriviaKind::Whitespace))
                && source[node.range.clone()].chars().all(|c| c == ' ' || c == '\t'))
        }) {
            continue;
        }

        // The `Member` is the last non-trivia child of a `Path`, with an
        // operand before it.
        let path = parent_of_node(tree, id);

        if path == u32::MAX || tree.node(path).kind != NodeKind::Path {
            continue;
        }

        let path_children = tree.child_ids(path).to_vec();
        let last = path_children.iter().copied().rev().find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)));
        let Some(operand) = path_children.iter().copied().find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
        else {
            continue; // no operand (soup)
        };

        if last != Some(id) || operand == id {
            continue;
        }

        // The operand's effective start: its first non-trivia child's start
        // — whitespace between tokens is a Trivia child inside the
        // operand's node.
        let operand_start = tree
            .child_ids(operand)
            .iter()
            .copied()
            .find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
            .map(|c| tree.node(c).range.start)
            .unwrap_or(tree.node(operand).range.start);

        // The owner of the value position: a statement binding (`LetStmt`),
        // a definition's body (`DefBody`, under a `Def`) or a `const` item's
        // value (`ConstItem`). A multi-line value (a Block) keeps its
        // spelling, like `literal_suffix_removal`.
        let path_parent = parent_of_node(tree, path);

        let owner = if path_parent != u32::MAX && tree.node(path_parent).kind == NodeKind::DefBody {
            parent_of_node(tree, path_parent)
        } else {
            path_parent
        };

        if owner == u32::MAX
            || !matches!(tree.node(owner).kind, NodeKind::LetStmt | NodeKind::Def | NodeKind::ConstItem)
        {
            continue;
        }

        // The annotation names the target: exactly one token whose text
        // starts with an ASCII letter.
        let annot = tree
            .child_ids(owner)
            .iter()
            .copied()
            .find(|&c| matches!(tree.node(c).kind, NodeKind::TypeAnnot | NodeKind::Type));
        let Some(annot) = annot else { continue };
        let real: Vec<u32> = tree
            .child_ids(annot)
            .iter()
            .copied()
            .filter(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
            .collect();
        if real.len() != 1 || tree.node(real[0]).kind != NodeKind::Token {
            continue;
        }

        let target = text(&tree.node(real[0]).range);

        if !target.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            continue;
        }

        // The deletion end: the touching form's `()` is inside the `Member`;
        // the juxtaposed spaced form's empty `()` is the `Path`'s
        // next non-trivia sibling.
        let deletion_end = match children.iter().copied().find(|&c| tree.node(c).kind == NodeKind::Arg) {
            Some(arg) => {
                if !empty_arg(arg) {
                    continue; // `y.into(x)`: `into` takes no argument
                }

                let close = tree.child_ids(arg).iter().copied().rev().find(|&c| {
                    let node = tree.node(c);
                    node.kind == NodeKind::Token && text(&node.range) == ")"
                });
                let Some(close) = close else { continue }; // unbalanced soup
                tree.node(close).range.end
            }
            None => {
                let owner_children = tree.child_ids(path_parent).to_vec();
                let Some(pos) = owner_children.iter().position(|&c| c == path) else {
                    continue;
                };
                let next = owner_children[pos + 1..]
                    .iter()
                    .copied()
                    .find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)));
                let Some(next) = next else { continue };

                if tree.node(next).kind != NodeKind::Arg || !empty_arg(next) {
                    continue;
                }

                // The gap between the `Member` and the `()` must be
                // whitespace on one line.
                if !source[tree.node(id).range.end..tree.node(next).range.start].chars().all(|c| c == ' ' || c == '\t')
                {
                    continue;
                }

                tree.node(next).range.end
            }
        };

        // `Target::from ` touching the operand; the `.into()` goes with its
        // leading gap and its `()`.
        edits.push((operand_start, operand_start, format!("{target}::from ")));
        edits.push((tree.node(id).range.start, deletion_end, String::new()));
    }

    apply_edits(source, edits)
}

/// `Status::Pending` becomes `.Pending` wherever
/// that resolves. `.V` resolves to the one enum in scope that has
/// a variant of that name; when two enums do, the error names both and the
/// path picks one, so the path form is canonical there. The formatter
/// cannot see the whole scope, so the guard is file-local: the enums
/// declared in this file (an `enum` item's name is the token after the
/// `enum` keyword; each `|` line's first token after `|` is a variant
/// name) go into a variant-name → enum-names map, and a path whose
/// non-trivia children are exactly the three tokens `E`, `::`, `V` — both
/// names starting with a capital letter (PascalCase) — is
/// rewritten to `.V` exactly when the map has one enum named `E` declaring
/// `V`. The gap between the tokens must be whitespace on one line (the
/// rewrite replaces `E::` with `.` and would eat a comment or a line
/// break); anything else — an undeclared variant (`Job::Queued`,
/// `T::IS_COPY`, `sqlite::SQLITE_OK`), a qualified path, a member chain,
/// a generics list, `Self::Pending`, a `use`-imported enum — keeps its
/// spelling. Idempotent: `.V` is a `Variant`, not a three-token `Path`.
pub(super) fn variant_path_removal(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];

    // The file-local scope: a variant name and the enums declared in this
    // file that carry it.
    let mut owners: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());

        if tree.node(id).kind != NodeKind::EnumItem {
            continue;
        }

        // The enum's name is the first token after the `enum` keyword.
        let tokens: Vec<u32> = children.iter().copied().filter(|&c| tree.node(c).kind == NodeKind::Token).collect();
        let Some(&name_id) = tokens.get(1) else {
            continue;
        };
        let name = text(&tree.node(name_id).range).to_string();
        // Every `|` line under the enum names a variant; the
        // variant's name is the token after the `|`.
        let mut vstack: Vec<u32> = vec![id];

        while let Some(vid) = vstack.pop() {
            let vchildren = tree.child_ids(vid).to_vec();
            vstack.extend(vchildren.iter().copied());

            if tree.node(vid).kind != NodeKind::EnumVariant {
                continue;
            }

            let vtokens: Vec<u32> =
                vchildren.iter().copied().filter(|&c| tree.node(c).kind == NodeKind::Token).collect();
            if let Some(&vname_id) = vtokens.get(1) {
                let vname = text(&tree.node(vname_id).range).to_string();
                owners.entry(vname).or_default().push(name.clone());
            }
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

        // Exactly three token children — `E`, `::`, `V` — and no other
        // non-trivia child: a generics list or a member chain keeps the
        // author's spelling.
        let sig: Vec<u32> =
            children.iter().copied().filter(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_))).collect();
        if sig.len() != 3 || !sig.iter().all(|&c| tree.node(c).kind == NodeKind::Token) {
            continue;
        }

        let e = text(&tree.node(sig[0]).range);

        if text(&tree.node(sig[1]).range) != "::" {
            continue;
        }

        let v = text(&tree.node(sig[2]).range);

        if !e.chars().next().is_some_and(|c| c.is_uppercase()) || !v.chars().next().is_some_and(|c| c.is_uppercase()) {
            continue;
        }

        // The gap between the tokens is whitespace on one line: the
        // rewrite replaces `E::` with `.` and would eat a comment or a
        // line break.
        let gap = &source[tree.node(sig[0]).range.end..tree.node(sig[2]).range.start];

        if !gap.replace("::", "").chars().all(|c| c == ' ' || c == '\t') {
            continue;
        }

        // `.V` resolves: exactly one enum in the file declares the
        // variant, and the path names it.
        let Some(enums) = owners.get(v) else {
            continue;
        };

        if enums.len() != 1 || enums[0] != e {
            continue;
        }

        edits.push((tree.node(sig[0]).range.start, tree.node(sig[2]).range.start, "."));
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Rewrites **`.clone()` on an `Rc` → `.share()`**:
/// `Rc` and `Arc` don't implement `Clone`, so `.clone()` always means a
/// real copy. On an `Rc`/`Arc` the increment is the reference-count
/// `.share()`. The formatter cannot see types, so the guard is file-local,
/// as in other passes.
///
/// Pass 1 collects the names bound to an `Rc`/`Arc` in this file:
/// - a binding whose annotation opens an `Rc` or `Arc` generics list
///   (`let texture: Arc<Texture> = …` — the annotation's real children are
///   the `Rc`/`Arc` token and a `Generics` node);
/// - a binding whose value is an `Rc::new` / `Arc::new` path (the three
///   tokens in a row, the `Box::new` guard's shape — `let clicks = Rc::new
///   (…)`).
///
/// Pass 2 renames the `clone` token to `share` on a `Member` whose tokens
/// are exactly `.` `clone`, whose empty `()` has one of the two shapes
/// (`into_removal`'s: the touching form's `Arg` inside the `Member`, or
/// the juxtaposed spaced form's empty `Arg` sibling of the `Path`),
/// and whose `Path`'s first non-trivia child is a single Token whose text
/// is one of the collected names, with the `Member` as the next
/// non-trivia child — the receiver is exactly one such name. The rewrite is
/// a token-range edit on the method name only, so gaps, comments and the
/// spacing passes are untouched, and the pass is idempotent (no `clone`
/// member is left).
///
/// Kept, with the reason: a `.clone()` on any other name — a deep copy is
/// still `.clone()` (as in `pixels.clone()`), and a file without an
/// `Rc`/`Arc` binding rewrites nothing; a receiver chain or field
/// (`self.texture.clone()`, `make ().clone()`) — the formatter cannot see
/// the field's type; a `.clone()` with an argument, a comment inside the
/// `()`, or a non-whitespace gap between the member and its `()`; and a
/// parameter type from the `.nzi` (`push (z.clone ())`), which this file
/// doesn't show.
///
/// A `.clone()` on a field or a chain keeps its spelling: the formatter cannot
/// see the type of `self.texture`.
pub(super) fn rc_clone_removal(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];

    // Pass 1: the names bound to an `Rc` or `Arc` in this file.
    let mut rc_names: Vec<String> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());

        if tree.node(id).kind != NodeKind::LetStmt {
            continue;
        }

        // The binding's name: the first token inside its Pattern.
        let name = children.iter().copied().find(|&c| tree.node(c).kind == NodeKind::Pattern).and_then(|pattern| {
            tree.child_ids(pattern)
                .iter()
                .copied()
                .find(|&c| tree.node(c).kind == NodeKind::Token)
                .map(|c| text(&tree.node(c).range).to_string())
        });
        let Some(name) = name else { continue };

        // The annotation: a token `Rc` or `Arc` followed by a generics
        // list.
        let annotated = children
            .iter()
            .copied()
            .find(|&c| matches!(tree.node(c).kind, NodeKind::TypeAnnot | NodeKind::Type))
            .map(|annot| {
                let real: Vec<u32> = tree
                    .child_ids(annot)
                    .iter()
                    .copied()
                    .filter(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
                    .collect();
                real.len() >= 2
                    && tree.node(real[0]).kind == NodeKind::Token
                    && (text(&tree.node(real[0]).range) == "Rc" || text(&tree.node(real[0]).range) == "Arc")
                    && tree.node(real[1]).kind == NodeKind::Generics
            })
            .unwrap_or(false);

        // The value: an `Rc::new` / `Arc::new` path (the three tokens in a
        // row, a direct child of the binding).
        let built = children.iter().copied().any(|c| {
            if tree.node(c).kind != NodeKind::Path {
                return false;
            }

            let tokens: Vec<String> = tree
                .child_ids(c)
                .iter()
                .copied()
                .filter(|&t| tree.node(t).kind == NodeKind::Token)
                .map(|t| text(&tree.node(t).range).to_string())
                .collect();
            tokens.len() >= 3 && (tokens[0] == "Rc" || tokens[0] == "Arc") && tokens[1] == "::" && tokens[2] == "new"
        });

        if annotated || built {
            rc_names.push(name);
        }
    }

    if rc_names.is_empty() || gives_name(source, "clone") {
        return source.to_string();
    }

    // An empty `()` argument (the `into_removal` shape): every token under
    // the `Arg` is `(` then `)`, and every non-token leaf is whitespace
    // trivia — a comment keeps the author's spelling.
    let empty_arg = |arg: u32| -> bool {
        let mut tokens: Vec<u32> = Vec::new();
        let mut stack = vec![arg];
        let mut ok = true;

        while let Some(id) = stack.pop() {
            for &c in tree.child_ids(id) {
                let node = tree.node(c);

                match node.kind {
                    NodeKind::Token => tokens.push(c),
                    NodeKind::Trivia(TriviaKind::Whitespace) => {}
                    NodeKind::Path | NodeKind::Parens => stack.push(c),
                    _ => ok = false,
                }
            }
        }

        ok && tokens.len() == 2 && text(&tree.node(tokens[0]).range) == "(" && text(&tree.node(tokens[1]).range) == ")"
    };

    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());

        if tree.node(id).kind != NodeKind::Member {
            continue;
        }

        // A member whose tokens are exactly `.` and `clone`.
        let tokens: Vec<u32> = children.iter().copied().filter(|&c| tree.node(c).kind == NodeKind::Token).collect();

        if tokens.len() != 2 || text(&tree.node(tokens[0]).range) != "." || text(&tree.node(tokens[1]).range) != "clone"
        {
            continue;
        }

        // The receiver: the `Member` is the second non-trivia child of a
        // `Path` whose first non-trivia child is one Token whose text is a
        // name bound to an `Rc`/`Arc` in this file. A chain or a field
        // (`self.texture.clone()`, `make ().clone()`) keeps its spelling.
        let path = parent_of_node(tree, id);

        if path == u32::MAX || tree.node(path).kind != NodeKind::Path {
            continue;
        }

        let real: Vec<u32> = tree
            .child_ids(path)
            .iter()
            .copied()
            .filter(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
            .collect();
        if real.len() < 2 || real[1] != id {
            continue;
        }

        if tree.node(real[0]).kind != NodeKind::Token || !rc_names.iter().any(|n| n == text(&tree.node(real[0]).range))
        {
            continue;
        }

        // The empty `()`: inside the `Member` (the touching form) or the
        // `Path`'s next non-trivia sibling (the juxtaposed spaced form,
        // as in `into_removal`'s two shapes).
        let has_empty = match children.iter().copied().find(|&c| tree.node(c).kind == NodeKind::Arg) {
            Some(arg) => empty_arg(arg),
            None => {
                let path_parent = parent_of_node(tree, path);

                if path_parent == u32::MAX {
                    false
                } else {
                    let siblings = tree.child_ids(path_parent).to_vec();
                    let pos = siblings.iter().position(|&c| c == path);
                    let next = pos.and_then(|pos| {
                        siblings[pos + 1..].iter().copied().find(|&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
                    });

                    match next {
                        Some(next) if tree.node(next).kind == NodeKind::Arg && empty_arg(next) => {
                            // The gap between the member and the `()` must
                            // be whitespace on one line.
                            source[tree.node(id).range.end..tree.node(next).range.start]
                                .chars()
                                .all(|c| c == ' ' || c == '\t')
                        }
                        _ => false,
                    }
                }
            }
        };

        if !has_empty {
            continue;
        }

        // Rename the method: `clone` → `share`. The gap, the `()` and
        // everything else stay as the author wrote them.
        edits.push((tree.node(tokens[1]).range.start, tree.node(tokens[1]).range.end, "share"));
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// **`in` only where it ends a name early**: `in` stays when its body
/// is the rest of the line or a deeper block. When the body is simply the
/// lines that follow, a plain `let` means the same, so the `in` goes.
pub(super) fn let_in_canonicalization(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let lexed = lex(source);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id);
        stack.extend(children);

        if tree.node(id).kind != NodeKind::Block {
            continue;
        }

        for &binding in children {
            if !matches!(tree.node(binding).kind, NodeKind::LetStmt | NodeKind::Def) {
                continue;
            }

            let parts = tree.child_ids(binding);
            let in_token = parts.iter().copied().find(|&x| {
                let n = tree.node(x);
                n.kind == NodeKind::Token && source.get(n.range.clone()) == Some("in")
            });
            let body = parts.iter().copied().find(|&x| tree.node(x).kind == NodeKind::InBody);

            match (in_token, body) {
                (Some(in_token), Some(body)) => {
                    let nested = tree.child_ids(body).iter().any(|&x| tree.node(x).kind == NodeKind::Block);
                    let in_range = tree.node(in_token).range.clone();
                    // An empty body is the rest of the enclosing one.
                    let below =
                        token_span(tree, body).is_none_or(|(start, _)| source[in_range.end..start].contains('\n'));
                    if below && !nested {
                        plan_in_removal(in_range, source, &mut edits);
                    }
                }
                // At the end of a value of several lines, the parser leaves
                // the `in` inside the value.
                (None, _) => {
                    let Some((_, end)) = token_span(tree, binding) else { continue };
                    let last = lexed.tokens.iter().find(|t| t.range.end == end);

                    if let Some(t) = last.filter(|t| t.kind == TokenKind::Keyword(Keyword::In)) {
                        plan_in_removal(t.range.clone(), source, &mut edits);
                    }
                }
                _ => {}
            }
        }
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Delete one `let … in`'s `in` token. When the `in` sits alone on its line
/// (a multi-line binding), the whole line goes; otherwise only the
/// `in` and the whitespace run before it.
pub(super) fn plan_in_removal(range: std::ops::Range<usize>, source: &str, edits: &mut Vec<(usize, usize, String)>) {
    let (in_start, in_end) = (range.start, range.end);
    let line_start = source[..in_start].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = source[in_end..].find('\n').map(|i| in_end + i).unwrap_or(source.len());
    // The `in` is alone on its line when only whitespace precedes it on the
    // line (a multi-line binding's lone `in`) and nothing but
    // whitespace follows it.
    let alone = source[line_start..in_start].chars().all(|c| c == ' ' || c == '\t')
        && source[in_end..line_end].chars().all(|c| c == ' ' || c == '\t');
    if alone {
        // The `in` line goes entirely; the newline after it goes too when
        // there is one.
        let end = if source[in_end..].starts_with('\n') { in_end + 1 } else { in_end };
        edits.push((line_start, end, String::new()));
    } else {
        // Delete the `in` and the spaces/tabs before it, keeping any
        // trailing comment.
        let mut ws = in_start;

        while ws > line_start && matches!(source.as_bytes()[ws - 1], b' ' | b'\t') {
            ws -= 1;
        }

        edits.push((ws, in_end, String::new()));
    }
}
