//! The first line of a function as Rust, TypeScript, Go, Python and C write it.

use super::tokens::K;
use super::{is_end, PResult, Parser};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};

/// Where a parameter has its type: `a: T`, `a T` or `T a`.
#[derive(Clone, Copy, PartialEq)]
enum Style {
    Colon,
    Behind,
    Before,
    /// `f = (a: T) =>`
    Arrow,
}

/// What stands in front of a function elsewhere, and says nothing here.
pub(super) const MODIFIERS: &[&str] =
    &["pub", "export", "default", "public", "private", "protected", "internal", "static", "final", "inline"];

/// The types that a C function can give, as they start its line.
const C_TYPES: &[&str] = &["int", "void", "float", "double", "long", "short", "char", "bool", "string", "auto"];

/// A parameter: what comes instead of its text, and the text if its name and its type are read.
struct Read {
    /// The whole of it, up to the `,`.
    span: Span,
    edits: Vec<(Span, String)>,
    param: Option<Param>,
    receiver: Option<Receiver>,
}

impl Parser<'_> {
    /// Does one start here that reads as a call at first? `function` and `async` are words of the
    /// language, so a line with one of them is known at once.
    pub(super) fn at_foreign_function(&self) -> bool {
        self.kind() == K::Ident && self.function_word(0).is_some()
    }

    /// Does a function of another language start `n` tokens from here? Says where its name is.
    fn function_word(&self, mut n: usize) -> Option<(usize, Style)> {
        let is_modifier = |t: &super::Tok| t.kind == K::Ident && MODIFIERS.contains(&self.text_of(t));

        while is_modifier(self.peek_at(n)) {
            n += 1;

            // `pub(crate)`
            if self.peek_at(n).kind == K::P(Punct::LParen) && self.peek_at(n).touches {
                n += 3;
            }
        }

        if self.peek_at(n).kind == K::Kw(Keyword::Async) {
            n += 1;
        }

        let (word, name) = (self.peek_at(n), self.peek_at(n + 1));
        let starts = matches!(self.peek_at(n + 2).kind, K::P(Punct::LParen | Punct::Lt));

        if name.first_on_line || name.kind != K::Ident || !starts {
            return None;
        }

        match self.text_of(word) {
            own @ ("fn" | "def" | "func") if self.has_name(own) => None,
            "fn" | "def" | "function" | "fun" => Some((n + 1, Style::Colon)),
            "func" => Some((n + 1, Style::Behind)),
            ty if C_TYPES.contains(&ty) && self.peek_at(n + 2).touches => Some((n + 1, Style::Before)),
            _ => None,
        }
    }

    /// `fn total(xs: Vec<i64>) -> i64 {`, and the body as if it were a `let`.
    pub(super) fn foreign_function(&mut self, start: usize) -> Option<PResult<Stmt>> {
        let (name_at, style) = self.function_word(0)?;
        let head = self.closing_paren(name_at + 1)?;
        let after = self.peek_at(head + 1).kind;
        // `fn name (x)` is a call too.
        let is_head = matches!(
            after,
            K::Ident
                | K::P(
                    Punct::LBrace
                        | Punct::Colon
                        | Punct::Arrow
                        | Punct::Assign
                        | Punct::LParen
                        | Punct::LBracket
                        | Punct::Star
                )
        );

        if !is_head && self.kind() == K::Ident {
            return None;
        }

        Some(self.function_after(start, name_at, style))
    }

    /// Is this `const greet = (name: string): string => …`?
    pub(super) fn at_arrow_binding(&self) -> bool {
        let is_word = matches!(self.kind(), K::Kw(Keyword::Const | Keyword::Let)) || self.text() == "var";
        let n = 3 + usize::from(self.peek_at(3).kind == K::Kw(Keyword::Async));

        if !is_word || self.peek_at(1).kind != K::Ident || self.peek_at(2).kind != K::P(Punct::Assign) {
            return false;
        }

        if self.peek_at(n).kind != K::P(Punct::LParen) || self.peek_at(n).first_on_line {
            return false;
        }

        let Some(close) = self.closing_paren(n) else { return false };
        let mut at = close + 1;

        // The type of the result.
        if self.peek_at(at).kind == K::P(Punct::Colon) {
            while !self.fat_arrow_in(at) && !is_end(self.peek_at(at).kind) && !self.peek_at(at).first_on_line {
                at += 1;
            }
        }

        self.fat_arrow_in(at)
    }

    #[inline(never)]
    pub(super) fn arrow_binding(&mut self, start: usize) -> PResult<Stmt> {
        self.function_after(start, 1, Style::Arrow)
    }

    /// How many tokens from here the parentheses close that start after `n`, or after `<…>` there.
    pub(super) fn closing_paren(&self, n: usize) -> Option<usize> {
        let mut depth = 0;

        (n..self.toks.len() - self.pos).find(|&n| {
            match self.peek_at(n).kind {
                K::P(Punct::LParen) => depth += 1,
                K::P(Punct::RParen) => {
                    depth -= 1;
                    return depth == 0;
                }
                _ => {}
            }

            false
        })
    }

    fn function_after(&mut self, start: usize, name_at: usize, style: Style) -> PResult<Stmt> {
        let mut is_async = false;
        let word = self.peek_at(name_at - 1).clone();
        let word = if style == Style::Before { word.span.start..self.peek_at(name_at).span.end } else { word.span };

        for _ in 0..name_at {
            is_async |= self.at_kw(Keyword::Async);
            self.bump();
        }

        let result_before = (style == Style::Before).then(|| self.text_of(&self.toks[self.pos - 1]).to_string());
        let name = self.peek().clone();
        let mut edits = vec![(start..name.span.start, if is_async { "let async " } else { "let " }.to_string())];
        let errors = self.errors.len();
        self.bump();
        let bounds = self.generic_params()?;

        if style == Style::Arrow {
            self.bump();

            if self.eat_kw(Keyword::Async) {
                is_async = true;
                edits[0].1 = "let async ".into();
            }

            edits.push((name.span.end..self.peek().span.start, String::new()));
        }

        let open = self.bump().span; // (
        let mut can_edit = true;
        let mut reads = Vec::new();

        while !self.at_p(Punct::RParen) {
            match self.foreign_param(style) {
                Some(read) => reads.push(read),
                None => {
                    can_edit = false;
                    self.skip_param();
                }
            }

            if !self.eat_p(Punct::Comma) {
                break;
            }
        }

        if !self.at_p(Punct::RParen) {
            return self.expect_p(Punct::RParen).and(Err(()));
        }

        let close = self.bump().span;
        self.shared_types(&mut reads);
        self.param_edits(&reads, open.start..close.end, &mut edits);
        let mut head_end = close.end;
        // The `main` of C gives a number to the shell, and that of Nozomi nothing.
        let is_main = self.text_of(&name) == "main";
        let mut result = result_before.filter(|ty| !matches!(&**ty, "void" | "auto") && !is_main);

        if let Some(ty) = &result {
            edits.push((close.end..close.end, format!(" : {ty}")));
        }

        let is_python = self.at_p(Punct::Colon) && (self.at_block_after(0) || self.peek_at(1).first_on_line);

        if !is_python && !self.at_p(Punct::LBrace) && !self.at_p(Punct::Assign) && !is_end(self.kind()) {
            let has_sign = self.at_p(Punct::Arrow) || self.at_p(Punct::Colon);

            if has_sign {
                self.bump();
            }

            let ty = self.peek().span.start;
            let is_nothing = matches!(self.text(), "void" | "None")
                || self.at_p(Punct::LParen) && self.peek_at(1).kind == K::P(Punct::RParen);
            if style == Style::Arrow {
                self.ty_atom()?
            } else {
                self.ty()?
            };
            head_end = self.span_from(ty).end;

            if is_nothing {
                edits.push((close.end..head_end, String::new()));
            } else {
                edits.push((close.end..ty, " : ".to_string()));
                result = Some(self.src[ty..head_end].to_string());
            }
        }

        // `where T: Show`
        if !matches!(self.kind(), K::P(Punct::LBrace | Punct::Assign | Punct::Colon)) && !self.at_line_end() {
            can_edit = false;

            while !is_end(self.kind()) && !self.at_p(Punct::LBrace) {
                self.bump();
            }
        }

        let head = with_edits(&self.src[start..head_end], start, &edits);
        let message = match style {
            Style::Before => "functions are written with `let`, not a return type in front".to_string(),
            Style::Arrow => "a function has its parameters behind its name, and no `=>`".to_string(),
            _ if is_async => "async functions are written with `let async`".to_string(),
            _ => format!("functions are written with `let`, not `{}`", &self.src[word.clone()]),
        };
        let help = if can_edit {
            format!("write `{head} =`, and indent the lines below it")
        } else {
            edits.clear();
            "write `let name (a: i32) = ...` (blocks use indentation, not `{ ... }`)".to_string()
        };

        let is_outer = (style == Style::Arrow || self.src[word.clone()] == *"function") && self.consts.is_none();

        if is_outer {
            self.consts = Some(Vec::new());
        }

        let body = if self.at_line_end() {
            // The types in the head may have edits of their own.
            let is_plain = can_edit && self.errors.len() == errors;
            let val = val_line(self.text_of(&name), &reads, &result, self.src);
            let edits = if is_plain { vec![(start..head_end, val.clone())] } else { Vec::new() };
            self.mistake(word, "a function without a body is a `val`", &format!("write `{val}`"), edits);
            Ok(Expr { kind: ExprKind::Todo, span: head_end..head_end })
        } else {
            self.foreign_body(word, &message, &help, edits, head_end)
        };
        let consts = if is_outer { self.consts.take() } else { None };
        let body = body?;

        if is_main && style == Style::Before {
            self.no_exit_code(start);
        }

        if let Some(consts) = consts {
            self.lets_of_javascript(start, consts, head_end);
        }

        let mut def = self.empty_function(self.src[name.span].to_string(), bounds, body);
        def.is_async = is_async;
        def.receiver = reads.iter().find_map(|r| r.receiver.clone());
        def.params = reads.into_iter().filter_map(|r| r.param).collect();
        def.span = self.span_from(start);
        Ok(Stmt::Fns { rec: false, fns: vec![def] })
    }

    /// JavaScript has a `const` for each name that gets no other value. Here only what is known
    /// before the program runs is one, so those of the function that starts at `start` become a
    /// `let` together with it. A `let` whose name gets another value becomes a `let mut`.
    fn lets_of_javascript(&mut self, start: usize, consts: Vec<Span>, head_end: usize) {
        let end = self.toks[self.pos - 1].span.end;
        let body = self.toks.iter().filter(|t| head_end <= t.span.start && t.span.end <= end);
        let names: Vec<_> = body.filter(|t| t.kind == K::Ident).map(|t| t.span.clone()).collect();
        let before = |at: &Span| self.src[..at.start].trim_end();
        // The one of `for (let i = 0; …)` belongs to the loop.
        let is_let = |at: &Span| {
            let word = before(at).strip_suffix("let").filter(|_| before(at).len() < at.start);
            word.is_some_and(|line| !line.trim_end().ends_with('('))
        };
        let is_changed = |of: &Span| {
            names.iter().any(|at| {
                self.src[at.clone()] == self.src[of.clone()]
                    && !is_let(at)
                    && !before(at).ends_with('.')
                    && gets_value(self.src[at.end..].trim_start())
            })
        };
        let mutable: Vec<_> = names.iter().filter(|at| is_let(at) && is_changed(at)).map(|at| at.start).collect();

        if let Some(head) = self.edits_of_head(start) {
            head.extend(consts.into_iter().map(|word| (word, "let".to_string())));
            head.extend(mutable.into_iter().map(|at| (at..at, "mut ".to_string())));
            head.sort_by_key(|(at, _)| at.start);
            head.dedup();
        }
    }

    /// What makes a `let` of the function that starts at `start`, if that is known.
    fn edits_of_head(&mut self, start: usize) -> Option<&mut Vec<(Span, String)>> {
        let edits = self.errors.iter_mut().rev().map(|e| &mut e.edits);
        edits.into_iter().find(|edits| edits.first().is_some_and(|(at, _)| at.start == start))
    }

    /// The `return 0;` at the end of the `main` of C, which was just read.
    fn no_exit_code(&mut self, start: usize) {
        let mut last = self.toks[..self.pos]
            .iter()
            .rev()
            .filter(|t| t.token.is_some() && !matches!(t.kind, K::P(Punct::RBrace | Punct::Semicolon)));
        let (Some(code), Some(word)) = (last.next(), last.next()) else { return };

        if word.kind == K::Kw(Keyword::Return) && self.text_of(code) == "0" {
            let range = word.span.start..code.span.end;
            let rest = &self.src[range.end..];
            let end = range.end + if rest.trim_start().starts_with(';') { rest.find(';').unwrap_or(0) + 1 } else { 0 };
            let line = self.src[..range.start].trim_end().len()..end;
            let help = "leave it out: a program that comes to its end gives a 0 to the shell";
            self.mistake(range, "`main` gives no number", help, vec![(line.clone(), String::new())]);

            // Once the head is a `let`, nothing says any more that it was a `main` of C.
            if let Some(head) = self.edits_of_head(start) {
                head.push((line, String::new()));
                head.sort_by_key(|(at, _)| (at.start, at.end));
            }
        }
    }

    /// What stands behind the head: `{ … }`, a `:` with a block, or nothing.
    fn foreign_body(
        &mut self,
        word: Span,
        message: &str,
        help: &str,
        mut edits: Vec<(Span, String)>,
        head_end: usize,
    ) -> PResult<Expr> {
        if self.at_p(Punct::LBrace) {
            return self.block_without_braces(word, "=", message, help, edits);
        }

        if self.at_p(Punct::Colon) {
            let colon = self.bump().span;

            if !edits.is_empty() {
                edits.push((head_end..colon.end, " =".to_string()));
            }
        } else if self.at_p(Punct::Assign) {
            let start = self.bump().span.start;

            // `=>`
            if self.at_p(Punct::Gt) && self.peek().touches {
                let end = self.bump().span.end;

                if self.at_p(Punct::LBrace) {
                    edits.push((head_end..end, String::new()));
                    return self.block_without_braces(word, "=", message, help, edits);
                }

                if !edits.is_empty() {
                    edits.push((start..end, "=".to_string()));
                }
            }
        }

        self.mistake(word, message, help, edits);

        if self.at_line_end() {
            return Ok(Expr { kind: ExprKind::Todo, span: head_end..head_end });
        }

        self.expr_or_block()
    }

    /// Is this the `func(n int) int { … }` of Go or the `function (n) { … }` of JavaScript, which
    /// have no name?
    pub(super) fn at_nameless_function(&self) -> bool {
        let is_word = self.at_kw(Keyword::Function) || self.text() == "func" && !self.has_name("func");

        if !is_word || self.peek_at(1).kind != K::P(Punct::LParen) || self.keeps_tokens {
            return false;
        }

        let Some(close) = self.closing_paren(1) else { return false };
        let rest = (close + 1..close + 8).map(|n| self.peek_at(n)).take_while(|t| !t.first_on_line && !is_end(t.kind));
        rest.map(|t| t.kind).any(|kind| kind == K::P(Punct::LBrace))
    }

    #[inline(never)]
    pub(super) fn nameless_function(&mut self) -> PResult<Expr> {
        let word = self.bump().span;
        let style = if self.src[word.clone()] == *"func" { Style::Behind } else { Style::Colon };
        self.bump(); // (
        let errors = self.errors.len();
        let mut names = Vec::new();

        while !self.at_p(Punct::RParen) {
            match self.foreign_param(style) {
                Some(Read { param: Some(param), .. }) => names.push(self.src[param.pat.span.clone()].to_string()),
                _ => return Err(()),
            }

            if !self.eat_p(Punct::Comma) {
                break;
            }
        }

        if !self.at_p(Punct::RParen) {
            return self.expect_p(Punct::RParen).and(Err(()));
        }

        // The types say nothing that isn't known here.
        self.errors.truncate(errors);

        while !self.at_p(Punct::LBrace) {
            self.bump();
        }

        let names = if names.is_empty() { "()".to_string() } else { names.join(" ") };
        let end = self.toks[self.pos - 1].span.end;
        let edits = vec![(word.start..end, format!("fun {names}"))];
        let help = format!("write `fun {names} -> …`");
        self.block_without_braces(word, "->", "a function without a name is a `fun x -> …`", &help, edits)
    }

    /// One parameter, without the `,` after it.
    fn foreign_param(&mut self, style: Style) -> Option<Read> {
        let start = self.peek().span.start;
        let mut read = Read { span: start..start, edits: Vec::new(), param: None, receiver: None };
        let is_lent = self.at_p(Punct::Amp);
        let is_mut = self.peek_at(usize::from(is_lent)).kind == K::Kw(Keyword::Mut);
        let n = usize::from(is_lent) + usize::from(is_mut);

        // `self`, `&self`, `&mut self`
        if style == Style::Colon
            && self.text_of(self.peek_at(n)) == "self"
            && matches!(self.peek_at(n + 1).kind, K::P(Punct::Comma | Punct::RParen))
        {
            (0..=n).for_each(|_| drop(self.bump()));
            read.receiver = Some(match (is_lent, is_mut) {
                (true, true) => Receiver::RefMut,
                (true, false) => Receiver::Ref,
                _ => Receiver::Value,
            });
            read.span = self.span_from(start);
            return Some(read);
        }

        if style == Style::Before && !is_lent {
            return self.param_of_c(start);
        }

        // `&x: &u32`, where Rust takes the borrow off
        if is_lent && style == Style::Colon {
            self.bump();
        }

        let mutable = self.eat_kw(Keyword::Mut) && !is_lent;

        if self.kind() != K::Ident {
            return None;
        }

        let name = self.peek().clone();

        self.bump();

        // `name`, whose type may be behind the next one in Go
        if matches!(self.kind(), K::P(Punct::Comma | Punct::RParen)) {
            read.span = self.span_from(start);
            read.param = Some(self.typed(&name.span, mutable, None));
            return Some(read);
        }

        // `name?: string`
        let mark = self.peek().span.clone();
        let is_optional = self.peek_at(1).kind == K::P(Punct::Colon) && self.eat_p(Punct::Question);
        let has_colon = self.at_p(Punct::Colon);

        if has_colon != matches!(style, Style::Colon | Style::Arrow) {
            return None;
        }

        if has_colon {
            self.bump();
        } else {
            read.edits.push((name.span.end..self.peek().span.start, ": ".to_string()));
        }

        let mut ty = self.ty().ok()?;
        read.span = self.span_from(start);

        if is_optional && !matches!(ty, Type::Option(_)) {
            read.edits.extend([(mark, String::new()), (read.span.end..read.span.end, "?".to_string())]);
            ty = Type::Option(Box::new(ty));
        } else if is_optional {
            read.edits.push((mark, String::new()));
        }

        read.edits.insert(0, (start..start, "(".to_string()));
        read.edits.push((read.span.end..read.span.end, ")".to_string()));
        read.param = Some(self.typed(&name.span, mutable, Some(ty)));
        // A default value has a label here, and that changes the calls.
        matches!(self.kind(), K::P(Punct::Comma | Punct::RParen)).then_some(read)
    }

    /// `let twice (int n) = …`
    #[inline(never)]
    pub(super) fn at_param_of_c(&self) -> bool {
        let Some((_, name)) = self.type_words().filter(|_| !self.keeps_tokens) else { return false };
        let is_star = self.peek_at(name).kind == K::P(Punct::Star);
        self.peek_at(name + usize::from(is_star)).kind == K::Ident
    }

    #[inline(never)]
    pub(super) fn lone_param_of_c(&mut self, open: usize) -> PResult<Option<(Pat, Option<Type>)>> {
        let from = self.peek().span.start;

        if let Some(Read { edits, param: Some(param), .. }) = self.param_of_c(from) {
            let whole = open..self.expect_p(Punct::RParen)?.span.end;
            let new = edits.into_iter().map(|(_, new)| new).collect::<String>();
            let help = format!("write `{new}`");
            self.mistake(whole.clone(), "a type stands behind the name", &help, vec![(whole, new)]);
            return Ok(Some((param.pat, param.ty)));
        }

        while !self.at_p(Punct::RParen) && !is_end(self.kind()) {
            self.bump();
        }

        let help = "`(x: &mut i64)` changes the value of the caller, and `(xs: &[i64])` reads a list";
        self.mistake(self.span_from(open), "only `unsafe` code has pointers", help, Vec::new());
        self.expect_p(Punct::RParen)?;
        Ok(Some((Pat { kind: PatKind::Wild, span: self.span_from(open) }, Some(Type::Infer))))
    }

    /// `int n`, `const char *name`, `struct point p` and `int xs[]`
    #[inline(never)]
    fn param_of_c(&mut self, start: usize) -> Option<Read> {
        let mut read = Read { span: start..start, edits: Vec::new(), param: None, receiver: None };

        // `int main(void)`
        if self.text() == "void" && self.peek_at(1).kind == K::P(Punct::RParen) {
            read.span = self.bump().span;
            read.edits.push((read.span.clone(), String::new()));
            return Some(read);
        }

        let known = self.type_words();
        let n = known.map_or(1 + usize::from(self.at_kw(Keyword::Struct)), |(_, name)| name);
        let words: Vec<&str> = (0..n).map(|n| self.text_of(self.peek_at(n))).filter(|w| *w != "const").collect();
        let ty = match known {
            Some(_) => super::of_c::type_of_c(&words)?.to_string(),
            None if self.peek_at(n - 1).kind == K::Ident => words.last()?.to_string(),
            None => return None,
        };
        (0..n).for_each(|_| drop(self.bump()));
        let is_pointer = self.eat_p(Punct::Star);

        if self.kind() != K::Ident {
            return None;
        }

        let own = self.bump();
        let is_list = self.eat_p(Punct::LBracket);

        while is_list && !self.eat_p(Punct::RBracket) {
            if is_end(self.kind()) {
                return None;
            }

            self.bump();
        }

        let ty = match (ty.as_str(), is_pointer, is_list) {
            ("u8" | "char", true, false) | ("u8" | "char", false, true) => "&str".to_string(),
            (_, true, _) => return None,
            (ty, _, true) => format!("&[{ty}]"),
            (ty, ..) => ty.to_string(),
        };

        if !matches!(self.kind(), K::P(Punct::Comma | Punct::RParen)) {
            return None;
        }

        read.span = start..own.span.end.max(self.toks[self.pos - 1].span.end);
        read.edits.push((read.span.clone(), format!("({}: {ty})", self.text_of(&own))));
        read.param = Some(self.typed(&own.span, false, Some(Type::Infer)));
        Some(read)
    }

    fn typed(&self, name: &Span, mutable: bool, ty: Option<Type>) -> Param {
        let name_of = self.src[name.clone()].to_string();
        let pat = Pat { kind: PatKind::Bind { name: name_of, mutable }, span: name.clone() };
        Param { pat, label: None, default: None, ty }
    }

    /// `a, b int` of Go: the type of the last one is that of each.
    fn shared_types(&self, reads: &mut [Read]) {
        let mut ty: Option<(Type, String)> = None;

        for read in reads.iter_mut().rev() {
            let Some(param) = &mut read.param else { continue };

            match (&param.ty, &ty) {
                (Some(own), _) => {
                    let text = self.src[param.pat.span.end..read.span.end].trim_start().to_string();
                    ty = read.edits.iter().any(|(_, new)| new == ": ").then(|| (own.clone(), text));
                }
                (None, Some((of_next, text))) => {
                    param.ty = Some(of_next.clone());
                    read.edits.push((read.span.start..read.span.start, "(".to_string()));
                    read.edits.push((read.span.end..read.span.end, format!(": {text})")));
                }
                (None, None) => {}
            }
        }
    }

    /// `(a: T, b: U)` becomes ` (a: T) (b: U)`.
    fn param_edits(&self, reads: &[Read], range: Span, edits: &mut Vec<(Span, String)>) {
        let is_empty = reads.iter().all(|r| r.param.is_none() && r.receiver.is_none());

        if is_empty {
            edits.push((range, " ()".to_string()));
            return;
        }

        let mut last = range.start;

        for read in reads {
            edits.push((last..read.span.start, " ".to_string()));
            edits.extend(read.edits.iter().cloned());
            last = read.span.end;
        }

        edits.push((last..range.end, String::new()));
    }

    /// Up to the `,` or `)` after a parameter that can't be read.
    fn skip_param(&mut self) {
        let mut depth = 0;

        while self.kind() != K::Eof {
            match self.kind() {
                K::P(Punct::Comma | Punct::RParen) if depth == 0 => return,
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace | Punct::Lt) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                K::P(Punct::Gt) if depth > 0 => depth -= 1,
                _ => {}
            }

            self.bump();
        }
    }
}

