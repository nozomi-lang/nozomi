//! Patterns: `.Shipped at`, `(a, b)`, `[first, .., last]`, `{ id, .. }`.

use super::tokens::K;
use super::{is_upper, PResult, Parser};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};
use crate::tree::NodeKind;

const A_RANGE: &str = "a pattern can't be a range";
const A_TYPE: &str = "a part of a pattern has no type";

fn name_and_test(test: &str) -> String {
    format!("put a name there, and test it in an arm of a `match`: `when {test}`")
}

impl Parser<'_> {
    pub(super) fn pattern(&mut self) -> PResult<Pat> {
        let (start, errors) = (self.peek().span.start, self.errors.len());
        let first = self.pattern_app()?;

        let mut pat = if self.at_p(Punct::Pipe) && !self.pipe_starts_arm() {
            let mut alts = vec![first];

            while self.at_p(Punct::Pipe) && !self.pipe_starts_arm() {
                alts.push(self.node(NodeKind::OrPattern, |p| {
                    p.bump();
                    p.pattern_app()
                })?);
            }

            self.ranges_in_one(start, &alts, errors);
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

    /// `1..=9`, whose first value `from` has been read.
    fn range_pattern(&mut self, from: Option<Span>) -> PResult<PatKind> {
        let start = from.as_ref().map_or(self.peek().span.start, |s| s.start);
        self.bump();
        self.bump();
        self.eat_p(Punct::Assign);

        if self.kind() == K::Lit || self.at_p(Punct::Minus) {
            self.unary()?;
        }

        let range = self.span_from(start);
        let help = name_and_test(&self.test_of(&range));
        self.mistake(range, A_RANGE, &help, Vec::new());
        Ok(PatKind::Wild)
    }

    /// `..=9`, and not the `..` of a list.
    fn at_range_end(&self) -> bool {
        self.at_two_dots() && matches!(self.peek_at(2).kind, K::Lit | K::P(Punct::Assign | Punct::Minus))
    }

    /// `'a'..='z' | 'A'..='Z'` takes one name and one test.
    fn ranges_in_one(&mut self, start: usize, alts: &[Pat], errors: usize) {
        let is_test = |p: &Pat| matches!(p.kind, PatKind::Lit(_)) || self.is_range(&p.span);

        if !alts.iter().any(|p| self.is_range(&p.span)) || !alts.iter().all(is_test) {
            return;
        }

        let tests: Vec<String> = alts.iter().map(|p| self.test_of(&p.span)).collect();
        self.errors.truncate(errors);
        self.mistake(self.span_from(start), A_RANGE, &name_and_test(&tests.join(" || ")), Vec::new());
    }

    fn is_range(&self, span: &Span) -> bool {
        self.errors.iter().any(|e| e.message == A_RANGE && e.range == *span)
    }

    /// `n >= 1 && n <= 9` for the pattern `1..=9`, `n == 1` for `1`.
    fn test_of(&self, span: &Span) -> String {
        let code = &self.src[span.clone()];
        let name = if code.contains('\'') { 'c' } else { 'n' };
        let from = self.toks.partition_point(|t| t.span.start < span.start);
        let mut inside = self.toks[from..].iter().take_while(|t| t.span.end <= span.end);
        let Some(dots) = inside.find(|t| t.kind == K::P(Punct::Dot)) else { return format!("{name} == {code}") };
        let first = self.src[span.start..dots.span.start].trim();
        let last = self.src[dots.span.end + 1..span.end].trim();
        let mut tests = Vec::new();

        if !first.is_empty() {
            tests.push(format!("{name} >= {first}"));
        }

        if let Some(last) = last.strip_prefix('=') {
            tests.push(format!("{name} <= {}", last.trim()));
        } else if !last.is_empty() {
            tests.push(format!("{name} < {last}"));
        }

        tests.join(" && ")
    }

    /// `: u32` behind a part of a pattern.
    fn no_type(&mut self) -> PResult<()> {
        if self.at_p(Punct::Colon) {
            let start = self.toks[self.pos - 1].span.end;
            self.bump();
            self.ty()?;
            let range = self.span_from(start);
            let edits = vec![(range.clone(), String::new())];
            self.mistake(range.start + 1..range.end, A_TYPE, "leave it out", edits);
        }

        Ok(())
    }

    /// The types in the pattern of a `let` go behind it.
    pub(super) fn types_behind(&mut self, pat: &Pat, errors: usize) {
        let (typed, rest): (Vec<_>, Vec<_>) =
            self.errors.split_off(errors).into_iter().partition(|e| e.message == A_TYPE);
        self.errors.extend(rest);
        let Some(first) = typed.first() else { return };
        let edits: Vec<(Span, String)> = typed.iter().flat_map(|e| e.edits.clone()).collect();
        let types: Vec<&str> = typed.iter().map(|e| self.src[e.range.clone()].trim()).collect();
        let end = pat.span.end;
        let is_part = |p: &Pat| edits.iter().any(|(span, _)| span.start == p.span.end);

        let (help, edits) = match &pat.kind {
            PatKind::Tuple(items) if items.len() == types.len() && items.iter().all(is_part) => {
                let mut left = self.src[pat.span.clone()].to_string();
                edits.iter().rev().for_each(|(at, _)| {
                    left.replace_range(at.start - pat.span.start..at.end - pat.span.start, "");
                });
                let types = format!(": ({})", types.join(", "));
                let help = format!("write `let {left}{types} = …`");
                (help, edits.iter().cloned().chain([(end..end, types)]).collect())
            }
            _ => {
                let help = "leave it out, or write the type of the whole value: `let (a, b): (u32, String) = …`";
                (help.to_string(), Vec::new())
            }
        };

        self.mistake(first.range.clone(), A_TYPE, &help, edits);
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
        let Some((path, name)) = self.variant_name() else {
            return self.pattern_atom();
        };

        if self.at_p(Punct::LBrace) {
            let (fields, rest) = self.record_pattern_fields()?;
            return Ok(Pat {
                kind: PatKind::Variant { path, name, args: Vec::new(), record: Some((fields, rest)) },
                span: self.span_from(start),
            });
        }

        let mut args = Vec::new();

        while self.pattern_arg_starts() {
            args.push(self.pattern_atom()?);
        }

        Ok(Pat { kind: PatKind::Variant { path, name, args, record: None }, span: self.span_from(start) })
    }

    /// `.Queued`, `Queued` or `Job.Queued`: the path before the name, and the name.
    fn variant_name(&mut self) -> Option<(Vec<String>, String)> {
        if self.at_p(Punct::Dot) && self.peek_at(1).kind == K::Ident {
            self.bump();
            return Some((Vec::new(), self.bump_text()));
        }

        if self.kind() != K::Ident || !is_upper(self.text()) {
            return None;
        }

        let mut path = Vec::new();
        let mut name = self.bump_text();

        while self.at_p(Punct::Dot) && self.peek().touches && self.peek_at(1).kind == K::Ident {
            self.bump();
            path.push(std::mem::replace(&mut name, self.bump_text()));
        }

        Some((path, name))
    }

    pub(super) fn pattern_arg_starts(&self) -> bool {
        match self.kind() {
            K::Ident => !matches!(self.text(), "as" | "when"),
            K::Lit | K::P(Punct::LParen) | K::P(Punct::LBracket) | K::Kw(Keyword::Mut) => true,
            K::Kw(Keyword::True) | K::Kw(Keyword::False) => true,
            K::P(Punct::Dot) => self.peek_at(1).kind == K::Ident || self.at_range_end(),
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

        // A variant with no payload in argument position: `Some None`
        if let Some((path, name)) = self.variant_name() {
            let kind = PatKind::Variant { path, name, args: Vec::new(), record: None };
            return Ok(Pat { kind, span: self.span_from(start) });
        }

        let kind = match self.kind() {
            K::Ident if self.text() == "_" => {
                self.bump();
                PatKind::Wild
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

                if self.at_two_dots() {
                    self.range_pattern(Some(e.span))?
                } else {
                    PatKind::Lit(Box::new(e))
                }
            }
            K::P(Punct::Minus) => {
                let e = self.unary()?;

                if self.at_two_dots() {
                    self.range_pattern(Some(e.span))?
                } else {
                    PatKind::Lit(Box::new(e))
                }
            }
            K::P(Punct::LParen) => {
                self.bump();

                if self.eat_p(Punct::RParen) {
                    PatKind::Unit
                } else {
                    let first = self.pattern()?;
                    self.no_type()?;

                    if self.at_p(Punct::Comma) {
                        let mut items = vec![first];

                        while self.eat_p(Punct::Comma) {
                            if self.at_p(Punct::RParen) {
                                break;
                            }

                            items.push(self.pattern()?);
                            self.no_type()?;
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
                        self.no_type()?;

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
            K::P(Punct::Dot) if self.at_range_end() => self.range_pattern(None)?,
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
