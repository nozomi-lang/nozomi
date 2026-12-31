//! Where lines break and how far they are indented.

use super::view::View;
use super::*;
use std::collections::HashMap;

/// The layout pass: a block is two spaces deeper than the line that opened it.
/// A line that continues the one above moves with it, and
/// a comment with the line it stands beside.
pub(super) fn indentation(source: &str) -> String {
    let lexed = lex(source);
    let layouted = layout(&lexed);
    let starts = starts(source);

    // The new column of every line that starts with a token.
    let mut columns: Vec<Option<u32>> = vec![None; lexed.lines.len()];
    let mut blocks = vec![0u32];
    // The column of the block that ended just now.
    let mut closed = None;
    let mut boundary = true;
    let mut last_line = None;
    // How far the last line in each open block moved, and where the first one was. What goes on
    // after a block goes on with the line that opened it.
    let mut shifts = vec![(0i64, None)];
    // The column of the line with each open bracket that has its items below it, and how far these
    // move. They are two spaces deeper, as a block is. A block inside it has its own lines, so the
    // number of open blocks is kept too.
    let mut brackets: Vec<Option<(i64, usize, Option<i64>)>> = Vec::new();
    let mut is_after_pipe = false;
    let mut head: Option<u32> = None;
    let mut last_token = None;
    // How far the lines inside a text move, which is as far as the line it
    // starts on: only the indentation they share isn't part of the text.
    let mut in_text: Vec<Option<i64>> = vec![None; lexed.lines.len()];

    for event in &layouted.events {
        match event.kind {
            EventKind::Indent => {
                // A header may take several lines (as in `while a &&`), and
                // its body goes under the first. A closure's body goes under
                // the line the closure starts on, and the one of an `if` or
                // a `match` under the line with that word.
                let own_line = |t: u32| lexed.tokens[t as usize].line as usize - 1;
                let after_closure = last_token.is_some_and(|t: u32| {
                    matches!(
                        lexed.tokens[t as usize].kind,
                        TokenKind::Punct(Punct::Arrow) | TokenKind::Keyword(Keyword::Function)
                    )
                });

                let first_line = last_token.and_then(|t| {
                    let start = starts.get(&lexed.tokens[t as usize].range.start)?;
                    let at = lexed.tokens.binary_search_by_key(start, |t| t.range.start).ok()?;
                    Some(own_line(at as u32))
                });

                let opener = first_line.or(match head {
                    Some(h) if !after_closure && is_header(&lexed.tokens[h as usize], source) => Some(own_line(h)),
                    _ => last_line,
                });

                blocks.push(opener.and_then(|l: usize| columns[l]).map_or(2, |column| column + 2));
                shifts.push((0, None));
                boundary = true;
            }
            EventKind::Dedent => {
                if blocks.len() > 1 {
                    closed = blocks.pop();
                    shifts.pop();
                }

                // Only a line that goes on with the one above the block has no `Newline` now.
                boundary = false;
            }
            EventKind::Newline => boundary = true,
            EventKind::Token => {
                let token = &lexed.tokens[event.token as usize];
                let line = token.line as usize - 1;
                let end = lexed.last_line(token) as usize - 1;

                if last_line != Some(line) && line < columns.len() {
                    let old = lexed.line_indent(token) as i64;

                    if boundary {
                        head = Some(event.token);
                        let new = *blocks.last().unwrap();
                        let (shift, first) = shifts.last_mut().unwrap();
                        *shift = new as i64 - old;
                        first.get_or_insert(old);
                        columns[line] = Some(new);
                    } else if let Some((outer, _, moved)) =
                        brackets.last_mut().and_then(Option::as_mut).filter(|(_, depth, _)| *depth == blocks.len())
                    {
                        let is_end =
                            matches!(token.kind, TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace));
                        let moved = *moved.get_or_insert(*outer + 2 - old);
                        let new = if is_end { *outer } else { (old + moved).max(*outer + 2) };
                        // `fun () ->` has no block if what is below it isn't deeper.
                        let is_item = last_token.is_some_and(|t: u32| {
                            let opens = [Punct::LParen, Punct::LBracket, Punct::LBrace, Punct::Comma];
                            opens.iter().any(|p| lexed.tokens[t as usize].kind == TokenKind::Punct(*p))
                        });
                        let was_deeper = shifts.last().unwrap().1.is_none_or(|first| old > first);
                        let block = i64::from(*blocks.last().unwrap());
                        let new = if is_end || is_item || was_deeper { new } else { new.min(block) };
                        columns[line] = Some(new as u32);
                    } else {
                        let (shift, first) = *shifts.last().unwrap();
                        let block = *blocks.last().unwrap();
                        let new = (old + shift).max(0) as u32;
                        // In the column of its block it would start a line of its own.
                        let was_deeper = first.is_some_and(|first| old > first);
                        let new = if was_deeper && new <= block { block + 2 } else { new };
                        // As deep as the block above it, it would belong to the last line in there.
                        columns[line] = Some(match (closed, token.kind) {
                            (Some(c), TokenKind::Punct(Punct::Dot | Punct::Pipe)) => new.min(c.saturating_sub(2)),
                            (_, TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace)) | (None, _) => new,
                            (Some(c), _) => new.min(c.saturating_sub(1)),
                        });
                    }
                    is_after_pipe = token.kind == TokenKind::Punct(Punct::Pipe);
                }

                if end > line {
                    let old = lexed.line_indent(token) as i64;
                    let moved = in_text[line].unwrap_or(columns[line].map_or(0, |new| new as i64 - old));
                    let shared = shared_indent(token.text(source)) as i64;
                    in_text[line + 1..=end].fill(Some(moved.max(-shared)));
                }

                match token.kind {
                    TokenKind::Punct(Punct::LParen | Punct::LBracket | Punct::LBrace) => {
                        let is_last = lexed.tokens.get(event.token as usize + 1).is_some_and(|t| t.line > token.line);
                        // The fields of `| Circle {` are deeper than the name.
                        let column = columns[line].map(|c| c as i64 + if is_after_pipe { 2 } else { 0 });
                        brackets.push(column.filter(|_| is_last).map(|column| (column, blocks.len(), None)));
                    }
                    TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace) => drop(brackets.pop()),
                    _ => {}
                }

                boundary = false;
                closed = None;
                last_line = Some(end);
                last_token = Some(event.token);
            }
        }
    }

    let lines: Vec<&str> = source.split('\n').collect();
    move_comments(&lexed, &lines, &mut columns, &mut in_text);
    let mut out = String::with_capacity(source.len() + 16);

    for (index, line) in lines.into_iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }

        if let Some(moved) = in_text.get(index).copied().flatten() {
            let text = line.trim_start_matches(' ');
            let column = (line.len() - text.len()) as i64 + moved;

            if !line.is_empty() {
                out.push_str(&" ".repeat(column.max(0) as usize));
            }

            out.push_str(text);
            continue;
        }

        match columns.get(index).copied().flatten() {
            Some(column) => {
                out.push_str(&" ".repeat(column as usize));
                out.push_str(line.trim_start());
            }
            None => out.push_str(line),
        }
    }

    out
}

