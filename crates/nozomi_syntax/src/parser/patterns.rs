//! Patterns: `.Shipped at`, `(a, b)`, `[first, .., last]`, `{ id, .. }`.

use super::tokens::K;
use super::{is_upper, PResult, Parser};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};
use crate::tree::NodeKind;

impl Parser<'_> {
    pub(super) fn pattern(&mut self) -> PResult<Pat> {
        let start = self.peek().span.start;
        let first = self.pattern_app()?;

        let mut pat = if self.at_p(Punct::Pipe) && !self.pipe_starts_arm() {
            let mut alts = vec![first];

            while self.at_p(Punct::Pipe) && !self.pipe_starts_arm() {
                alts.push(self.node(NodeKind::OrPattern, |p| {
                    p.bump();
                    p.pattern_app()
                })?);
            }

            Pat { kind: PatKind::Or(alts), span: self.span_from(start) }
        } else {
            first
        };

        if self.at_ident_text("as") {
            let name = self.node(NodeKind::AsPattern, |p| {
                p.bump();
                p.ident()
            })?;
            pat = Pat { kind: PatKind::As(Box::new(pat), name), span: self.span_from(start) };
        }

        Ok(pat)
    }

    /// A pattern that isn't in brackets, where `.Rect w, h` and `a, b` are
    /// habits from other languages.
    pub(super) fn pattern_without_commas(&mut self) -> PResult<Pat> {
        let start = self.peek().span.start;
        let mut pat = self.pattern()?;

        if !self.at_p(Punct::Comma) {
            return Ok(pat);
        }

        let (mut items, mut commas) = (Vec::new(), Vec::new());

        while self.at_p(Punct::Comma) {
            commas.push((self.bump().span, String::new()));
            items.push(self.pattern()?);
        }

        let range = self.span_from(start);

        if let PatKind::Variant { args, record: None, .. } = &mut pat.kind {
            args.extend(items);
            let help = "write `.Rect width height`";
            self.mistake(range, "the values of a variant have no commas between them", help, commas);
            return Ok(pat);
        }

        let edits = vec![(start..start, "(".to_string()), (range.end..range.end, ")".to_string())];
        self.mistake(range.clone(), "a tuple needs parentheses", "write `(a, b)`", edits);
        items.insert(0, pat);
        Ok(Pat { kind: PatKind::Tuple(items), span: range })
    }

    /// A `|` at the start of a line opens the next arm, never an
    /// alternative.
    pub(super) fn pipe_starts_arm(&self) -> bool {
        self.peek().first_on_line
    }

    pub(super) fn pattern_app(&mut self) -> PResult<Pat> {
        let start = self.peek().span.start;

        // `.Variant args` or `Name args` / `Path.Variant args`
        let variant_name = if self.at_p(Punct::Dot) && self.peek_at(1).kind == K::Ident {
            self.bump();
            Some(self.bump_text())
        } else if self.kind() == K::Ident && is_upper(self.text()) {
            let mut name = self.bump_text();

            while self.at_p(Punct::Dot) && self.peek().touches && self.peek_at(1).kind == K::Ident {
                self.bump();
                name = self.bump_text(); // `Job.Queued`: the variant name decides
            }

            Some(name)
        } else {
            None
        };

        let Some(name) = variant_name else {
            return self.pattern_atom();
        };

        if self.at_p(Punct::LBrace) {
            let (fields, rest) = self.record_pattern_fields()?;
            return Ok(Pat {
                kind: PatKind::Variant { name, args: Vec::new(), record: Some((fields, rest)) },
                span: self.span_from(start),
            });
        }

        let mut args = Vec::new();

        while self.pattern_arg_starts() {
            args.push(self.pattern_atom()?);
        }

        Ok(Pat { kind: PatKind::Variant { name, args, record: None }, span: self.span_from(start) })
    }

    pub(super) fn pattern_arg_starts(&self) -> bool {
        match self.kind() {
            K::Ident => !matches!(self.text(), "as" | "when"),
            K::Lit | K::P(Punct::LParen) | K::P(Punct::LBracket) | K::Kw(Keyword::Mut) => true,
            K::Kw(Keyword::True) | K::Kw(Keyword::False) => true,
            K::P(Punct::Dot) => self.peek_at(1).kind == K::Ident,
            K::P(Punct::Minus) => self.peek_at(1).kind == K::Lit,
            _ => false,
        }
    }

    pub(super) fn record_pattern_fields(&mut self) -> PResult<(Vec<(String, Pat)>, bool)> {
        self.node(NodeKind::RecordPattern, |p| p.nested(|p| p.record_pattern_inner()))
    }

    pub(super) fn record_pattern_inner(&mut self) -> PResult<(Vec<(String, Pat)>, bool)> {
        self.expect_p(Punct::LBrace)?;
        let mut fields = Vec::new();
        let mut rest = false;

        while !self.at_p(Punct::RBrace) {
            if self.at_p(Punct::Dot) {
                self.bump();
                self.expect_p(Punct::Dot)?;
                rest = true;
            } else {
                let s = self.peek().span.clone();
                let mutable = self.eat_kw(Keyword::Mut);
                let name = self.ident()?;

                let pat = if self.eat_p(Punct::Colon) {
                    self.pattern()?
                } else {
                    Pat { kind: PatKind::Bind { name: name.clone(), mutable }, span: s }
                };

                fields.push((name, pat));
            }

            if !self.eat_p(Punct::Comma) {
                break;
            }
        }

        self.expect_p(Punct::RBrace)?;
        Ok((fields, rest))
    }

    pub(super) fn pattern_atom(&mut self) -> PResult<Pat> {
        self.nested(|p| match p.kind() {
            K::P(Punct::LParen) => p.node(NodeKind::TuplePattern, |p| p.pattern_atom_inner()),
            K::P(Punct::LBracket) => p.node(NodeKind::RecordPattern, |p| p.pattern_atom_inner()),
            _ => p.pattern_atom_inner(),
        })
    }

    pub(super) fn pattern_atom_inner(&mut self) -> PResult<Pat> {
        let start = self.peek().span.start;

        let kind = match self.kind() {
            K::Ident if self.text() == "_" => {
                self.bump();
                PatKind::Wild
            }
            K::Ident if is_upper(self.text()) => {
                // A variant with no payload in argument position: `Some None`
                let name = self.bump_text();
                PatKind::Variant { name, args: Vec::new(), record: None }
            }
            K::Ident => PatKind::Bind { name: self.bump_text(), mutable: false },
            K::Kw(Keyword::Mut) => {
                self.bump();
                PatKind::Bind { name: self.ident()?, mutable: true }
            }
            K::P(Punct::Amp) => {
                self.bump();
                self.eat_kw(Keyword::Mut);
                return self.pattern_atom();
            }
            K::Lit | K::Kw(Keyword::True) | K::Kw(Keyword::False) => {
                let e = self.atom()?;
                PatKind::Lit(Box::new(e))
            }
            K::P(Punct::Minus) => {
                let e = self.unary()?;
                PatKind::Lit(Box::new(e))
            }
            K::P(Punct::Dot) if self.peek_at(1).kind == K::Ident => {
                self.bump();
                let name = self.bump_text();
                PatKind::Variant { name, args: Vec::new(), record: None }
            }
            K::P(Punct::LParen) => {
                self.bump();

                if self.eat_p(Punct::RParen) {
                    PatKind::Unit
                } else {
                    let first = self.pattern()?;

                    if self.at_p(Punct::Comma) {
                        let mut items = vec![first];

                        while self.eat_p(Punct::Comma) {
                            if self.at_p(Punct::RParen) {
                                break;
                            }

                            items.push(self.pattern()?);
                        }

                        self.expect_p(Punct::RParen)?;
                        PatKind::Tuple(items)
                    } else {
                        self.expect_p(Punct::RParen)?;
                        return Ok(first);
                    }
                }
            }
            K::P(Punct::LBracket) => {
                self.bump();
                let mut before = Vec::new();
                let mut after = Vec::new();
                let mut rest = None;

                while !self.at_p(Punct::RBracket) {
                    if self.at_p(Punct::Dot) && self.peek_at(1).kind == K::P(Punct::Dot) {
                        self.bump();
                        self.bump();
                        rest = Some(None);
                    } else if self.kind() == K::Ident && self.peek_at(1).kind == K::P(Punct::At) {
                        let name = self.bump_text();
                        self.bump(); // @
                        self.expect_p(Punct::Dot)?;
                        self.expect_p(Punct::Dot)?;
                        rest = Some(Some(name));
                    } else {
                        let p = self.pattern()?;

                        if rest.is_some() {
                            after.push(p)
                        } else {
                            before.push(p)
                        }
                    }

                    if !self.eat_p(Punct::Comma) {
                        break;
                    }
                }

                self.expect_p(Punct::RBracket)?;
                PatKind::Slice { before, rest, after }
            }
            K::P(Punct::LBrace) => {
                let (fields, rest) = self.record_pattern_fields()?;
                PatKind::Struct { name: String::new(), fields, rest }
            }
            _ => {
                self.error_here("expected a pattern")?;
                unreachable!()
            }
        };

        Ok(Pat { kind, span: self.span_from(start) })
    }
}

/// Can this pattern fail to match, going by its spelling?
pub(super) fn can_fail(p: &Pat) -> bool {
    match &p.kind {
        PatKind::Wild | PatKind::Bind { .. } | PatKind::Unit => false,
        PatKind::Tuple(ps) => ps.iter().any(can_fail),
        PatKind::Struct { fields, .. } => fields.iter().any(|f| can_fail(&f.1)),
        PatKind::As(p, _) => can_fail(p),
        _ => true,
    }
}
