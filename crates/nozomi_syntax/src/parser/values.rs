//! `|x| x + 1`, `lambda x: x + 1` and `a ? b : c`.

use super::tokens::K;
use super::Parser;
use crate::ast::*;
use crate::lexer::{Keyword, Punct};

const FUN: &str = "write `fun x -> x + 1`";

/// `a, (b, c)` as `a` and `(b, c)`.
fn parts(text: &str) -> Vec<&str> {
    let (mut depth, mut start) = (0, 0);
    let mut parts = Vec::new();

    for (i, c) in text.char_indices() {
        depth += i32::from("(<[".contains(c)) - i32::from(")>]".contains(c));

        if c == ',' && depth == 0 {
            parts.push(&text[start..i]);
            start = i + 1;
        }
    }

    parts.push(&text[start..]);
    parts.into_iter().map(str::trim).filter(|part| !part.is_empty()).collect()
}

/// `fun a (b: i64) ->`, for the names between two bars or before a `:`.
fn head(names: &str) -> String {
    let written = |name: &&str| {
        let name = name.trim_start_matches('&');
        if name.contains(':') {
            format!("({name})")
        } else {
            name.to_string()
        }
    };
    let names: Vec<String> = parts(names).iter().map(written).collect();
    if names.is_empty() {
        "fun () ->".into()
    } else {
        format!("fun {} ->", names.join(" "))
    }
}

impl Parser<'_> {
    #[inline(never)]
    pub(super) fn rust_closure(&mut self) -> ExprKind {
        let bar = self.bump().span;

        while !matches!(self.kind(), K::P(Punct::Pipe) | K::Newline | K::Dedent | K::Eof) {
            self.bump();
        }

        let mut edits = Vec::new();

        if self.at_p(Punct::Pipe) {
            let end = self.bump().span;
            let space = if self.peek().touches { " " } else { "" };
            edits.push((bar.start..end.end, head(&self.src[bar.end..end.start]) + space));
        }

        self.mistake(bar, "closures are written `fun x -> ...`, not `|x| ...`", FUN, edits);
        let _ = self.expr();
        ExprKind::Unit
    }

    #[inline(never)]
    pub(super) fn python_lambda(&mut self) -> ExprKind {
        let word = self.bump().span;

        while !matches!(self.kind(), K::P(Punct::Colon) | K::Newline | K::Dedent | K::Eof) {
            self.bump();
        }

        let has_colon = self.at_p(Punct::Colon);
        let mut edits = Vec::new();

        if has_colon {
            let colon = self.bump().span;
            edits.push((word.start..colon.end, head(&self.src[word.end..colon.start])));
        }

        let message = "anonymous functions are written `fun x -> ...`, not `lambda x: ...`";
        self.mistake(word, message, FUN, edits);

        if has_colon {
            let _ = self.expr();
        }

        ExprKind::Unit
    }

    /// The `? a : b` that is here, after its condition.
    #[inline(never)]
    pub(super) fn ternary(&mut self) {
        let start = self.start_of_condition();
        let mark = self.bump().span;
        let at = self.errors.len();
        let _ = self.expr();
        let mut edits = Vec::new();

        if self.at_p(Punct::Colon) {
            let colon = self.bump().span;

            if let Some(start) = start {
                edits = vec![(start..start, "if ".into()), (mark.clone(), "then".into()), (colon, "else".into())];
            }

            let _ = self.expr();
        }

        let help = "write `if condition then a else b`";
        self.mistake(mark, "Nozomi has no `? :` ternary operator", help, edits);
        self.errors[at..].rotate_right(1);
    }

    /// Where the condition starts that ends here: after a `=`, a `return`, a `(`, a `,` or a `:`.
    /// At the start of a line, a function can come before it: `print x > 1 ? a : b`.
    fn start_of_condition(&self) -> Option<usize> {
        let mut depth = 0;

        for i in (0..self.pos).rev() {
            match self.toks[i].kind {
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth += 1,
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) if depth > 0 => depth -= 1,
                K::P(
                    Punct::LParen
                    | Punct::LBracket
                    | Punct::LBrace
                    | Punct::Assign
                    | Punct::Comma
                    | Punct::Colon
                    | Punct::Arrow,
                )
                | K::Kw(Keyword::Return)
                    if depth == 0 =>
                {
                    return Some(self.toks[i + 1].span.start);
                }
                K::Newline | K::Indent | K::Dedent if depth == 0 => return None,
                _ => {}
            }
        }

        None
    }
}