/// A comment on a line of its own goes where the code in its column goes: the line below it, or
/// one above it, as at the end of a block. Any other one moves as far as the line below.
fn move_comments(lexed: &Lexed, lines: &[&str], columns: &mut [Option<u32>], in_text: &mut [Option<i64>]) {
    let indent = |line: usize| (lines[line].len() - lines[line].trim_start_matches([' ', '\t']).len()) as i64;
    let mut moves = Vec::new();

    for comment in lexed.trivia.iter().filter(|t| t.kind.is_comment()) {
        let line = lexed.lines.partition_point(|&start| start <= comment.range.start) - 1;
        let own = indent(line);

        if columns[line].is_some() || in_text[line].is_some() || lexed.lines[line] + own as usize != comment.range.start
        {
            continue;
        }

        let moved = |line: usize| columns[line].map(|new| new as i64 - indent(line));
        let below = (line + 1..lines.len()).find(|&l| columns[l].is_some());
        let above = (0..line).rev().filter(|&l| columns[l].is_some()).find(|&l| indent(l) <= own);
        let beside = below.filter(|&l| indent(l) == own).or(above.filter(|&l| indent(l) == own));

        if let Some(moved) = beside.or(below).or(above).and_then(moved) {
            moves.push((line, lexed.lines.partition_point(|&start| start < comment.range.end), moved));
        }
    }

    for (line, end, moved) in moves {
        let moved = moved.max(-indent(line));
        let inside = (line + 1..end).filter(|&l| !lines[l].trim().is_empty());
        let shared = inside.clone().map(indent).min().unwrap_or(0);
        columns[line] = Some((indent(line) + moved) as u32);

        for l in inside.filter(|&l| columns[l].is_none()) {
            in_text[l] = Some(moved.max(-shared));
        }
    }
}

