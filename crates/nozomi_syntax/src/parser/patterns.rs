//! Patterns: `.Shipped at`, `(a, b)`, `[first, .., last]`, `{ id, .. }`.

use super::tokens::K;
use super::{is_upper, PResult, Parser};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};
use crate::tree::NodeKind;

const A_TYPE: &str = "a part of a pattern has no type";
pub(super) const MUT_TWICE: &str = "`mut` stands here twice";

impl Parser<'_> {
    /// The `mut` before a name.
    pub(super) fn eat_mut(&mut self) -> bool {
        let is_mut = self.eat_kw(Keyword::Mut);

        while is_mut && self.at_kw(Keyword::Mut) {
            let range = self.bump().span.start..self.peek().span.start;
            self.mistake(range.clone(), MUT_TWICE, "leave one out", vec![(range, String::new())]);
        }

        is_mut
    }

    pub(super) fn pattern(&mut self) -> PResult<Pat> {
        let start = self.peek().span.start;
        let first = self.cons_pattern()?;

        let mut pat = if self.at_p(Punct::Pipe) && !self.pipe_starts_arm() {
            let mut alts = vec![first];

            while self.at_p(Punct::Pipe) && !self.pipe_starts_arm() {
                alts.push(self.node(NodeKind::OrPattern, |p| {
                    p.bump();
                    p.cons_pattern()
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

    /// `9`, `-9` or `'z'`. Nothing that follows it is an argument: `| 1..=9 | None | …`.
    fn lone_number(&mut self) -> PResult<Expr> {
        if !self.at_p(Punct::Minus) {
            return self.atom();
        }

        if self.peek_at(1).kind != K::Lit {
            return self.unary();
        }

        let start = self.peek().span.start;
        let e = self.node(NodeKind::Prefix, |p| {
            p.bump();
            p.atom()
        })?;
        let span = self.span_from(start);

        let kind = match e.kind {
            ExprKind::Int(n, ty) => ExprKind::Int(-n, ty),
            ExprKind::Float(double, single, ty) => ExprKind::Float(-double, -single, ty),
            _ => ExprKind::Unary(UnOp::Neg, Box::new(e)),
        };
        Ok(Expr { kind, span })
    }

    /// `1..=9`, whose first value `from` has been read.
    fn range_pattern(&mut self, from: Option<Expr>) -> PResult<PatKind> {
        let start = from.as_ref().map_or(self.peek().span.start, |e| e.span.start);
        self.bump();
        self.bump();
        let inclusive = self.at_p(Punct::Assign) && self.peek().touches;

        if inclusive {
            self.bump();
        }

        let has_end = self.kind() == K::Lit || self.at_p(Punct::Minus);
        let end = if has_end { Some(self.lone_number()?) } else { None };
        let end_name = if end.is_none() && self.peek().touches { self.name_with_dots() } else { None };

        if let (Some(start), Some(end)) = (&from, &end) {
            return Ok(PatKind::Range { start: Box::new(start.clone()), end: Box::new(end.clone()), inclusive });
        }

        // `LIMIT..=9` and `u32.MIN..=9`: the name before it was a pattern of its own.
        let before = &self.src[..start];
        let start_name = before.trim_end_matches(|c: char| c.is_alphanumeric() || matches!(c, '_' | '.')).len();
        let start_name = if from.is_none() { start_name..start } else { start..start };
        let range = self.span_from(start_name.start);
        let code = |e: &Expr| &self.src[e.span.clone()];
        let name = if self.src[range.clone()].contains('\'') { 'c' } else { 'n' };
        let has_name = !start_name.is_empty() || end_name.is_some();
        let first = from.as_ref().map(code).or((!start_name.is_empty()).then(|| &self.src[start_name]));
        let last = end.as_ref().map(code).or(end_name.map(|name| &self.src[name]));
        let sign = if inclusive { "<=" } else { "<" };

        let test = match (first, last) {
            (Some(first), Some(last)) => format!("{name} >= {first} && {name} {sign} {last}"),
            (Some(first), None) => format!("{name} >= {first}"),
            (None, Some(last)) => format!("{name} {sign} {last}"),
            (None, None) => format!("{name} < 10"),
        };

        let (message, help) = if has_name {
            (
                "a range in a pattern goes from one written number or character to another",
                "put a name there and test it",
            )
        } else {
            ("a range in a pattern has a start and an end", "write both, or put a name there and test it")
        };

        self.mistake(range, message, &format!("{help}: `when {test}`"), Vec::new());
        Ok(PatKind::Wild)
    }

    /// Where `LIMIT` or `u32.MAX` is, after going past it.
    fn name_with_dots(&mut self) -> Option<Span> {
        let start = self.peek().span.start;

        while self.kind() == K::Ident {
            self.bump();

            if !(self.at_p(Punct::Dot) && self.peek().touches && self.peek_at(1).kind == K::Ident) {
                return Some(self.span_from(start));
            }

            self.bump();
        }

        None
    }

    /// `..=9`, and not the `..` of a list.
    fn at_range_end(&self) -> bool {
        self.at_two_dots() && matches!(self.peek_at(2).kind, K::Lit | K::P(Punct::Assign | Punct::Minus))
    }

    /// The `..` or `..rest` of a list.
    fn rest_of_list(&mut self) -> PResult<Option<Rest>> {
        let start = self.peek().span.start;

        // Rust's `rest @ ..`
        if self.kind() == K::Ident && self.peek_at(1).kind == K::P(Punct::At) {
            let name = self.bump_text();
            self.bump();
            self.expect_p(Punct::Dot)?;
            self.expect_p(Punct::Dot)?;
            let span = self.span_from(start);
            let help = format!("write `..{name}`");
            let edits = vec![(span.clone(), format!("..{name}"))];
            self.mistake(span.clone(), "the name of the rest goes after the dots", &help, edits);
            return Ok(Some(Rest { name: Some(name), span }));
        }

        if let Some(rest) = self.rest_of_other_languages() {
            return Ok(Some(rest));
        }

        if !self.at_two_dots() || self.at_range_end() {
            return Ok(None);
        }

        self.bump();
        let dots = self.bump().span.end;

        // `.. as rest`
        if self.at_ident_text("as") && self.peek_at(1).kind == K::Ident {
            self.bump();
        }

        if self.at_kw(Keyword::Mut) {
            let range = self.bump().span.start..self.peek().span.start;
            let help = "leave out the `mut`: `sort` and `reverse` can change `xs[1..]` where it is";
            self.mistake(
                range.clone(),
                "the rest is a borrowed part, so it can't change",
                help,
                vec![(range, String::new())],
            );
        } else if self.kind() == K::Ident && !self.peek().touches {
            let name = self.peek().span.clone();
            let help = format!("write `..{}`", &self.src[name.clone()]);
            let edits = vec![(dots..name.start, String::new())];
            self.mistake(start..name.end, "there is no space between the dots and the name of the rest", &help, edits);
        }

        let name = if self.kind() == K::Ident { Some(self.bump_text()) } else { None };
        Ok(Some(Rest { name, span: self.span_from(start) }))
    }

    /// `...rest`, `*rest` and `rest..`.
    fn rest_of_other_languages(&mut self) -> Option<Rest> {
        let is = |p: &Self, i: usize, punct| p.peek_at(i).kind == K::P(punct);
        let is_name = |p: &Self, i: usize| p.peek_at(i).kind == K::Ident;
        let touch = |p: &Self, last: usize| (1..=last).all(|i| p.peek_at(i).touches);
        let has_dots = |p: &Self, from: usize| is(p, from, Punct::Dot) && is(p, from + 1, Punct::Dot);

        let (count, name) = if has_dots(self, 0) && is(self, 2, Punct::Dot) && touch(self, 2) {
            if is_name(self, 3) {
                (4, Some(3))
            } else {
                (3, None)
            }
        } else if is(self, 0, Punct::Star) && is_name(self, 1) {
            (2, Some(1))
        } else if is_name(self, 0) && has_dots(self, 1) && touch(self, 2) {
            (3, Some(0))
        } else {
            return None;
        };

        let start = self.peek().span.start;
        let name = name.map(|i| self.text_of(self.peek_at(i)).to_string());
        (0..count).for_each(|_| drop(self.bump()));
        let span = self.span_from(start);
        let right = format!("..{}", name.as_deref().unwrap_or_default());
        let edits = vec![(span.clone(), right.clone())];
        self.mistake(
            span.clone(),
            "the rest of a list has two dots before its name",
            &format!("write `{right}`"),
            edits,
        );
        Some(Rest { name, span })
    }

    /// `x :: rest`, as other languages write it.
    fn cons_pattern(&mut self) -> PResult<Pat> {
        let start = self.peek().span.start;
        let first = self.pattern_app()?;

        if !self.at_p(Punct::ColonColon) {
            return Ok(first);
        }

        let mut items = vec![first];

        while self.eat_p(Punct::ColonColon) {
            items.push(self.pattern_app()?);
        }

        let last = items.pop().expect("one for each `::`");
        let span = self.span_from(start);
        let code = |p: &Pat| self.src[p.span.clone()].to_string();
        let mut parts: Vec<String> = items.iter().map(code).collect();

        let rest = match &last.kind {
            PatKind::Bind { name, .. } => Some(Rest { name: Some(name.clone()), span: last.span.clone() }),
            PatKind::Slice { before, rest: None, .. } if before.is_empty() => None,
            _ => Some(Rest { name: None, span: last.span.clone() }),
        };

        let is_known = matches!(last.kind, PatKind::Bind { .. } | PatKind::Wild) || rest.is_none();
        parts.extend(rest.iter().map(|r| format!("..{}", r.name.as_deref().unwrap_or_default())));
        let list = format!("[{}]", parts.join(", "));
        let edits = if is_known { vec![(span.clone(), list.clone())] } else { Vec::new() };
        self.mistake(span.clone(), "a Vector has no `::`", &format!("write `{list}`"), edits);
        Ok(Pat { kind: PatKind::Slice { before: items, rest, after: Vec::new() }, span })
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

        if !self.is_result_of_go(&range) {
            let edits = vec![(start..start, "(".to_string()), (range.end..range.end, ")".to_string())];
            let help = format!("write `({})`", &self.src[range.clone()]);
            self.mistake(range.clone(), "a tuple needs parentheses", &help, edits);
        }

        items.insert(0, pat);
        Ok(Pat { kind: PatKind::Tuple(items), span: range })
    }

    /// A `|` at the start of a line opens the next arm, never an
    /// alternative.
    pub(super) fn pipe_starts_arm(&self) -> bool {
        self.peek().first_on_line
    }

    pub(super) fn pattern_app(&mut self) -> PResult<Pat> {
        let (start, start_at) = (self.peek().span.start, self.pos);

        // `.Variant args` or `Name args` / `Path.Variant args`
        let Some((path, name)) = self.variant_name() else {
            return self.pattern_atom();
        };

        if self.at_p(Punct::LBrace) {
            let (fields, rest) = self.record_pattern_fields()?;

            if self.toks[start_at].kind == K::P(Punct::Dot) && self.pattern_arg_starts() {
                let help = format!(
                    "the fields of a variant are all in its `{{ … }}`, and `..` stands for the others: `.{name} {{ x, .. \
                     }}`. A struct that it holds has parentheses: `.{name} (Point {{ x, .. }}) _`"
                );
                let found = format!("nothing can follow the `}}`, found `{}`", self.text());
                self.mistake(self.peek().span.clone(), &found, &help, Vec::new());

                while self.pattern_arg_starts() {
                    self.pattern_atom()?;
                }
            }

            return Ok(Pat {
                kind: PatKind::Variant { path, name, args: Vec::new(), record: Some((fields, rest)) },
                span: self.span_from(start),
            });
        }

        let mut args = Vec::new();

        while self.pattern_arg_starts() {
            args.push(self.pattern_atom()?);
        }

        if self.at_word_as_name() {
            self.error_here("expected a name")?;
        }

        Ok(Pat { kind: PatKind::Variant { path, name, args, record: None }, span: self.span_from(start) })
    }

    /// `.Queued`, `Queued`, `Job.Queued` or `event.Event.Paste`, where `event` is a module of a
    /// crate: the path before the name, and the name.
    fn variant_name(&mut self) -> Option<(Vec<String>, String)> {
        if self.at_p(Punct::Dot) && self.peek_at(1).kind == K::Ident {
            self.bump();
            return Some((Vec::new(), self.bump_text()));
        }

        if self.kind() != K::Ident || !is_upper(self.text()) && !self.path_of_type_ahead(0) {
            return None;
        }

        let mut path = Vec::new();
        let mut name = self.bump_text();

        while self.goes_on(0) {
            self.bump();
            path.push(std::mem::replace(&mut name, self.bump_text()));
        }

        Some((path, name))
    }

    /// Is there a `.name` after `n` tokens? `Expr::Num` is read as `Expr.Num`, as in an expression.
    fn goes_on(&self, n: usize) -> bool {
        let (dot, name) = (self.peek_at(n), self.peek_at(n + 1));
        let is_dot = dot.kind == K::P(Punct::Dot) || dot.kind == K::P(Punct::ColonColon) && name.touches;
        is_dot && dot.touches && name.kind == K::Ident
    }

    /// Does `event.Event` start `n` tokens from here, more than one name with a type at the end?
    pub(super) fn path_of_type_ahead(&self, mut n: usize) -> bool {
        let start = n;

        while self.goes_on(n + 1) {
            n += 2;
        }

        n > start && is_upper(self.text_of(self.peek_at(n)))
    }

    pub(super) fn pattern_arg_starts(&self) -> bool {
        match self.kind() {
            K::Ident => !matches!(self.text(), "as" | "when"),
            K::Lit | K::P(Punct::LParen | Punct::LBracket | Punct::Amp) | K::Kw(Keyword::Mut) => true,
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
                let start = self.peek().span.start;
                let mutable = self.eat_mut();
                let at = self.peek().span.start;
                let name = self.ident()?;

                let pat = if self.eat_p(Punct::Colon) {
                    if mutable {
                        self.mut_before_field(start..at, &name);
                    }

                    self.pattern()?
                } else {
                    Pat { kind: PatKind::Bind { name: name.clone(), mutable }, span: self.span_from(start) }
                };

                // `{ name cups }`
                if self.kind() == K::Ident {
                    self.no_comma(&name, self.pos);
                    fields.push((name, pat));
                    continue;
                }

                fields.push((name, pat));
            }

            if !self.eat_p(Punct::Comma) {
                break;
            }
        }

        self.expect_p(Punct::RBrace)?;
        Ok((fields, rest))
    }

    /// The `mut` in `{ mut x: y }`, whose new name comes next.
    fn mut_before_field(&mut self, place: Span, field: &str) {
        let next = self.peek().clone();
        let is_name = next.kind == K::Ident && !is_upper(self.text());
        let message = "`mut` goes before the new name, and not before the field";

        let (help, edits) = match is_name {
            true => (
                format!("write `{field}: mut {}`", self.text()),
                vec![(place.clone(), String::new()), (next.span.start..next.span.start, "mut ".to_string())],
            ),
            false => ("leave it out, and put it before a name".to_string(), vec![(place.clone(), String::new())]),
        };

        self.mistake(place, message, &help, edits);
    }

    /// The `&` or `&mut` that Rust writes before a name to take a borrow off. Here the name gets
    /// the same with it and without it.
    #[inline(never)]
    pub(super) fn idle_borrow(&mut self, place: &str, help: &str) {
        let start = self.peek().span.start;
        let borrow = if self.peek_at(1).kind == K::Kw(Keyword::Mut) { "&mut" } else { "&" };

        while self.eat_p(Punct::Amp) || self.eat_p(Punct::DoubleAmp) {
            self.eat_kw(Keyword::Mut);
        }

        let range = self.span_from(start);
        let message = format!("`{borrow}` does nothing {place}");
        let rest = &self.src[range.end..];
        let end = self.src.len() - rest.trim_start_matches(' ').len();
        self.mistake(range, &message, help, vec![(start..end, String::new())]);
    }

    /// The same before the name of a parameter, where it looks as if it borrowed.
    pub(super) fn idle_borrow_of_param(&mut self) {
        if !matches!(self.kind(), K::P(Punct::Amp | Punct::DoubleAmp)) {
            return;
        }

        let is_mut = self.peek_at(1).kind == K::Kw(Keyword::Mut);
        let borrow = if is_mut { "&mut" } else { "&" };
        let space = if is_mut { " " } else { "" };
        let help = format!("to borrow, say it in the type, as in `(name: {borrow}{space}String)`");
        self.idle_borrow("before the name of a parameter", &help);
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
                self.eat_mut();
                PatKind::Bind { name: self.ident()?, mutable: true }
            }
            K::P(Punct::Amp | Punct::DoubleAmp) => {
                self.idle_borrow("in a pattern", "leave it out");
                return self.pattern_atom();
            }
            K::Lit | K::Kw(Keyword::True) | K::Kw(Keyword::False) => {
                let e = self.atom()?;

                if self.at_two_dots() {
                    self.range_pattern(Some(e))?
                } else {
                    PatKind::Lit(Box::new(e))
                }
            }
            K::P(Punct::Minus) => {
                let e = self.lone_number()?;

                if self.at_two_dots() {
                    self.range_pattern(Some(e))?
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
                    if let Some(found) = self.rest_of_list()? {
                        if rest.is_some() {
                            let help =
                                "how many items it stands for has to be clear: write the other ones as names or `_`";
                            self.mistake(found.span.clone(), "a list pattern has only one `..`", help, Vec::new());
                        }

                        rest = Some(found);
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
