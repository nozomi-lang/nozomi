//! Blocks in `{ … }`, as other languages have them.
//!
//! The lines between the braces are laid out again without them. So a block in braces is one
//! mistake, and what is wrong inside it is still found.

use super::tokens::{layout, virt, Tok, K};
use super::{is_end, is_layout, PResult, Parser};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};

impl Parser<'_> {
    /// A block that starts with a `{`. `word` stands there in Nozomi, as the `then` of an `if`.
    pub(super) fn block_in_braces(&mut self, word: &str, message: &str, help: &str) -> PResult<Expr> {
        self.block_without_braces(self.peek().span.clone(), word, message, help, Vec::new())
    }

    /// The same for a mistake in `range`, where `edits` are a part of it.
    pub(super) fn block_without_braces(
        &mut self,
        range: Span,
        word: &str,
        message: &str,
        help: &str,
        mut edits: Vec<(Span, String)>,
    ) -> PResult<Expr> {
        let start = self.peek().span.end;
        let of_block = self
            .lay_out_braces(word)
            .or_else(|| self.one_line_in_braces(word))
            .or_else(|| self.lay_out_line(word, Punct::Semicolon));
        let is_known = of_block.is_some();

        match of_block {
            Some(of_block) => edits.extend(of_block),
            None => edits.clear(),
        }

        self.mistake(range, message, help, edits);

        if !is_known {
            self.skip_braces();
            return Err(());
        }

        let close = self.matching_brace().map(|close| self.toks[close].span.start);
        self.bump();
        let body = self.body();

        while close.is_some_and(|close| self.peek().span.start <= close) && self.kind() != K::Eof {
            self.bump();
        }

        Ok(body.unwrap_or(Expr { kind: ExprKind::Todo, span: start..start }))
    }

    /// The fields, variants or arms in the braces that start here, each on a line of its own and
    /// without a comma. With `has_bars`, each has a `|` in front.
    pub(super) fn parts_in_braces(&mut self, word: &str, has_bars: bool) -> Option<Vec<(Span, String)>> {
        let mut edits = self.lay_out_braces(word).or_else(|| self.lay_out_line(word, Punct::Comma))?;
        let mut depth = 0;
        let mut at = self.pos + 1;

        loop {
            let (last, kind) = (self.toks[at - 1].kind, self.toks[at].kind);

            // A bracket inside isn't closed.
            if kind == K::Eof {
                return None;
            }

            let is_first = depth == 1 && matches!(last, K::Indent | K::Dedent | K::Newline);

            if has_bars && is_first && matches!(kind, K::Ident | K::Lit | K::P(Punct::LParen | Punct::Dot)) {
                let start = self.toks[at].span.start;
                edits.push((start..start, "| ".to_string()));
                self.toks.insert(at, virt(K::P(Punct::Pipe), start));
                at += 1;
            }

            let next = &self.toks[at + 1];

            // `Some x => x`
            if has_bars && depth == 1 && kind == K::P(Punct::Assign) && next.kind == K::P(Punct::Gt) {
                let arrow = self.toks[at].span.start..next.span.end;
                edits.push((arrow.clone(), "->".to_string()));
                self.toks.remove(at);
                self.toks[at] = Tok { kind: K::P(Punct::Arrow), span: arrow, ..self.toks[at].clone() };
                at += 1;
                continue;
            }

            match kind {
                K::Indent | K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                K::Dedent | K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                K::P(Punct::Comma) if depth == 1 && is_layout(self.toks[at + 1].kind) => {
                    edits.push((self.toks.remove(at).span, String::new()));
                    continue;
                }
                _ => {}
            }

            if depth <= 0 {
                edits.sort_by_key(|(at, _)| (at.start, at.end));
                return Some(edits);
            }

            at += 1;
        }
    }

    /// `{ name: String, age: u32 }` or `{ f x; g x }`, as lines.
    pub(super) fn lay_out_line(&mut self, word: &str, between: Punct) -> Option<Vec<(Span, String)>> {
        let (open, close) = (self.pos, self.brace_to_lay_out()?);
        let mut inner = self.toks[open + 1..close].to_vec();
        inner.pop_if(|last| last.kind == K::P(between));
        let (start, end) = (inner.first()?.span.start, inner.last()?.span.end);

        let is_empty_part = inner.last()?.kind == K::P(between);

        if is_empty_part || self.toks[close].first_on_line || inner.iter().any(|t| t.first_on_line) {
            return None;
        }

        let brace = self.toks[open].span.start;
        let line = format!("\n{:1$}", "", self.indent_at(brace) + 2);
        let mut edits = vec![(self.text_end_before(brace)..start, word_before(word) + &line)];
        let mut depth = 0;

        for i in 0..inner.len() {
            match inner[i].kind {
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace | Punct::Lt) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                K::P(Punct::Gt) if i > 0 && inner[i - 1].kind != K::P(Punct::Assign) => depth -= 1,
                K::P(Punct::ShiftRight) => depth -= 2,
                K::P(p) if p == between && depth == 0 => {
                    let next = inner[i + 1].span.start;
                    edits.push((inner[i].span.start..next, line.clone()));
                    inner[i] = virt(K::Newline, next);
                }
                _ => {}
            }
        }

        edits.push((end..self.toks[close].span.end, String::new()));
        inner.insert(0, virt(K::Indent, start));
        inner.push(virt(K::Dedent, end));
        self.toks.splice(open + 1..close, inner);
        Some(edits)
    }

    /// Makes a block of the lines in the braces that start here, if they have the shape of one, and
    /// gives the edits that leave the braces out.
    pub(super) fn lay_out_braces(&mut self, word: &str) -> Option<Vec<(Span, String)>> {
        let (open, close) = (self.pos, self.brace_to_lay_out()?);
        let (start, end) = (self.toks[open].span.clone(), self.toks[close].span.clone());
        let lines = &self.toks[open + 1..close];
        let indent = self.indent_at(start.start);
        let is_deeper = |t: &Tok| self.src[..t.span.start].len() - self.line_start(t.span.start) > indent;

        if !lines.first()?.first_on_line
            || !self.toks[close].first_on_line
            || !lines.iter().filter(|t| t.first_on_line).all(is_deeper)
        {
            return None;
        }

        let inner = self.laid_out(start.end..end.start);
        let next = &self.toks[close + 1];
        // The `else` of `} else {` goes where the `}` was.
        let last = if next.kind == K::Kw(Keyword::Else) && !next.first_on_line {
            end.start..next.span.start
        } else {
            self.text_end_before(end.start)..end.end
        };
        let first = self.text_end_before(start.start)..start.end;
        self.toks.splice(open + 1..close, inner);
        Some(vec![(first, word_before(word)), (last, String::new())])
    }

    /// The tokens of a part of the file that stood in brackets, with its lines and blocks.
    pub(super) fn laid_out(&mut self, place: Span) -> Vec<Tok> {
        let mut found = Vec::new();
        let mut toks = layout(&self.src[place.clone()], place.start, &mut found);
        toks.pop(); // the end of the file

        // They keep their places in the file.
        for t in toks.iter_mut().filter(|t| t.token.is_some()) {
            let at = self.toks.partition_point(|old| old.span.start < t.span.start);
            let old = self.toks[at..].iter().take_while(|old| old.span.start == t.span.start);
            t.token = old.filter_map(|old| old.token).next();
        }

        // What was wrong with a token was found with the whole file already.
        found.retain(|new| !self.errors.iter().any(|old| old.range == new.range && old.message == new.message));
        self.errors.extend(found);
        toks
    }

    /// `if a { b } else { c }`
    fn one_line_in_braces(&self, word: &str) -> Option<Vec<(Span, String)>> {
        let last = self.toks[..self.pos].last().map(|t| t.kind);
        let is_after_word = matches!(last, Some(K::Kw(Keyword::Else) | K::P(Punct::Arrow | Punct::Assign | Punct::Gt)));
        // `f(func(n int) int { return n }, 4)`
        let is_before_comma = |close: &usize| word == "->" && self.toks[close + 1].kind == K::P(Punct::Comma);
        let close = self.closing_brace().or_else(|| self.matching_brace().filter(is_before_comma))?;
        let inner = &self.toks[self.pos + 1..close];
        let semicolons = inner.iter().rev().take_while(|t| t.kind == K::P(Punct::Semicolon)).count();
        let (body, _) = inner.split_at(inner.len() - semicolons);
        let has_more = body.iter().any(|t| t.first_on_line || t.kind == K::P(Punct::Semicolon));

        if word.is_empty() && !is_after_word || has_more || self.toks[close].first_on_line {
            return None;
        }

        let (open, first, last) = (&self.peek().span, body.first()?, body.last()?);
        let before = self.text_end_before(open.start);
        Some(vec![
            (before..first.span.start, format!("{} ", word_before(word))),
            (last.span.end..self.toks[close].span.end, String::new()),
        ])
    }

    fn brace_to_lay_out(&self) -> Option<usize> {
        if self.keeps_tokens {
            None
        } else {
            self.closing_brace()
        }
    }

    /// What is left out of `while … { … }` up to its first line, its end, and how that line starts.
    pub(super) fn braces_of_loop(&self) -> Option<(usize, Span, String)> {
        if !self.at_p(Punct::LBrace) || self.keeps_tokens {
            return None;
        }

        let close = self.closing_brace().filter(|&close| self.toks[close].first_on_line)?;
        let first = self.toks[self.pos + 1..close].iter().find(|t| t.first_on_line)?.span.start;
        let end = self.toks[close].span.clone();
        let line = self.src[self.line_start(first)..first].to_string();
        Some((self.peek().span.end, self.text_end_before(end.start)..end.end, line))
    }

    /// Where the `{` here is closed, if nothing else comes after it on its line than an `else`.
    pub(super) fn closing_brace(&self) -> Option<usize> {
        let close = self.matching_brace()?;
        let next = self.toks.get(close + 1)?;
        let is_over = is_end(next.kind) || next.first_on_line || next.kind == K::Kw(Keyword::Else);
        is_over.then_some(close)
    }

    fn matching_brace(&self) -> Option<usize> {
        let mut depth = 0;

        (self.pos..self.toks.len()).find(|&i| {
            match self.toks[i].kind {
                K::P(Punct::LBrace) => depth += 1,
                K::P(Punct::RBrace) => depth -= 1,
                _ => {}
            }

            depth == 0
        })
    }

    pub(super) fn line_start(&self, at: usize) -> usize {
        self.src[..at].rfind('\n').map_or(0, |at| at + 1)
    }

    /// How far the line that `at` is in is indented.
    pub(super) fn indent_at(&self, at: usize) -> usize {
        let line = &self.src[self.line_start(at)..];
        line.len() - line.trim_start_matches([' ', '\t']).len()
    }

    /// A line break, and the start of a line as far in as the one that `at` is in.
    pub(super) fn line_like(&self, at: usize) -> String {
        let line = self.line_start(at);
        format!("\n{}", &self.src[line..line + self.indent_at(at)])
    }

    pub(super) fn text_end_before(&self, at: usize) -> usize {
        self.src[..at].trim_end().len()
    }
}

fn word_before(word: &str) -> String {
    if word.is_empty() {
        String::new()
    } else {
        format!(" {word}")
    }
}
