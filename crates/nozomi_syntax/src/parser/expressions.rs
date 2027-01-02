//! Expressions: operators, calls and their arguments, chains, closures, `if`
//! and `match`.

use super::tokens::K;
use super::{is_end, is_layout, is_upper, PResult, Parser, STEP};
use crate::ast::*;
use crate::layout::ELIF;
use crate::lexer::{Keyword, Punct};
use crate::templates::STAYS_ON_LINE;
use crate::tree::NodeKind;

/// What helps when a value is where `try … else` needs an error.
pub(super) const FILLED: &str = "a list has no `; n` in it";
pub const DEFAULT_VALUE: &str = "for a default value use `.unwrap_or`";

/// What to write for something that stops a program in other languages.
pub fn how_to_stop(name: &str) -> Option<&'static str> {
    match name {
        "panic" | "unreachable" | "failwith" => Some(
            "`fail \"why\"` returns an error, and `x.expect \"why\"` stops the program if an Option or a Result has \
             no value",
        ),
        "todo" | "unimplemented" => Some("write `...`, which stands for code that isn't written yet"),
        _ => None,
    }
}

impl Parser<'_> {
    pub fn expr(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;
        let e = self.binary(0)?;

        if self.at_two_dots() {
            let dots = self.bump().span.start..self.bump().span.end;

            if self.in_index && self.at_p(Punct::RBracket) {
                let end = Box::new(Expr { kind: ExprKind::End, span: dots });
                let kind = ExprKind::Range { start: Box::new(e), end, inclusive: false };
                return Ok(Expr { kind, span: self.span_from(start) });
            }

            let inclusive = self.at_p(Punct::Assign) && self.peek().touches;

            if inclusive {
                self.bump();
            } else if self.at_p(Punct::RParen) {
                let help = "only brackets take one, as in `xs[1..]`: write the end here, as in `1..xs.len`";
                self.mistake(dots, "this range has no end", help, Vec::new());
                return Ok(e);
            }

            let end = self.binary(0)?;
            return Ok(Expr {
                kind: ExprKind::Range { start: Box::new(e), end: Box::new(end), inclusive },
                span: self.span_from(start),
            });
        }

        if self.at_kw(Keyword::If) && self.at_choice_of_python() {
            self.choice_of_python(&e.span);
        }

        Ok(e)
    }

    /// `...` or `???`, for what isn't written yet.
    fn three_of(&mut self, p: Punct, written: &str) {
        let start = self.peek().span.start;
        while self.eat_p(p) {}
        let range = self.span_from(start);

        if &self.src[range.clone()] != written {
            let edits = vec![(range.clone(), written.to_string())];
            self.mistake(range, "what isn't written yet is a `...`", &format!("write `{written}`"), edits);
        }
    }

    /// Exactly two dots: `...` is a body that isn't written yet.
    pub(super) fn at_two_dots(&self) -> bool {
        self.at_p(Punct::Dot)
            && self.peek_at(1).kind == K::P(Punct::Dot)
            && self.peek_at(1).touches
            && self.peek_at(2).kind != K::P(Punct::Dot)
    }

    /// What stands between the brackets: also `2..` and `..2`.
    fn index(&mut self) -> PResult<Expr> {
        let (bracket, start) = (self.toks[self.pos - 1].span.start, self.peek().span.start);

        // `xs[:3]`
        if self.at_p(Punct::Colon) {
            self.slice_of_python(None);
            return Ok(Expr { kind: ExprKind::Int(0.into(), None), span: self.span_from(start) });
        }

        if self.at_two_dots() {
            let dots = self.bump().span.start..self.bump().span.end;
            let inclusive = self.at_p(Punct::Assign) && self.peek().touches;

            if inclusive {
                self.bump();
            }

            // `xs[..]`
            if self.at_p(Punct::RBracket) {
                let brackets = (bracket..self.peek().span.end, String::new());
                let help = "for all of it leave out the brackets";
                self.mistake(dots.clone(), "this range has no start and no end", help, vec![brackets]);
                return Ok(Expr { kind: ExprKind::Int(0.into(), None), span: dots });
            }

            let end = Box::new(self.binary(0)?);
            let zero = Box::new(Expr { kind: ExprKind::Int(0.into(), None), span: dots });
            return Ok(Expr { kind: ExprKind::Range { start: zero, end, inclusive }, span: self.span_from(start) });
        }

        let outer = std::mem::replace(&mut self.in_index, true);
        let index = self.expr();
        self.in_index = outer;
        index
    }

    pub(super) fn binop(&self) -> Option<(BinOp, u8)> {
        let op = match self.kind() {
            K::P(Punct::DoubleAmp) => (BinOp::And, 2),
            K::P(Punct::EqEq) => (BinOp::Eq, 3),
            K::P(Punct::Assign) if self.in_condition && !self.at_fat_arrow() => (BinOp::Eq, 3),
            K::Kw(Keyword::And) if !self.peek().first_on_line => (BinOp::And, 2),
            K::P(Punct::NotEq) => (BinOp::Ne, 3),
            K::P(Punct::Lt) => (BinOp::Lt, 3),
            K::P(Punct::LtEq) => (BinOp::Le, 3),
            K::P(Punct::Gt) => (BinOp::Gt, 3),
            K::P(Punct::GtEq) => (BinOp::Ge, 3),
            K::P(Punct::Caret) => (BinOp::Xor, 4),
            K::P(Punct::PipeArrow) => (BinOp::Pipe, 5),
            K::P(Punct::ShiftLeft) => (BinOp::Shl, 6),
            K::P(Punct::ShiftLeftPercent) => (BinOp::WrapShl, 6),
            K::P(Punct::ShiftRight) => (BinOp::Shr, 6),
            K::P(Punct::Plus) => (BinOp::Add, 7),
            K::P(Punct::Minus) => (BinOp::Sub, 7),
            K::P(Punct::PlusPercent) => (BinOp::WrapAdd, 7),
            K::P(Punct::MinusPercent) => (BinOp::WrapSub, 7),
            K::P(Punct::Star) => (BinOp::Mul, 8),
            K::P(Punct::Slash) => (BinOp::Div, 8),
            K::P(Punct::Percent) => (BinOp::Rem, 8),
            K::P(Punct::StarPercent) => (BinOp::WrapMul, 8),
            // `||` is two `|` tokens to this lexer when spaced oddly; the
            // lexer produces Pipe Pipe for `||`.
            K::P(Punct::Pipe) if self.text() == "||" => (BinOp::Or, 1),
            _ => return None,
        };

        Some(op)
    }

    pub(super) fn binary(&mut self, min: u8) -> PResult<Expr> {
        self.measured(|p| p.binary_inner(min))
    }

    fn binary_inner(&mut self, min: u8) -> PResult<Expr> {
        let start = self.peek().span.start;
        let mut lhs = self.unary()?;
        self.conversions(&lhs);

        if self.at_power() {
            lhs = self.power(lhs)?;
        }

        loop {
            if self.at_p(Punct::Plus) && self.peek_at(1).kind == K::P(Punct::Plus) && self.peek_at(1).touches {
                let span = self.bump().span.start..self.bump().span.end;
                self.mistake(
                    span.clone(),
                    "Nozomi has no `++`: write `x += 1`",
                    "write `x += 1`",
                    vec![(span, " += 1".into())],
                );
                break;
            }

            if self.at_p(Punct::Minus) && self.peek_at(1).kind == K::P(Punct::Minus) && self.peek_at(1).touches {
                let span = self.bump().span.start..self.bump().span.end;
                self.mistake(
                    span.clone(),
                    "Nozomi has no `--`: write `x -= 1`",
                    "write `x -= 1`",
                    vec![(span, " -= 1".into())],
                );
                break;
            }

            if let Some(sign) = self.assigning_sign() {
                self.bump();
                self.bump();
                self.assigned_by_sign(start, sign)?;
                break;
            }

            let Some((op, prec)) = self.binop() else { break };

            if prec < min {
                break;
            }

            self.longer(if op == BinOp::Pipe { STEP } else { 1 })?;
            let sign = self.peek().span.clone();

            let rhs = self.node(NodeKind::BinOp, |p| {
                let text = p.src;
                let word = &text[p.bump().span];

                if op == BinOp::And && word == "and" {
                    p.mistake(sign.clone(), "`and` is `&&` here", "write `&&`", vec![(sign.clone(), "&&".into())]);
                } else if word == "=" {
                    let message = "`=` gives a value to a name, and `==` compares two";
                    p.mistake(sign.clone(), message, "write `==`", vec![(sign.clone(), "==".into())]);
                } else if matches!(op, BinOp::Eq | BinOp::Ne) && p.at_p(Punct::Assign) && p.peek().touches {
                    let extra = p.bump().span;
                    let message = if op == BinOp::Eq {
                        "equality is `==`, not `===`"
                    } else {
                        "what isn't equal is `!=`, not `!==`"
                    };
                    p.mistake(extra.clone(), message, &format!("write `{word}`"), vec![(extra, String::new())]);
                }
                let rhs = p.binary(prec + 1)?;

                if op == BinOp::Pipe && p.at_p(Punct::LBracket) && p.peek().touches {
                    p.index_after_step(&lhs, &rhs)?;
                }

                Ok(rhs)
            })?;

            if op == BinOp::Sub {
                self.negative_argument(&lhs, sign, &rhs);
            }

            // `>>` between functions is composition; the run time
            // decides, since both read the same.
            lhs = Expr { kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span: self.span_from(start) };
        }

        Ok(lhs)
    }

    /// The sign of `^=` and its like, which other languages have. Here only `+`, `-`, `*`, `/` and
    /// `%` have one.
    fn assigning_sign(&self) -> Option<&'static str> {
        let sign = match self.text() {
            "&" | "&&" => "&&",
            "|" | "||" => "||",
            "^" => "^",
            "<<" => "<<",
            ">>" => ">>",
            "+%" => "+%",
            "-%" => "-%",
            "*%" => "*%",
            _ => return None,
        };
        let next = self.peek_at(1);
        (next.kind == K::P(Punct::Assign) && next.touches).then_some(sign)
    }

    /// `flags |= 4` is `flags = flags || 4`. What it changes starts at `start`.
    fn assigned_by_sign(&mut self, start: usize, sign: &str) -> PResult<()> {
        let end = self.toks[self.pos - 1].span.end;
        let written = self.toks[self.pos - 2].span.start;
        let value = self.binary(0)?;
        let place = self.src[start..written].trim_end();
        let mut edits = vec![(written..end, format!("= {place} {sign}"))];

        if matches!(value.kind, ExprKind::Binary(..)) {
            edits.push((value.span.start..value.span.start, "(".into()));
            edits.push((value.span.end..value.span.end, ")".into()));
        }

        let message = format!("Nozomi has no `{}`", &self.src[written..end]);
        self.mistake(written..end, &message, &format!("write `{place} = {place} {sign} …`"), edits);
        Ok(())
    }

    /// `f 0 -200 100` reads as `f 0 - (200 100)`, and a number can't be called.
    fn negative_argument(&mut self, before: &Expr, sign: Span, after: &Expr) {
        let ExprKind::Call(number, _) = &after.kind else { return };
        let mut called = before;

        while let ExprKind::Binary(_, _, last) = &called.kind {
            called = last;
        }

        let is_number = matches!(number.kind, ExprKind::Int(..) | ExprKind::Float(..));

        if is_number && matches!(called.kind, ExprKind::Call(..) | ExprKind::Name(_) | ExprKind::Field(..)) {
            let new = format!("(-{})", &self.src[number.span.clone()]);
            let message = "a negative number needs parentheses as an argument";
            let place = sign.start..number.span.end;
            self.mistake(place.clone(), message, &format!("write `{new}`"), vec![(place, new)]);
        }
    }

    fn at_power(&self) -> bool {
        let next = self.peek_at(1);
        self.at_p(Punct::Star) && next.kind == K::P(Punct::Star) && next.touches
    }

    /// `x ** 2.0`. As `x * *y` it would be a product without a word, so this is no `BinOp`:
    /// the formatter leaves it alone.
    fn power(&mut self, base: Expr) -> PResult<Expr> {
        let sign = self.peek().span.start..self.peek_at(1).span.end;
        let mut parts = vec![base];

        while self.at_power() {
            self.bump();
            self.bump();
            parts.push(self.unary()?);
        }

        let last = parts.len() - 1;
        let mut new = self.as_argument(&parts[last].span);

        for (i, part) in parts[..last].iter().enumerate().rev() {
            new = format!("{}.pow {new}", self.as_argument(&part.span));

            if i > 0 {
                new = format!("({new})");
            }
        }

        let whole = self.span_from(parts[0].span.start);

        // `a.cmp **b` has the spaces of a call with an argument.
        let is_argument = self.src[..sign.start].ends_with(' ') && !self.src[sign.end..].starts_with(' ');

        if let ([call, given], true) = (parts.as_slice(), is_argument) {
            let (call, given) = (&self.src[call.span.clone()], &self.src[given.span.clone()]);
            let help = format!("write `{call} (*(*{given}))` for a call, or `{new}` for a power");
            self.mistake(sign, "Nozomi has no `**`", &help, Vec::new());
            return Ok(Expr { span: whole, ..parts.swap_remove(0) });
        }

        let is_negative = self.src[whole.clone()].starts_with('-');

        let help = match parts.as_slice() {
            // Languages differ in what the `-` is for.
            _ if is_negative => "write `-(x.pow n)` or `(-x).pow n`".to_string(),
            [a, b] if !matches!(b.kind, ExprKind::Int(..) | ExprKind::Float(..)) => {
                let (a, b) = (&self.src[a.span.clone()], &self.src[b.span.clone()]);
                format!("write `{new}`, or `{a} * *{b}` for a product with what `{b}` leads to")
            }
            _ => format!("write `{new}`"),
        };

        let edits = if is_negative { Vec::new() } else { vec![(whole.clone(), new)] };
        self.mistake(sign, "Nozomi has no `**`: write `x.pow n`", &help, edits);
        Ok(Expr { span: whole, ..parts.swap_remove(0) })
    }

    /// `half side |> .queues[i]`
    fn index_after_step(&mut self, value: &Expr, step: &Expr) -> PResult<()> {
        let index = self.peek().span.start;
        let whole = self.chain_suffixes(step.clone(), step.span.start)?.span;
        let is_field = self.src[whole.clone()].starts_with('.');
        let new = format!("{}{}", self.as_argument(&value.span), &self.src[whole.clone()]);
        let help = if is_field { format!("write `{new}`") } else { "give the value before it a name".to_string() };
        let edits = if is_field { vec![(value.span.start..whole.end, new)] } else { Vec::new() };
        self.mistake(index..whole.end, "a step after `|>` can't have an index", &help, edits);
        Ok(())
    }

    /// `n as u64`
    fn conversions(&mut self, value: &Expr) {
        while self.at_ident_text("as") && is_number(self.text_of(self.peek_at(1))) {
            let start = self.bump().span.start;
            let ty = self.bump_text();
            let from = self.toks.partition_point(|t| t.span.start < value.span.start);
            let is_piped = from > 0 && self.toks[from - 1].kind == K::P(Punct::PipeArrow);
            let value = if is_piped { "x".to_string() } else { self.as_argument(&value.span) };

            let help = match ty.as_str() {
                "f32" | "f64" => format!("write `{ty}.from {value}`"),
                "char" => format!("write `char.from {value}`, or `char.try_from {value}` if not every value is one"),
                _ => format!(
                    "write `{ty}.from {value}` if every value fits, `{ty}.try_from {value}` for a Result, or \
                     `{ty}.truncate_from {value}` to cut off a float or a larger number"
                ),
            };

            self.mistake(self.span_from(start), "numbers aren't converted with `as`", &help, Vec::new());
        }
    }

    /// The code at `span` as an argument of a call.
    pub(super) fn as_argument(&self, span: &Span) -> String {
        let code = &self.src[span.clone()];
        let from = self.toks.partition_point(|t| t.span.start < span.start);
        // The end of the code in a string is a token too, right after its last one.
        let tokens = self.toks[from..].iter().take_while(|t| t.span.start < span.end);
        let mut level = 0;

        let is_one = tokens.filter(|t| !is_layout(t.kind)).all(|t| {
            let is_inside = level > 0;

            match t.kind {
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => level += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => level -= 1,
                K::Ident | K::Lit | K::Kw(Keyword::True | Keyword::False) | K::P(Punct::Dot | Punct::Question) => {}
                _ if !is_inside => return false,
                _ => {}
            }

            is_inside || t.touches || t.span.start == span.start
        });

        if is_one {
            code.to_string()
        } else {
            format!("({code})")
        }
    }

    pub(super) fn unary(&mut self) -> PResult<Expr> {
        self.nested(|p| p.unary_inner())
    }

    fn unary_inner(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;

        let kind = match self.kind() {
            K::P(Punct::Minus | Punct::Bang | Punct::Star) => {
                let (op, inner) = self.node(NodeKind::Prefix, |p| Ok((p.bump().kind, p.after_star(Self::call)?)))?;

                match (op, inner.kind) {
                    // A negative literal stays a literal.
                    (K::P(Punct::Minus), ExprKind::Int(n, ty)) => ExprKind::Int(-n, ty),
                    (K::P(Punct::Minus), ExprKind::Float(double, single, ty)) => ExprKind::Float(-double, -single, ty),
                    (op, kind) => {
                        let op = match op {
                            K::P(Punct::Minus) => UnOp::Neg,
                            K::P(Punct::Bang) => UnOp::Not,
                            _ => UnOp::Deref,
                        };

                        ExprKind::Unary(op, Box::new(Expr { kind, span: inner.span }))
                    }
                }
            }
            K::P(Punct::Amp) if self.at_borrow_before_dyn() => return self.borrow_before_dyn(),
            K::P(Punct::Amp) => {
                let e = self.reference()?;
                self.after_reference(&e)?;
                return Ok(e);
            }
            K::Kw(Keyword::Move) => ExprKind::Move(Box::new(self.word(NodeKind::Prefix, |p| p.unary())?)),
            K::Kw(Keyword::Await) => ExprKind::Await(Box::new(self.word(NodeKind::Await, |p| p.call())?)),
            K::Kw(Keyword::Try) => return self.node(NodeKind::Path, |p| p.node(NodeKind::Try, |p| p.try_expr())),
            K::Kw(Keyword::Unsafe) => ExprKind::Unsafe(Box::new(self.word(NodeKind::Unsafe, |p| {
                if p.kind() == K::Indent {
                    p.block_expr()
                } else {
                    p.unary()
                }
            })?)),
            // `~bits`, and not the `~name:` of an argument.
            K::P(Punct::Tilde) if self.peek_at(1).touches && self.peek_at(2).kind != K::P(Punct::Colon) => {
                let sign = self.bump().span;
                let edits = vec![(sign.clone(), "!".to_string())];
                self.mistake(
                    sign,
                    "Nozomi has no `~`",
                    "write `!`, which also turns the bits of a number around",
                    edits,
                );
                return self.unary();
            }
            _ => return self.call(),
        };

        Ok(Expr { kind, span: self.span_from(start) })
    }

    /// `&x`, `&mut x`, `&*pointer`. What comes after it isn't a part of it:
    /// `f &x y` and `f &*x y` give two arguments to `f`.
    pub(super) fn reference(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;
        let kind = self.node(NodeKind::Prefix, |p| {
            p.bump();
            let mutable = p.eat_kw(Keyword::Mut);
            let place = if p.at_p(Punct::Star) { p.led_to()? } else { p.chain()? };
            Ok(ExprKind::Ref { mutable, expr: Box::new(place) })
        })?;
        let e = Expr { kind, span: self.span_from(start) };

        if matches!(&e.kind, ExprKind::Ref { expr, .. } if is_wrapper(expr)) {
            self.after_reference(&e)?;
        }

        Ok(e)
    }

    /// `&mut dyn c`, as Rust writes the type. Ours is `dyn &mut c`.
    fn at_borrow_before_dyn(&self) -> bool {
        let dyn_at = if self.peek_at(1).kind == K::Kw(Keyword::Mut) { 2 } else { 1 };
        let after = self.peek_at(dyn_at + 1);
        self.text_of(self.peek_at(dyn_at)) == "dyn"
            && !after.touches
            && matches!(after.kind, K::Ident | K::P(Punct::LParen | Punct::Amp))
    }

    #[inline(never)]
    fn borrow_before_dyn(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;
        self.node(NodeKind::Path, |p| {
            p.node(NodeKind::Type, |p| {
                p.bump();
                let mutable = p.eat_kw(Keyword::Mut);
                let borrow = p.span_from(start);
                p.bump(); // dyn
                let value = p.peek().span.start;
                let is_lent = p.at_p(Punct::Amp);
                let lent = if is_lent {
                    p.reference()?
                } else {
                    let expr = Box::new(p.chain()?);
                    Expr { kind: ExprKind::Ref { mutable, expr }, span: p.span_from(value) }
                };

                let (sign, new) = match (is_lent, mutable) {
                    (true, _) => ("&", "dyn "),
                    (_, false) => ("&", "dyn &"),
                    (_, true) => ("&mut", "dyn &mut "),
                };
                let help = format!("write `{new}{}`", &p.src[lent.span.clone()]);
                let message = format!("the `{sign}` goes after `dyn`");
                p.mistake(borrow, &message, &help, vec![(start..value, new.to_string())]);
                Ok(Expr { kind: ExprKind::Dyn(Box::new(lent)), span: p.span_from(start) })
            })
        })
    }

    /// The `*x` in `&*x`.
    fn led_to(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;
        let place = self.node(NodeKind::Prefix, |p| {
            p.bump();
            p.after_star(Self::chain)
        })?;
        Ok(Expr { kind: ExprKind::Unary(UnOp::Deref, Box::new(place)), span: self.span_from(start) })
    }

    /// What a `*` is for. A second `*` needs parentheses.
    fn after_star(&mut self, place: fn(&mut Self) -> PResult<Expr>) -> PResult<Expr> {
        if !self.at_p(Punct::Star) {
            return place(self);
        }

        let inner = self.nested(Self::led_to)?;
        let Span { start, end } = inner.span;
        let edits = vec![(start..start, "(".to_string()), (end..end, ")".to_string())];
        self.mistake(start..end, "a second `*` needs parentheses", "write `*(*x)`", edits);
        Ok(inner)
    }

    /// `let a = &f x`: the `&` borrows `f`, and nothing calls it.
    fn after_reference(&mut self, reference: &Expr) -> PResult<()> {
        let ExprKind::Ref { expr, .. } = &reference.kind else { return Ok(()) };

        if !self.starts_arg() {
            return Ok(());
        }

        let place = match &expr.kind {
            ExprKind::Unary(UnOp::Deref, place) => &place.span,
            _ => &expr.span,
        };
        // `&`, `&*` or `&mut *`.
        let sign = &self.src[reference.span.start..place.start];
        let name = &self.src[place.clone()];
        let message = format!("this `{}` is only for `{name}`, without what comes after it", sign.trim_end());
        let help = format!("write `{sign}({name} …)`");
        self.args()?;
        let end = self.span_from(place.start).end;
        let edits = vec![(place.start..place.start, "(".to_string()), (end..end, ")".to_string())];
        self.mistake(reference.span.clone(), &message, &help, edits);
        Ok(())
    }

    /// A word in front of an expression: `move x`, `await x`, `unsafe x`.
    pub(super) fn word(&mut self, kind: NodeKind, operand: impl FnOnce(&mut Self) -> PResult<Expr>) -> PResult<Expr> {
        self.node(NodeKind::Path, |p| {
            p.node(kind, |p| {
                p.bump();
                p.nested(operand)
            })
        })
    }

    /// Does the next token start a juxtaposed argument?
    pub(super) fn starts_arg(&self) -> bool {
        let t = self.peek();

        if t.touches {
            return false;
        }

        match t.kind {
            K::Ident => !matches!(self.text(), "as" | "deriving" | "do") && !(self.else_taken && self.at_elif()),
            K::P(Punct::Amp) => self.assigning_sign().is_none(),
            K::Lit | K::P(Punct::LParen) | K::P(Punct::LBracket) | K::P(Punct::Tilde) => true,
            K::P(Punct::LBrace) => self.brace_has_with(0),
            K::P(Punct::Dot) => !t.first_on_line && matches!(self.peek_at(1).kind, K::Ident | K::Lit),
            K::P(Punct::Pipe) if self.at_rust_closure() => true,
            K::Kw(Keyword::Fun | Keyword::Function | Keyword::Move) => true,
            K::Kw(Keyword::Async) => self.peek_at(1).kind == K::Kw(Keyword::Fun),
            K::Kw(Keyword::True) | K::Kw(Keyword::False) | K::Kw(Keyword::Unsafe) => true,
            _ => false,
        }
    }

    pub(super) fn at_leading_method(&self) -> bool {
        let t = self.peek();
        t.kind == K::P(Punct::Dot)
            && t.first_on_line
            && matches!(self.peek_at(1).kind, K::Ident | K::Kw(_))
            && !is_upper(self.text_of(self.peek_at(1)))
    }

    /// Is this `assert` with what it asserts after it, and not the name alone?
    fn at_assert(&self) -> bool {
        if !self.at_ident_text("assert") {
            return false;
        }

        let t = self.peek_at(1);

        match t.kind {
            K::Ident | K::Lit | K::P(Punct::LParen) => true,
            K::P(Punct::LBracket | Punct::LBrace | Punct::Amp | Punct::Dot | Punct::Bang) => !t.touches,
            K::P(Punct::Minus | Punct::Star) => !t.touches && self.peek_at(2).touches,
            K::Kw(k) => matches!(
                k,
                Keyword::True
                    | Keyword::False
                    | Keyword::Fun
                    | Keyword::Function
                    | Keyword::Async
                    | Keyword::Move
                    | Keyword::Unsafe
                    | Keyword::Try
                    | Keyword::Await
                    | Keyword::If
                    | Keyword::Match
            ),
            _ => false,
        }
    }

    /// `assert` takes the whole expression after it.
    fn assert_call(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;
        let callee = self.node(NodeKind::Path, |p| {
            let name = p.bump_text();
            Expr { kind: ExprKind::Name(name), span: p.span_from(start) }
        });
        let value = self.node(NodeKind::Arg, |p| p.nested(|p| p.expr()))?;

        // `assert ok, "why"`
        if self.at_p(Punct::Comma) && self.text_of(self.peek_at(1)).ends_with('"') {
            self.bump();
            let message = self.bump().span;
            self.mistake(message, "`assert` has no message", "say what it checks in a comment", Vec::new());
        }

        let kind = ExprKind::Call(Box::new(callee), vec![Arg { label: None, value }]);
        Ok(Expr { kind, span: self.span_from(start) })
    }

    /// A callee, its juxtaposed arguments and leading-dot lines.
    pub(super) fn call(&mut self) -> PResult<Expr> {
        self.measured(Self::call_inner)
    }

    fn call_inner(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;

        if self.at_ident_text("dyn") && self.peek_at(1).kind == K::P(Punct::Amp) {
            return self.dyn_reference();
        }

        if self.at_assert() {
            return self.assert_call();
        }

        let shorthand = self.at_shorthand();
        // `orders` and the leading-dot lines right under it are one node.
        let (mut e, name) = self.node_unless(
            self.pos == self.statement_at && matches!(self.kind(), K::Kw(Keyword::If | Keyword::Match)),
            NodeKind::Path,
            |p| {
                let (mut e, name) = if shorthand { p.shorthand_head()? } else { (p.chain_inner()?, 0..0) };

                while p.at_leading_method() {
                    p.longer(STEP)?;
                    e = p.member(e, start)?;
                    e = p.chain_suffixes(e, start)?;
                }

                Ok((e, name))
            },
        )?;
        e = self.with_args(e, start)?;

        // Leading-dot lines continue the chain on the result.
        while self.at_leading_method() {
            self.longer(STEP)?;
            e = self.node(NodeKind::Arg, |p| {
                p.node(NodeKind::Path, |p| {
                    let e = p.member(e, start)?;
                    p.chain_suffixes(e, start)
                })
            })?;
            e = self.with_args(e, start)?;
        }

        Ok(if shorthand { self.shorthand(e, name, start) } else { e })
    }

    /// `dyn &circle`
    pub(super) fn dyn_reference(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;
        self.node(NodeKind::Path, |p| {
            p.node(NodeKind::Type, |p| {
                p.bump(); // dyn
                Ok(Expr { kind: ExprKind::Dyn(Box::new(p.reference()?)), span: p.span_from(start) })
            })
        })
    }

    pub(super) fn with_args(&mut self, mut e: Expr, start: usize) -> PResult<Expr> {
        let first = self.peek().clone();
        let args = self.args()?;

        // Nobody calls a number.
        if !args.is_empty()
            && first.first_on_line
            && matches!(e.kind, ExprKind::Int(..) | ExprKind::Float(..) | ExprKind::Str(_) | ExprKind::Bool(_))
        {
            self.deeper_line(first.span);
        }

        if !args.is_empty() {
            e = Expr { kind: ExprKind::Call(Box::new(e), args), span: self.span_from(start) };
        }

        self.question_marks(e, start)
    }

    pub(super) fn node_unless<T>(&mut self, bare: bool, kind: NodeKind, parse: impl FnOnce(&mut Self) -> T) -> T {
        if bare {
            parse(self)
        } else {
            self.node(kind, parse)
        }
    }

    /// `.name` where an expression is expected: a function of one argument.
    pub(super) fn at_shorthand(&self) -> bool {
        self.at_p(Punct::Dot) && self.peek_at(1).kind == K::Ident && !is_upper(self.text_of(self.peek_at(1)))
    }

    /// `.1` as an argument: a function that gives this part of a tuple.
    fn at_part(&self) -> bool {
        self.at_p(Punct::Dot) && self.at_digits(1)
    }

    /// Is the token at this distance a `1`, or the `0.1` of `pair.0.1`?
    fn at_digits(&self, distance: usize) -> bool {
        let next = self.peek_at(distance);
        next.kind == K::Lit && next.touches && self.text_of(next).starts_with(|c: char| c.is_ascii_digit())
    }

    /// `.1` or `.0.1` behind `e`.
    fn parts(&mut self, mut e: Expr, start: usize) -> Expr {
        let places = self.node(NodeKind::Member, |p| {
            p.bump();
            p.bump_text()
        });

        let mut end = self.span_from(start).end - places.len();

        for place in places.split_inclusive('.') {
            end += place.len();
            let name = place.trim_end_matches('.');
            let span = start..end - (place.len() - name.len());
            e = Expr { kind: ExprKind::Field(Box::new(e), name.to_string()), span };
        }

        e
    }

    /// `.address.city` on the unnamed argument, and where its name is.
    pub(super) fn shorthand_head(&mut self) -> PResult<(Expr, Span)> {
        let start = self.peek().span.start;
        let at = self.peek_at(1).span.clone();
        let it = Expr { kind: ExprKind::Name(SHORTHAND.into()), span: at.clone() };

        let mut e = if self.at_part() {
            self.parts(it, start)
        } else {
            let name = self.node(NodeKind::Variant, |p| {
                p.bump();
                p.ident()
            })?;
            Expr { kind: ExprKind::Field(Box::new(it), name), span: self.span_from(start) }
        };

        while self.at_p(Punct::Dot) && self.peek().touches {
            if self.at_digits(1) {
                e = self.parts(e, start);
            } else if self.peek_at(1).kind == K::Ident {
                e = self.member(e, start)?;
            } else {
                break;
            }
        }

        Ok((e, at))
    }

    pub(super) fn shorthand(&self, body: Expr, at: Span, start: usize) -> Expr {
        let pat = Pat { kind: PatKind::Bind { name: SHORTHAND.into(), mutable: false }, span: at };
        Expr {
            kind: ExprKind::Closure { params: vec![pat], types: vec![None], unit: false, body: Box::new(body) },
            span: self.span_from(start),
        }
    }

    /// `.name`, with the type arguments and `(…)` that touch it.
    pub(super) fn member(&mut self, e: Expr, start: usize) -> PResult<Expr> {
        self.node(NodeKind::Member, |p| {
            p.bump(); // .

            // `order.`
            if p.is_cut_off() {
                p.missing("expected a name after `.`")?;
                return Ok(e);
            }

            let name = p.member_name()?;

            let kind = if name == "await" {
                p.late_await(&e, start);
                ExprKind::Await(Box::new(e))
            } else {
                ExprKind::Field(Box::new(e), name)
            };

            let mut e = Expr { kind, span: p.span_from(start) };

            if p.at_p(Punct::Lt) && p.peek().touches && p.type_args_ahead() {
                p.unread_types(&e)?;
            }

            if p.at_p(Punct::LParen) && p.peek().touches {
                e = p.paren_call(e, start)?;
            }

            Ok(e)
        })
    }

    /// The `<u32>` of `text.parse<u32>`. No call reads it, so it can't stay there.
    fn unread_types(&mut self, of: &Expr) -> PResult<()> {
        let start = self.peek().span.start;
        self.type_args()?;
        let span = self.span_from(start);
        let types = self.src[span.clone()].to_string();

        let example = match &of.kind {
            ExprKind::Name(name) | ExprKind::Field(_, name) if is_upper(name) => format!("x: {name}{types}"),
            ExprKind::Field(_, name) if matches!(name.as_str(), "parse" | "collect" | "into" | "sum") => {
                format!("x: {}", &types[1..types.len() - 1])
            }
            _ => "n: u32".into(),
        };
        let help = format!("write the type of what this gives where it goes, as in `let {example} = …`");

        let message = format!("`{types}` says nothing here: a call takes no types");
        // `.collect` gives a Vector anyway.
        let is_vector = types.starts_with("<Vec<") && matches!(&of.kind, ExprKind::Field(_, name) if name == "collect");
        let mut edits = if is_vector { vec![(of.span.end..span.end, String::new())] } else { Vec::new() };

        if let Some(name) = self.name_for_type(of).filter(|_| !is_vector) {
            edits =
                vec![(name..name, format!(": {}", &types[1..types.len() - 1])), (of.span.end..span.end, String::new())];
        }

        self.mistake(span, &message, &help, edits);
        Ok(())
    }

    /// `load("a").await` is `await load "a"`.
    fn late_await(&mut self, e: &Expr, start: usize) {
        let word = e.span.end..self.span_from(start).end;
        let before = self.toks[..self.pos].iter().rev().find(|t| t.span.end <= start);
        let is_first = before
            .is_none_or(|t| matches!(t.kind, K::Newline | K::Indent | K::Dedent | K::P(Punct::Assign | Punct::LParen)));
        let (open, close) = if is_first && !self.at_p(Punct::Dot) { ("await ", "") } else { ("(await ", ")") };

        let edits = match e.kind {
            // `load "a".await` awaits the text.
            ExprKind::Str(_) | ExprKind::Int(..) => vec![],
            _ => vec![(start..start, open.into()), (word.clone(), close.into())],
        };

        self.mistake(word, "`await` comes first", "write `await load \"a\"`", edits);
    }

    /// `log("hi")`: not canonical, and groups as if spaced.
    pub(super) fn paren_call(&mut self, e: Expr, start: usize) -> PResult<Expr> {
        let value = self.node(NodeKind::Arg, |p| p.with_else_taken(false, |p| p.group(true)))?;
        Ok(Expr { kind: ExprKind::Call(Box::new(e), vec![Arg { label: None, value }]), span: self.span_from(start) })
    }

    /// Does the `<` here close before anything a type can't hold?
    pub(super) fn type_args_ahead(&self) -> bool {
        let mut level = 0;

        for t in &self.toks[self.pos..] {
            match t.kind {
                K::P(Punct::Lt) => level += 1,
                K::P(Punct::Gt) => {
                    level -= 1;

                    if level == 0 {
                        return true;
                    }
                }
                K::Ident | K::Lifetime | K::Kw(Keyword::Mut) => {}
                K::P(
                    Punct::Comma
                    | Punct::Amp
                    | Punct::Dot
                    | Punct::Question
                    | Punct::Arrow
                    | Punct::LParen
                    | Punct::RParen
                    | Punct::LBracket
                    | Punct::RBracket,
                ) => {}
                _ => return false,
            }
        }

        false
    }

    pub(super) fn args(&mut self) -> PResult<Vec<Arg>> {
        let mut args = Vec::new();

        while self.starts_arg() || self.at_not() {
            if self.at_not() {
                let value = self.node(NodeKind::Arg, |p| p.unary())?;
                let Span { start, end } = value.span;
                let edits = vec![(start..start, "(".to_string()), (end..end, ")".to_string())];
                let help = "write `f (!x)`";
                self.mistake(start..end, "an argument that starts with `!` needs parentheses", help, edits);
                args.push(Arg { label: None, value });
                break;
            }

            // A closure without parentheses goes on to the end of the call.
            let last = matches!(self.kind(), K::Kw(Keyword::Fun | Keyword::Function))
                || self.kind() == K::Kw(Keyword::Move) && self.peek_at(1).kind == K::Kw(Keyword::Fun);
            let arg = self.node(NodeKind::Arg, |p| {
                if !p.eat_p(Punct::Tilde) {
                    return Ok(Arg { label: None, value: p.arg_atom()? });
                }

                let span = p.peek().span.clone();
                let label = p.ident()?;

                let value = if p.at_p(Punct::Colon) && p.peek().touches {
                    p.bump();
                    p.arg_atom()?
                } else {
                    Expr { kind: ExprKind::Name(label.clone()), span }
                };

                Ok(Arg { label: Some(label), value })
            })?;
            args.push(arg);

            if last {
                break;
            }
        }

        Ok(args)
    }

    /// `f !x`
    fn at_not(&self) -> bool {
        self.at_p(Punct::Bang) && !self.peek().touches && self.peek_at(1).touches
    }

    pub(super) fn arg_atom(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;

        let kind = match self.kind() {
            K::P(Punct::Amp) => return self.reference(),
            K::Kw(Keyword::Move) => ExprKind::Move(Box::new(self.word(NodeKind::Prefix, |p| p.arg_atom())?)),
            K::Kw(Keyword::Unsafe) => ExprKind::Unsafe(Box::new(self.word(NodeKind::Unsafe, |p| p.arg_atom())?)),
            _ if self.at_shorthand() || self.at_part() => {
                // No arguments of its own: `.is_paid`, `.address.city`.
                let (body, name) = self.node(NodeKind::Path, |p| p.shorthand_head())?;
                return Ok(self.shorthand(body, name, start));
            }
            _ => return self.chain(),
        };

        Ok(Expr { kind, span: self.span_from(start) })
    }

    /// `try call`, `try call else "context"`, `try call else .Variant payload`, `try call else wrong line`.
    /// It takes the whole call to its right, as `await` does.
    pub(super) fn try_expr(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;
        self.bump(); // try
        let e = self.unary()?;
        let mut label = None;

        if !self.else_taken && self.eat_kw(Keyword::Else) {
            self.needless_fail();
            label = match self.try_label()? {
                None => Some(TryLabel::Error(Box::new(self.made_error()?))),
                label => label,
            };
        }

        Ok(Expr { kind: ExprKind::Try { expr: Box::new(e), label }, span: self.span_from(start) })
    }

    fn needless_fail(&mut self) {
        if !self.at_ident_text("fail") {
            return;
        }

        let word = self.bump().span;
        let edits = vec![(word.start..self.peek().span.start, String::new())];
        let message = "after `try … else` comes the error itself, without `fail`";
        self.mistake(word, message, "write `try … else error`", edits);
    }

    /// The call after `try … else`. What follows it could belong to the error as well as to the value.
    fn made_error(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;

        let is_jump = matches!(self.text(), "return" | "break" | "next");
        let is_call = self.kind() == K::Ident && !is_jump || self.at_p(Punct::LParen);

        if !is_call || self.peek().first_on_line {
            let result = self.error_here("after `try … else` comes the error: `.Variant`, a text or a call");
            if let Some(e) = self.errors.last_mut() {
                e.help = Some(DEFAULT_VALUE.into());
            }
            result?;
        }

        let made = self.chain()?;
        let made = self.with_args(made, start)?;

        if self.binop().is_some() || self.at_leading_method() {
            let span = self.peek().span.clone();
            let message = format!("does this `{}` belong to the value or to the error?", self.text());
            let help =
                "put parentheses around `try … else …` for the value, or around what comes after `else` for the error";
            self.mistake(span, &message, help, Vec::new());
        }

        Ok(made)
    }

    pub(super) fn try_label(&mut self) -> PResult<Option<TryLabel>> {
        if self.kind() == K::Lit && self.text().starts_with('"') {
            return Ok(Some(TryLabel::Context(Box::new(self.atom()?))));
        }

        if self.at_p(Punct::Dot)
            && self.peek_at(1).kind == K::Ident
            && is_upper(self.text_of(self.peek_at(1)))
            && !self.peek().first_on_line
        {
            let start = self.peek().span.start;
            let name = self.node(NodeKind::Variant, |p| {
                p.bump();
                p.ident()
            })?;

            if self.at_p(Punct::LBrace) && !self.peek().touches {
                let kind = ExprKind::Struct { name: vec![format!(".{name}")], fields: self.struct_fields()? };
                return Ok(Some(TryLabel::Error(Box::new(Expr { kind, span: self.span_from(start) }))));
            }

            let variant = Expr { kind: ExprKind::Variant(name.clone()), span: self.span_from(start) };
            let mut values = self.args()?;

            if values.len() > 1 || values.iter().any(|value| value.label.is_some()) {
                let call = Expr { kind: ExprKind::Call(Box::new(variant), values), span: self.span_from(start) };
                return Ok(Some(TryLabel::Error(Box::new(call))));
            }

            let payload = values.pop().map(|arg| Box::new(arg.value));
            return Ok(Some(TryLabel::Variant { name, payload }));
        }

        Ok(None)
    }

    /// Rust's `?` after a call, plus `?.`, `??`, `?:`, and `? :` from other languages.
    pub(super) fn question_marks(&mut self, mut e: Expr, start: usize) -> PResult<Expr> {
        while self.at_p(Punct::Question) {
            // `???` is a typed hole, not three `?`.
            if self.peek_at(1).kind == K::P(Punct::Question) && self.peek_at(1).touches {
                if self.peek_at(2).kind == K::P(Punct::Question) && self.peek_at(2).touches {
                    break;
                }
                self.or_else_of_others(&(start..e.span.end));
                return Ok(e);
            }

            if self.peek_at(1).kind == K::P(Punct::Dot) && self.peek_at(1).touches {
                let span = self.bump().span.start..self.bump().span.end;
                self.mistake(
                    span,
                    "Nozomi has no `?.`: use `match` or `.map`",
                    "write `u.map (fun x -> x.field)` or `match u with`",
                    Vec::new(),
                );
                let _ = self.ident();
                return Ok(e);
            }

            if self.peek_at(1).kind == K::P(Punct::Colon) && self.peek_at(1).touches {
                let span = self.bump().span.start..self.bump().span.end;
                self.mistake(
                    span,
                    "Nozomi has no `?:`: write `x.unwrap_or default`",
                    "write `x.unwrap_or default`",
                    Vec::new(),
                );
                let _ = self.expr();
                return Ok(e);
            }

            if !self.peek().touches && self.line_has_colon() {
                self.ternary();
                return Ok(e);
            }

            let span = self.peek().span.clone();
            self.bump();
            let label = self.try_label()?;
            let write = if label.is_some() { "`try … else …`" } else { "`try` in front of it" };
            let edits = if label.is_none() { self.try_of_rust(start, &span) } else { Vec::new() };
            let message = format!("Nozomi has no `?` after a call: write {write}");
            self.mistake(span, &message, "`try` gives the value, or returns the error", edits);
            e = Expr { kind: ExprKind::Try { expr: Box::new(e), label }, span: self.span_from(start) };
        }

        Ok(e)
    }

    fn line_has_colon(&self) -> bool {
        let mut depth = 0usize;
        let mut i = 1;
        loop {
            match self.peek_at(i).kind {
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth = depth.saturating_sub(1),
                K::P(Punct::Colon) if depth == 0 => return true,
                K::Newline | K::Indent | K::Dedent | K::Eof => return false,
                _ => {}
            }
            i += 1;
        }
    }

    fn at_python_lambda(&self) -> bool {
        let mut i = 1;
        loop {
            let t = self.peek_at(i);
            if t.first_on_line {
                return false;
            }
            match t.kind {
                K::P(Punct::Colon) => return true,
                K::Ident | K::P(Punct::Comma) => i += 1,
                _ => return false,
            }
        }
    }

    fn at_rust_closure(&self) -> bool {
        if !self.at_p(Punct::Pipe) || self.peek().first_on_line {
            return false;
        }

        // `a | b | c` has a space on both sides.
        let is_behind_value = self
            .pos
            .checked_sub(1)
            .is_some_and(|i| matches!(self.toks[i].kind, K::Ident | K::Lit | K::P(Punct::RParen | Punct::RBracket)));

        if is_behind_value && !self.peek().touches && !self.peek_at(1).touches {
            return false;
        }

        let mut i = 1;
        let mut depth = 0;
        loop {
            match self.peek_at(i).kind {
                // `(.Hr | .Si, x)`, a part of a pattern
                K::P(Punct::Pipe) if depth > 0 => return false,
                K::P(Punct::Pipe) => return !self.at_arm_after(i),
                K::P(p @ (Punct::LParen | Punct::RParen)) => {
                    depth += if p == Punct::LParen { 1 } else { -1 };
                    i += 1;
                }
                K::Ident | K::Kw(Keyword::Mut) => i += 1,
                K::P(Punct::Comma | Punct::Colon | Punct::Amp) => i += 1,
                K::P(Punct::Lt | Punct::Gt | Punct::Dot) => i += 1,
                _ => return false,
            }
        }
    }

    /// Is what follows the `|` that is `n` tokens from here the rest of `A _ | B -> …`, the next arm
    /// on a line? The body of a closure has no `->` behind a pattern.
    fn at_arm_after(&self, n: usize) -> bool {
        let mut depth = 0;

        for n in n + 1.. {
            let t = self.peek_at(n);

            match t.kind {
                // `|x| x` and an arm on the next line
                K::P(Punct::Pipe) if t.first_on_line && depth == 0 => return false,
                // `|x| -> u32 { … }`
                K::P(Punct::Arrow) => return depth == 0 && !matches!(self.peek_at(n - 1).kind, K::P(Punct::Pipe)),
                K::Kw(Keyword::When) => return depth == 0,
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) if depth == 0 => return false,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                K::Ident | K::Lit | K::Kw(Keyword::Mut | Keyword::True | Keyword::False) => {}
                K::P(Punct::Pipe | Punct::Comma | Punct::Dot | Punct::Assign) => {}
                K::P(Punct::Amp | Punct::Minus | Punct::Colon) => {}
                _ => return false,
            }
        }

        false
    }

    /// `then.Some`: no value is before the `.`, so it has no field.
    fn dot_after_word(&mut self) {
        let dot = self.peek().clone();
        let Some(before) = self.pos.checked_sub(1).map(|i| self.toks[i].clone()) else { return };

        if !dot.touches || !matches!(before.kind, K::Kw(_)) {
            return;
        }

        let word = self.text_of(&before);
        let help = format!("remove the `.`, or, before a variant, put a space in front of it: `{word} .Name`");
        let message = format!("this `.` can't touch `{word}`");
        self.mistake(dot.span, &message, &help, Vec::new());
    }

    /// An atom and its touching suffixes: `.field`, `[index]`, `<T>`.
    pub(super) fn chain(&mut self) -> PResult<Expr> {
        self.node(NodeKind::Path, |p| p.chain_inner())
    }

    pub(super) fn chain_inner(&mut self) -> PResult<Expr> {
        self.measured(|p| {
            let start = p.peek().span.start;
            let e = p.atom()?;
            p.chain_suffixes(e, start)
        })
    }

    pub(super) fn chain_suffixes(&mut self, mut e: Expr, start: usize) -> PResult<Expr> {
        loop {
            let t = self.peek();

            if !t.touches && t.kind != K::P(Punct::ColonColon) {
                break;
            }

            let next = self.peek_at(1).clone();

            match t.kind {
                K::P(Punct::Dot) if matches!(next.kind, K::Ident | K::Kw(_)) || is_end(next.kind) => {
                    e = self.member(e, start)?;

                    if let Some(name) = self.at_fields().then(|| type_path(&e)).flatten() {
                        let fields = self.struct_fields()?;
                        e = Expr { kind: ExprKind::Struct { name, fields }, span: self.span_from(start) };
                    }
                }
                // `pair.0`, and `t.0.1`, which lexes as `t` `.` `0.1`.
                K::P(Punct::Dot) if self.at_digits(1) => e = self.parts(e, start),
                K::P(Punct::ColonColon) if matches!(next.kind, K::Ident | K::Kw(_)) => {
                    self.bump();
                    e = Expr { kind: ExprKind::Field(Box::new(e), self.bump_text()), span: self.span_from(start) };
                }
                K::P(Punct::ColonColon) if next.kind == K::P(Punct::Lt) => {
                    self.bump();
                    self.unread_types(&e)?;
                }
                K::P(Punct::LBracket) => {
                    let idx = self.node(NodeKind::Index, |p| {
                        p.bump();
                        let idx = p.index()?;
                        if p.at_p(Punct::Colon) {
                            p.slice_of_python(Some(&idx));
                        }
                        p.expect_p(Punct::RBracket)?;
                        Ok(idx)
                    })?;
                    e = Expr { kind: ExprKind::Index(Box::new(e), Box::new(idx)), span: self.span_from(start) };
                }
                K::P(Punct::Bang) if matches!(next.kind, K::P(Punct::LParen | Punct::LBracket | Punct::LBrace)) => {
                    e = self.macro_of_rust(&e, start)?;
                }
                K::P(Punct::Lt) if self.type_args_ahead() => self.unread_types(&e)?,
                K::P(Punct::LParen) => e = self.paren_call(e, start)?,
                _ => break,
            }

            self.longer(STEP)?;
        }

        Ok(e)
    }

    pub(super) fn atom(&mut self) -> PResult<Expr> {
        let bracket = matches!(self.kind(), K::P(Punct::LParen | Punct::LBracket | Punct::LBrace));
        let taken = self.else_taken && !bracket;
        self.with_else_taken(taken, |p| p.atom_inner())
    }

    pub(super) fn atom_inner(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;

        let kind = match self.kind() {
            K::Lit => {
                let t = self.bump();
                self.literal(t)?
            }
            K::Kw(Keyword::True) => {
                self.bump();
                ExprKind::Bool(true)
            }
            K::Kw(Keyword::False) => {
                self.bump();
                ExprKind::Bool(false)
            }
            K::Ident
                if self.peek_at(1).kind == K::Lit
                    && self.peek_at(1).touches
                    && self.text_of(self.peek_at(1)).starts_with('"') =>
            {
                // A tagged string: `sql"…"`. Python `f"…"` is a common mistake.
                let tag_span = self.peek().span.clone();
                let tag = self.bump_text();
                let t = self.bump();
                if tag == "f" {
                    self.text_of_python(tag_span, t.span)
                } else {
                    let parts = self.string_parts(t.span.start + 1, t.span.end - 1, false)?;
                    ExprKind::Tagged { tag, parts }
                }
            }
            K::Ident
                if self.text() == "b" && self.peek_at(1).touches && self.text_of(self.peek_at(1)).starts_with('\'') =>
            {
                let b = self.bump().span;
                let t = self.bump();
                let help = format!("write `{}`, which is a byte where a `u8` is wanted", self.text_of(&t));
                self.mistake(b.clone(), "a byte has no `b` before it", &help, vec![(b, String::new())]);
                self.literal(t)?
            }
            K::Ident if self.text() == "lambda" && self.at_python_lambda() => self.python_lambda(),
            K::P(Punct::Pipe) if self.text() == "||" && !self.peek().first_on_line => self.rust_closure(),
            K::P(Punct::Pipe) if self.at_rust_closure() => self.rust_closure(),
            K::Ident if matches!(self.text(), "return" | "break" | "fail") => {
                let s = self.jump()?;
                ExprKind::Block(vec![s])
            }
            K::Ident if self.text() == "next" && self.peek_at(1).kind == K::Kw(Keyword::If) => {
                let s = self.jump()?;
                ExprKind::Block(vec![s])
            }
            K::Kw(Keyword::Return) | K::Kw(Keyword::Continue) => {
                let s = self.jump()?;
                ExprKind::Block(vec![s])
            }
            K::Ident if self.at_made_in_go() => self.made_in_go()?,
            K::Ident | K::Kw(Keyword::Function) if self.at_nameless_function() => return self.nameless_function(),
            K::Ident => {
                let name = self.bump_text();

                if self.at_touching_fields(&name) {
                    self.touching_fields(name)?
                } else if is_upper(&name)
                    && self.at_p(Punct::LBrace)
                    && !self.peek().touches
                    && (!self.in_condition || self.at_fields())
                {
                    let fields = self.struct_fields()?;
                    ExprKind::Struct { name: vec![name], fields }
                } else {
                    ExprKind::Name(name)
                }
            }
            K::P(Punct::Dot) if self.peek_at(1).kind == K::P(Punct::Dot) => {
                self.node(NodeKind::Variant, |p| p.three_of(Punct::Dot, "..."));
                ExprKind::Todo
            }
            K::P(Punct::Question) if self.peek_at(1).kind == K::P(Punct::Question) => {
                self.three_of(Punct::Question, "???");
                ExprKind::Todo
            }
            K::P(Punct::Dot) if self.peek_at(1).kind == K::Lit => {
                let span = self.peek().span.start..self.peek_at(1).span.end;
                let is_piped = self.pos > 0 && self.toks[self.pos - 1].kind == K::P(Punct::PipeArrow);

                let (message, help) = if is_piped {
                    ("a part of a tuple needs no `|>`", "write `pair.1`, or `(f x).1` for the result of a call")
                } else {
                    let help = "`pair.1` is a part of a tuple, `pairs.map .1` gives that part of each one, \
                                and `0.5` is a number below one";
                    ("there is nothing before this `.`", help)
                };

                self.mistake(span, message, help, vec![]);
                return Err(());
            }
            K::P(Punct::Dot) => {
                self.dot_after_word();
                let name = self.node(NodeKind::Variant, |p| {
                    p.bump();
                    p.ident()
                })?;

                if self.at_p(Punct::LBrace) && !self.peek().touches {
                    let fields = self.struct_fields()?;
                    ExprKind::Struct { name: vec![format!(".{name}")], fields }
                } else {
                    ExprKind::Variant(name)
                }
            }
            K::P(Punct::LParen) => {
                let kind = self.group_kind();
                return self.node(kind, |p| p.group(false));
            }
            K::P(Punct::LBracket) => {
                self.list_of_go();
                let items = self.node(NodeKind::Array, |p| {
                    p.bump();
                    let mut items = Vec::new();

                    while !p.at_p(Punct::RBracket) {
                        items.push(p.expr()?);

                        if p.at_p(Punct::Semicolon) && items.len() == 1 {
                            p.filled(start, &items[0])?;
                            break;
                        }

                        if p.at_kw(Keyword::For) && items.len() == 1 {
                            p.comprehension(start, &items[0]);
                            break;
                        }

                        if !p.eat_p(Punct::Comma) {
                            break;
                        }
                    }

                    p.expect_p(Punct::RBracket)?;
                    Ok(items)
                })?;
                ExprKind::Array(items)
            }
            K::P(Punct::LBrace) => self.flat_node(NodeKind::RecordUpdate, |p| p.record_update())?,
            K::Kw(Keyword::Fun) => self.node(NodeKind::Closure, |p| p.closure())?,
            K::Kw(Keyword::Async) if self.peek_at(1).kind == K::Kw(Keyword::Fun) => {
                let help = "write a function with `let async`, and use its name";
                self.mistake(self.peek().span.clone(), "`async fun` isn't supported yet", help, vec![]);
                self.node(NodeKind::Closure, |p| {
                    p.bump();
                    p.node(NodeKind::Closure, |p| p.closure())
                })?
            }
            K::Kw(Keyword::Async) if matches!(self.peek_at(1).kind, K::Kw(Keyword::Move) | K::P(Punct::LBrace)) => {
                let help = "put the code into a function with `let async`, and write its call here, \
                            as in `tasks.spawn (load url)`";
                self.mistake(self.peek().span.clone(), "there are no `async` blocks", help, vec![]);
                return Err(());
            }
            K::Kw(Keyword::Function) => self.node(NodeKind::Closure, |p| {
                p.bump();
                Ok(ExprKind::Function(p.arms()?))
            })?,
            K::Kw(Keyword::If) => return self.node(NodeKind::IfStmt, |p| p.if_expr()),
            K::Kw(Keyword::Match) => {
                let (scrutinee, arms) = self.node(NodeKind::MatchExpr, |p| {
                    p.bump();
                    let scrutinee = p.expr()?;

                    if p.at_line_end() {
                        p.missing("expected `with`")?;
                        return Ok((scrutinee, Vec::new()));
                    }

                    let braces = p.at_p(Punct::LBrace);
                    p.expect_word_before_block(start, Keyword::With)?;
                    let arms = p.node(NodeKind::Block, |p| p.arms())?;
                    p.end_of_braces(braces);
                    Ok((scrutinee, arms))
                })?;
                ExprKind::Match { scrutinee: Box::new(scrutinee), arms }
            }
            _ => return self.missing("expected an expression"),
        };

        Ok(Expr { kind, span: self.span_from(start) })
    }

    /// The `; n` of `[0; n]`, whose `[` is at `start`.
    fn filled(&mut self, start: usize, value: &Expr) -> PResult<()> {
        let errors = self.errors.len();
        let before = self.toks[..self.pos].iter().rfind(|t| t.span.end <= start).map(|t| t.kind);
        self.bump(); // ;
        let count = self.expr()?;
        let (value, count) = (self.as_argument(&value.span), self.as_argument(&count.span));

        if !self.at_p(Punct::RBracket) {
            return self.expect_p(Punct::RBracket).map(drop);
        }

        let range = start..self.peek().span.end;
        let is_whole = match before {
            None => true,
            Some(K::P(p)) => matches!(p, Punct::Assign | Punct::Arrow | Punct::LParen | Punct::Comma),
            Some(k) => is_layout(k),
        } && match self.peek_at(1).kind {
            K::P(p) => matches!(p, Punct::RParen | Punct::Comma),
            k => is_layout(k) || k == K::Eof,
        };

        let call = format!("Vector.filled {count} {value}");
        let help = format!("write `{call}`");
        let new = if is_whole { call } else { format!("({call})") };
        // What is wrong inside it comes first.
        let edits = if self.errors.len() == errors { vec![(range.clone(), new)] } else { Vec::new() };
        self.mistake(range, FILLED, &help, edits);
        Ok(())
    }

    /// `{"a": 1}`
    pub(super) fn at_map_in_braces(&self) -> bool {
        self.peek_at(1).kind == K::Lit && self.peek_at(2).kind == K::P(Punct::Colon)
    }

    pub(super) fn map_in_braces(&mut self) {
        let help = "write `let mut m = Map.new` and `m[\"a\"] = 1`";
        self.mistake(self.peek().span.clone(), "maps aren't written with `{ ... }`", help, Vec::new());
        self.skip_braces();
    }

    /// `{ order with status: … }`
    pub(super) fn record_update(&mut self) -> PResult<ExprKind> {
        if self.peek_at(1).kind == K::P(Punct::RBrace) || self.at_map_in_braces() {
            self.map_in_braces();
            return Ok(ExprKind::Unit);
        }

        if self.peek_at(1).kind == K::Ident && self.peek_at(2).kind == K::P(Punct::Colon) {
            return self.nameless_struct();
        }

        if !self.brace_has_with(0) {
            let block = self.block_in_braces(
                "",
                "blocks use indentation, not `{ ... }`",
                "leave out `{` and `}`, and indent the lines below `then`, `with`, or `=`",
            );
            return Ok(block.map_or(ExprKind::Unit, |block| block.kind));
        }

        self.bump();
        let base = self.expr()?;
        self.expect_kw(Keyword::With)?;
        let mut fields = Vec::new();

        while !self.at_p(Punct::RBrace) {
            let (name, value) = self.field()?;
            let goes_on = self.another_field(&name)?;
            fields.push((name, value));

            if !goes_on {
                break;
            }
        }

        self.expect_p(Punct::RBrace)?;
        Ok(ExprKind::RecordUpdate { base: Box::new(base), fields })
    }

    /// Does the `{ ... }` starting `n` tokens from here contain `with` at depth 1 (a record update)?
    pub(super) fn brace_has_with(&self, n: usize) -> bool {
        let mut depth = 0usize;
        let mut i = n;

        while let Some(t) = self.toks.get(self.pos + i) {
            match t.kind {
                K::P(Punct::LBrace) => depth += 1,
                K::P(Punct::RBrace) => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return false;
                    }
                }
                K::Kw(Keyword::With) if depth == 1 => return true,
                K::Eof => return false,
                _ => {}
            }
            i += 1;
        }

        false
    }

    /// Skip `{ ... }` matching the `{` at the current position.
    pub(super) fn skip_braces(&mut self) {
        let mut depth = 0usize;

        while self.kind() != K::Eof {
            match self.bump().kind {
                K::P(Punct::LBrace) => depth += 1,
                K::P(Punct::RBrace) => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
    }

    /// `fun x (y: u32) -> body`
    pub(super) fn closure(&mut self) -> PResult<ExprKind> {
        let fun = self.bump().span;
        let (mut params, mut types, mut units) = (Vec::new(), Vec::new(), Vec::new());

        while !self.at_p(Punct::Arrow) && !self.at_fat_arrow() {
            if self.is_cut_off() {
                let body = Box::new(self.missing("expected `->`")?);
                return Ok(ExprKind::Closure { params, types, unit: !units.is_empty(), body });
            }

            let group = matches!(self.kind(), K::P(Punct::LParen | Punct::LBracket | Punct::LBrace));
            let start = self.peek().span.start;
            let param = self.flat_node(if group { NodeKind::Params } else { NodeKind::Param }, |p| {
                if p.at_p(Punct::LParen) {
                    return p.pattern_group();
                }

                p.idle_borrow_of_param();
                Ok(Some((p.pattern_atom()?, None)))
            })?;

            match param {
                Some((pat, ty)) => {
                    params.push(pat);
                    types.push(ty);
                }
                None => units.push(self.span_from(start)),
            }
        }

        if params.is_empty() && units.is_empty() {
            let edits = vec![(fun.end..fun.end, " ()".to_string())];
            self.mistake(fun, "this `fun` has no parameters", "write `fun () -> …`", edits);
        }

        let unit = params.is_empty();
        self.one_unit(units, unit);
        self.expect_p(Punct::Arrow)?;
        let is_condition = std::mem::replace(&mut self.in_condition, false);
        let body = self.expr_or_block();
        self.in_condition = is_condition;
        Ok(ExprKind::Closure { params, types, unit, body: Box::new(body?) })
    }

    /// Is this `{ name: value }`, and not the change of a record, `{ order with … }`?
    /// `Item{name: "tea"}`
    fn at_touching_fields(&self, name: &str) -> bool {
        let brace = self.peek();
        let is_field = self.peek_at(1).kind == K::Ident && self.peek_at(2).kind == K::P(Punct::Colon);
        is_upper(name) && brace.kind == K::P(Punct::LBrace) && brace.touches && is_field
    }

    #[inline(never)]
    fn touching_fields(&mut self, name: String) -> PResult<ExprKind> {
        let brace = self.peek().span.clone();
        let edits = vec![(brace.start..brace.start, " ".to_string())];
        let help = format!("write `{name} {{ … }}`");
        self.mistake(brace, "a struct has a space before its `{`", &help, edits);
        Ok(ExprKind::Struct { name: vec![name], fields: self.struct_fields()? })
    }

    pub(super) fn at_fields(&self) -> bool {
        self.at_p(Punct::LBrace)
            && !self.peek().touches
            && matches!(
                (self.peek_at(1).kind, self.peek_at(2).kind),
                (K::Ident, K::P(Punct::Colon | Punct::Comma | Punct::RBrace)) | (K::P(Punct::Dot), K::P(Punct::Dot))
            )
    }

    pub(super) fn struct_fields(&mut self) -> PResult<Vec<(String, Expr)>> {
        self.node(NodeKind::StructLit, |p| p.with_else_taken(false, |p| p.struct_fields_inner()))
    }

    pub(super) fn struct_fields_inner(&mut self) -> PResult<Vec<(String, Expr)>> {
        let start = self.pos;
        self.expect_p(Punct::LBrace)?;
        let mut fields = Vec::new();
        let mut old = None;

        while !self.at_p(Punct::RBrace) {
            if old.is_none() && self.at_two_dots() {
                let dots = self.bump().span.start;
                self.bump();
                old = Some((dots, self.expr()?));

                if !self.eat_p(Punct::Comma) {
                    break;
                }

                continue;
            }

            let named = self.peek_at(1).kind == K::P(Punct::Colon);
            let (name, value) = self.node(if named { NodeKind::Field } else { NodeKind::Path }, Self::field)?;
            let goes_on = self.another_field(&name)?;
            fields.push((name, value));

            if !goes_on {
                break;
            }
        }

        self.expect_p(Punct::RBrace)?;

        if let Some((dots, old)) = old {
            self.old_record(start, dots, &old, &fields);
        }

        Ok(fields)
    }

    /// Does another field come after this one?
    fn another_field(&mut self, last: &str) -> PResult<bool> {
        // `{ name: "tea" cups: 3 }`, where the text seems to get `cups`.
        let is_taken = self.at_p(Punct::Colon)
            && self.toks[self.pos - 1].kind == K::Ident
            && self.toks[self.pos - 2].kind != K::P(Punct::Colon);

        if is_taken {
            self.no_comma(last, self.pos - 1);
            return Err(());
        }

        Ok(self.comma_after(last))
    }

    /// `bound: 2`, or `bound` for `bound: bound`.
    fn field(&mut self) -> PResult<(String, Expr)> {
        let span = self.peek().span.clone();
        let name = self.ident()?;

        let value = if self.at_p(Punct::Comma) || self.at_p(Punct::RBrace) {
            Expr { kind: ExprKind::Name(name.clone()), span }
        } else {
            if self.at_p(Punct::Assign) {
                let sign = self.bump().span.clone();
                let edits = vec![(span.end..sign.end, ":".to_string())];
                let help = format!("write `{name}: …`");
                self.mistake(sign, "a field has a `:` before its value, and no `=`", &help, edits);
            } else {
                self.expect_p(Punct::Colon)?;
            }

            self.expr()?
        };

        Ok((name, value))
    }

    /// `Entry { bound, ..old }`, whose `{` is the token at `brace`.
    fn old_record(&mut self, brace: usize, dots: usize, old: &Expr, fields: &[(String, Expr)]) {
        let mut first = brace.saturating_sub(1);

        while first >= 2 && self.toks[first].touches && self.toks[first - 1].kind == K::P(Punct::Dot) {
            first -= 2;
        }

        let whole = self.span_from(self.toks[first].span.start);
        let base = &self.src[old.span.clone()];
        let given: Vec<_> = fields
            .iter()
            .map(|(name, x)| match &self.src[x.span.clone()] {
                value if value == name => value.to_string(),
                value => format!("{name}: {value}"),
            })
            .collect();
        let new = if given.is_empty() { base.into() } else { format!("{{ {base} with {} }}", given.join(", ")) };
        // Nothing else that is written there may get lost, such as a comment.
        let is_plain = !self.src[whole.clone()].contains("//") && self.toks[first].kind == K::Ident;
        // `Shape.Box { width, ..old }` may be a variant, and only a struct can be changed like that.
        let is_struct = first + 1 == brace;
        let edits = if is_plain && is_struct { vec![(whole, new.clone())] } else { Vec::new() };
        let help = if self.toks[first].kind != K::Ident {
            "write all fields of the variant".into()
        } else if new.contains('\n') {
            "write `{ old with field: value }`".into()
        } else {
            format!("write `{new}`")
        };
        self.mistake(dots..old.span.end, "the fields of another record are taken with `with`", &help, edits);
    }

    pub(super) fn if_expr(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;
        self.bump(); // if
        if self.eat_kw(Keyword::Let) {
            let pat = self.node(NodeKind::Pattern, |p| p.pattern())?;
            self.expect_p(Punct::Assign)?;
            let value = self.expr()?;

            if let ExprKind::Binary(BinOp::And, ..) = value.kind {
                let message = "an `if let` has no second condition";
                let help = "put an `if` inside it, or write `match … with` and an arm such as `| Some x when x > 2`";
                self.mistake(value.span.clone(), message, help, vec![]);
                return Err(());
            }

            let then = self.then_body(start)?;
            let else_ = self.else_branch()?;
            return Ok(Expr {
                kind: ExprKind::IfLet { pat, value: Box::new(value), then: Box::new(then), else_ },
                span: self.span_from(start),
            });
        }

        self.let_before_condition(start);
        self.then_after_parens();
        let cond = self.condition()?;
        let then = self.then_body(start)?;
        let else_ = self.else_branch()?;
        Ok(Expr {
            kind: ExprKind::If { cond: Box::new(cond), then: Box::new(then), else_ },
            span: self.span_from(start),
        })
    }

    /// The `then` of the `if` at `start`, and what is behind it.
    fn then_body(&mut self, start: usize) -> PResult<Expr> {
        if self.at_line_end() {
            return self.missing("expected `then`");
        }

        if self.at_p(Punct::LBrace) {
            let message = "`if` uses `then` and indentation, not `{ ... }`";
            let help = "write `if condition then` and indent the lines below it";
            return self.with_else_taken(true, |p| p.block_in_braces("then", message, help));
        }

        self.then_for_colon();
        self.expect_word_before_block(start, Keyword::Then)?;
        self.with_else_taken(true, |p| p.body())
    }

    /// What stands behind `if` or `while`.
    pub(super) fn condition(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;
        let before = std::mem::replace(&mut self.in_condition, true);
        let cond = self.expr();
        self.in_condition = before;
        let cond = cond?;

        // `x in xs`
        if self.at_kw(Keyword::In) {
            self.bump();
            let list = self.expr()?;
            let is_name = |e: &Expr| matches!(e.kind, ExprKind::Name(_) | ExprKind::Field(..));
            let is_plain = is_name(&cond) || matches!(cond.kind, ExprKind::Int(..) | ExprKind::Str(_));
            let text = |e: &Expr| self.src[e.span.clone()].to_string();
            let (help, edits) = if is_plain && is_name(&list) {
                let new = format!("{}.contains {}", text(&list), text(&cond));
                (format!("write `{new}`"), vec![(start..list.span.end, new)])
            } else {
                ("write `xs.contains x`".into(), Vec::new())
            };
            self.mistake(start..list.span.end, "`in` is only for a `for`", &help, edits);
        }

        Ok(cond)
    }

    pub(super) fn else_branch(&mut self) -> PResult<Option<Box<Expr>>> {
        if self.newline_then(|k, _| k == K::Kw(Keyword::Else)) {
            self.skip_newlines();
        }

        if self.at_elif() {
            self.skip_newlines();
            let word = self.peek().span.clone();
            let message = format!("`{}` is `else if` here", self.text());
            self.mistake(word.clone(), &message, "write `else if`", vec![(word, "else if".to_string())]);
            return Ok(Some(Box::new(self.nested(|p| p.node(NodeKind::IfStmt, |p| p.if_expr()))?)));
        }

        let end = self.peek().span.end;

        if !self.eat_kw(Keyword::Else) {
            return Ok(None);
        }

        if self.at_kw(Keyword::If) {
            return Ok(Some(Box::new(
                self.nested(|p| p.node(NodeKind::Path, |p| p.node(NodeKind::IfStmt, |p| p.if_expr())))?,
            )));
        }

        if self.at_p(Punct::Colon) {
            self.colon_after_else(end);
        }

        if self.at_p(Punct::LBrace) && !self.brace_has_with(0) {
            let (message, help) = ("an `else` has no `{ … }`", "leave them out, and indent the lines below it");
            return Ok(Some(Box::new(self.block_in_braces("", message, help)?)));
        }

        Ok(Some(Box::new(self.body()?)))
    }

    /// Is this an `elif` with a condition, here or on the next line?
    fn at_elif(&self) -> bool {
        let rest = &self.toks[self.pos..];
        let Some(at) = rest.iter().position(|t| t.kind != K::Newline) else { return false };
        let mut line =
            rest[at + 1..].iter().take_while(|t| !matches!(t.kind, K::Newline | K::Dedent | K::Eof)).peekable();

        // `if ready then elif else 0` has a variable with this name.
        if rest[at].kind != K::Ident
            || !ELIF.contains(&self.text_of(&rest[at]))
            || line.peek().is_none_or(|t| match t.kind {
                K::Kw(Keyword::Else | Keyword::Then) => true,
                K::P(Punct::Dot) => t.touches,
                _ => false,
            })
        {
            return false;
        }

        let mut depth = 0;

        while let Some(t) = line.next() {
            match t.kind {
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) if depth == 0 => return false,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                K::P(Punct::Colon) if depth == 0 && line.peek().is_some_and(|next| !next.touches) => return true,
                // `{ note: if big then Some elsif else None, seen: 1 }`
                K::P(Punct::Comma) | K::Kw(Keyword::Else) if depth == 0 => return false,
                _ => {}
            }

            if matches!(line.peek().map(|t| t.kind), Some(K::Kw(Keyword::Then) | K::Indent)) {
                return true;
            }
        }

        false
    }

    /// `| pat [when guard] -> body`, inline or one per line in a block.
    pub(super) fn arms(&mut self) -> PResult<Vec<Arm>> {
        Ok(self.arms_of(false)?.into_iter().map(|(arm, _)| arm).collect())
    }
    /// The arms, and what each arm of a `select` waits for.
    pub(super) fn arms_of(&mut self, is_select: bool) -> PResult<Vec<(Arm, Option<Expr>)>> {
        let mut arms = Vec::new();
        let block = self.kind() == K::Indent;
        let start = self.pos;
        let is_too_far_left = !block && self.starts_arms_too_far_left();

        if block {
            self.bump();
        }

        loop {
            if block {
                self.skip_newlines();

                if self.kind() == K::Dedent {
                    self.bump();
                    break;
                }

                if self.kind() == K::Eof {
                    break;
                }
            } else if self.newline_then(|k, _| k == K::P(Punct::Pipe)) && (is_too_far_left || !arms.is_empty()) {
                self.skip_newlines();
            }

            if !self.at_p(Punct::Pipe) {
                if block {
                    let _ = self.error_here("expected `|` and a match arm");
                    self.skip_line();
                    continue;
                }

                break;
            }

            let r = self.node(NodeKind::Arm, |p| {
                p.bump(); // |
                let pat = p.node(NodeKind::Pattern, |p| p.pattern_without_commas())?;
                // `| job <- jobs.recv -> …`: a `select` arm waits.
                let mut waits_for = None;

                if p.at_p(Punct::Lt) && p.peek_at(1).kind == K::P(Punct::Minus) {
                    let start = p.peek().span.start;
                    p.bump();
                    p.bump();

                    if !is_select {
                        p.error(p.span_from(start), "only an arm of a `select` can wait for something with `<-`");
                    }

                    waits_for = Some(p.expr()?);
                }

                if p.at_kw(Keyword::If) {
                    let span = p.peek().span.clone();
                    let edit = (span.clone(), "when".to_string());
                    p.mistake(
                        span,
                        "a condition on an arm starts with `when`",
                        "`| Some n when n > 9 -> …`",
                        vec![edit],
                    );
                }

                let guard = if p.eat_kw(Keyword::When) || p.eat_kw(Keyword::If) {
                    Some(p.node(NodeKind::Guard, |p| p.expr())?)
                } else {
                    None
                };

                if p.at_line_end() {
                    return Ok((Arm { pat, guard, body: p.missing("expected `->`")? }, waits_for));
                }

                p.expect_p(Punct::Arrow)?;
                Ok((Arm { pat, guard, body: p.body()? }, waits_for))
            });

            match r {
                Ok(arm) => arms.push(arm),
                Err(()) if block => self.skip_line(),
                Err(()) => return Err(()),
            }
        }

        let lines =
            (start + 1..self.pos).filter(|&i| is_layout(self.toks[i - 1].kind) && !is_layout(self.toks[i].kind));
        let places: Vec<usize> = lines.map(|i| self.toks[i].span.start).collect();

        // There are none if no arm could be read.
        if is_too_far_left && !places.is_empty() {
            let edits = places.iter().map(|&at| (at..at, "  ".to_string())).collect();
            let may_be_farther_left = self.may_be_farther_left(start);

            let word = match self.toks[start - 1].kind {
                K::Kw(Keyword::Function) => "function",
                _ if is_select => "select",
                _ => "match",
            };

            let message = format!("the arms of a `{word}` are indented");
            let help = "put two more spaces before each `|`, and before the lines below it";

            if may_be_farther_left {
                let help = format!("{help}. Or does the line with the `{word}` belong two to the left?");
                self.mistake(places[0]..places[0] + 1, &message, &help, Vec::new());
            } else {
                self.mistake(places[0]..places[0] + 1, &message, help, edits);
            }
        }

        Ok(arms)
    }
    /// Could the line of this token stand after the block that it ends? Then the arms below it are
    /// where they belong, and the line isn't.
    fn may_be_farther_left(&self, at: usize) -> bool {
        let line = self.toks[..at].iter().rposition(|t| is_layout(t.kind));
        let Some(line) = line.filter(|&i| self.toks[i].kind != K::Indent) else { return false };
        let first = self.toks[line + 1].span.start;
        let indent = first - self.src[..first].rfind('\n').map_or(0, |n| n + 1);
        let next = self.toks[self.pos..].iter().map(|t| t.kind).find(|&kind| kind != K::Newline);
        indent >= 4 && matches!(next, Some(K::Dedent | K::Eof))
    }

    /// Do the arms stand right under the line with the `match`, as in OCaml? Below another
    /// arm they could be that one's.
    fn starts_arms_too_far_left(&self) -> bool {
        let line = self.toks[..self.pos].iter().rposition(|t| is_layout(t.kind)).map_or(0, |i| i + 1);
        self.kind() == K::Newline
            && self.toks[line].kind != K::P(Punct::Pipe)
            && self.newline_then(|k, _| k == K::P(Punct::Pipe))
    }

    /// `( … )`: unit, an operator as a function, a group or a tuple. A
    /// group holding `_` is a closure.
    pub(super) fn group(&mut self, args: bool) -> PResult<Expr> {
        let start = self.peek().span.start;
        self.bump(); // (
        if self.eat_p(Punct::RParen) {
            return Ok(Expr { kind: ExprKind::Unit, span: self.span_from(start) });
        }

        if let (Some((op, _)), K::P(Punct::RParen)) = (self.binop(), self.peek_at(1).kind) {
            self.bump();
            self.bump();
            return Ok(operator(op, self.span_from(start)));
        }

        // Between the parentheses of `f(a, b)` each value is an argument.
        let item = |p: &mut Self| {
            if p.at_two_dots() {
                let at = p.peek().span.start;
                let e = p.index()?;
                let help = "only between `[` and `]` it can start with the `..`";
                p.mistake(e.span.clone(), "this range needs its start", help, vec![(at..at, "0".into())]);
                return Ok(e);
            }

            if !args {
                return p.expr();
            }

            p.node(NodeKind::Arg, |p| {
                if p.at_p(Punct::Tilde) {
                    let start = p.peek().span.start;
                    p.bump();
                    p.ident()?;
                    p.expect_p(Punct::Colon)?;
                    p.error(p.span_from(start), "write a call with a `~name:` without parentheses: `f ~name:value`");
                }

                p.expr()
            })
        };
        let first = item(self)?;

        if self.at_fat_arrow() {
            return self.arrow_function(start, &first);
        }

        if let Some(closure) = first.open_closure().filter(|_| self.assign_op().is_some()) {
            let op = self.peek().span.clone();
            self.assignment()?;
            self.change_as_value(op, closure);
        }

        self.type_after_value(None);

        let mut e = if self.at_p(Punct::Comma) {
            let mut items = vec![first];

            while self.eat_p(Punct::Comma) && !self.at_p(Punct::RParen) {
                items.push(item(self)?);
            }

            self.end_of_print(start);
            self.close(start, Punct::RParen)?;
            Expr { kind: ExprKind::Tuple(items), span: self.span_from(start) }
        } else {
            // A closure block inside parentheses ends at the `)` line.
            self.skip_newlines();
            self.close(start, Punct::RParen)?;
            let mut inner = first;
            inner.span = self.span_from(start);
            inner
        };

        let mut holes = Vec::new();
        number_holes(&mut e, &mut holes);

        if !holes.is_empty() {
            let span = e.span.clone();
            let params: Vec<Pat> = holes
                .into_iter()
                .map(|name| Pat { kind: PatKind::Bind { name, mutable: false }, span: span.clone() })
                .collect();
            e = Expr {
                kind: ExprKind::Closure { types: vec![None; params.len()], params, unit: false, body: Box::new(e) },
                span,
            };
        }

        Ok(e)
    }

    /// The `end=" "` of a `print` of Python, where the `=` is next.
    #[inline(never)]
    fn end_of_print(&mut self, open: usize) {
        let word = self.toks[self.pos - 1].span.clone();

        if !self.at_p(Punct::Assign) || &self.src[word.clone()] != "end" || !self.src[..open].ends_with("print") {
            return;
        }

        self.mistake(word, "a `print` has no `end`", STAYS_ON_LINE, Vec::new());

        while !is_end(self.kind()) {
            self.bump();
        }
    }

    /// `(x => x * 2)` and `((a, b) => a + b)`, behind the `(` at `start`.
    fn arrow_function(&mut self, start: usize, params: &Expr) -> PResult<Expr> {
        let arrow = self.bump().span.start..self.bump().span.end;
        let names = self.src[params.span.clone()].replace(['(', ')', ','], " ");
        let names = names.split_whitespace().collect::<Vec<_>>().join(" ");
        let names = if names.is_empty() { "()".into() } else { names };
        let new = format!("fun {names} ->");
        let mut edits = vec![(params.span.start..arrow.end, new.clone())];

        // `xs.map(` needs a space, but not where the chain goes on.
        if !self.src[..start].ends_with([' ', '(', '\n', '[']) && !self.goes_on_after_parens(start) {
            edits.insert(0, (start..start, " ".into()));
        }

        let is_plain = names.chars().all(|c| c.is_alphanumeric() || " _()".contains(c));
        let message = "arrow functions are written `fun x -> …`, not `x => …`";
        self.mistake(arrow, message, &format!("write `{new} …`"), if is_plain { edits } else { Vec::new() });
        let at = self.errors.len() - 1;
        self.expr()?;

        if self.at_p(Punct::Comma) && self.src[..start].ends_with(".reduce") {
            self.start_of_reduce(start, at)?;
        }

        self.close(start, Punct::RParen)?;
        Ok(Expr { kind: ExprKind::Unit, span: self.span_from(start) })
    }

    /// The `, 0` of `xs.reduce((sum, x) => sum + x, 0)`, whose arrow is the error at `arrow`.
    #[inline(never)]
    fn start_of_reduce(&mut self, open: usize, arrow: usize) -> PResult<()> {
        let comma = self.toks[self.pos - 1].span.end;
        self.bump();
        let errors = self.errors.len();
        let value = self.expr()?.span;
        let text = &self.src[value.clone()];
        let is_one = text.chars().all(|c| c.is_alphanumeric() || "_.".contains(c))
            || text.starts_with(['[', '"', '(']) && self.peek_at(0).kind == K::P(Punct::RParen);
        let text = if is_one { text.to_string() } else { format!("({text})") };
        let can_move = self.errors.len() == errors && !text.contains(['\n', '{']) && !self.goes_on_after_parens(open);
        let error = &mut self.errors[arrow];
        let closure = error.edits.last().map_or("fun sum x ->", |(_, new)| new);
        error.help = Some(format!("write `xs.fold {text} ({closure} …)`"));
        error.message = "`reduce` starts with the first item: with a start of its own it is a `fold`".into();

        if can_move && !error.edits.is_empty() {
            error.edits.retain(|(at, _)| !at.is_empty());
            error.edits.insert(0, (open..open, format!(" {text} ")));
            error.edits.insert(0, (open - "reduce".len()..open, "fold".into()));
            error.edits.push((comma..value.end, String::new()));
        } else {
            error.edits.clear();
        }

        Ok(())
    }

    /// Is there a `.join` after the parentheses that start at `open`?
    fn goes_on_after_parens(&self, open: usize) -> bool {
        let first = self.toks[..self.pos].iter().rposition(|t| t.span.start == open).unwrap_or(self.pos);
        let mut depth = 0;

        for i in first..self.toks.len() {
            match self.toks[i].kind {
                K::P(Punct::LParen) => depth += 1,
                K::P(Punct::RParen) => depth -= 1,
                _ => {}
            }

            if depth == 0 {
                return self.toks.get(i + 1).is_some_and(|t| t.kind == K::P(Punct::Dot) && !t.first_on_line);
            }
        }

        false
    }

    /// What the `(` here opens, for the tree.
    pub(super) fn group_kind(&self) -> NodeKind {
        if self.peek_at(2).kind == K::P(Punct::RParen) && matches!(self.peek_at(1).kind, K::P(p) if p != Punct::LParen)
        {
            return NodeKind::OperatorRef;
        }

        let mut level = 0;

        for t in &self.toks[self.pos..] {
            match t.kind {
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => level += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => {
                    level -= 1;

                    if level == 0 {
                        break;
                    }
                }
                K::P(Punct::Comma) if level == 1 => return NodeKind::Tuple,
                K::Newline | K::Indent | K::Eof => break,
                _ => {}
            }
        }

        NodeKind::Parens
    }
}

