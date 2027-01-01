//! Loops, bindings and results of other languages that are close enough to read.

use super::tokens::K;
use super::{is_end, is_layout, PResult, Parser};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};

const ONE_RESULT: &str = "a function gives one value, and not an error beside it";
const ITEMS: &str = "a loop over items is a `for … in …`";

impl Parser<'_> {
    /// `a, b := f x` and `a, b = 1, 2`
    pub(super) fn several_names(&mut self, start: usize) -> Option<PResult<Stmt>> {
        let mut n = 0;

        while self.peek_at(n).kind == K::Ident && self.peek_at(n + 1).kind == K::P(Punct::Comma) {
            n += 2;
        }

        let is_new = self.is_short_let(n + 1);
        let is_change = self.peek_at(n + 1).kind == K::P(Punct::Assign);

        if n == 0 || self.peek_at(n).kind != K::Ident || !is_new && !is_change {
            return None;
        }

        let names: Vec<_> = (0..=n).step_by(2).map(|n| self.peek_at(n).clone()).collect();
        let range = start..self.peek_at(n).span.end;
        (0..=n).for_each(|_| drop(self.bump()));
        let op = self.bump().span;
        let op = if is_new { op.start..self.bump().span.end } else { op };
        let left = format!("({})", &self.src[range.clone()]);

        if self.is_result_of_go(&range) {
        } else if is_new {
            let edits = vec![(range.clone(), format!("let {left}")), (op.clone(), "=".into())];
            let help = format!("write `let {left} = ...`");
            self.mistake(op, "variables are bound with `let`, not `:=`", &help, edits);
        } else {
            let help = format!("new names start with a `let`: `let {left} = …`. Others change one at a time");
            self.mistake(range.clone(), "a tuple needs parentheses", &help, Vec::new());
        }

        let bind = |t: &super::Tok| Pat {
            kind: PatKind::Bind { name: self.text_of(t).to_string(), mutable: false },
            span: t.span.clone(),
        };
        let pat = Pat { kind: PatKind::Tuple(names.iter().map(bind).collect()), span: range };
        let value = self.expr_or_block().map(|value| self.several_values(value));
        Some(value.map(|value| Stmt::Let { pat, ty: None, value, else_: None, span: self.span_from(start) }))
    }

    /// Is the name at `i`, which stands behind a bracket or a comma, part of what a line names?
    fn is_in_pattern(&self, i: usize) -> bool {
        let line = self.toks[..i].iter().rev().take_while(|t| t.kind != K::P(Punct::Assign));
        let first = line.scan(false, |done, t| (!std::mem::replace(done, t.first_on_line)).then_some(t)).last();
        let after = self.toks.get(i + 1).map(|t| t.kind);

        matches!(after, Some(K::P(Punct::Comma | Punct::RParen | Punct::RBrace)))
            && first.is_some_and(|t| {
                let starts = K::Kw(Keyword::Let) == t.kind || matches!(t.kind, K::Kw(Keyword::Use | Keyword::For));
                t.first_on_line && (starts || t.kind == K::P(Punct::Pipe))
            })
    }

    /// Is the name at `i` one behind that of a `let` or a `fun`, as in `let twice n =`?
    fn is_after_let(&self, i: usize) -> bool {
        let mut depth = 0;
        let mut is_type = false;

        for t in self.toks[..i].iter().rev() {
            match t.kind {
                K::Kw(Keyword::Fun) if depth == 0 => return true,
                K::P(Punct::RParen) => depth += 1,
                K::P(Punct::LParen) if depth > 0 => depth -= 1,
                K::P(Punct::LParen | Punct::Assign | Punct::Arrow) if depth == 0 => return false,
                // `let half (n: i64) : double`, but not `let Pair { left: double } = …`
                K::P(Punct::Colon) if depth == 0 => is_type = true,
                K::P(Punct::LBrace) => is_type = false,
                _ => {}
            }

            if t.first_on_line {
                return !is_type && matches!(t.kind, K::Kw(Keyword::Let | Keyword::And));
            }
        }

        false
    }

    /// Does something in this file have this name?
    pub(super) fn has_name(&self, word: &str) -> bool {
        self.toks.iter().enumerate().any(|(i, t)| {
            if t.kind != K::Ident || self.text_of(t) != word {
                return false;
            }

            let is_bound = matches!(self.toks.get(i + 1).map(|t| t.kind), Some(K::P(Punct::Colon | Punct::Arrow)));
            // `let async wait`, but not the `async fn wait` of Rust
            let before = self.toks[..i].iter().rfind(|t| t.kind != K::Kw(Keyword::Async));

            is_bound
                || before.is_some_and(|before| match before.kind {
                    K::Kw(Keyword::Let | Keyword::Rec | Keyword::Mut | Keyword::Fun | Keyword::And | Keyword::For) => {
                        true
                    }
                    // `let (double, n) = …` and `use Numbers.{double, half}`
                    K::P(Punct::LParen | Punct::LBrace | Punct::Comma) => self.is_in_pattern(i),
                    K::P(Punct::Dot) => true,
                    _ if !t.first_on_line => self.is_after_let(i),
                    _ => false,
                })
        })
    }

    /// Is there a `:=` in `n` tokens from here?
    pub(super) fn is_short_let(&self, n: usize) -> bool {
        let op = self.peek_at(n + 1);
        self.peek_at(n).kind == K::P(Punct::Colon) && op.kind == K::P(Punct::Assign) && op.touches
    }

    /// Says what `n, err` and `n, ok` are here, if that is what stands in `range`.
    pub(super) fn is_result_of_go(&mut self, range: &Span) -> bool {
        let mut names = self.src[range.clone()].split(',').map(str::trim);
        let (Some(first), Some(last)) = (names.next(), names.next_back()) else { return false };

        let help = match last {
            "err" if first == "_" => "what can fail gives a `Result`: write `try` before it, or `match` it".to_string(),
            "err" => {
                format!("what can fail gives a `Result`: `let {first} = try …`, or a `match` with an arm for its `Err`")
            }
            "ok" => format!("what can be missing is an `Option`: write `if let Some {first} = … then`"),
            _ => return false,
        };

        self.mistake(range.clone(), &format!("there is one result, so `{last}` has nothing to hold"), &help, vec![]);
        true
    }

    /// What follows `first` in `return a, b` and `let p = 1, 2`.
    pub(super) fn several_values(&mut self, first: Expr) -> Expr {
        if !self.at_p(Punct::Comma) || self.peek().first_on_line || !self.is_line_without_brackets() {
            return first;
        }

        let start = first.span.start;
        let mut items = vec![first];

        while self.at_p(Punct::Comma) {
            self.bump();

            match self.expr() {
                Ok(item) => items.push(item),
                Err(()) => break,
            }
        }

        let range = self.span_from(start);
        let last = items.last().map_or("", |e| &self.src[e.span.clone()]);

        if items.len() == 2 && last == "nil" {
            let value = self.as_argument(&items[0].span);
            let edits = vec![(range.clone(), format!("Ok {value}"))];
            self.mistake(range.clone(), ONE_RESULT, &format!("write `Ok {value}`"), edits);
        } else if last == "err" || last.starts_with("errors.") || last.starts_with("fmt.Errorf") {
            let help = "write `fail \"why\"`, in a function that gives a `Result<f64, String>`";
            self.mistake(range.clone(), ONE_RESULT, help, Vec::new());
        } else {
            let edits = vec![(start..start, "(".to_string()), (range.end..range.end, ")".to_string())];
            let help = format!("write `({})`", &self.src[range.clone()]);
            self.mistake(range.clone(), "a tuple needs parentheses", &help, edits);
        }

        Expr { kind: ExprKind::Tuple(items), span: range }
    }

    /// Does the line end before a bracket closes that was open here already?
    fn is_line_without_brackets(&self) -> bool {
        let mut depth = 0;

        for t in &self.toks[self.pos..] {
            match t.kind {
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                kind if is_layout(kind) || kind == K::Eof => return true,
                _ => {}
            }

            if depth < 0 {
                return false;
            }
        }

        true
    }

    /// `if x := 5; x > 3 {`: what comes before the condition goes on a line above the `if`.
    pub(super) fn let_before_condition(&mut self, start: usize) {
        let mut n = 0;

        while self.peek_at(n).kind == K::Ident && self.peek_at(n + 1).kind == K::P(Punct::Comma) {
            n += 2;
        }

        if self.peek_at(n).kind != K::Ident || !self.is_short_let(n + 1) {
            return;
        }

        let from = self.peek().span.start;
        let names = from..self.peek_at(n).span.end;
        (0..n + 3).for_each(|_| drop(self.bump()));
        let value = self.peek().span.start;

        while !is_end(self.kind()) && !matches!(self.kind(), K::P(Punct::Semicolon | Punct::LBrace)) {
            self.bump();
        }

        let binding = from..self.span_from(from).end;

        if self.at_p(Punct::Semicolon) {
            self.bump();
        }

        // `if x := {`
        if binding.end <= value || self.is_result_of_go(&names) {
            return;
        }

        let left = &self.src[names];
        let left = if n > 0 { format!("({left})") } else { left.to_string() };
        let new = format!("let {left} = {}", &self.src[value..binding.end]);
        let help = format!("write `{new}` on the line above");
        let starts_line = self.toks.iter().any(|t| t.span.start == start && t.first_on_line);
        let indent = self.indent_at(start);

        let edits = if starts_line {
            vec![(start..self.peek().span.start, format!("{new}\n{:indent$}if ", ""))]
        } else {
            Vec::new()
        };

        self.mistake(binding, "an `if` has only a condition", &help, edits);
    }

    /// The loops of C, Go and TypeScript, after their `for`.
    #[inline(never)]
    pub(super) fn foreign_for(&mut self, start: usize) -> Option<PResult<Stmt>> {
        self.counting_for(start).or_else(|| self.for_range(start)).or_else(|| self.for_of(start))
    }

    /// `for i, x := range xs` of Go
    fn for_range(&mut self, start: usize) -> Option<PResult<Stmt>> {
        let last = if self.peek_at(1).kind == K::P(Punct::Comma) { 2 } else { 0 };

        if self.kind() != K::Ident || !self.is_short_let(last + 1) || self.text_of(self.peek_at(last + 3)) != "range" {
            return None;
        }

        let from = self.peek().span.start;
        let index = self.text().to_string();
        let item = self.text_of(self.peek_at(last)).to_string();
        (0..last + 4).for_each(|_| drop(self.bump()));

        let list = match self.condition() {
            Ok(list) => self.as_argument(&list.span),
            Err(()) => return Some(Err(())),
        };

        // A `range` of Go also goes over a map or a channel, and only the name shows which it is.
        let is_place = matches!(&*index, "i" | "j" | "n" | "idx" | "index" | "pos" | "_");
        let is_number = list.starts_with(|c: char| c.is_ascii_digit());

        let (header, other) = match (last, &*index, &*item) {
            (0, ..) if is_number => (format!("{index} in 0..{list}"), None),
            (_, "_", _) if last > 0 => (format!("{item} in {list}"), None),
            (0, ..) | (_, _, "_") if is_place => (format!("{index} in 0..{list}.len"), None),
            (0, ..) | (_, _, "_") => {
                let other = format!("`for {index} in {list}` for a channel, or `for {index} in 0..{list}.len`");
                (format!("{index} in {list}.keys"), Some(("for the keys of a Map", other)))
            }
            _ if is_place => (format!("({index}, {item}) in {list}.enumerate"), None),
            _ => {
                let other = format!("`for ({index}, {item}) in {list}.enumerate` for the places of a Vector");
                (format!("({index}, {item}) in {list}"), Some(("for a Map", other)))
            }
        };

        let at = self.errors.len();
        let stmt = self.for_with(start, from..self.span_from(from).end, ITEMS, &header);

        if let Some((of, other)) = other {
            self.errors[at].help = Some(format!("write `for {header}` {of}, {other}"));
        }

        Some(stmt)
    }

    /// `for (const x of xs)`, `for (auto x : xs)` and `for (x in xs)`
    fn for_of(&mut self, start: usize) -> Option<PResult<Stmt>> {
        let is_word = matches!(self.text_of(self.peek_at(1)), "const" | "let" | "var" | "auto" | "val");
        let n =
            if is_word || self.peek_at(2).kind == K::Ident && self.text_of(self.peek_at(2)) != "of" { 2 } else { 1 };
        let between = self.peek_at(n + 1);
        // `(n: u32, name)` is a pattern.
        let is_colon = n == 2 && between.kind == K::P(Punct::Colon);

        if !self.at_p(Punct::LParen)
            || self.peek_at(n).kind != K::Ident
            || !matches!(between.kind, K::Kw(Keyword::In)) && !is_colon && self.text_of(between) != "of"
        {
            return None;
        }

        // In JavaScript an `in` goes over the places, and not over the items.
        let is_index = is_word && between.kind == K::Kw(Keyword::In);
        // The `char`s of a text are its bytes in C++.
        let is_byte = is_colon && self.text_of(self.peek_at(1)) == "char";
        let from = self.peek().span.start;
        let name = self.text_of(self.peek_at(n)).to_string();
        (0..n + 2).for_each(|_| drop(self.bump()));

        let list = match self.expr() {
            Ok(list) => list.span,
            Err(()) => return Some(Err(())),
        };

        if !self.at_p(Punct::RParen) {
            return Some(self.expect_p(Punct::RParen).and(Err(())));
        }

        self.bump();

        let header = if is_index {
            format!("{name} in 0..{}.len", self.as_argument(&list))
        } else {
            format!("{name} in {}", &self.src[list])
        };

        let at = self.errors.len();
        let stmt = self.for_with(start, from..self.span_from(from).end, ITEMS, &header);

        if is_byte {
            self.errors[at].help =
                Some(format!("write `for {header}` for a list, and `for {header}.chars` for the characters of a text"));
            self.errors[at].edits.clear();
        }

        Some(stmt)
    }

    /// The loop that starts at `start`, with `header` instead of what is in `range`.
    pub(super) fn for_with(&mut self, start: usize, range: Span, message: &str, header: &str) -> PResult<Stmt> {
        let mut edits = vec![(range.clone(), header.to_string())];
        let has_block = self.at_p(Punct::LBrace) || self.kind() == K::Indent || self.at_line_end();

        // `for (…) sum += x;`
        if !has_block {
            let line = format!("\n{:1$}", "", self.indent_at(start) + 2);
            edits.push((range.end..self.peek().span.start, line));
        }

        self.mistake(range, message, &format!("write `for {header}`"), edits);
        self.repeated(start)
    }

    /// What a loop of another language does again and again.
    pub(super) fn repeated(&mut self, start: usize) -> PResult<Stmt> {
        let has_block = self.at_p(Punct::LBrace) || self.kind() == K::Indent || self.at_line_end();
        let body = Box::new(if has_block { self.loop_body(start)? } else { self.body()? });
        let pat = Pat { kind: PatKind::Wild, span: start..start };
        let iter = Expr { kind: ExprKind::Todo, span: start..start };
        Ok(Stmt::For { par: false, mutable: false, pat, iter, body, span: self.span_from(start) })
    }
}
