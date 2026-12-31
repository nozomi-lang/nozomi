//! `if (x) return 1` and `for x in xs: print x`: a header with its statement on the same line.

use super::tokens::{virt, K};
use super::{is_layout, Parser};
use crate::ast::Span;
use crate::lexer::{Keyword, Punct};

/// What goes on with the condition instead of starting a statement.
const OPERATORS: [&str; 5] = ["and", "or", "is", "as", "instanceof"];

impl Parser<'_> {
    /// Puts a `then` after the parentheses here, if a statement follows them.
    #[inline(never)]
    pub(super) fn then_after_parens(&mut self) {
        if let Some(at) = self.statement_after_parens() {
            let end = self.toks[at - 1].span.end;
            self.put_then(at, end..end);
        }
    }

    /// `if x == 3: continue`
    #[inline(never)]
    pub(super) fn then_for_colon(&mut self) {
        if self.at_p(Punct::Colon) && self.is_statement(self.pos + 1) && !self.keeps_tokens {
            let colon = self.toks.remove(self.pos).span;
            let before = self.text_end_before(colon.start);
            self.put_then(self.pos, before..colon.end);
        }
    }

    /// The `:` in `else:`, whose `else` ends at `end`.
    #[inline(never)]
    pub(super) fn colon_after_else(&mut self, end: usize) {
        if !self.is_statement(self.pos + 1) {
            return self.leave_out_before_block(end, "an `else`");
        }

        let colon = self.bump().span;
        self.mistake(colon.clone(), "an `else` has no `:`", "leave it out", vec![(end..colon.end, String::new())]);
    }

    fn put_then(&mut self, at: usize, place: Span) {
        let start = self.toks[at].span.start;
        let message = "an `if` has a `then` before what it does";
        let help = "write `if x > 2 then return 1`";
        self.mistake(place.clone(), message, help, vec![(place, " then".to_string())]);
        self.toks.insert(at, virt(K::Kw(Keyword::Then), start));
    }

    /// `while (x > 0) x -= 1`
    #[inline(never)]
    pub(super) fn block_after_parens(&mut self) {
        if let Some(at) = self.statement_after_parens() {
            self.put_block(at, self.toks[at - 1].span.end);
        }
    }

    /// The statement here, or after a `:`, on the line of its loop.
    #[inline(never)]
    pub(super) fn block_on_line(&mut self) {
        let has_colon = self.at_p(Punct::Colon);
        let at = self.pos + usize::from(has_colon);

        if self.keeps_tokens || !self.is_statement(at) {
            return;
        }

        if has_colon {
            self.toks.remove(self.pos);
        }

        self.put_block(self.pos, self.text_end_before(self.toks[self.pos].span.start));
    }

    /// Makes the rest of the line from the token `at` on a block, below the line that ends at `end`.
    fn put_block(&mut self, at: usize, end: usize) {
        let start = self.toks[at].span.start;
        let rest = self.toks[at..].iter().take_while(|t| !is_layout(t.kind) && t.kind != K::Eof).count();
        let last = self.toks[at + rest - 1].span.end;
        let line = format!("\n{:1$}", "", self.indent_at(start) + 2);
        let from = self.src[..end].strip_suffix(':').map_or(end, str::len);
        let edits = vec![(from..start, line)];
        self.mistake(start..last, "the lines of a loop stand below it", "write it on the next line, indented", edits);
        self.toks.insert(at + rest, virt(K::Dedent, last));
        self.toks.insert(at, virt(K::Indent, start));
    }

    /// The token after the parentheses that start here, if it starts a statement.
    fn statement_after_parens(&self) -> Option<usize> {
        if !self.at_p(Punct::LParen) || self.keeps_tokens {
            return None;
        }

        let mut depth = 0;
        let close = (self.pos..self.toks.len()).find(|&i| {
            match self.toks[i].kind {
                K::P(Punct::LParen) => depth += 1,
                K::P(Punct::RParen) => depth -= 1,
                _ => {}
            }

            depth == 0
        })?;

        self.is_statement(close + 1).then_some(close + 1)
    }

    /// Does the token `at` start a statement that ends with its line, where no `then` or block follows?
    fn is_statement(&self, at: usize) -> bool {
        let Some(first) = self.toks.get(at) else { return false };
        let is_start = match first.kind {
            K::Ident => !OPERATORS.contains(&self.text_of(first)),
            K::Lit | K::Kw(Keyword::Return | Keyword::Continue) => true,
            _ => false,
        };
        let is_over = |k| matches!(k, K::Kw(Keyword::Then) | K::Eof) || is_layout(k);
        let end = self.toks[at..].iter().find(|t| is_over(t.kind));
        is_start && end.is_some_and(|t| !matches!(t.kind, K::Kw(Keyword::Then) | K::Indent))
    }
}
