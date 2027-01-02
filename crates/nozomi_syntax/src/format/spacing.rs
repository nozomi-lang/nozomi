//! The space around operators, commas, colons, braces and words.

use super::view::View;
use super::*;

/// Pass 0: spacing around operators. Every `BinOp` and `AssignStmt` node's
/// first *token* child is its operator token (the parser opens the node just
/// before taking the operator; whitespace trivia that preceded the operator
/// lands inside the node, ahead of it), so the tree names the operator's role
/// without the formatter re-deriving precedence: a `BinOp` operator always
/// gets one space on both sides, a `Prefix` operator keeps what the
/// author wrote.
///
/// A gap is rewritten only when both neighbouring tokens sit on the same line
/// and the gap holds nothing but spaces and tabs — so an operator at the end
/// of a line (its operand starts the next line) keeps the line break, and the
/// run of spaces before a trailing comment keeps its alignment.
pub(super) fn operator_spacing(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let lexed = lex(source);

    // Gaps to collapse to one space: (start, end) byte ranges, disjoint.
    let mut gaps: Vec<(usize, usize)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());
        let node = tree.node(id);

        if node.kind != NodeKind::BinOp && node.kind != NodeKind::AssignStmt {
            continue;
        }

        // The operator is the first token child; trivia before it (the gap
        // the formatter is about to fix) is not a token and is skipped.
        let Some(&op_child) = children.iter().find(|&&c| tree.node(c).kind == NodeKind::Token) else {
            continue; // a recovered fragment without a real operator
        };
        let op_range = tree.node(op_child).range.clone();

        // The sign in `f 0 -200 100` shows what was meant.
        let is_sign = &source[op_range.clone()] == "-";
        if is_sign && parse.errors.iter().any(|e| e.range.start == op_range.start) {
            continue;
        }

        let Some(index) = lexed.tokens.iter().position(|token| token.range.start == op_range.start) else {
            continue;
        };
        let op = &lexed.tokens[index];

        if index > 0 {
            let prev = &lexed.tokens[index - 1];

            if prev.line == op.line {
                let gap = &source[prev.range.end..op.range.start];

                if gap.chars().all(|c| c == ' ' || c == '\t') {
                    gaps.push((prev.range.end, op.range.start));
                }
            }
        }

        if index + 1 < lexed.tokens.len() {
            let next = &lexed.tokens[index + 1];

            if next.line == op.line {
                let gap = &source[op.range.end..next.range.start];

                if gap.chars().all(|c| c == ' ' || c == '\t') {
                    gaps.push((op.range.end, next.range.start));
                }
            }
        }
    }

    if gaps.is_empty() {
        return source.to_string();
    }

    apply_edits(source, gaps.into_iter().map(|(start, end)| (start, end, " ")).collect())
}

