//! `|x| x + 1`, `lambda x: x + 1`, `a ? b : c` and `b if a else c`.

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
        let is_empty = self.text() == "||";
        let bar = self.bump().span;

        if is_empty {
            let space = if self.peek().touches { " " } else { "" };
            let edits = vec![(bar.clone(), format!("fun () ->{space}"))];
            self.mistake(bar, "closures are written `fun () -> ...`, not `|| ...`", "write `fun () -> …`", edits);
            let _ = self.expr();
            return ExprKind::Unit;
        }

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

    /// Is this the `if` of `b if a else c`? The one of `return b if a` has no `else`.
    pub(super) fn at_choice_of_python(&self) -> bool {
        let mut depth = 0;

        for t in &self.toks[self.pos + 1..] {
            match t.kind {
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) if depth == 0 => return false,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                K::Kw(Keyword::Else) if depth == 0 => return !t.first_on_line,
                K::Kw(Keyword::Then) | K::P(Punct::Comma | Punct::Colon) if depth == 0 => return false,
                K::Newline | K::Indent | K::Dedent | K::Eof => return false,
                _ => {}
            }
        }

        false
    }

    /// The `if a else c` that is here, after the `b` in `value`.
    #[inline(never)]
    pub(super) fn choice_of_python(&mut self, value: &Span) {
        let start = self.pos;
        let word = self.bump().span;
        let at = self.errors.len();
        let condition = self.expr();
        let mut edits = Vec::new();

        if self.at_kw(Keyword::Else) {
            let end = self.bump().span.end;

            if let Ok(condition) = condition.as_ref().map(|c| &self.src[c.span.clone()]) {
                // A `return if a` is a condition of the `return`.
                let before = self.toks[..start].iter().rev().find(|t| t.span.end <= value.start);
                let is_jump = before.is_some_and(|t| matches!(self.text_of(t), "return" | "fail"));
                let open = if is_jump { "(" } else { "" };
                edits.push((value.start..value.start, format!("{open}if {condition} then ")));
                edits.push((value.end..end, " else".into()));

                // The condition gets its own edits first.
                if self.errors.len() > at {
                    edits.clear();
                }

                let last = self.expr().map_or(end, |e| e.span.end);

                if is_jump && !edits.is_empty() {
                    edits.push((last..last, ")".into()));
                }
            }
        }

        let help = "write `if condition then a else b`";
        self.mistake(word, "the condition of a choice comes first", help, edits);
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
