//! What other languages write behind a value: `x()?`, `x ?? y`, `xs[1:3]`, and the `for` in
//! `[x * 2 for x in xs]`.

use super::tokens::K;
use super::Parser;
use crate::ast::*;
use crate::lexer::{Keyword, Punct};

impl Parser<'_> {
    /// The edits that make `try load 3` of `load(3)?`, whose value starts at `start`.
    #[inline(never)]
    pub(super) fn try_of_rust(&self, start: usize, mark: &Span) -> Vec<(Span, String)> {
        let before = |at: usize| self.toks[..self.pos].iter().rev().find(|t| t.span.end <= at);
        let mut start = start;

        // `await load(3)?` tries what came.
        while let Some(t) = before(start).filter(|t| t.kind == K::Kw(Keyword::Await)) {
            start = t.span.start;
        }

        let is_alone = before(start).is_none_or(|t| {
            matches!(
                t.kind,
                K::Newline
                    | K::Indent
                    | K::Dedent
                    | K::Kw(Keyword::Return | Keyword::Then | Keyword::Else)
                    | K::P(Punct::Assign | Punct::LParen | Punct::LBracket | Punct::Comma | Punct::Arrow)
            )
        });
        let goes_on = self.at_p(Punct::Dot) || self.at_p(Punct::Question);
        let [open, close] = if is_alone && !goes_on { ["try ", ""] } else { ["(try ", ")"] };
        vec![(start..start, open.into()), (mark.clone(), close.into())]
    }

    /// `let n = text.parse::<i64>()?`: where `n` can have the type that stands behind the `of`.
    #[inline(never)]
    pub(super) fn name_for_type(&self, of: &Expr) -> Option<usize> {
        let is_known = matches!(&of.kind, ExprKind::Field(_, name) if matches!(&**name, "parse" | "sum" | "product"));

        if !is_known {
            return None;
        }

        let name = self.new_name_of(of.span.start)?;

        // `()`, and then only what takes the value out.
        let at = |n: usize| self.peek_at(n);
        let is_empty = at(0).kind == K::P(Punct::LParen) && at(1).kind == K::P(Punct::RParen);
        let mut next = 2;

        while at(next).kind == K::P(Punct::Dot)
            && matches!(self.text_of(at(next + 1)), "ok" | "unwrap" | "expect" | "unwrap_or")
        {
            next = self.closing_paren(next + 2)? + 1;
        }

        next += usize::from(at(next).kind == K::P(Punct::Question));

        (is_empty && (at(next).first_on_line || super::is_end(at(next).kind))).then_some(name)
    }

    /// Where the name ends that `let name =` or `name :=` gives to the value that starts at `value`.
    pub(super) fn new_name_of(&self, value: usize) -> Option<usize> {
        let first = self.toks[..=self.pos].iter().rposition(|t| t.first_on_line && t.span.start < value)?;
        let mut line = self.toks[first..].iter().take_while(|t| t.span.start < value).peekable();
        let is_let = line.next_if(|t| t.kind == K::Kw(Keyword::Let)).is_some();
        line.next_if(|t| t.kind == K::Kw(Keyword::Mut));
        let name = line.next().filter(|t| t.kind == K::Ident)?;
        let is_short = line.next_if(|t| t.kind == K::P(Punct::Colon)).is_some();
        line.next().filter(|t| t.kind == K::P(Punct::Assign))?;
        line.next_if(|t| t.kind == K::Kw(Keyword::Try));

        (is_let != is_short && line.next().is_none()).then_some(name.span.end)
    }

    /// The `?? y` that is here, behind the value in `of`.
    #[inline(never)]
    pub(super) fn or_else_of_others(&mut self, of: &Span) {
        let mark = self.bump().span.start..self.bump().span.end;

        if self.at_p(Punct::Assign) && self.peek().touches {
            let mark = mark.start..self.bump().span.end;
            let place = &self.src[of.clone()];
            let help = match place.ends_with(']') {
                true => format!("`{place} += 1` starts at 0 in a Map, and `{place}.push x` at an empty Vector"),
                false => format!("write `if {place}.is_none then {place} = Some …` on a line of its own"),
            };
            let _ = self.expr();
            self.mistake(mark, "Nozomi has no `??=`", &help, Vec::new());
            return;
        }

        let errors = self.errors.len();
        // `f x |> .unwrap_or 0`, but `x.unwrap_or 0`.
        let is_one = !self.as_argument(of).starts_with('(') && !self.src[of.clone()].contains(['(', ' ']);
        let new = if is_one { (of.end..mark.end, ".unwrap_or") } else { (mark.clone(), "|> .unwrap_or") };
        let mut edits = vec![(new.0, new.1.to_string())];

        if let Ok(other) = self.expr() {
            let written = &self.src[other.span.clone()];
            let new = self.as_argument(&other.span);

            // `(a + b)` keeps its own parentheses.
            if new != written && new.starts_with('(') {
                edits.push((other.span.start..other.span.start, "(".into()));
                edits.push((other.span.end..other.span.end, ")".into()));
            }
        }

        let help = "write `x.unwrap_or default`, or `f x |> .unwrap_or default`";
        self.mistake(mark, "Nozomi has no `??`: write `x.unwrap_or default`", help, edits);
        self.errors[errors..].rotate_right(1);
    }

    /// The `:3` of `xs[1:3]`, behind the 1.
    #[inline(never)]
    pub(super) fn slice_of_python(&mut self, first: Option<&Expr>) {
        let colon = self.bump().span;
        let mut is_known = first.is_none_or(|e| !self.src[e.span.clone()].starts_with('-'));

        if !self.at_p(Punct::RBracket) {
            is_known &= !self.at_p(Punct::Minus);
            let _ = self.expr();
        }

        // `xs[::2]`
        is_known &= self.at_p(Punct::RBracket);
        let new = if first.is_none() { "0.." } else { ".." };
        let edits = if is_known { vec![(colon.clone(), new.to_string())] } else { Vec::new() };
        let help = "write `&xs[1..3]`, and `&xs[xs.len - 2..]` for the last two";
        self.mistake(colon, "slices use `..`, not `:`", help, edits);

        while !self.at_p(Punct::RBracket) && !super::is_end(self.kind()) {
            self.bump();
        }
    }

    /// The `for x in xs if x > 2` of `[x * 2 for x in xs if x > 2]`, whose `[` is at `open`.
    #[inline(never)]
    pub(super) fn comprehension(&mut self, open: usize, value: &Expr) {
        let word = self.bump().span;
        let errors = self.errors.len();
        let new = self.steps_of_comprehension(value).filter(|_| self.errors.len() == errors);
        let mut depth = 0usize;

        while self.kind() != K::Eof && !(depth == 0 && self.at_p(Punct::RBracket)) {
            match self.bump().kind {
                K::P(Punct::LBracket) => depth += 1,
                K::P(Punct::RBracket) => depth -= 1,
                _ => {}
            }
        }

        let end = self.peek().span.end;
        let before = self.toks[..self.pos].iter().rev().find(|t| t.span.end <= open);
        let is_argument = before.is_some_and(|t| t.kind == K::Ident || t.kind == K::P(Punct::RParen));
        let new = new.map(|new| if is_argument { format!("({new})") } else { new });
        let edits: Vec<_> = new.into_iter().map(|new| (open..end, new)).collect();
        let help = "write `xs.map (fun x -> ...)` or build a `Vector.new` in a `for` loop";
        self.mistake(word, "Nozomi has no list comprehensions", help, edits);
        self.errors[errors..].rotate_right(1);
    }

    /// `(xs.filter (fun x -> x > 2)).map (fun x -> x * 2)`
    fn steps_of_comprehension(&mut self, value: &Expr) -> Option<String> {
        let from = self.peek().span.start;

        while !self.at_kw(Keyword::In) {
            if super::is_end(self.kind()) {
                return None;
            }

            self.bump();
        }

        let names = self.src[from..self.bump().span.start].trim();
        let name =
            if names.contains(',') && !names.starts_with('(') { format!("({names})") } else { names.to_string() };
        let list = self.expr().ok()?;
        let filter = if self.eat_kw(Keyword::If) { Some(self.expr().ok()?.span) } else { None };

        if !self.at_p(Punct::RBracket) {
            return None;
        }

        let mut steps = self.counted_in_python(&list).unwrap_or_else(|| self.as_argument(&list.span));
        let value = &self.src[value.span.clone()];

        if let Some(filter) = &filter {
            steps = format!("{steps}.filter (fun {name} -> {})", &self.src[filter.clone()]);
        }

        if value != names {
            steps = if filter.is_some() { format!("({steps})") } else { steps };
            steps = format!("{steps}.map (fun {name} -> {value})");
        }

        // `[x for x in xs]` is another list with the same items.
        Some(if filter.is_none() && value == names { format!("{steps}.clone") } else { steps })
    }

    /// `(0..n)` for `range(n)`
    fn counted_in_python(&self, list: &Expr) -> Option<String> {
        let ExprKind::Call(f, args) = &list.kind else { return None };
        let ([Arg { value, .. }], ExprKind::Name(name)) = (&args[..], &f.kind) else { return None };
        let text = |e: &Expr| &self.src[e.span.clone()];

        match &value.kind {
            _ if name != "range" => None,
            ExprKind::Tuple(items) => match &items[..] {
                [a, b] => Some(format!("({}..{})", text(a), text(b))),
                _ => None,
            },
            _ => {
                let end = text(value);
                let inside = end.strip_prefix('(').and_then(|end| end.strip_suffix(')'));
                let end = inside.filter(|inside| !inside.contains(['(', ')'])).unwrap_or(end);
                Some(format!("(0..{end})"))
            }
        }
    }
}
