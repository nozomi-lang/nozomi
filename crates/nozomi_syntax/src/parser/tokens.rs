//! The tokens of a file, with the lines and blocks they form.

use crate::ast::Span;
use crate::layout::{self, EventKind};
use crate::lexer::{self, Keyword, Lexed, Punct, Token, TokenKind};
use crate::tree::ParseError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum K {
    Ident,
    Lit,
    Lifetime,
    Kw(Keyword),
    P(Punct),
    Newline,
    Indent,
    Dedent,
    Eof,
}

#[derive(Debug, Clone)]
pub(super) struct Tok {
    pub(super) kind: K,
    /// Where it is in `Lexed::tokens`.
    pub(super) token: Option<u32>,
    pub(super) span: Span,
    /// The first token on its physical line.
    pub(super) first_on_line: bool,
    /// No gap between this token and the previous one.
    pub(super) touches: bool,
}

fn token_kind(kind: TokenKind) -> K {
    match kind {
        TokenKind::Ident => K::Ident,
        TokenKind::Literal => K::Lit,
        TokenKind::Lifetime => K::Lifetime,
        TokenKind::Keyword(k) => K::Kw(k),
        TokenKind::Punct(p) => K::P(p),
    }
}

/// Lex and lay out `source`, starting byte offsets at `base`.
pub(super) fn layout(source: &str, base: usize, errors: &mut Vec<ParseError>) -> Vec<Tok> {
    let mut toks = layout_lexed(&lexer::lex(source), source, base, errors);
    leave_out_semicolons(&mut toks, errors);
    toks
}

/// A `;` at the end of a line, as in C.
fn leave_out_semicolons(toks: &mut Vec<Tok>, errors: &mut Vec<ParseError>) {
    let mut is_last = false;
    let mut found = Vec::new();

    for i in (0..toks.len()).rev() {
        let is_semi = toks[i].kind == K::P(Punct::Semicolon);
        is_last = matches!(toks[i].kind, K::Newline | K::Indent | K::Dedent | K::Eof) || is_last && is_semi;

        if is_last && is_semi {
            found.push(toks.remove(i).span);
        }
    }

    errors.extend(found.into_iter().rev().map(|span| ParseError {
        help: Some("leave it out".into()),
        edits: vec![(span.clone(), String::new())],
        ..ParseError::new(span, SEMICOLON)
    }));
}

const SEMICOLON: &str = "a line has no `;` at its end";
pub(super) const FAT_ARROW: &str = "`=>` is `->` here";

/// Who writes `;` or `=>` does it everywhere. That is one mistake, at the first place.
pub(super) fn join_habits(errors: &mut Vec<ParseError>) {
    for habit in [SEMICOLON, FAT_ARROW] {
        let mut places: Vec<ParseError> = errors.extract_if(.., |e| e.message == habit).collect();
        places.sort_by_key(|e| e.range.start);
        let edits = places.iter().flat_map(|e| e.edits.clone()).collect();
        let others = places.len().saturating_sub(1);
        let Some(mut first) = places.into_iter().next() else { continue };

        if let (1.., Some(help)) = (others, &mut first.help) {
            let word = if others == 1 { "place" } else { "places" };
            help.push_str(&format!(", here and in {others} other {word}"));
        }

        errors.push(ParseError { edits, ..first });
    }
}

pub(super) fn layout_lexed(lexed: &Lexed, source: &str, base: usize, errors: &mut Vec<ParseError>) -> Vec<Tok> {
    let layouted = layout::layout(lexed);
    let moved = |range: &Span| range.start + base..range.end + base;
    errors.extend(lexed.errors.iter().map(|e| {
        let edits = e.instead.iter().map(|new| (moved(&e.range), new.clone())).collect();
        let help = e.instead.as_ref().map(|new| format!("write `{new}`"));
        ParseError { edits, help, ..ParseError::new(moved(&e.range), &e.message) }
    }));
    errors.extend(layouted.errors.iter().map(|e| {
        let help = Some(e.help.to_string());
        ParseError { help, ..ParseError::new(moved(&e.range), &e.message) }
    }));
    let end = source.len() + base;
    let events = &layouted.events;
    let mut out: Vec<Tok> = Vec::with_capacity(events.len() + 1);
    let mut prev: Option<&Token> = None;

    for (i, event) in events.iter().enumerate() {
        let at = || {
            events[i..]
                .iter()
                .find(|e| e.kind == EventKind::Token)
                .map_or(end, |e| lexed.tokens[e.token as usize].range.start + base)
        };

        match event.kind {
            EventKind::Token => {
                let t = &lexed.tokens[event.token as usize];
                out.push(Tok {
                    kind: token_kind(t.kind),
                    token: Some(event.token),
                    span: t.range.start + base..t.range.end + base,
                    first_on_line: prev.is_none_or(|p| lexed.last_line(p) != t.line),
                    touches: prev.is_some_and(|p| t.touches(p)),
                });
                prev = Some(t);
            }
            // The INDENT says it all.
            EventKind::Newline if events.get(i + 1).is_some_and(|e| e.kind == EventKind::Indent) => {}
            EventKind::Newline => out.push(virt(K::Newline, at())),
            EventKind::Indent => out.push(virt(K::Indent, at())),
            EventKind::Dedent => out.push(virt(K::Dedent, at())),
        }
    }

    out.push(virt(K::Eof, end));
    out
}

pub(super) fn virt(kind: K, at: usize) -> Tok {
    Tok { kind, token: None, span: at..at, first_on_line: false, touches: false }
}

/// The laid-out token stream, one logical line per output line (for
/// debugging the layout rule: `nozomi tokens file.nz`).
pub fn debug_tokens(source: &str) -> String {
    let mut errors = Vec::new();
    let toks = layout(source, 0, &mut errors);
    let mut out = String::new();

    for t in &toks {
        match t.kind {
            K::Newline => out.push_str("⏎\n"),
            K::Indent => out.push_str("{INDENT} "),
            K::Dedent => out.push_str("{DEDENT} "),
            K::Eof => out.push_str("{EOF}"),
            _ => {
                out.push_str(&source[t.span.clone()]);
                out.push(if t.touches { '·' } else { ' ' });
            }
        }
    }

    out
}
