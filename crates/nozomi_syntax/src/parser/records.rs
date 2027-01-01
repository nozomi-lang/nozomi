//! The types with fields of TypeScript and Go, and the lists and structs that they write.

use super::tokens::{Tok, K};
use super::{is_layout, PResult, Parser};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};

const FIELDS: &str = "a type with fields is a `struct`";
const NAMELESS: &str = "a struct needs its name before the `{`";
const A_LIST: &str = "a list is a `Vector`";

/// `{ name: "tea" }`, where only the whole file tells which struct it is.
pub(super) struct Nameless {
    brace: Span,
    fields: Vec<String>,
    /// Where the last field ends.
    end: usize,
}

impl Parser<'_> {
    /// How many tokens come before the `{` of `interface Item {`, `type Item = {` and
    /// `type Item struct {`, if there are fields in it.
    fn header_of_fields(&self) -> Option<usize> {
        let third = self.peek_at(2);
        let is_named = self.peek_at(1).kind == K::Ident && !self.peek_at(1).first_on_line;

        let n = match self.kind() {
            K::Ident if self.text() == "interface" => 2,
            K::Kw(Keyword::Type) if third.kind == K::P(Punct::Assign) || self.text_of(third) == "struct" => 3,
            _ => return None,
        };

        if !is_named || self.peek_at(n).kind != K::P(Punct::LBrace) {
            return None;
        }

        // What has a `(` behind its name is a method.
        let inside = self.toks[self.pos + n + 1..].iter().filter(|t| !is_layout(t.kind));
        let first: Vec<K> = inside.take(2).map(|t| t.kind).collect();
        let is_field = matches!(first[..], [K::Ident | K::Kw(_), after] if after != K::P(Punct::LParen));
        (is_field && !self.has_methods(n) && (n == 3 || self.is_interface(n))).then_some(n)
    }

    /// `interface Point { x: 5 }` can be a call too. This one has a `;`, lines without a comma
    /// between them, or a type that only TypeScript has.
    fn is_interface(&self, n: usize) -> bool {
        let inside = &self.toks[self.pos + n + 1..];
        let len = inside.iter().take_while(|t| t.kind != K::P(Punct::RBrace)).count();
        let fields: Vec<&Tok> = inside[..len].iter().filter(|t| !is_layout(t.kind)).collect();
        let is_type = |t: &&Tok| matches!(self.text_of(t), "string" | "number" | "boolean");
        let ends_line = |two: &[&Tok]| two[1].first_on_line && two[0].kind != K::P(Punct::Comma);
        let has_semicolon = fields.iter().any(|t| t.kind == K::P(Punct::Semicolon));
        (has_semicolon || fields.iter().any(is_type) || fields.windows(2).any(ends_line)) && self.is_no_name()
    }

    /// Is there an `area(): number` in the braces that come after `n` tokens?
    fn has_methods(&self, n: usize) -> bool {
        let mut depth = 0;

        for (i, t) in self.toks.iter().enumerate().skip(self.pos + n) {
            let (next, after) = (self.toks.get(i + 1), self.toks.get(i + 2));

            match t.kind {
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                _ => {}
            }

            let is_method = next.is_some_and(|t| t.kind == K::Ident && t.first_on_line)
                && after.is_some_and(|t| t.kind == K::P(Punct::LParen));

            if depth == 0 || depth == 1 && is_method {
                return depth == 1 && is_method;
            }
        }

        false
    }

    #[inline(never)]
    pub(super) fn at_foreign_struct(&self) -> bool {
        !self.keeps_tokens && self.header_of_fields().is_some()
    }

    #[inline(never)]
    pub(super) fn foreign_struct(&mut self, start: usize) -> PResult<Stmt> {
        let n = self.header_of_fields().ok_or(())?;
        let name = self.peek_at(1).clone();
        let mut edits = vec![(self.peek().span.clone(), "struct".to_string())];
        (0..n).for_each(|_| drop(self.bump()));

        if n == 3 {
            edits.push((name.span.end..self.toks[self.pos - 1].span.end, String::new()));
        }

        let open = self.peek().span.clone();
        let is_on_line = !self.peek_at(1).first_on_line && !is_layout(self.peek_at(1).kind);
        let has_semicolons = self.toks[self.pos..]
            .iter()
            .take_while(|t| t.kind != K::P(Punct::RBrace))
            .any(|t| t.kind == K::P(Punct::Semicolon));

        let lines = if is_on_line && has_semicolons {
            self.lay_out_line("", Punct::Semicolon)
        } else {
            self.parts_in_braces("", false)
        };

        let is_known = lines.is_some();
        edits.extend(lines.into_iter().flatten());
        let range = start..open.end;
        let at = self.errors.len();
        let mut fields = Vec::new();
        let name = self.text_of(&name).to_string();

        if is_known {
            self.bump();
            self.lines(&name, "field", |p| p.foreign_field(&mut fields, &mut edits));
            self.end_of_braces(true);
        } else {
            self.skip_braces();
            edits.clear();
        }

        // `type Shape = { … } | { … }`
        if self.at_p(Punct::Pipe) {
            self.skip_line();
            self.errors.truncate(at);
            let help = format!("write `enum {name}`, and each on a line of its own below it: `| Circle {{ r: f64 }}`");
            self.mistake(range, "a type that is one of several is an `enum`", &help, Vec::new());
            return Ok(Stmt::Decl { kind: "foreign", span: self.span_from(start) });
        }

        let help = format!("write `struct {name}`, and each field on a line of its own below it: `name: String`");
        self.mistake(range, FIELDS, &help, edits);
        // It comes before what is wrong in its fields.
        self.errors[at..].rotate_right(1);

        Ok(Stmt::Struct(StructDef {
            name,
            generics: Vec::new(),
            fields,
            deriving: Vec::new(),
            attributes: Vec::new(),
            is_distinct: false,
            is_c: false,
            span: self.span_from(start),
        }))
    }

    /// `readonly name?: string` and `x, y float64`
    #[inline(never)]
    fn foreign_field(&mut self, fields: &mut Vec<(String, Type)>, edits: &mut Vec<(Span, String)>) -> PResult<()> {
        if self.text() == "readonly" && self.peek_at(1).kind == K::Ident {
            let word = self.bump().span;
            edits.push((word.start..self.peek().span.start, String::new()));
        }

        let start = self.peek().span.start;
        let mut names = vec![self.ident()?];

        while self.eat_p(Punct::Comma) {
            names.push(self.ident()?);
        }

        let end = self.span_from(start).end;
        let mark = self.peek().span.clone();
        let is_optional = self.eat_p(Punct::Question);
        let has_colon = self.eat_p(Punct::Colon);
        let from = self.peek().span.start;
        let ty = self.ty()?;
        let to = self.span_from(from).end;

        if is_optional {
            edits.push((mark, String::new()));
            edits.push((to..to, "?".to_string()));
        }

        if names.len() > 1 {
            let line = format!(": {}{}", &self.src[from..to], self.line_like(start));
            edits.push((start..to, names.join(&line) + ": " + &self.src[from..to]));
        } else if !has_colon {
            edits.push((end..from, ": ".to_string()));
        }

        let ty = if is_optional { Type::Option(Box::new(ty)) } else { ty };
        fields.extend(names.into_iter().map(|name| (name, ty.clone())));
        Ok(())
    }

    /// `{ name: "tea" }`, whose struct is found at the end.
    #[inline(never)]
    pub(super) fn nameless_struct(&mut self) -> PResult<ExprKind> {
        let brace = self.peek().span.clone();
        let help = "each struct has its name in front, as in `Point { x: 1 }`";
        self.mistake(brace.clone(), NAMELESS, help, Vec::new());
        let fields = self.struct_fields()?;
        let names = fields.iter().map(|(name, _)| name.clone()).collect();
        let end = fields.last().map_or(brace.end, |(_, value)| value.span.end);
        self.nameless.push(Nameless { brace, fields: names, end });
        Ok(ExprKind::Struct { name: vec!["_".into()], fields })
    }

    /// Gives each struct without a name the one that has the same fields, if there is only one.
    /// Those that it leaves out are `None`, where that is one of their values.
    pub(super) fn name_structs(&mut self, items: &[Stmt]) {
        for Nameless { brace, fields, end } in std::mem::take(&mut self.nameless) {
            let mut same = items.iter().filter_map(|item| match item {
                Stmt::Struct(s) => {
                    let has = |name: &String| s.fields.iter().any(|(field, _)| field == name);
                    let is_left_out = |(name, _): &&(String, Type)| !fields.contains(name);
                    let left_out: Vec<_> = s.fields.iter().filter(is_left_out).collect();
                    let is_same = fields.iter().all(has) && left_out.iter().all(|(_, t)| matches!(t, Type::Option(_)));
                    is_same.then_some((&s.name, left_out))
                }
                _ => None,
            });

            let (Some((name, left_out)), None) = (same.next(), same.next()) else { continue };
            let error = self.errors.iter_mut().find(|e| e.range == brace && e.message == NAMELESS);
            let Some(error) = error else { continue };
            error.help = Some(format!("write `{name} {{ {}: … }}`", fields.join(": …, ")));
            error.edits = vec![(brace.start..brace.start, format!("{name} "))];

            if !left_out.is_empty() {
                let none: String = left_out.iter().map(|(field, _)| format!(", {field}: None")).collect();
                error.edits.push((end..end, none));
            }
        }
    }

    /// `[]Item{ … }` of Go: a list, with a type that it doesn't need here.
    #[inline(never)]
    pub(super) fn list_of_go(&mut self) {
        let next = self.peek_at(1);

        if next.kind != K::P(Punct::RBracket) || !next.touches || !self.peek_at(2).touches || self.keeps_tokens {
            return;
        }

        let (pos, errors, steps) = (self.pos, self.errors.len(), self.steps.len());
        let is_type = self.ty().is_ok();
        let brace = self.pos;
        self.pos = pos;
        self.errors.truncate(errors);
        self.steps.truncate(steps);

        if !is_type || self.toks[brace].kind != K::P(Punct::LBrace) || !self.toks[brace].touches {
            return;
        }

        let mut depth = 0;
        let close = (brace..self.toks.len()).find(|&i| {
            match self.toks[i].kind {
                K::P(Punct::LBrace) => depth += 1,
                K::P(Punct::RBrace) => depth -= 1,
                _ => {}
            }

            depth == 0
        });

        let Some(close) = close else { return };
        let head = self.peek().span.start..self.toks[brace].span.end;
        // `[]float64{1, 2}` has numbers with a point, and a `1` alone is none.
        let is_plain = matches!(self.text_of(self.peek_at(2)), "string" | "int" | "bool")
            || self.text_of(self.peek_at(2)).starts_with(char::is_uppercase)
            || self.toks[brace + 1].kind != K::Lit;
        let last = self.toks[close].span.clone();
        let edits = vec![(head.clone(), "[".to_string()), (last, "]".to_string())];
        let (help, edits) = match is_plain {
            true => ("write `[1, 2, 3]`", edits),
            false => ("write `[1.0, 2.0]`, or the type after a number, as in `[1u8, 2]`", Vec::new()),
        };
        self.mistake(head, "a list is written in `[ ]`, without its type", help, edits);
        self.toks[close].kind = K::P(Punct::RBracket);
        self.toks[brace].kind = K::P(Punct::LBracket);
        self.toks.drain(pos..brace);
    }

    /// `make([]int, 0)`, `make(map[string]int)` and `map[string]int{ … }`
    pub(super) fn at_made_in_go(&self) -> bool {
        let is = |n: usize, p: Punct| self.peek_at(n).kind == K::P(p) && self.peek_at(n).touches;
        let is_map = |n: usize| self.text_of(self.peek_at(n)) == "map" && is(n + 1, Punct::LBracket);

        let is_type = |n: usize| {
            self.peek_at(n).touches && matches!(self.peek_at(n).kind, K::Ident | K::P(Punct::LBracket | Punct::Star))
        };

        match self.text() {
            "make" if is(1, Punct::LParen) => {
                let close = (2..8).find(|&n| is(n, Punct::RBracket));
                (is_map(2) || is(2, Punct::LBracket) && is(3, Punct::RBracket)) && close.is_some_and(|n| is_type(n + 1))
            }
            // `map[key]` may be a table that has this name.
            "map" if is_map(0) => {
                let close = (2..6).find(|&n| is(n, Punct::RBracket));
                close.is_some_and(|n| self.peek_at(n + 1).kind == K::Ident && is(n + 2, Punct::LBrace))
            }
            _ => false,
        }
    }

    #[inline(never)]
    pub(super) fn made_in_go(&mut self) -> PResult<ExprKind> {
        let start = self.peek().span.start;
        let is_make = self.bump_text() == "make";
        let is_map = !is_make || self.text_of(self.peek_at(1)) == "map";

        let mut nothing = None;
        let from = if is_make { self.peek_at(1).span.start } else { start };

        if is_make {
            self.bump();
            let errors = self.errors.len();
            self.ty()?;
            self.errors.truncate(errors);
            let item = self.src[from..self.span_from(from).end].trim_start_matches("[]");
            nothing = if item == "int" { Some("0i64") } else { super::of_c::nothing_of(item) };
        } else {
            while !self.at_p(Punct::LBrace) {
                self.bump();
            }
        }

        let ty = own_type(&self.src[from..self.span_from(from).end]);

        // `make([]int, 0)` has nothing in it, and `make([]int, 3)` has three zeros.
        let is_empty = if !is_make {
            self.peek_at(1).kind == K::P(Punct::RBrace)
        } else {
            is_map || self.at_p(Punct::Comma) && self.text_of(self.peek_at(1)) == "0"
        };
        let (open, close) = if is_make { (Punct::LParen, Punct::RParen) } else { (Punct::LBrace, Punct::RBrace) };
        let mut depth = usize::from(is_make);
        let first = if is_make { from - 1 } else { self.peek().span.start };
        let count = self.pos + 1;

        loop {
            match self.kind() {
                K::P(p) if p == open => depth += 1,
                K::P(p) if p == close => depth -= 1,
                kind if super::is_end(kind) && kind != K::Newline => {
                    self.close(first, close)?;
                    return Err(());
                }
                _ => {}
            }

            self.bump();

            if depth == 0 {
                break;
            }
        }

        // `make([]int, n)`, and nothing after the `n`
        let count = (is_make && !is_map && self.pos == count + 2).then(|| self.text_of(&self.toks[count]));

        let new = match (is_empty, count, nothing) {
            (true, ..) => Some(if is_map { "Map.new" } else { "[]" }.to_string()),
            (false, Some(count), Some(nothing)) => Some(format!("Vector.filled {count} {nothing}")),
            _ => None,
        };
        let mut edits: Vec<_> = new.map(|new| (self.span_from(start), new)).into_iter().collect();

        if let (true, false, Some(ty), Some(name)) = (is_empty, edits.is_empty(), ty, self.new_name_of(start)) {
            edits.insert(0, (name..name, format!(": {ty}")));
        }

        let help = match (is_map, is_empty) {
            (true, true) => "write `Map.new`: what goes in says its types",
            (true, false) => "start with `Map.new`, and put each in with `ages.insert \"ana\" 31`",
            (false, true) => "write `[]`: what goes in says its type",
            (false, false) => "write `Vector.filled 3 0`, or start with `[]` and `push` each",
        };
        let message = if is_map { "a new table is a `Map.new`" } else { "a new list is written `[]`" };
        self.mistake(self.span_from(start), message, help, edits);

        Ok(if is_map {
            let map = Expr { kind: ExprKind::Name("Map".into()), span: self.span_from(start) };
            ExprKind::Field(Box::new(map), "new".into())
        } else {
            ExprKind::Array(Vec::new())
        })
    }

    /// The `[]Item` of Go, whose `[` is at `start`. What follows the `]` is next.
    #[inline(never)]
    pub(super) fn type_of_go_list(&mut self, start: usize) -> PResult<Type> {
        let brackets = start..self.bump().span.end;
        let from = self.peek().span.start;
        let at = self.errors.len();
        let inner = self.ty()?;
        let end = self.span_from(from).end;
        let help = format!("write `Vector<{}>`", &self.src[from..end]);
        let edits = vec![(brackets, "Vector<".to_string()), (end..end, ">".to_string())];
        self.mistake(start..end, A_LIST, &help, edits);
        self.errors[at..].rotate_right(1);
        Ok(Type::Path { segments: vec!["Vector".into()], args: vec![inner] })
    }

    /// The `map[string]int` of Go, from what follows its `]` on.
    #[inline(never)]
    pub(super) fn type_of_go_map(&mut self, start: usize, key: Type, close: Span) -> PResult<Type> {
        let open = start + "map".len();
        let from = self.peek().span.start;
        let at = self.errors.len();
        let value = self.ty()?;
        let end = self.span_from(from).end;
        let help = format!("write `Map<{}, {}>`", &self.src[open + 1..close.start], &self.src[from..end]);
        let edits = vec![(start..open + 1, "Map<".to_string()), (close, ", ".into()), (end..end, ">".into())];
        self.mistake(start..end, "a table from keys to values is a `Map`", &help, edits);
        self.errors[at..].rotate_right(1);
        Ok(Type::Path { segments: vec!["Map".into()], args: vec![key, value] })
    }
}

/// `Vector<i64>` for the `[]int` of Go, and `Map<String, i64>` for its `map[string]int`.
fn own_type(ty: &str) -> Option<String> {
    let own = |name: &str| {
        let is_name = name.chars().all(|c| c.is_alphanumeric() || c == '_') && !name.is_empty();
        is_name.then(|| super::of_c::type_of_c(&[name]).unwrap_or(name).to_string())
    };

    if let Some(item) = ty.strip_prefix("[]") {
        return Some(format!("Vector<{}>", own(item)?));
    }

    let (key, value) = ty.strip_prefix("map[")?.split_once(']')?;
    Some(format!("Map<{}, {}>", own(key)?, own(value)?))
}
