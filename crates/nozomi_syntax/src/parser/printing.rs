//! The macros of Rust, and the `f"…"` of Python.

use super::tokens::K;
use super::{PResult, Parser};
use crate::ast::*;
use crate::lexer::Punct;
use crate::templates::{hole, in_text, with_braces};

const NO_MACROS: &str = "Nozomi has no `!` macros";
const TO_PRINT: &str = "write `print \"hello\"` (no `!` or parentheses needed)";

/// What stands in the brackets of a macro.
struct Given {
    /// The text it starts with, without the quotes.
    text: Option<Span>,
    values: Vec<Span>,
    is_read: bool,
}

impl Parser<'_> {
    /// A macro whose name starts at `start`, from its `!` on.
    pub(super) fn macro_of_rust(&mut self, name: &Expr, start: usize) -> PResult<Expr> {
        let bang = self.bump().span;
        let name = if let ExprKind::Name(n) = &name.kind { n.as_str() } else { "" };

        if name == "vec" && self.at_p(Punct::LBracket) {
            return self.vec_of_rust(start..bang.end);
        }

        let errors = self.errors.len();
        let given = self.given_to_macro(name);
        let span = self.span_from(start);
        // What is wrong inside is repaired where it stands, before it moves.
        let new = if self.errors.len() == errors { self.without_macro(name, &given) } else { None };
        let edits: Vec<_> = new.into_iter().map(|new| (span.clone(), new)).collect();
        let as_help = edits.first().map(|(_, new)| format!("write `{new}`"));

        let text = given.text.map_or("", |at| &self.src[at]);

        let (message, help) = match name {
            "print" | "eprint" if !text.ends_with("\\n") => (
                "Nozomi has no `!` macros: write `print ...`",
                "every `print` ends its line, so put a line in one text",
            ),
            "println" | "format" if text.contains(":#?}") => {
                (NO_MACROS, "`#{x:?}` shows a value on one line, and there is nothing that spreads it over several")
            }
            "println" | "print" | "eprintln" | "eprint" => ("Nozomi has no `!` macros: write `print ...`", TO_PRINT),
            "format" => {
                ("Nozomi has no `format!(...)`: write `\"#{...}\"`", "strings interpolate directly with `#{...}`")
            }
            "assert" | "assert_eq" | "assert_ne" => {
                (NO_MACROS, "write `assert a == b`: it shows both sides if they differ")
            }
            _ => (NO_MACROS, super::how_to_stop(name).unwrap_or("call an ordinary function without `!`")),
        };

        let help = as_help.as_deref().filter(|_| super::how_to_stop(name).is_none()).unwrap_or(help);
        self.mistake(bang, message, help, edits);

        let kind = match name {
            "format" => ExprKind::Str(Vec::new()),
            "todo" | "unimplemented" => ExprKind::Todo,
            _ => ExprKind::Unit,
        };
        Ok(Expr { kind, span })
    }

    /// `vec![1, 2]`: the list behind it is one already.
    fn vec_of_rust(&mut self, word: Span) -> PResult<Expr> {
        let message = "Nozomi has no `vec![...]`: write `[1, 2, 3]`";
        let mut depth = 0;

        let repeats = self.toks[self.pos..]
            .iter()
            .take_while(|t| {
                match t.kind {
                    K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                    K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                    _ => {}
                }

                depth > 0
            })
            .any(|t| t.kind == K::P(Punct::Semicolon));

        if repeats {
            return Ok(self.repeated(word, message));
        }

        let help = "list literals are already `Vector`s: `[1, 2, 3]`";
        self.mistake(word.clone(), message, help, vec![(word, String::new())]);
        self.atom()
    }

    /// `vec![0; n]`
    fn repeated(&mut self, word: Span, message: &str) -> Expr {
        self.bump();
        let item = self.toks[self.pos].clone();
        let is_literal = item.kind == K::Lit && self.peek_at(1).kind == K::P(Punct::Semicolon);
        let mut times = None;

        while !matches!(self.kind(), K::Eof | K::P(Punct::RBracket)) {
            if self.eat_p(Punct::Semicolon) {
                times = self.expr().ok().map(|n| n.span);
                break;
            }

            self.bump();
        }

        let (is_read, is_closed) = (times.is_some(), self.eat_p(Punct::RBracket));
        let span = self.span_from(word.start);
        let (item, n) = (self.text_of(&item), times.map_or("n", |n| &self.src[n]));
        // An integer has no type of its own.
        let ty = if n.bytes().all(|b| b.is_ascii_digit()) { "u32" } else { "" };
        let new = format!("(0{ty}..{n}).map (fun _ -> {item}) |> .collect");
        let is_known = is_literal && is_closed && is_read;
        let help = "write `(0..n).map (fun _ -> 0) |> .collect` for `n` times the same";
        let edits = if is_known { vec![(span.clone(), new)] } else { Vec::new() };
        self.mistake(word, message, help, edits);
        Expr { kind: ExprKind::Unit, span }
    }

    /// Reads the brackets of a macro.
    fn given_to_macro(&mut self, name: &str) -> Given {
        let mut given = Given { text: None, values: Vec::new(), is_read: false };
        let starts_with_text = !matches!(name, "" | "assert" | "assert_eq" | "assert_ne");
        let mut depth = 0;

        let close = self.toks[self.pos..].iter().find(|t| {
            match t.kind {
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                _ => {}
            }

            depth == 0
        });

        // Where nothing closes them, that has been said, and the line tells where to go on.
        let Some(close) = close.map(|t| t.span.start) else {
            while self.kind() != K::Eof {
                self.bump();
            }

            return given;
        };

        self.bump();

        if starts_with_text && self.kind() == K::Lit && self.text().starts_with('"') && self.text().len() > 1 {
            let quoted = self.bump().span;
            given.text = Some(quoted.start + 1..quoted.end - 1);
            given.is_read = self.peek().span.start == close || self.eat_p(Punct::Comma);
        } else {
            given.is_read = true;
        }

        while given.is_read && self.peek().span.start < close {
            match self.expr() {
                Ok(value) => given.values.push(value.span),
                Err(()) => given.is_read = false,
            }

            given.is_read &= self.peek().span.start == close || self.eat_p(Punct::Comma);
        }

        while self.peek().span.start <= close && self.kind() != K::Eof {
            self.bump();
        }

        given
    }

    /// The same in Nozomi, where nobody has to decide anything.
    fn without_macro(&self, name: &str, given: &Given) -> Option<String> {
        let values: Vec<&str> = given.values.iter().map(|v| &self.src[v.clone()]).collect();

        if matches!(name, "todo" | "unimplemented") {
            return Some("...".into());
        }

        if !given.is_read || values.iter().any(|v| v.contains('\n')) {
            return None;
        }

        let word = match name {
            "println" | "print" | "format" => "print",
            "eprintln" | "eprint" => "eprint",
            "assert" => {
                return match &given.values[..] {
                    [is_so] => Some(format!("assert {}", self.as_argument(is_so))),
                    // What a message is for, the checker says.
                    [_, _] => Some(format!("assert({})", values.join(", "))),
                    _ => None,
                };
            }
            "assert_eq" | "assert_ne" => {
                let [a, b] = &given.values[..] else { return None };
                let sign = if name == "assert_eq" { "==" } else { "!=" };
                return Some(format!("assert ({} {sign} {})", self.as_argument(a), self.as_argument(b)));
            }
            _ => return None,
        };

        let text = given.text.as_ref().map_or("", |at| &self.src[at.clone()]);

        if given.text.is_none() && !values.is_empty() {
            return None;
        }

        // `print` ends the line, so the text doesn't have to.
        let text = if matches!(name, "print" | "eprint") { text.strip_suffix("\\n")? } else { text };
        let is_ours = values.is_empty() && text.contains("#{");
        let new = if is_ours { text.to_string() } else { in_text(&with_braces(text)?, &values)? };

        Some(match &given.values[..] {
            _ if name == "format" => format!("\"{new}\""),
            [value] if new == hole(values[0], "") => format!("{word} {}", self.as_argument(value)),
            _ => format!("{word} \"{new}\""),
        })
    }

    /// `f"{name} is {age}"`, whose text is at `quoted`.
    pub(super) fn text_of_python(&mut self, f: Span, quoted: Span) -> ExprKind {
        let text = &self.src[quoted.start + 1..quoted.end - 1];
        let new =
            if text.contains("#{") { Some(text.to_string()) } else { with_braces(text).and_then(|t| in_text(&t, &[])) };
        let edits: Vec<_> = new.into_iter().map(|new| (f.start..quoted.end, format!("\"{new}\""))).collect();
        let message = "strings don't need an `f` prefix: write `\"hello #{name}\"`";
        self.mistake(f, message, "ordinary `\"...\"` strings already interpolate with `#{...}`", edits);
        ExprKind::Str(Vec::new())
    }
}