/// `val area : &self -> f64`
fn val_line(name: &str, reads: &[Read], result: &Option<String>, src: &str) -> String {
    let types = reads.iter().filter_map(|read| match (&read.receiver, &read.param) {
        (Some(Receiver::Ref), _) => Some("&self".to_string()),
        (Some(Receiver::RefMut), _) => Some("&mut self".to_string()),
        (Some(Receiver::Value), _) => Some("self".to_string()),
        (None, Some(param)) => Some(src[param.pat.span.end..read.span.end].trim_start_matches([':', ' ']).to_string())
            .filter(|t| !t.is_empty()),
        _ => None,
    });
    let mut types: Vec<String> = types.collect();

    if types.is_empty() {
        types.push("()".to_string());
    }

    types.push(result.clone().unwrap_or_else(|| "()".to_string()));
    format!("val {name} : {}", types.join(" -> "))
}

/// `text`, which starts at `start` in the file, with the edits made.
pub(super) fn with_edits(text: &str, start: usize, edits: &[(Span, String)]) -> String {
    let (mut out, mut at) = (String::new(), start);

    for (span, new) in edits {
        out.push_str(&text[at - start..span.start - start]);
        out.push_str(new);
        at = span.end;
    }

    out + &text[at - start..]
}

/// Does this follow a name that gets another value, as ` = 1`, ` += 1` or `++`?
fn gets_value(rest: &str) -> bool {
    let is_plain = rest.starts_with('=') && !rest.starts_with("==") && !rest.starts_with("=>");
    is_plain || ["+=", "-=", "*=", "/=", "%=", "++", "--"].iter().any(|op| rest.starts_with(op))
}