fn is_number(name: &str) -> bool {
    let is_int = name.starts_with(['i', 'u']) && matches!(&name[1..], "8" | "16" | "32" | "64" | "128" | "size");
    is_int || matches!(name, "f32" | "f64" | "char")
}

const OPERANDS: [&str; 2] = [" left", " right"];

/// The `+` of a closure that was written `(+)`.
pub fn as_operator(e: &Expr) -> Option<BinOp> {
    let ExprKind::Closure { body, .. } = &e.kind else { return None };

    match &body.kind {
        ExprKind::Binary(op, left, _) if matches!(&left.kind, ExprKind::Name(n) if n == OPERANDS[0]) => Some(*op),
        _ => None,
    }
}

/// `(+)` is `fun a b -> a + b`.
fn operator(op: BinOp, span: Span) -> Expr {
    let names = OPERANDS;
    let e = |kind| Expr { kind, span: span.clone() };
    let [left, right] = names.map(|name| Box::new(e(ExprKind::Name(name.into()))));
    let params =
        names.map(|name| Pat { kind: PatKind::Bind { name: name.into(), mutable: false }, span: span.clone() });
    e(ExprKind::Closure {
        params: params.into(),
        types: vec![None, None],
        unit: false,
        body: Box::new(e(ExprKind::Binary(op, left, right))),
    })
}

