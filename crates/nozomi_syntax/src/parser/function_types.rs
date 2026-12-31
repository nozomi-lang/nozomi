//! The type of a function as Rust, Go and TypeScript write it: `impl Fn(i32) -> i32`,
//! `func(int) int` and `(n: number) => number`.

use super::tokens::K;
use super::{is_end, PResult, Parser};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};

#[derive(Clone, Copy, PartialEq)]
enum Of {
    Rust,
    Go,
    TypeScript,
}

impl Parser<'_> {
    /// Which language, and how many tokens from here the `(` is.
    fn function_type(&self) -> Option<(Of, usize)> {
        let word = |n: usize| self.text_of(self.peek_at(n));
        let first = usize::from(self.at_kw(Keyword::Impl) || word(0) == "dyn");

        if matches!(word(first), "Fn" | "FnMut" | "FnOnce") && self.peek_at(first + 1).kind == K::P(Punct::LParen) {
            return Some((Of::Rust, first + 1));
        }

        if word(0) == "func" && self.peek_at(1).kind == K::P(Punct::LParen) {
            return Some((Of::Go, 1));
        }

        if !self.at_p(Punct::LParen) {
            return None;
        }

        let close = self.closing_paren(0)?;
        self.fat_arrow_in(close + 1).then_some((Of::TypeScript, 0))
    }

    /// Is there a `=>` in `n` tokens from here?
    pub(super) fn fat_arrow_in(&self, n: usize) -> bool {
        self.peek_at(n).kind == K::P(Punct::Assign)
            && self.peek_at(n + 1).kind == K::P(Punct::Gt)
            && self.peek_at(n + 1).touches
    }

    pub(super) fn at_function_type(&self) -> bool {
        matches!(self.kind(), K::Ident | K::Kw(Keyword::Impl) | K::P(Punct::LParen)) && self.function_type().is_some()
    }

    #[inline(never)]
    pub(super) fn type_of_function(&mut self) -> PResult<Type> {
        let (of, open) = self.function_type().ok_or(())?;
        let start = self.peek().span.start;
        // `&dyn Fn(i32) -> i32` borrows all of it.
        let is_lent = self.toks[..self.pos].last().is_some_and(|t| t.kind == K::P(Punct::Amp));
        let errors = self.errors.len();
        (0..=open).for_each(|_| drop(self.bump()));
        let mut edits = vec![(start..self.toks[self.pos - 1].span.end, String::new())];
        let mut params = Vec::new();

        while !self.at_p(Punct::RParen) {
            if of == Of::TypeScript && self.kind() == K::Ident && self.peek_at(1).kind == K::P(Punct::Colon) {
                let name = self.bump().span.start;
                self.bump();
                edits.push((name..self.peek().span.start, String::new()));
            }

            params.push(self.ty_atom()?);

            if !self.at_p(Punct::Comma) {
                break;
            }

            edits.push((self.bump().span, " ->".into()));
        }

        if !self.at_p(Punct::RParen) {
            return self.expect_p(Punct::RParen).and(Err(()));
        }

        let close = self.bump().span;
        let nothing = if params.is_empty() { "()" } else { "" };

        let has_result = match of {
            Of::Rust if self.eat_p(Punct::Arrow) => {
                edits.push((close, nothing.into()));
                true
            }
            Of::TypeScript => {
                self.bump();
                edits.push((close.start..self.bump().span.end, format!("{nothing} ->")));
                true
            }
            Of::Go
                if !is_end(self.kind())
                    && !matches!(self.kind(), K::P(Punct::Comma | Punct::Assign | Punct::LBrace)) =>
            {
                edits.push((close, format!("{nothing} ->")));
                true
            }
            _ => {
                edits.push((close, format!("{nothing} -> ()")));
                false
            }
        };

        let ret = if has_result && self.text() == "void" {
            edits.push((self.bump().span, "()".into()));
            Type::Tuple(Vec::new())
        } else if has_result {
            self.ty_atom()?
        } else {
            Type::Tuple(Vec::new())
        };

        if is_lent {
            edits.clear();
        }

        let help = "write `i64 -> i64`, or `i64 -> i64 -> i64` with two parameters";
        self.mistake(self.span_from(start), "the type of a function is written with `->` alone", help, edits);
        self.errors[errors..].rotate_right(1);
        Ok(Type::Fn { params, ret: Box::new(ret) })
    }
}