/// Pass 0: spacing in match arm heads, or-patterns, closures and type
/// arrows.
///
/// An arm's structural tokens are direct token children of the `Arm` node:
/// the `|` that opens it, the `when` guard keyword, the `<-` of a `select`
/// channel (a `Punct::Lt` followed by a `Punct::Minus`, two tokens), and
/// the `->` before the body. Each gets one space on both sides, except the
/// two halves of `<-`, which touch. The pattern, guard expression, channel
/// expression and body are nodes of their own, so their inner spacing is
/// other passes' work.
///
/// The same goes for **or-patterns**: a `|` inside a tuple pattern
/// (`(.Hr | .Si | .At, [only])`) is a direct token child of the `OrPattern`
/// node, and gets the same one-space-on-both-sides spelling as an arm's
/// `|`. A top-level `| .A | .B` (no brackets) is two `Arm`s, each with its
/// own `|`, which this pass already owns — the pattern parser only opens
/// an `OrPattern` inside brackets (`parser.rs::pattern`'s depth guard).
///
/// The same goes for **closures**: a `fun` closure's `->` is a
/// direct token child of the `Closure` node too (the `function` keyword
/// closure's arms are `Arm`s already), so `fun{ x, .. }->x` gets the same
/// one-space-on-both-sides spelling as an arm's `->`.
///
/// The same goes for **type arrows**: a type's `->` is a direct
/// token child of the `TypeArrow` node (the parser opens it before taking
/// the arrow, in `parser.rs::type_inner`'s arrow chain), so every arrow in
/// a `val` line, a definition's result annotation and a type annotation
/// (`let v: u32 -> u32 = f`) gets the same one-space-on-both-sides
/// spelling.
///
/// The same constraints as operator spacing: a gap is rewritten only when
/// both neighbouring tokens sit on the same line and the gap holds nothing
/// but spaces and tabs — an `->` at the end of a line keeps its break, and
/// a gap holding a comment keeps its bytes.
pub(super) fn arm_spacing(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let lexed = lex(source);
    let text = |r: &std::ops::Range<usize>| &tree.source[r.clone()];

    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());

        if tree.node(id).kind != NodeKind::Arm
            && tree.node(id).kind != NodeKind::OrPattern
            && tree.node(id).kind != NodeKind::Closure
            && tree.node(id).kind != NodeKind::TypeArrow
        {
            continue;
        }

        for &c in &children {
            let child = tree.node(c);

            if child.kind != NodeKind::Token {
                continue;
            }

            let t = text(&child.range);

            if t != "|" && t != "when" && t != "->" && t != "<" && t != "-" {
                continue;
            }

            let Some(index) = lexed.tokens.iter().position(|token| token.range.start == child.range.start) else {
                continue;
            };
            let op = &lexed.tokens[index];

            if index > 0 {
                let prev = &lexed.tokens[index - 1];

                if prev.line == op.line {
                    let gap = &source[prev.range.end..op.range.start];

                    if gap.chars().all(|c| c == ' ' || c == '\t') {
                        // The two halves of `<-` touch; everything
                        // else gets one space before it.
                        let before_is_channel = t == "-" && &source[prev.range.clone()] == "<";
                        let replacement = if before_is_channel { "" } else { " " };
                        edits.push((prev.range.end, op.range.start, replacement));
                    }
                }
            }

            if index + 1 < lexed.tokens.len() {
                let next = &lexed.tokens[index + 1];

                if next.line == op.line {
                    let gap = &source[op.range.end..next.range.start];

                    if gap.chars().all(|c| c == ' ' || c == '\t') {
                        // `<-`: the `-` half touches the `<`. `|`, `when`,
                        // `-` and `->` get one space after them.
                        let after_is_channel = t == "<" && &source[next.range.clone()] == "-";

                        let replacement = if after_is_channel {
                            ""
                        } else if matches!(t, "|" | "when" | "->" | "-") {
                            " "
                        } else {
                            continue;
                        };

                        edits.push((op.range.end, next.range.start, replacement));
                    }
                }
            }
        }
    }

    // A boundary between two arm tokens can be claimed by both (the gap
    // after `A` and the gap before `B`); dedupe by range so an edit is
    // never applied twice.
    edits.sort_unstable();
    apply_edits(source, dedupe_by_range(edits))
}