/// Is this a name that the parser made up? Those start with a space, so a
/// program can't have them.
pub fn is_made_up(name: &str) -> bool {
    name.starts_with(' ')
}

/// The name a `.name` shorthand binds its argument to.
const SHORTHAND: &str = " it";

/// Replace each `_` in a group (not inside a nested closure or group) by a
/// numbered parameter name.
fn number_holes(e: &mut Expr, holes: &mut Vec<String>) {
    match &mut e.kind {
        ExprKind::Name(n) if n == "_" => {
            let name = format!(" {}", holes.len());
            holes.push(name.clone());
            *n = name;
        }
        ExprKind::Closure { .. } | ExprKind::Function(_) => {}
        ExprKind::Field(a, _)
        | ExprKind::Unary(_, a)
        | ExprKind::Move(a)
        | ExprKind::Dyn(a)
        | ExprKind::Unsafe(a)
        | ExprKind::Await(a) => number_holes(a, holes),
        ExprKind::Ref { expr, .. } => number_holes(expr, holes),
        ExprKind::Try { expr, .. } => number_holes(expr, holes),
        ExprKind::Call(f, args) => {
            number_holes(f, holes);

            for a in args {
                number_holes(&mut a.value, holes);
            }
        }
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            number_holes(a, holes);
            number_holes(b, holes);
        }
        ExprKind::Tuple(items) | ExprKind::Array(items) => {
            for i in items {
                number_holes(i, holes);
            }
        }
        _ => {}
    }
}

/// `Some`, `Ok` or `Err`, which are nothing without a value.
fn is_wrapper(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Name(n) if matches!(n.as_str(), "Some" | "Ok" | "Err"))
}

/// The names in `Shapes.Square`, `Shape.Box` or `event.KeyEvent`, where `event` is a module of a crate.
fn type_path(e: &Expr) -> Option<Vec<String>> {
    let mut path = Vec::new();
    let mut at = e;

    while let ExprKind::Field(of, name) = &at.kind {
        path.insert(0, name.clone());
        at = of;
    }

    let ExprKind::Name(first) = &at.kind else { return None };
    path.insert(0, first.clone());
    path.last().is_some_and(|last| is_upper(last)).then_some(path)
}
