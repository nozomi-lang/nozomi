//! `Option<T>` is `T?`, and bounds go inside the `<…>`.

use super::view::has_type;
use super::*;

/// Rewrites **`Option<T>` → `T?`**, the short spelling of an optional
/// type. The rewrite finds every `Option` ident that
/// opens a generics list in a type position and replaces `Option<inner>`
/// with `inner?`. Two tree shapes carry the list: a `Generics` node after
/// the `Option` token (annotations, `val` lines, fields, parameters, alias
/// right-hand sides), or flat `<`…`>` tokens inside a `Params` group or an
/// outer `Generics` list (`Vector<Option<u32>>`).
///
/// Guards:
/// - the parent must be a type position. A declaration name (`struct
///   Option<T>`, `type Option<T> = …`, `let Option<T> x`) and an expression
///   path (`let y = Option<User>`, `use Option<User>`) keep their spelling —
///   the rewrite is only for types.
/// - `::` before `Option` makes it a path segment (`std::Option<User>`):
///   the segment keeps its path (see below).
/// - the list must hold one argument: a top-level comma (`Option<A, B>`) is
///   not the `Option<T>` shape.
/// - a line or doc comment inside the span keeps the author's spelling (the
///   rewrite would eat it); block comments are tokens until the lexer makes
///   them trivia, and survive inside the replacement.
///
/// `?` applies to the whole type before it, so `&User?` is an
/// optional reference. Keep `&Option<User>` and `&mut Option<User>`.
///
/// Nested `Option<Option<u32>>` reaches its fixed point `u32??`: one round
/// rewrites the outermost `Option` (the inner one's edit overlaps the outer
/// one's span and is skipped by `apply_edits`), and the pass reruns on the
/// result until no edit applies. Every round that edits shortens the source
/// by at least five bytes, so the loop stops.
///
/// `std::Option<User>` keeps its path — the rewrite replaces the
/// `Option` ident with a suffix on its argument, which does not compose with
/// a path segment (`std::User?` would read as the optional `std::User`, a
/// different type). Only the bare `Option<User>` is rewritten.
pub(super) fn optional_type_removal(source: &str) -> String {
    if has_type(source, "Option") {
        return source.to_string();
    }

    let mut current = source.to_string();

    for _ in 0..1000 {
        let once = optional_type_round(&current);

        if once == current {
            break;
        }

        current = once;
    }

    current
}