/// Where each `then` is, and the `if` it belongs to; each `with`, and its `match`.
fn starts(source: &str) -> HashMap<usize, usize> {
    let view = View::new(source);
    let start = |id: u32| view.node(id).range.start;
    let ifs = view.all(NodeKind::IfStmt).map(|id| (id, "then"));
    let matches = view.all(NodeKind::MatchExpr).map(|id| (id, "with"));

    ifs.chain(matches)
        .filter_map(|(id, word)| {
            let kids = view.kids(id);
            let end = kids.iter().find(|&&c| view.token(c) == word)?;
            Some((start(*end), start(kids[0])))
        })
        .collect()
}

/// The indentation that the lines of a text share, without its first line.
fn shared_indent(text: &str) -> usize {
    let indent = |line: &str| line.len() - line.trim_start_matches(' ').len();
    text.split('\n').skip(1).filter(|line| !line.trim_end().is_empty()).map(indent).min().unwrap_or(0)
}

/// The 1-based line a byte offset starts on.
pub(super) fn line_of(source: &str, byte: usize) -> usize {
    source[..byte].matches('\n').count() + 1
}

/// Pass 0: statement-`if` line breaking.
///
/// A statement-level `if` (an `IfStmt` whose parent is a `Block` or the
/// `File`) with no `else` and a body of exactly one statement has one
/// canonical spelling: the `if … then` header and the statement on one line
/// when the joined line fits in 80 columns, and the header alone on its
/// line (with the statement one indent deeper) otherwise. Which side of the
/// rule a source is on depends on its width, so both directions are
/// handled: a split single-statement `if` that fits joins onto one line, and
/// a one-line `if` wider than 80 columns breaks after its `then`. Everything
/// else keeps its lines: an `if` with `else`, a multi-statement body, a
/// statement that spans lines, and a gap (or a trailing comment position)
/// that is not plain whitespace keeps its bytes.
///
/// A comment after the statement counts toward the 80 columns: the whole line
/// must fit.
pub(super) fn statement_if_lines(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;

    // parent_of: every node's parent id (u32::MAX for the root).
    let mut parent_of: Vec<u32> = vec![u32::MAX; tree.nodes.len()];
    {
        let mut stack: Vec<(u32, u32)> = vec![(tree.root, u32::MAX)];

        while let Some((id, parent)) = stack.pop() {
            parent_of[id as usize] = parent;

            for &c in tree.child_ids(id) {
                stack.push((c, id));
            }
        }
    }

    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut stack: Vec<u32> = vec![tree.root];

    while let Some(id) = stack.pop() {
        let children: Vec<u32> = tree.child_ids(id).to_vec();

        for &c in &children {
            stack.push(c);
        }

        if tree.node(id).kind == NodeKind::IfStmt {
            plan_statement_if(tree, &parent_of, id, source, &mut edits);
        }
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Decide one statement `if`'s edit (join or break), or nothing.
pub(super) fn plan_statement_if(
    tree: &crate::tree::Tree,
    parent_of: &[u32],
    id: u32,
    source: &str,
    edits: &mut Vec<(usize, usize, String)>,
) {
    let parent = parent_of[id as usize];

    if parent == u32::MAX {
        return;
    }

    if !matches!(tree.node(parent).kind, NodeKind::Block | NodeKind::File) {
        return;
    }

    // The `then` token, whether an `else` token exists, and the body child.
    let children: Vec<u32> = tree.child_ids(id).to_vec();
    let mut then_at: Option<usize> = None;
    let mut has_else = false;

    for (index, &c) in children.iter().enumerate() {
        let node = tree.node(c);

        if node.kind == NodeKind::Token {
            let text = &source[node.range.clone()];

            if text == "then" {
                then_at = Some(index);
            }

            if text == "else" {
                has_else = true;
            }
        }
    }

    let Some(then_at) = then_at else { return };

    if has_else || then_at + 1 >= children.len() {
        return;
    }

    let then_end = tree.node(children[then_at]).range.end;
    let body = tree.node(children[then_at + 1]);

    // The body child after `then`: an indented `Block` (the split spelling)
    // or a single inline expression (the one-line spelling). Its token span
    // covers the body however it is shaped — a juxtaposed call is a `Path`
    // plus a sibling `Arg`, so one statement can be several nodes.
    let statement = children[then_at + 1];
    let Some((stmt_start, stmt_end)) = token_span(tree, statement) else {
        return;
    };
    let stmt_text = &source[stmt_start..stmt_end];

    if stmt_text.contains('\n') {
        return;
    }

    // The `if` token starts the statement line; its indent is whitespace.
    let if_start = tree.node(children[0]).range.start;
    let line_start = source[..if_start].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let indent = &source[line_start..if_start];

    if !indent.chars().all(|c| c == ' ') {
        return;
    }

    let indent_width = indent.chars().count();

    if body.kind == NodeKind::Block {
        // Split spelling: join when the whole body sits on one physical
        // line and the joined line fits. A body whose tokens span lines (a
        // multi-statement body) never joins.
        let span_text = &source[stmt_start..stmt_end];

        if span_text.contains('\n') {
            return;
        }

        let gap = &source[then_end..stmt_start];

        if !gap.chars().all(|c| c == ' ' || c == '\t' || c == '\n') {
            return;
        }

        let line_end = source[stmt_end..].find('\n').map(|i| stmt_end + i).unwrap_or(source.len());
        let trailing = &source[stmt_end..line_end];
        let width = indent_width
            + source[if_start..then_end].chars().count()
            + 1
            + span_text.chars().count()
            + trailing.chars().count();
        if width <= 80 {
            edits.push((then_end, stmt_start, " ".to_string()));
        }
    } else {
        // One-line spelling: break after `then` when the line is too wide.
        let line_end = source[stmt_end..].find('\n').map(|i| stmt_end + i).unwrap_or(source.len());
        let width = source[line_start..line_end].chars().count();

        if width > 80 {
            // The gap between `then` and the body must be plain whitespace;
            // the new line's indent is fixed by the indentation pass (a
            // deeper line after a `then` header opens a block), so
            // any extra space here works — two per indent level keeps it
            // visibly deeper before that pass runs.
            let gap = &source[then_end..stmt_start];

            if !gap.chars().all(|c| c == ' ' || c == '\t') {
                return;
            }

            edits.push((then_end, stmt_start, format!("\n{indent}  ")));
        }
    }
}

/// The byte span covered by the token leaves of a subtree (its first token
/// through its last token's end).
pub(super) fn token_span(tree: &crate::tree::Tree, id: u32) -> Option<(usize, usize)> {
    let mut first: Option<usize> = None;
    let mut last: Option<usize> = None;
    let mut stack: Vec<u32> = vec![id];

    while let Some(id) = stack.pop() {
        let node = tree.node(id);

        if node.kind == NodeKind::Token {
            first = Some(first.map_or(node.range.start, |f: usize| f.min(node.range.start)));
            last = Some(last.map_or(node.range.end, |l: usize| l.max(node.range.end)));
        }

        for &c in tree.child_ids(id) {
            stack.push(c);
        }
    }

    match (first, last) {
        (Some(f), Some(l)) => Some((f, l)),
        _ => None,
    }
}

/// Pass 0: blank lines. A run of consecutive empty lines collapses to a
/// single empty line, which is the simplest rule.
///
/// None stay at the start and at the end of the file. The ones inside a text
/// or a comment are part of it.
pub(super) fn blank_lines(source: &str) -> String {
    let lexed = lex(source);
    let mut inside = vec![false; lexed.lines.len() + 1];
    let comments = lexed.trivia.iter().filter(|t| t.kind == TriviaKind::BlockComment).map(|t| t.range.clone());
    let texts = lexed.tokens.iter().filter(|t| t.multiline).map(|t| t.range.clone());

    for range in comments.chain(texts) {
        let line = |at| lexed.lines.partition_point(|&start| start <= at);
        inside[line(range.start)..line(range.end)].fill(true);
    }

    let mut kept: Vec<&str> = Vec::new();
    let mut in_run = true;

    // `split('\n')` keeps the empty last piece when the source ends with a
    // newline, so `join` below restores any trailing newline exactly.
    for (index, line) in source.split('\n').enumerate() {
        let empty = !inside[index] && line.chars().all(|c| c == ' ' || c == '\t');

        if empty && in_run {
            continue;
        }

        in_run = empty;
        kept.push(line);
    }

    kept.join("\n")
}