/// Pass 0: spacing around commas. A comma gets no space before
/// it and exactly one space after it. Commas are self-describing tokens, so
/// the pass works on the lexed tokens alone, with no tree.
///
/// The same constraints as operator spacing: a gap is rewritten only when
/// both neighbouring tokens sit on the same line and the gap holds nothing
/// but spaces and tabs — a comma at the end of a line keeps its break, and a
/// gap that holds a comment keeps its bytes (so a trailing comment's
/// alignment survives).
pub(super) fn comma_spacing(source: &str) -> String {
    let lexed = lex(source);
    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();

    for (index, token) in lexed.tokens.iter().enumerate() {
        if token.kind != TokenKind::Punct(Punct::Comma) || token.multiline {
            continue;
        }

        if index > 0 {
            let prev = &lexed.tokens[index - 1];

            if prev.line == token.line && !prev.multiline {
                let gap = &source[prev.range.end..token.range.start];

                if gap.chars().all(|c| c == ' ' || c == '\t') {
                    // No space before a comma.
                    edits.push((prev.range.end, token.range.start, ""));
                }
            }
        }

        if index + 1 < lexed.tokens.len() {
            let next = &lexed.tokens[index + 1];

            if next.line == token.line && !next.multiline {
                let gap = &source[token.range.end..next.range.start];

                if gap.chars().all(|c| c == ' ' || c == '\t') {
                    // One space after a comma, and none in `(id,)`.
                    let closes = matches!(next.kind, TokenKind::Punct(Punct::RParen | Punct::RBracket));
                    edits.push((token.range.end, next.range.start, if closes { "" } else { " " }));
                }
            }
        }
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Nothing is between a round or square bracket and what is in it: `[1, 2]`, `(a, b)`. A line
/// break stays, and so does a comment, also the `# …` of another language.
pub(super) fn bracket_spacing(source: &str) -> String {
    let lexed = lex(source);
    let opens = |t: &Token| matches!(t.kind, TokenKind::Punct(Punct::LParen | Punct::LBracket));
    let closes = |t: &Token| matches!(t.kind, TokenKind::Punct(Punct::RParen | Punct::RBracket));
    let foreign: Vec<u32> = lexed.tokens.iter().filter(|t| t.text(source) == "#").map(|t| t.line).collect();
    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();

    for pair in lexed.tokens.windows(2).filter(|pair| !foreign.contains(&pair[0].line)) {
        let gap = pair[0].range.end..pair[1].range.start;

        if (opens(&pair[0]) || closes(&pair[1]))
            && !gap.is_empty()
            && source[gap.clone()].chars().all(|c| c == ' ' || c == '\t')
        {
            edits.push((gap.start, gap.end, ""));
        }
    }

    apply_edits(source, edits)
}

/// Pass 0: spacing around colons. The canonical spelling depends on the
/// colon's role, and the tree names the role by the colon's parent — the
/// colon is a direct token child of the node that owns it:
/// - a `val` line (`val cost : &[u8] -> usize`) and a definition's
///   result annotation (`let subtotal (items: &[Item]) : Money =`)
///   put **one space on both sides** of the colon;
/// - a label's colon — `~port:u16` in a parameter list or a `val` line,
///   `~port:6543` at a call — **touches on both sides**;
/// - every other colon — a binding's type annotation (`let n: u32`),
///   a struct field, a struct-literal field, a parameter annotation
///   (`(items: Type)`), a `const` item and a generics bound
///   (`<T: Bound>`) — gets **no space before it and exactly one space
///   after it**.
///
/// A label's colon is recognised by its spelling, not only by its parent:
/// when the token before the colon is an ident and the one before that is
/// `~`, the colon belongs to a label. This matters because a definition's
/// `(host, ~port:u16)` parameter group is one flat `Params` node (the
/// definition scan routes the group to `paren_group`), so the label's
/// colon has no `LabeledParam` parent there.
///
/// The same constraints as the other spacing passes: a gap is rewritten only
/// when both neighbouring tokens sit on the same line and the gap holds
/// nothing but spaces and tabs — a colon at the end of a line keeps its
/// break, and a gap holding a comment keeps its bytes. `::` is its own
/// token and is never touched.
pub(super) fn colon_spacing(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let lexed = lex(source);

    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());
        let parent_kind = tree.node(id).kind;

        for &c in &children {
            let child = tree.node(c);

            if child.kind != NodeKind::Token || &tree.source[child.range.clone()] != ":" {
                continue;
            }

            let Some(index) = lexed.tokens.iter().position(|token| token.range.start == child.range.start) else {
                continue;
            };
            // A label: `~ name` before the colon, wherever it sits.
            let is_label = index >= 2
                && lexed.tokens[index - 1].kind == TokenKind::Ident
                && lexed.tokens[index - 2].kind == TokenKind::Punct(Punct::Tilde);
            let (before, after) = if is_label {
                // `~port:u16`, `~port:6543`: both touch.
                ("", "")
            } else {
                match parent_kind {
                    // `val name : type` and a definition's result
                    // annotation after its parameters.
                    NodeKind::ValLine | NodeKind::Def => (" ", " "),
                    // Everything else: `let n: u32`, struct and
                    // literal fields, parameter annotations, `const`,
                    // `<T: Bound>`.
                    _ => ("", " "),
                }
            };

            let colon = &lexed.tokens[index];

            if index > 0 {
                let prev = &lexed.tokens[index - 1];

                if prev.line == colon.line && !prev.multiline {
                    let gap = &source[prev.range.end..child.range.start];

                    if gap.chars().all(|c| c == ' ' || c == '\t') {
                        edits.push((prev.range.end, child.range.start, before));
                    }
                }
            }

            if index + 1 < lexed.tokens.len() {
                let next = &lexed.tokens[index + 1];

                if next.line == colon.line && !next.multiline {
                    let gap = &source[child.range.end..next.range.start];

                    if gap.chars().all(|c| c == ' ' || c == '\t') {
                        edits.push((child.range.end, next.range.start, after));
                    }
                }
            }
        }
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Pass 0: spacing around `=`. Every `=` whose role the tree
/// names by its parent — the `=` is a direct token child of the owning
/// node — gets exactly one space on both sides:
/// - a binding's value (`let n = 5`) — `LetStmt`;
/// - a definition's body (`let f x = …`) — `Def`;
/// - a `const` item's value — `ConstItem`;
/// - a `type`/`distinct` alias — `TypeAlias`;
/// - a labelled parameter's default (`~port:u16 = 5432`; `~(workers
///   = 4)`) — `LabeledParam`.
///
/// An `AssignStmt`'s `=` (`x = y`, `count += 1`) belongs to the operator
/// spacing pass already; `==` is its own token. The same constraints as
/// the other spacing passes: a gap is rewritten only when both neighbouring
/// tokens sit on the same line and the gap holds nothing but spaces and
/// tabs — an `=` at the end of a line (a line that ends in `=` opens a
/// block) keeps its break, and a gap holding a comment keeps its bytes.
pub(super) fn equals_spacing(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let lexed = lex(source);

    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children = tree.child_ids(id).to_vec();
        stack.extend(children.iter().copied());
        let parent_kind = tree.node(id).kind;

        if !matches!(
            parent_kind,
            NodeKind::LetStmt | NodeKind::Def | NodeKind::ConstItem | NodeKind::TypeAlias | NodeKind::LabeledParam
        ) {
            continue;
        }

        for &c in &children {
            let child = tree.node(c);

            if child.kind != NodeKind::Token || &tree.source[child.range.clone()] != "=" {
                continue;
            }

            let Some(index) = lexed.tokens.iter().position(|token| token.range.start == child.range.start) else {
                continue;
            };
            let eq = &lexed.tokens[index];

            if is_end_of_range(&lexed, index) {
                continue;
            }

            if index > 0 {
                let prev = &lexed.tokens[index - 1];

                if prev.line == eq.line && !prev.multiline {
                    let gap = &source[prev.range.end..child.range.start];

                    if gap.chars().all(|c| c == ' ' || c == '\t') {
                        edits.push((prev.range.end, child.range.start, " "));
                    }
                }
            }

            if index + 1 < lexed.tokens.len() {
                let next = &lexed.tokens[index + 1];

                if next.line == eq.line && !next.multiline {
                    let gap = &source[child.range.end..next.range.start];

                    if gap.chars().all(|c| c == ' ' || c == '\t') {
                        edits.push((child.range.end, next.range.start, " "));
                    }
                }
            }
        }
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Pass 0: spacing around braces. Braces mean only named fields —
/// a block never uses `{` — and every named-field group gets exactly one
/// space before a `{` that is not at the start of a line, one space after
/// a `{` and one space before a `}`. This covers struct literals
/// (`Point { x: 0 }`), record updates (`{ order with status: .Pending }`),
/// record patterns (`| .Rect { width, height }`), field views
/// (`&mut self { log }`) and closure pattern parameters (`fun { x, .. }`).
/// Braces are self-describing tokens, so the pass works on the lexed
/// tokens alone, with no tree; `#{…}` is one lexer token and is
/// never touched.
///
/// The same constraints as the other spacing passes: a gap is rewritten
/// only when both neighbouring tokens sit on the same line and the gap
/// holds nothing but spaces and tabs — a brace at the end of a line keeps
/// its break, and a gap holding a comment keeps its bytes (the comment is
/// trivia, so the gap to the next real token crosses the newline and is
/// left alone).
///
/// Nothing is around the names of a `use` line: `use Crate.Shop.{open, close}`.
pub(super) fn brace_spacing(source: &str) -> String {
    let lexed = lex(source);
    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut is_use = false;

    for (index, token) in lexed.tokens.iter().enumerate() {
        if token.multiline || !matches!(token.kind, TokenKind::Punct(Punct::LBrace) | TokenKind::Punct(Punct::RBrace)) {
            continue;
        }

        if token.kind == TokenKind::Punct(Punct::LBrace) {
            is_use = index > 0 && lexed.tokens[index - 1].kind == TokenKind::Punct(Punct::Dot);
        }

        if index > 0 {
            let prev = &lexed.tokens[index - 1];

            if prev.line == token.line && !prev.multiline {
                let gap = &source[prev.range.end..token.range.start];

                if gap.chars().all(|c| c == ' ' || c == '\t') {
                    // One space before a `{` (when it is not at the start
                    // of a line or inside a bracket); a `}` follows its
                    // group's last token.
                    let opens = matches!(prev.kind, TokenKind::Punct(Punct::LParen | Punct::LBracket));
                    let is_inside = opens && token.kind == TokenKind::Punct(Punct::LBrace);
                    edits.push((prev.range.end, token.range.start, if is_inside || is_use { "" } else { " " }));
                }
            }
        }

        if index + 1 < lexed.tokens.len() {
            let next = &lexed.tokens[index + 1];
            // A `}` followed by a comma: the gap before the comma belongs
            // to `comma_spacing` (no space before a comma), so the brace
            // pass leaves it alone (`[Point { x: 1 }, Point { y: 2 }]`).
            // A `}` followed by a closer (`)`/`]`): nested closers group
            // and touch (`Ok (Db { handle })`). A `.` or `[` there is the
            // author's: touching, it is part of the value.
            // A type's `:` touches it.
            let is_type = token.kind == TokenKind::Punct(Punct::RBrace) && next.kind == TokenKind::Punct(Punct::Colon);
            let owner_owns_it = token.kind == TokenKind::Punct(Punct::RBrace)
                && matches!(
                    next.kind,
                    TokenKind::Punct(Punct::Comma)
                        | TokenKind::Punct(Punct::RParen)
                        | TokenKind::Punct(Punct::RBracket)
                        | TokenKind::Punct(Punct::Dot)
                        | TokenKind::Punct(Punct::LBracket)
                );
            if next.line == token.line && !next.multiline && !owner_owns_it {
                let gap = &source[token.range.end..next.range.start];

                if gap.chars().all(|c| c == ' ' || c == '\t') {
                    // One space after a `{` and one space before a `}`
                    // (empty braces get one space too).
                    edits.push((token.range.end, next.range.start, if is_type || is_use { "" } else { " " }));
                }
            }
        }
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Several names in a `use` line are on one line if they fit there, and otherwise
/// each on its own. A single one has no braces.
pub(super) fn use_braces(source: &str) -> String {
    const WIDTH: usize = 80;
    let view = View::new(source);
    let mut edits = Vec::new();

    for item in view.all(NodeKind::UseItem) {
        let Some(&path) = view.kids(item).iter().find(|&&k| view.is(k, NodeKind::Path)) else { continue };
        let parts = view.kids(path);
        let tokens = view.tokens(&parts);
        let Some((start, end)) = view.span(item) else { continue };

        if ["//", "/*"].iter().any(|c| source[start..end].contains(c)) {
            continue;
        }

        let open = tokens.iter().position(|t| *t == "{").unwrap_or(tokens.len());
        let module = format!("use {}", tokens[..open].concat());

        let names = match &tokens[open..] {
            [] => String::new(),
            [_, names @ .., "}"] => {
                let names: Vec<&str> = names.iter().filter(|t| **t != ",").copied().collect();
                let line = names.join(", ");
                let width = module.len() + line.len() + 2;

                match names[..] {
                    [name] => name.to_string(),
                    _ if width <= WIDTH => format!("{{{line}}}"),
                    _ => format!("{{\n  {},\n}}", names.join(",\n  ")),
                }
            }
            _ => continue,
        };

        edits.push((start, end, module + &names));
    }

    apply_edits(source, edits)
}

/// Pass 0: spacing around path separators and dots.
///
/// A path's `::` touches on both sides — `sqlite::sqlite3` is written
/// touching everywhere, and the turbofish `::<T>` too. A dot touches
/// what follows: `items.len`, `else .ReadSource`, the `...` body
/// placeholder and `..` ranges are all written with the dot glued to
/// what follows.
///
/// The left side is the author's: `users.map .name` passes `.name` and
/// `status: .Paid` names a variant, so a space there has a meaning.
///
/// The same line-only constraints as the other spacing passes: a gap is
/// rewritten only when both neighbouring tokens sit on the same line and
/// the gap holds nothing but spaces and tabs.
pub(super) fn dot_colon_spacing(source: &str) -> String {
    let lexed = lex(source);
    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();

    for (index, token) in lexed.tokens.iter().enumerate() {
        if token.multiline {
            continue;
        }

        match token.kind {
            // `::` touches on both sides.
            TokenKind::Punct(Punct::ColonColon) => {
                if index > 0 {
                    let prev = &lexed.tokens[index - 1];

                    if prev.line == token.line && !prev.multiline {
                        let gap = &source[prev.range.end..token.range.start];

                        if gap.chars().all(|c| c == ' ' || c == '\t') {
                            edits.push((prev.range.end, token.range.start, ""));
                        }
                    }
                }

                if index + 1 < lexed.tokens.len() {
                    let next = &lexed.tokens[index + 1];

                    if next.line == token.line && !next.multiline {
                        let gap = &source[token.range.end..next.range.start];

                        if gap.chars().all(|c| c == ' ' || c == '\t') {
                            edits.push((token.range.end, next.range.start, ""));
                        }
                    }
                }
            }
            // A dot touches what follows, and so does `..=`.
            TokenKind::Punct(Punct::Dot | Punct::Assign) => {
                if token.kind != TokenKind::Punct(Punct::Dot) && !is_end_of_range(&lexed, index) {
                    continue;
                }

                if index + 1 < lexed.tokens.len() {
                    let next = &lexed.tokens[index + 1];

                    // A `}` after a dot is owned by `brace_spacing`: a
                    // named-field group ends with one space before the `}`
                    // (`fun { x, .. } -> x`, `RecordPattern` alike), so
                    // the dot leaves that gap alone.
                    if next.kind != TokenKind::Punct(Punct::RBrace) && next.line == token.line && !next.multiline {
                        let gap = &source[token.range.end..next.range.start];

                        if gap.chars().all(|c| c == ' ' || c == '\t') {
                            edits.push((token.range.end, next.range.start, ""));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Is this the `=` of `..=`?
fn is_end_of_range(lexed: &Lexed, index: usize) -> bool {
    let dot = TokenKind::Punct(Punct::Dot);
    let Some([a, b]) = index.checked_sub(2).map(|from| &lexed.tokens[from..index]) else { return false };
    let touches = a.range.end == b.range.start && b.range.end == lexed.tokens[index].range.start;
    touches && a.kind == dot && b.kind == dot
}

/// Pass 0: one space between two tokens on a line.
///
/// A run of spaces or tabs between two neighbouring tokens on the same
/// line collapses to one space, so `print   "x"` and `print "x"` have one
/// format. Indentation is before the first token on a line, so it is not a
/// gap here and keeps the indentation pass's column. Comments are trivia
/// rather than tokens, and `comment_spacing` has the spaces beside them.
/// Touching tokens are left to the pass that owns them.
///
/// `# …` may be a comment of another language, so its line is left as it is.
/// What is in an attribute's `#[…]` is Rust, which no pass changes.
pub(super) fn word_spacing(source: &str) -> String {
    let lexed = lex(source);
    let is_attribute = |i: usize| lexed.tokens.get(i + 1).is_some_and(|t| t.text(source) == "[");
    let foreign = lexed.tokens.iter().enumerate().filter(|(i, t)| t.text(source) == "#" && !is_attribute(*i));
    let foreign: Vec<u32> = foreign.map(|(_, t)| t.line).collect();
    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();

    for pair in lexed.tokens.windows(2) {
        let (prev, next) = (&pair[0], &pair[1]);

        if foreign.contains(&next.line) {
            continue;
        }

        let gap = &source[prev.range.end..next.range.start];

        if !gap.is_empty() && gap != " " && gap.chars().all(|c| c == ' ' || c == '\t') {
            edits.push((prev.range.end, next.range.start, " "));
        }
    }

    apply_edits(source, edits)
}

/// Pass 0: spacing around the `in`, `else` and `then` keywords.
///
/// All get exactly one space on both sides: `for item in items`,
/// a `let … = … in` body opener, `if c then a else b` and
/// `if c then` with the `then` alone (`then` is one of
/// the block-opening words). The same line-only constraints as the other
/// spacing passes: an `in`, `else` or `then` at the end of a line (it
/// opens a block) keeps its break, and a gap holding a comment keeps
/// its bytes. A leading keyword on a line keeps its indent (the gap
/// crosses the line).
pub(super) fn keyword_spacing(source: &str) -> String {
    let lexed = lex(source);
    let mut edits: Vec<(usize, usize, &'static str)> = Vec::new();

    for (index, token) in lexed.tokens.iter().enumerate() {
        if token.multiline
            || !matches!(
                token.kind,
                TokenKind::Keyword(Keyword::In) | TokenKind::Keyword(Keyword::Else) | TokenKind::Keyword(Keyword::Then)
            )
        {
            continue;
        }

        if index > 0 {
            let prev = &lexed.tokens[index - 1];

            if prev.line == token.line && !prev.multiline {
                let gap = &source[prev.range.end..token.range.start];

                if gap.chars().all(|c| c == ' ' || c == '\t') {
                    edits.push((prev.range.end, token.range.start, " "));
                }
            }
        }

        if index + 1 < lexed.tokens.len() {
            let next = &lexed.tokens[index + 1];

            if next.line == token.line && !next.multiline {
                let gap = &source[token.range.end..next.range.start];

                if gap.chars().all(|c| c == ' ' || c == '\t') {
                    edits.push((token.range.end, next.range.start, " "));
                }
            }
        }
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Pass 0: the space beside comments, and none at the end of a line.
///
/// The spaces before a comment at the end of a line stay where it stands below or above the
/// next comment, with no empty line between them. A line that still gets shorter doesn't
/// fit to the others yet, so those come last.
pub(super) fn comment_spacing(source: &str) -> String {
    let lexed = lex(source);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut before_comments = Vec::new();

    for (i, space) in lexed.trivia.iter().enumerate().filter(|(_, t)| t.kind == TriviaKind::Whitespace) {
        let std::ops::Range { start, end } = space.range;
        let text = &source[start..end];
        let next = lexed.trivia.get(i + 1).filter(|next| next.range.start == end);
        let is_after_one = i > 0 && lexed.trivia[i - 1].range.end == start;

        if let Some((breaks, indent)) = text.rsplit_once('\n') {
            // A line can end with `\r\n`.
            let breaks: String =
                breaks.split('\n').map(|line| line.trim_matches([' ', '\t']).to_owned() + "\n").collect();
            edits.push((start, end, breaks + indent));
        } else if end == source.len() {
            edits.push((start, end, String::new()));
        } else if lexed.lines.binary_search(&start).is_ok() {
            // The indentation of the first line.
        } else if next.is_some_and(|next| ends_line(source, next)) {
            before_comments.push((start, end));
        } else if next.is_some() || is_after_one {
            edits.push((start, end, " ".to_string()));
        }
    }

    edits.retain(|(start, end, new)| source[*start..*end] != *new);

    if edits.is_empty() {
        let lines = comment_lines(source, &lexed);
        let is_alone = |at: usize| {
            let own = lexed.lines.partition_point(|&start| start <= at) - 1;
            // The next comment, up to an empty line.
            let fits = |line: Option<&Line>| line.is_some_and(|line| *line == lines[own]);
            !fits(lines[..own].iter().rev().find(|line| **line != Line::Code))
                && !fits(lines[own + 1..].iter().find(|line| **line != Line::Code))
        };
        let alone = before_comments.into_iter().filter(|&(start, end)| end > start + 1 && is_alone(end));
        edits.extend(alone.map(|(start, end)| (start, end, " ".to_string())));
    }

    apply_edits(source, edits)
}

/// Is this a comment with nothing after it?
fn ends_line(source: &str, comment: &Trivia) -> bool {
    comment.kind.is_comment() && source[comment.range.end..].lines().next().unwrap_or("").trim().is_empty()
}

#[derive(Clone, PartialEq)]
enum Line {
    Empty,
    Code,
    /// The column where the comment at its end starts.
    Comment(usize),
}

fn comment_lines(source: &str, lexed: &Lexed) -> Vec<Line> {
    let kind = |line: &str| if line.trim().is_empty() { Line::Empty } else { Line::Code };
    let mut lines: Vec<Line> = source.split('\n').map(kind).collect();

    for comment in lexed.trivia.iter().filter(|t| ends_line(source, t)) {
        let line = lexed.lines.partition_point(|&start| start <= comment.range.start) - 1;
        lines[line] = Line::Comment(source[lexed.lines[line]..comment.range.start].chars().count());
    }

    lines
}