pub(super) fn optional_type_round(source: &str) -> String {
    let parse = crate::parse(source);
    let tree = &parse.tree;
    let text = |c: u32| tree.source[tree.node(c).range.clone()].to_string();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    let mut stack: Vec<(u32, u32)> = vec![(tree.root, u32::MAX)];

    while let Some((id, parent)) = stack.pop() {
        let children = tree.child_ids(id).to_vec();

        for &c in &children {
            stack.push((c, id));
        }

        let node = tree.node(id);

        if node.kind != NodeKind::Token || tree.source[node.range.clone()] != *"Option" {
            continue;
        }

        if parent == u32::MAX {
            continue;
        }

        let parent_kind = tree.node(parent).kind;

        // Type positions only. A
        // declaration name (StructItem/EnumItem/TraitItem/ImplItem/
        // TypeAlias/DefName) and an expression path (Path — `let y =
        // Option<User>`, `use Option<User>`) keep their spelling.
        if !matches!(
            parent_kind,
            NodeKind::Type
                | NodeKind::TypeRef
                | NodeKind::TypePtr
                | NodeKind::TypeArray
                | NodeKind::TypeTuple
                | NodeKind::TypeArrow
                | NodeKind::TypeAnnot
                | NodeKind::ValLine
                | NodeKind::Field
                | NodeKind::LabeledParam
                | NodeKind::Params
                | NodeKind::Generics
        ) {
            continue;
        }

        let siblings = tree.child_ids(parent).to_vec();
        let Some(idx) = siblings.iter().position(|&c| c == id) else {
            continue;
        };
        // Parameters and generic arguments can be flat token lists, without
        // a TypeRef or TypePtr node. Look at the prefix in both shapes.
        let mut prefix = siblings[..idx]
            .iter()
            .rev()
            .filter(|&&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
            .map(|&c| text(c));
        let mut before = prefix.next();

        if matches!(before.as_deref(), Some("mut" | "const")) {
            before = prefix.next();
        }
        if before.as_deref().is_some_and(|s| s.starts_with('\'')) {
            before = prefix.next();
        }
        if parent_kind == NodeKind::TypeRef || matches!(before.as_deref(), Some("&" | "::" | ".")) {
            continue;
        }
        let parenthesised = parent_kind == NodeKind::TypePtr || before.as_deref() == Some("*");

        // The next non-trivia sibling opens the generics list: a `Generics`
        // node, or a flat `<` token inside a `Params` group or an outer
        // `Generics` list.
        let Some(&next) = siblings[idx + 1..].iter().find(|&&c| !matches!(tree.node(c).kind, NodeKind::Trivia(_)))
        else {
            continue;
        };

        // `lt`/`gt`: the opening `<` and the `>` that closes it; `inner`:
        // the children between them; `zone`: every child between the
        // `Option` token and `gt` (the comment check).
        let (lt, gt, inner, zone): (u32, u32, Vec<u32>, Vec<u32>);

        match tree.node(next).kind {
            NodeKind::Generics => {
                let gchildren = tree.child_ids(next).to_vec();
                let lp = gchildren.iter().position(|&c| tree.node(c).kind == NodeKind::Token && text(c) == "<");
                let gp = gchildren.iter().rposition(|&c| tree.node(c).kind == NodeKind::Token && text(c) == ">");
                let (Some(lp), Some(gp)) = (lp, gp) else {
                    continue;
                };

                if lp >= gp {
                    continue;
                }

                lt = gchildren[lp];
                gt = gchildren[gp];
                inner = gchildren[lp + 1..gp].to_vec();
                zone = siblings[idx + 1..]
                    .iter()
                    .take_while(|&&c| c != next)
                    .copied()
                    .chain(inner.iter().copied())
                    .collect();
            }
            NodeKind::Token if text(next) == "<" => {
                // A flat `<`…`>` list: scan the siblings after `<` for the
                // `>` that closes it (the lexer splits `>>` into two
                // tokens, so the scan counts nesting depth).
                lt = next;
                let lp = siblings.iter().position(|&c| c == lt).expect("the opening `<` is a sibling");
                let mut depth = 1u32;
                let mut gp = None;

                for (k, &c) in siblings[lp + 1..].iter().enumerate() {
                    if tree.node(c).kind == NodeKind::Token {
                        match text(c).as_str() {
                            "<" => depth += 1,
                            ">" => {
                                depth -= 1;

                                if depth == 0 {
                                    gp = Some(lp + 1 + k);
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                }

                let Some(gp) = gp else {
                    continue;
                };
                gt = siblings[gp];
                inner = siblings[lp + 1..gp].to_vec();
                zone = siblings[idx + 1..lp].iter().copied().chain(inner.iter().copied()).collect();
            }
            _ => continue,
        }

        // A comment inside the span keeps the author's spelling: the rewrite
        // would eat it.
        let has_comment =
            zone.iter().any(|&c| matches!(tree.node(c).kind, NodeKind::Trivia(kind) if kind.is_comment()));
        if has_comment {
            continue;
        }

        // One argument only: a top-level comma (`Option<A, B>`) is not the
        // `Option<T>` shape.
        let mut depth = 0i32;
        let mut top_comma = false;

        for &c in &inner {
            if tree.node(c).kind != NodeKind::Token {
                continue;
            }

            match text(c).as_str() {
                "<" | "(" | "[" | "{" => depth += 1,
                ">" | ")" | "]" | "}" => depth -= 1,
                "," if depth == 0 => top_comma = true,
                _ => {}
            }
        }

        if top_comma {
            continue;
        }

        let inner_text = tree.source[tree.node(lt).range.end..tree.node(gt).range.start].trim().to_string();

        if inner_text.is_empty() {
            continue;
        }

        // `Option<A -> B>` is `(A -> B)?`: the `?` is only for the `B` of `A -> B?`.
        let parenthesised_inner = {
            let tokens = lex(&inner_text).tokens;
            let is_async = tokens.first().is_some_and(|t| t.kind == TokenKind::Keyword(Keyword::Async));
            let mut depth = 0;
            is_async
                || tokens.iter().any(|t| {
                    match t.kind {
                        TokenKind::Punct(Punct::Lt | Punct::LParen | Punct::LBracket) => depth += 1,
                        TokenKind::Punct(Punct::Gt | Punct::RParen | Punct::RBracket) => depth -= 1,
                        _ => {}
                    }

                    depth == 0 && t.kind == TokenKind::Punct(Punct::Arrow)
                })
        };
        let inner_text = if parenthesised_inner { format!("({inner_text})") } else { inner_text };
        let replacement = if parenthesised { format!("({inner_text}?)") } else { format!("{inner_text}?") };
        edits.push((tree.node(id).range.start, tree.node(gt).range.end, replacement));
    }

    apply_edits(source, dedupe_by_range(edits))
}

/// Split token indices into top-level comma-separated groups; the commas
/// themselves are dropped. An empty group (a trailing comma) stays empty.
pub(super) fn comma_groups(tokens: &[Token], indices: &[usize]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = vec![Vec::new()];
    let mut depth = 0u32;

    for &i in indices {
        match tokens[i].kind {
            TokenKind::Punct(Punct::Lt | Punct::LBracket | Punct::LParen | Punct::LBrace) => depth += 1,
            TokenKind::Punct(Punct::Gt | Punct::RBracket | Punct::RParen | Punct::RBrace) => {
                depth = depth.saturating_sub(1)
            }
            TokenKind::Punct(Punct::Comma) if depth == 0 => {
                groups.push(Vec::new());
                continue;
            }
            _ => {}
        }

        groups.last_mut().unwrap().push(i);
    }

    groups
}

/// The source text of a comma group, verbatim.
pub(super) fn group_text(source: &str, tokens: &[Token], group: &[usize]) -> String {
    if group.is_empty() {
        return String::new();
    }

    source[tokens[group[0]].range.start..tokens[*group.last().unwrap()].range.end].to_string()
}

/// A group's leading name: its first token when it is an identifier or a
/// lifetime, so a bound can be matched against a generics entry.
pub(super) fn group_key(source: &str, tokens: &[Token], group: &[usize]) -> Option<String> {
    match tokens.get(*group.first()?)?.kind {
        TokenKind::Ident | TokenKind::Lifetime => Some(tokens[group[0]].text(source).to_string()),
        _ => None,
    }
}

/// `where` clause → angle brackets.
///
/// Trait bounds are inline only — `<T: Bound>` after the name — so a
/// `where` clause is the non-canonical spelling, and the
/// formatter moves it into the angle brackets: `let f x where T: Shape =`
/// becomes `let f<T: Shape> x =`. The clause is the run of tokens after the
/// `where` ident up to the `=` that opens the body, or to the end of
/// the `where` line (a `val` line or an item header ends there); the
/// whitespace-only gap after the content is consumed, so the rewrite leaves
/// no double space (`let f x =`). A `.where` member access, a `where::foo`
/// path segment and a `where` in the declaration's name position (right
/// after a declaration keyword, e.g. `let where x =`) are names and stay.
///
/// When the name already has a generics list, the bounds merge into it: a
/// bound whose leading name matches an existing entry replaces that entry
/// (`f<T> where T: Shape` → `f<T: Shape>`); a bound that matches nothing is
/// appended (`f<T> where U: Ord` → `f<T, U: Ord>`). A comment inside the
/// clause or inside the generics list keeps the author's spelling (the
/// rewrite would eat or rebuild it), and so does a bare `where` with no
/// bound. The rewrite is a token-range edit, so it works on broken code
/// too, and it is idempotent: after the move no `where` ident is left in
/// the signature.
pub(super) fn where_clause_removal(source: &str) -> String {
    let lexed = lex(source);
    let tokens = &lexed.tokens;
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    for (index, token) in tokens.iter().enumerate() {
        if token.kind != TokenKind::Ident || token.text(source) != "where" || token.multiline {
            continue;
        }

        // `.where` and `::where` are a member access and a path segment;
        // `where::foo` is a path segment; a `where` right after a
        // declaration keyword is the declaration's own name.
        if index > 0
            && matches!(
                tokens[index - 1].kind,
                TokenKind::Punct(Punct::Dot) | TokenKind::Punct(Punct::ColonColon) | TokenKind::Keyword(_)
            )
        {
            continue;
        }

        // `let f where y = …` has a parameter called `where`.
        let is_bound = |t: &Token| t.text(source).starts_with(char::is_uppercase);
        let has_colon = tokens.get(index + 2).is_some_and(|t| t.kind == TokenKind::Punct(Punct::Colon));

        if !has_colon || !tokens.get(index + 1).is_some_and(is_bound) {
            continue;
        }

        // The clause content: the tokens after `where`, up to the `=` that
        // opens the body or to the end of the `where` line. A bare
        // `where` with no bound stays.
        let mut depth = 0u32;
        let mut content: Vec<usize> = Vec::new();

        for (offset, t) in tokens.iter().enumerate().skip(index + 1) {
            if t.line != token.line {
                break;
            }

            match t.kind {
                TokenKind::Punct(Punct::Lt | Punct::LBracket | Punct::LParen | Punct::LBrace) => {
                    depth += 1;
                }
                TokenKind::Punct(Punct::Gt | Punct::RBracket | Punct::RParen | Punct::RBrace) => {
                    depth = depth.saturating_sub(1);
                }
                TokenKind::Punct(Punct::Assign) if depth == 0 => break,
                _ => {}
            }

            content.push(offset);
        }

        if content.is_empty() {
            continue;
        }

        // The deletion region: the whitespace-only gap before `where`, the
        // `where` and its content, and the whitespace-only gap after the
        // content up to the `=` or the end of the line, so the rewrite
        // leaves no double space and no trailing space (the `=` spacing
        // pass puts the signature's spacing back). A comment inside the
        // region keeps the author's spelling.
        let bytes = source.as_bytes();
        let mut region_start = token.range.start;

        while region_start > 0 && (bytes[region_start - 1] == b' ' || bytes[region_start - 1] == b'\t') {
            region_start -= 1;
        }

        let region_end = tokens[*content.last().unwrap()].range.end;
        let mut gap_end = region_end;

        while gap_end < bytes.len() && (bytes[gap_end] == b' ' || bytes[gap_end] == b'\t') {
            gap_end += 1;
        }

        let commented =
            lexed.trivia.iter().any(|t| t.kind.is_comment() && t.range.start < gap_end && region_start < t.range.end);
        if commented {
            continue;
        }

        // Walk back from `where` to the declaration's name: parameter
        // tokens are skipped; a declaration keyword or a `package`/`default`
        // modifier stops the walk.
        let mut depth = 0u32;
        let mut stop: Option<usize> = None;
        let mut i = index;

        while i > 0 {
            i -= 1;
            let t = &tokens[i];

            match t.kind {
                TokenKind::Keyword(Keyword::Rec | Keyword::Async | Keyword::Mut) => {}
                TokenKind::Keyword(_) => {
                    stop = Some(i);
                    break;
                }
                TokenKind::Ident if t.text(source) == "package" || t.text(source) == "default" => {
                    stop = Some(i);
                    break;
                }
                TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace | Punct::Gt) => {
                    depth += 1;
                }
                TokenKind::Punct(Punct::LParen | Punct::LBracket | Punct::LBrace | Punct::Lt) => {
                    if depth == 0 {
                        stop = Some(i);
                        break;
                    }

                    depth -= 1;
                }
                TokenKind::Ident | TokenKind::Lifetime | TokenKind::Literal => {}
                TokenKind::Punct(_) => {}
            }
        }

        let Some(stop) = stop else { continue };

        // The declaration name: skip the start keyword's modifiers, then the
        // name and its path segments (generics attach after the last one).
        let start = &tokens[stop];
        let mut j = stop + 1;

        if start.kind == TokenKind::Ident {
            // `package`/`default`: a `val` keyword follows.
            if !matches!(tokens.get(j).map(|t| &t.kind), Some(TokenKind::Keyword(Keyword::Val))) {
                continue;
            }

            j += 1;
        }

        if !matches!(
            start.kind,
            TokenKind::Keyword(
                Keyword::Let
                    | Keyword::Val
                    | Keyword::Struct
                    | Keyword::Enum
                    | Keyword::Trait
                    | Keyword::Impl
                    | Keyword::Const
                    | Keyword::Type
                    | Keyword::And
                    | Keyword::Function
            )
        ) {
            continue;
        }

        while j < tokens.len()
            && matches!(tokens[j].kind, TokenKind::Keyword(Keyword::Rec | Keyword::Async | Keyword::Mut))
        {
            j += 1;
        }

        let name = match tokens.get(j) {
            Some(t) if t.kind == TokenKind::Ident => t,
            _ => continue,
        };

        let mut name_end = name.range.end;
        j += 1;

        while tokens.get(j).is_some_and(|t| t.kind == TokenKind::Punct(Punct::ColonColon))
            && tokens.get(j + 1).is_some_and(|t| t.kind == TokenKind::Ident)
        {
            name_end = tokens[j + 1].range.end;
            j += 2;
        }

        let content_text = group_text(source, tokens, &content);

        if tokens.get(j).is_some_and(|t| t.kind == TokenKind::Punct(Punct::Lt)) {
            // An existing generics list: find its closing `>` (the lexer
            // splits `>>` into two tokens, so the scan counts nesting).
            let lt = j;
            let mut depth = 1u32;
            let mut gt: Option<usize> = None;
            let mut k = lt + 1;

            while k < tokens.len() {
                match tokens[k].kind {
                    TokenKind::Punct(Punct::Lt) => depth += 1,
                    TokenKind::Punct(Punct::Gt) => {
                        depth -= 1;

                        if depth == 0 {
                            gt = Some(k);
                            break;
                        }
                    }
                    _ => {}
                }

                k += 1;
            }

            let Some(gt) = gt else { continue };
            // A comment inside the generics list keeps the author's
            // spelling (the rebuild would eat it).
            let generics_commented = lexed.trivia.iter().any(|t| {
                t.kind.is_comment() && t.range.start < tokens[gt].range.end && tokens[lt].range.start < t.range.end
            });

            if generics_commented {
                continue;
            }

            // Merge: a bound whose leading name matches an existing entry
            // replaces it; a bound that matches nothing is appended.
            let entry_indices: Vec<usize> = (lt + 1..gt).collect();
            let mut entries: Vec<String> = comma_groups(tokens, &entry_indices)
                .iter()
                .map(|g| group_text(source, tokens, g))
                .filter(|t| !t.trim().is_empty())
                .collect();
            let mut keys: Vec<Option<String>> = comma_groups(tokens, &entry_indices)
                .iter()
                .filter(|g| !group_text(source, tokens, g).trim().is_empty())
                .map(|g| group_key(source, tokens, g))
                .collect();
            for bg in comma_groups(tokens, &content) {
                let btext = group_text(source, tokens, &bg);

                if btext.trim().is_empty() {
                    continue;
                }

                let bkey = group_key(source, tokens, &bg);

                match bkey.as_deref().and_then(|k| keys.iter().position(|ek| ek.as_deref() == Some(k))) {
                    Some(pos) => entries[pos] = btext,
                    None => {
                        entries.push(btext);
                        keys.push(None);
                    }
                }
            }

            let rebuilt = format!("<{}>", entries.join(", "));
            edits.push((tokens[lt].range.start, tokens[gt].range.end, rebuilt));
        } else {
            // No generics list: `<content>` touches the name.
            edits.push((name_end, name_end, format!("<{}>", content_text)));
        }

        // Delete the clause.
        edits.push((region_start, gap_end, String::new()));
    }

    apply_edits(source, dedupe_by_range(edits))
}
