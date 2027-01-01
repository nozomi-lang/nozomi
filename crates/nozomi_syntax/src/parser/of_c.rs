//! Lines of C, C++ and Go that start with a word we don't have: `#include`, `static`, `int i;`.

use super::functions::MODIFIERS;
use super::tokens::K;
use super::{is_layout, PResult, Parser, Tok};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};

/// What the headers have that `print`, texts, numbers and lists do here.
const HEADERS: &[&str] = &[
    "stdio.h",
    "stdlib.h",
    "string.h",
    "math.h",
    "stdbool.h",
    "stdint.h",
    "stddef.h",
    "limits.h",
    "ctype.h",
    "assert.h",
    "iostream",
    "string",
    "vector",
    "map",
    "unordered_map",
    "set",
    "algorithm",
    "cmath",
    "cstdio",
    "cstdlib",
    "cstring",
    "numeric",
    "optional",
    "memory",
];

const POINTER: &str = "`Vector.filled 10 0` makes a list of a length, and `&x` lends a value";

/// The type that `unsigned char` and `size_t` are.
pub(super) fn type_of_c(words: &[&str]) -> Option<&'static str> {
    let is_unsigned = words.contains(&"unsigned");
    let name = words.iter().rfind(|word| !matches!(**word, "unsigned" | "signed")).copied().unwrap_or("int");

    Some(match (name, is_unsigned) {
        ("int" | "long", false) | ("int64_t", _) => "i64",
        ("int" | "long", true) | ("uint64_t", _) => "u64",
        ("short", false) | ("int16_t", _) => "i16",
        ("short", true) | ("uint16_t", _) => "u16",
        ("char", true) | ("uint8_t", _) => "u8",
        ("int8_t", _) => "i8",
        ("int32_t", _) => "i32",
        ("uint32_t", _) => "u32",
        ("size_t", _) => "usize",
        ("float" | "double", _) => "f64",
        ("bool", _) => "bool",
        ("char", _) => "char",
        ("string", _) => "String",
        _ => return None,
    })
}

/// The types of C++ that have a type in `<…>`, and its text.
const TEMPLATES: &[&str] = &["vector", "map", "unordered_map", "optional", "string"];

/// `Vector<String>` for `std::vector<std::string>`
fn type_of_cpp(ty: &str) -> Option<String> {
    let ty = ty.trim();
    let ty = ty.strip_prefix("std::").unwrap_or(ty);
    let Some((of, inside)) = ty.split_once('<') else {
        let words: Vec<&str> = ty.split_whitespace().collect();
        let is_own = words.len() == 1 && ty.starts_with(char::is_uppercase);
        return type_of_c(&words).map(String::from).or(is_own.then(|| ty.to_string()));
    };
    let inside = inside.trim_end().strip_suffix('>')?;

    match of.trim() {
        "vector" => Some(format!("Vector<{}>", type_of_cpp(inside)?)),
        "optional" => Some(format!("{}?", type_of_cpp(inside)?)),
        "map" | "unordered_map" => {
            let (key, value) = inside.split_once(',').filter(|(key, _)| !key.contains('<'))?;
            Some(format!("Map<{}, {}>", type_of_cpp(key)?, type_of_cpp(value)?))
        }
        _ => None,
    }
}

fn is_type_of_c(word: &str) -> bool {
    matches!(word, "unsigned" | "signed") || type_of_c(&[word]).is_some()
}

/// What a name has that gets its value later.
pub(super) fn nothing_of(ty: &str) -> Option<&'static str> {
    let ty = ty.trim();

    Some(match ty {
        "f32" | "f64" | "float32" | "float64" | "float" | "double" => "0.0",
        "string" | "String" => "\"\"",
        "bool" | "boolean" => "false",
        "number" => "0",
        _ if ty.starts_with("[]") || ty.ends_with("[]") || ty.starts_with("Vector<") => "[]",
        _ if ty.starts_with("map[") || ty.starts_with("Map<") => "Map.new",
        _ => {
            let size = ty.strip_prefix("int").or(ty.strip_prefix("uint")).or(ty.strip_prefix(['i', 'u']))?;
            matches!(size, "" | "8" | "16" | "32" | "64" | "size").then_some("0")?
        }
    })
}

impl Parser<'_> {
    /// How many words are here that only say who can see a name: `pub`, `export`, `static`.
    fn needless_words(&self) -> usize {
        let mut n = 0;

        while self.peek_at(n).kind == K::Ident
            && MODIFIERS.contains(&self.text_of(self.peek_at(n)))
            && (n == 0 || !self.peek_at(n).first_on_line)
        {
            n += 1;

            // `pub(crate)`
            if self.peek_at(n).kind == K::P(Punct::LParen) && self.peek_at(n).touches {
                n += 3;
            }
        }

        n
    }

    /// `pub struct`, `export const`, `static int count`
    pub(super) fn at_needless_word(&self) -> bool {
        let n = self.needless_words();
        let next = self.peek_at(n);
        let is_item = matches!(
            next.kind,
            K::Kw(
                Keyword::Struct
                    | Keyword::Enum
                    | Keyword::Trait
                    | Keyword::Const
                    | Keyword::Type
                    | Keyword::Let
                    | Keyword::Use
                    | Keyword::Impl
            )
        );
        let is_of_others = next.kind == K::Ident
            && (matches!(self.text_of(next), "mod" | "interface" | "class" | "abstract" | "var")
                || is_type_of_c(self.text_of(next)));
        n > 0 && !next.first_on_line && (is_item || is_of_others && self.peek_at(n + 1).kind == K::Ident)
    }

    #[inline(never)]
    pub(super) fn after_needless_words(&mut self) -> PResult<Stmt> {
        let start = self.peek().span.start;
        let n = self.needless_words();
        let word = start..self.peek_at(n - 1).span.end;
        let text = self.src[word.clone()].to_string();
        (0..n).for_each(|_| drop(self.bump()));
        let help = "leave it out: other files can use everything that a file has";
        let edits = vec![(start..self.peek().span.start, String::new())];
        self.mistake(word, &format!("nothing needs `{text}` before it"), help, edits);
        self.statement()
    }

    /// Does something in this file have the word here as its name? The code in a text doesn't see the
    /// rest of the file, but nothing is declared there either.
    pub(super) fn is_own_name(&self) -> bool {
        self.keeps_tokens || self.has_name(self.text())
    }

    /// `struct point p;`, a name for a struct without its values
    pub(super) fn at_struct_value(&self) -> bool {
        let is_name = |n: usize| self.peek_at(n).kind == K::Ident && !self.peek_at(n).first_on_line;
        let last = self.peek_at(3);
        is_name(1)
            && is_name(2)
            && (last.first_on_line || super::is_end(last.kind))
            && !matches!(self.text_of(self.peek_at(2)), "deriving")
    }

    #[inline(never)]
    pub(super) fn struct_value(&mut self, start: usize) -> PResult<Stmt> {
        self.bump();
        let of = self.bump_text();
        let at = self.peek().span.clone();
        let name = self.bump_text();
        let help = format!("write `let {name} = {of} {{ x: 1, y: 2 }}`, with the names of its fields");
        self.mistake(self.span_from(start), "a struct gets its values where it is made", &help, Vec::new());
        let pat = Pat { kind: PatKind::Bind { name, mutable: true }, span: at };
        let value = Expr { kind: ExprKind::Todo, span: start..start };
        Ok(Stmt::Let { pat, ty: None, value, else_: None, span: self.span_from(start) })
    }

    /// `do { … } while (x < 3);`
    pub(super) fn at_do_while(&self) -> bool {
        self.text() == "do" && self.peek_at(1).kind == K::P(Punct::LBrace) && !self.keeps_tokens
    }

    #[inline(never)]
    pub(super) fn do_while(&mut self, start: usize) -> PResult<Stmt> {
        let word = self.bump().span;
        let mut depth = 0;

        let close = (self.pos..self.toks.len()).find(|&i| {
            match self.toks[i].kind {
                K::P(Punct::LBrace) => depth += 1,
                K::P(Punct::RBrace) => depth -= 1,
                _ => {}
            }

            depth == 0
        });

        let mut edits = Vec::new();
        let message = "Nozomi has no `do { ... } while` loop";
        let help = "write `while true` and leave it with `break if ...`";
        let body = &self.toks[self.pos + 1..close.unwrap_or(self.pos + 1)];
        let first = body.iter().find(|t| t.first_on_line).map(|t| t.span.start);
        // What `continue` leaves out has no place for the question.
        let is_plain = !body.iter().any(|t| self.text_of(t) == "continue");

        if let (Some(close), Some(first), true) = (close, first, is_plain) {
            let is_last = self.toks[close].first_on_line
                && self.toks.get(close + 1).is_some_and(|t| t.kind == K::Kw(Keyword::While));
            let open = self.peek().span.end;
            let line = self.src[..first].rfind('\n').map_or(0, |at| at + 1);
            let line = self.src[line..first].to_string();
            let end = self.toks[close].span.start;

            if is_last {
                self.pos = close + 2;
                let condition = self.expr()?.span;
                let text = &self.src[condition.clone()];
                let text = if text.starts_with('(') { text.to_string() } else { format!("({text})") };
                edits.push((word.start..open, "while true".to_string()));
                edits.push((self.src[..end].trim_end().len()..condition.end, format!("\n{line}break if !{text}")));
            }
        }

        self.mistake(word, message, help, edits.clone());

        if edits.is_empty() {
            self.skip_foreign_block();
        }

        Ok(Stmt::Decl { kind: "foreign", span: self.span_from(start) })
    }

    /// `static NAME: &str = …` of Rust
    pub(super) fn at_static_of_rust(&self) -> bool {
        self.text() == "static" && self.peek_at(1).kind == K::Ident && self.peek_at(2).kind == K::P(Punct::Colon)
    }

    #[inline(never)]
    pub(super) fn static_of_rust(&mut self, start: usize) -> PResult<Stmt> {
        let word = self.peek().span.clone();
        let help = "write `const NAME: … = …`, which is known before the program runs";
        self.mistake(word.clone(), "Nozomi has `const`, not `static`", help, vec![(word, "const".into())]);
        self.const_item(start)
    }

    /// `var names []string`
    pub(super) fn at_var_of_go(&self) -> bool {
        let is_type = matches!(self.peek_at(2).kind, K::Ident | K::P(Punct::LBracket | Punct::Star));
        self.text() == "var"
            && !self.is_own_name()
            && self.peek_at(1).kind == K::Ident
            && is_type
            && !self.peek_at(2).first_on_line
    }

    /// `var names []string`, after the name
    pub(super) fn at_type_of_go(&self) -> bool {
        matches!(self.kind(), K::Ident | K::P(Punct::LBracket | Punct::Star)) && !self.peek().first_on_line
    }

    pub(super) fn type_of_go(&mut self) -> PResult<Type> {
        let at = self.peek().span.start;
        let before = self.toks[self.pos - 1].span.end;
        let errors = self.errors.len();
        let ty = self.ty()?;

        // It is part of the edit for the `var`.
        if let Some(var) = self.errors[..errors].last_mut() {
            var.edits.push((before..at, ": ".to_string()));
        }

        Ok(ty)
    }

    /// `pub age: u32` and `int x, y`, a field of a struct
    #[inline(never)]
    pub(super) fn field_of_others(&mut self, fields: &mut Vec<(String, Type)>) -> PResult<bool> {
        let n = self.needless_words();

        if n > 0 && self.peek_at(n).kind == K::Ident && !self.peek_at(n).first_on_line {
            let start = self.peek().span.start;
            let word = start..self.peek_at(n - 1).span.end;
            let text = self.src[word.clone()].to_string();
            (0..n).for_each(|_| drop(self.bump()));
            let edits = vec![(start..self.peek().span.start, String::new())];
            let help = "leave it out: other files can use every field";
            self.mistake(word, &format!("nothing needs `{text}` before it"), help, edits);
        }

        let Some((first, name)) = self.type_words() else { return self.field_of_go(fields) };

        if !matches!(self.peek_at(name).kind, K::Ident | K::P(Punct::Star)) {
            return Ok(false);
        }

        let words: Vec<&str> = (first..name).map(|n| self.text_of(self.peek_at(n))).collect();
        let Some(ty) = type_of_c(&words) else { return Ok(false) };
        let start = self.peek().span.start;
        (0..name).for_each(|_| drop(self.bump()));
        let mut lines = Vec::new();
        let mut is_known = true;

        loop {
            let is_pointer = self.eat_p(Punct::Star);
            let name = self.ident()?;
            let is_list = self.at_p(Punct::LBracket);

            while self.eat_p(Punct::LBracket) {
                while !self.at_p(Punct::RBracket) {
                    self.bump();
                }

                self.bump();
            }

            // The text of C is a `char *` or a `char []`.
            let is_text = ty == "char" && (is_pointer || is_list);
            is_known &= !is_pointer || is_text;

            let ty = match (is_text, is_list) {
                (true, _) => "String".to_string(),
                (false, true) => format!("Vector<{ty}>"),
                _ => ty.to_string(),
            };

            lines.push(format!("{name}: {ty}"));
            fields.push((name, Type::Infer));

            if !self.eat_p(Punct::Comma) {
                break;
            }
        }

        let all = self.span_from(start);
        let new = lines.join(&self.line_like(start));
        let help = format!("write `{}`", lines[0]);
        let edits = if is_known { vec![(all.clone(), new)] } else { Vec::new() };
        self.mistake(all, "a field has its name first", &help, edits);
        Ok(true)
    }

    /// `Name string`
    fn field_of_go(&mut self, fields: &mut Vec<(String, Type)>) -> PResult<bool> {
        let is_type = matches!(self.peek_at(1).kind, K::Ident | K::P(Punct::LBracket | Punct::Star));

        if self.kind() != K::Ident || !is_type || self.peek_at(1).first_on_line {
            return Ok(false);
        }

        let name = self.bump();
        let from = self.peek().span.start;
        let errors = self.errors.len();
        let ty = self.ty()?;
        let text = self.text_of(&name).to_string();
        let help = format!("write `{text}: {}`", &self.src[from..self.span_from(from).end]);
        let edits = vec![(name.span.end..from, ": ".to_string())];
        self.mistake(name.span, "a field has a `:` before its type", &help, edits);
        self.errors[errors..].rotate_right(1);
        fields.push((text, ty));
        Ok(true)
    }

    pub(super) fn at_typedef(&self) -> bool {
        self.text() == "typedef"
            && !self.peek_at(1).first_on_line
            && matches!(self.peek_at(1).kind, K::Ident | K::Kw(Keyword::Enum | Keyword::Struct))
            && !self.is_own_name()
    }

    /// `typedef enum { RED } color;`, whose name comes last, and `typedef int id;`
    #[inline(never)]
    pub(super) fn typedef(&mut self, start: usize) -> PResult<Stmt> {
        let word = self.bump().span;
        let mut edits = Vec::new();

        let help = if matches!(self.kind(), K::Kw(_)) {
            let kind = self.bump_text();

            // `struct point`, which only C needs
            if self.kind() == K::Ident {
                self.bump();
            }

            if self.at_p(Punct::LBrace) {
                let open = self.peek().span.start;
                self.skip_braces();
                let close = self.span_from(start).end;

                if self.kind() == K::Ident {
                    let name = self.bump_text();
                    edits.push((start..open, format!("{kind} {name} ")));
                    edits.push((close..self.span_from(start).end, String::new()));
                }
            }

            format!("write `{kind} Name`, and what is in it on the lines below")
        } else {
            let mut words = Vec::new();

            while self.kind() == K::Ident {
                words.push(self.bump_text());
            }

            if let Some((name, words)) = words.split_last() {
                let words: Vec<&str> = words.iter().map(String::as_str).collect();
                let ty = type_of_c(&words).map(String::from).unwrap_or(words.join(" "));
                edits.push((start..self.span_from(start).end, format!("type {name} = {ty}")));
            }

            "write `type Id = i64`".to_string()
        };

        self.mistake(word, "a type gets its name first", &help, edits);
        self.rest_after_typedef();
        Ok(Stmt::Decl { kind: "foreign", span: self.span_from(start) })
    }

    fn rest_after_typedef(&mut self) {
        while !self.at_line_end() && !self.at_p(Punct::Semicolon) {
            self.bump();
        }
    }

    /// The words of a type of C here, and the place of the name behind them.
    pub(super) fn type_words(&self) -> Option<(usize, usize)> {
        let first = usize::from(self.at_kw(Keyword::Const));
        let words = (first..)
            .take_while(|&n| self.peek_at(n).kind == K::Ident && is_type_of_c(self.text_of(self.peek_at(n))))
            .count();
        let is_auto = self.text_of(self.peek_at(first)) == "auto";
        let name = first + words.max(usize::from(is_auto));
        (name > first && !self.peek_at(name).first_on_line).then_some((first, name))
    }

    /// `int x = 5`, `char *name = …`, `int xs[3] = …`, and `int i;`, whose `;` no call of ours has.
    pub(super) fn at_declaration_of_c(&self) -> bool {
        let Some((_, mut n)) = self.type_words() else { return false };

        while self.peek_at(n).kind == K::P(Punct::Star) {
            n += 1;
        }

        if self.peek_at(n).kind != K::Ident || self.keeps_tokens {
            return false;
        }

        while self.peek_at(n + 1).kind == K::P(Punct::LBracket) {
            let Some(close) = (n + 2..n + 8).find(|&n| self.peek_at(n).kind == K::P(Punct::RBracket)) else {
                return false;
            };
            n = close;
        }

        let ends = |t: &Tok| t.kind == K::Eof || is_layout(t.kind) || t.first_on_line;
        let line = &self.toks[self.pos + n + 1..];
        let last = line.iter().take_while(|t| !ends(t)).last().or(Some(self.peek_at(n)));
        // A `;` at the end of a line is no token.
        let has_end = last.is_some_and(|t| self.src[t.span.end..].trim_start_matches([' ', '\t']).starts_with(';'));

        let has_value = || line.iter().take_while(|t| !ends(t)).any(|t| t.kind == K::P(Punct::Assign));

        match self.peek_at(n + 1).kind {
            K::P(Punct::Assign) => true,
            K::P(Punct::Comma) => has_end || has_value(),
            _ => ends(self.peek_at(n + 1)) && (has_end || !self.is_own_name()),
        }
    }

    #[inline(never)]
    pub(super) fn declaration_of_c(&mut self, start: usize) -> PResult<Stmt> {
        let (first, name) = self.type_words().ok_or(())?;
        let words: Vec<&str> = (first..name).map(|n| self.text_of(self.peek_at(n))).collect();
        let ty = type_of_c(&words).filter(|_| words != ["auto"]);
        let word = start..self.peek_at(name - 1).span.end;
        (0..name).for_each(|_| drop(self.bump()));
        let errors = self.errors.len();
        let mut from = start;
        let mut edits = Vec::new();
        let mut last = None;
        let mut has_pointer = false;

        loop {
            let mut stars = 0;

            while self.eat_p(Punct::Star) {
                stars += 1;
            }

            let at = self.peek().span.clone();
            let name = self.ident()?;
            let mut counts = Vec::new();

            while self.at_p(Punct::LBracket) {
                self.bump();
                let inside = self.peek().span.start;

                while !self.at_p(Punct::RBracket) {
                    self.bump();
                }

                counts.push(self.src[inside..self.bump().span.start].trim().to_string());
            }

            // The text of C is a `char *` or a `char []`.
            let is_text = ty == Some("char") && stars + counts.len() == 1;
            has_pointer |= stars > 0 && !is_text;
            let item = ty.unwrap_or("_").to_string();
            let count = if is_text { 0 } else { counts.len() };
            let whole = if is_text { "String".into() } else { (0..count).fold(item, |ty, _| format!("Vector<{ty}>")) };
            let behind = self.toks[self.pos - 1].span.end;
            let filled = |of: &str| {
                let all = counts.iter().rev().take(count);
                all.fold(of.to_string(), |of, count| {
                    format!("Vector.filled {count} {}", if of.contains(' ') { format!("({of})") } else { of })
                })
            };
            let has_value = self.eat_p(Punct::Assign);
            let value_at = self.peek().span.start;

            let value = if !has_value {
                nothing_of(&whole.replace("Vector<", "").replace('>', "")).map(filled)
            } else if self.at_p(Punct::LBrace) && count > 0 {
                let brackets = self.list_of_c();
                let is_nothing =
                    self.src[value_at..self.span_from(value_at).end].split_whitespace().collect::<String>() == "{0}";
                let is_filled = is_nothing && counts.iter().all(|count| !count.is_empty());

                if is_filled {
                    edits.push((value_at..self.span_from(value_at).end, filled("0")));
                } else {
                    edits.extend(brackets);
                }

                None
            } else {
                self.expr_or_block()?;
                None
            };

            edits.push((from..at.start, if has_value { "let ".into() } else { "let mut ".into() }));
            let ty = if ty.is_some() { format!(": {whole}") } else { String::new() };

            match value {
                Some(value) => edits.push((at.end..behind, format!("{ty} = {value}"))),
                None => edits.push((at.end..behind, ty)),
            }

            last = last.or(Some((name, at)));

            if !self.at_p(Punct::Comma) {
                break;
            }

            // The next name has a line of its own.
            from = self.bump().span.start;
            edits.push((from..from, format!("\n{:1$}", "", self.indent_at(start))));
        }

        let (name, at) = last.ok_or(())?;

        if has_pointer {
            self.mistake(word, "only `unsafe` code has pointers", POINTER, Vec::new());
        } else {
            edits.retain(|(at, new)| !at.is_empty() || !new.is_empty());
            edits.sort_by_key(|(at, _)| at.start);
            let whole = super::functions::with_edits(&self.src[self.span_from(start)], start, &edits);
            let is_short = !whole.contains(['\n', '{', ';']) && whole.len() < 60;
            let mut help = if is_short { format!("write `{whole}`") } else { format!("write `let {name} = …`") };

            // `int mode = 010;`
            let digits = whole.split_once("= 0").map_or("", |(_, rest)| rest);

            if digits.starts_with(|c: char| c.is_ascii_digit()) {
                help = "a number that starts with a 0 is octal in C, and here it isn't: `0o10` is 8".into();
                edits.clear();
            }

            self.mistake(word, "a value starts with `let`, not with its type", &help, edits);
        }

        self.errors[errors..].rotate_right(1);
        let pat = Pat { kind: PatKind::Bind { name, mutable: false }, span: at };
        let value = Expr { kind: ExprKind::Todo, span: start..start };
        Ok(Stmt::Let { pat, ty: None, value, else_: None, span: self.span_from(start) })
    }

    /// `std::vector<int> xs = …`: where its type starts, and where its name is.
    pub(super) fn at_declaration_of_cpp(&self) -> Option<(usize, usize)> {
        let first = usize::from(self.at_kw(Keyword::Const));
        let has_std =
            self.text_of(self.peek_at(first)) == "std" && self.peek_at(first + 1).kind == K::P(Punct::ColonColon);
        let word = first + if has_std { 2 } else { 0 };
        let mut n = word + 1;
        let mut depth = 0;

        if !TEMPLATES.contains(&self.text_of(self.peek_at(word))) || self.keeps_tokens {
            return None;
        }

        while depth > 0 || self.peek_at(n).kind == K::P(Punct::Lt) && n == word + 1 {
            match self.peek_at(n).kind {
                K::P(Punct::Lt) => depth += 1,
                K::P(Punct::Gt) => depth -= 1,
                K::Ident | K::P(Punct::ColonColon | Punct::Comma | Punct::Star) => {}
                _ => return None,
            }

            n += 1;
        }

        let name = self.peek_at(n);
        let is_type = has_std || n > word + 1;
        (is_type && name.kind == K::Ident && !name.first_on_line).then_some((first, n))
    }

    #[inline(never)]
    pub(super) fn declaration_of_cpp(&mut self, start: usize) -> PResult<Stmt> {
        let (first, name) = self.at_declaration_of_cpp().ok_or(())?;
        let word = self.peek_at(first).span.start..self.peek_at(name - 1).span.end;
        let ty = type_of_cpp(&self.src[word.clone()]);
        (0..name).for_each(|_| drop(self.bump()));
        let errors = self.errors.len();
        let at = self.peek().span.clone();
        let name = self.bump_text();
        let has_value = self.eat_p(Punct::Assign);
        let from = self.peek().span.start;
        let is_list = ty.as_ref().is_some_and(|ty| ty.starts_with("Vector<"));
        let is_over = !has_value && (self.at_line_end() || self.at_p(Punct::Semicolon));

        let value = if is_over {
            let nothing = ty.as_deref().and_then(|ty| if ty.ends_with('?') { Some("None") } else { nothing_of(ty) });
            nothing.map(|nothing| vec![(at.end..at.end, format!(" = {nothing}"))])
        } else if self.at_p(Punct::LBrace) {
            let brackets = self.list_of_c();
            // `xs{1, 2}`
            let equals = if has_value { vec![] } else { vec![(at.end..from, " = ".to_string())] };
            is_list.then(|| [equals, brackets].concat())
        } else if has_value {
            self.expr_or_block()?;
            Some(vec![])
        } else {
            // `xs(10, 0)`
            while !self.at_line_end() && !self.at_p(Punct::Semicolon) {
                self.bump();
            }

            None
        };

        let has_no_calls = has_value && !self.src[from..self.span_from(from).end].contains("::");
        let help = match (&ty, &value) {
            (Some(ty), Some(value)) if is_over => format!("write `let mut {name}: {ty}{}`", value[0].1),
            (Some(ty), _) => format!("write `let {name}: {ty} = …`"),
            _ => format!("write `let {name} = …`"),
        };
        let edits = match (ty, value) {
            (Some(ty), Some(mut value)) if is_over || is_list || has_no_calls => {
                let word = if is_over { "let mut " } else { "let " };
                value.insert(0, (at.end..at.end, format!(": {ty}")));
                value.insert(0, (start..at.start, word.into()));
                value
            }
            _ => Vec::new(),
        };
        self.mistake(word, "a value starts with `let`, not with its type", &help, edits);
        // The errors in its value come after it.
        self.errors[errors..].rotate_right(1);
        let pat = Pat { kind: PatKind::Bind { name, mutable: is_over }, span: at };
        let value = Expr { kind: ExprKind::Todo, span: start..start };
        Ok(Stmt::Let { pat, ty: None, value, else_: None, span: self.span_from(start) })
    }

    /// `mod shapes {` of Rust
    pub(super) fn at_block_of_rust_module(&self) -> bool {
        self.text() == "mod" && self.peek_at(1).kind == K::Ident && self.peek_at(2).kind == K::P(Punct::LBrace)
    }

    #[inline(never)]
    pub(super) fn module_of_rust(&mut self, start: usize) -> PResult<Stmt> {
        let name = self.text_of(self.peek_at(1)).to_string();
        let span = start..self.peek_at(1).span.end;
        let help = match name.as_str() {
            "test" | "tests" => "tests need no module: write each `#[test]` beside the code, without the braces".into(),
            _ => format!("put what is between the braces into the file `{name}.nz`, and write `mod {name}` here"),
        };
        self.mistake(span, "a module is a file of its own", &help, Vec::new());
        self.skip_foreign_block();
        Ok(Stmt::Decl { kind: "foreign", span: self.span_from(start) })
    }

    /// The edits that make `[[1], [2]]` of the `{{1}, {2}}` here.
    fn list_of_c(&mut self) -> Vec<(Span, String)> {
        let mut depth = 0;
        let mut edits = Vec::new();

        loop {
            let t = self.bump();

            match t.kind {
                K::P(Punct::LBrace) => (depth, _) = (depth + 1, edits.push((t.span, "[".to_string()))),
                K::P(Punct::RBrace) => (depth, _) = (depth - 1, edits.push((t.span, "]".to_string()))),
                K::Eof => return Vec::new(),
                _ => {}
            }

            if depth == 0 {
                return edits;
            }
        }
    }

    /// `#include <stdio.h>` and `#define MAX 10`, whose `#` is at `hash`. Says so if it is one.
    #[inline(never)]
    pub(super) fn line_for_the_preprocessor(&mut self, hash: Span) -> bool {
        let word = self.text_of(self.peek_at(1)).to_string();
        let end = self.src[hash.start..].find('\n').map_or(self.src.len(), |at| hash.start + at);
        let rest = self.src[self.peek_at(1).span.end.min(end)..end].trim();
        let word_at = hash.start..self.peek_at(1).span.end;

        match word.as_str() {
            "include" => {
                let header = rest.trim_matches(['<', '>', '"']);
                let line = hash.start..(end + 1).min(self.src.len());

                if HEADERS.contains(&header) {
                    let help = "leave it out: `print`, texts, lists and the methods of numbers are always there";
                    self.mistake(word_at, "Nozomi has no `#include`", help, vec![(line, String::new())]);
                } else {
                    let help = "a file next to this one is `mod shapes`, and a crate of Rust `use Crate.Name`";
                    self.mistake(word_at, "Nozomi has no `#include`", help, Vec::new());
                }
            }
            "define" => {
                let name = self.peek_at(2).clone();
                let has_params = self.peek_at(3).kind == K::P(Punct::LParen) && self.peek_at(3).touches;
                let value = self.src[name.span.end.min(end)..end].split("//").next().unwrap_or("").trim();

                if name.kind != K::Ident || has_params || value.is_empty() {
                    let help = "a value is a `const MAX = 10`, and a macro with parameters a function";
                    self.mistake(word_at, "Nozomi has no `#define`", help, Vec::new());
                } else {
                    let name = self.text_of(&name);
                    let new = format!("const {name} = ");
                    let to = end - self.src[..end].rfind(value).map_or(0, |at| end - at);
                    self.mistake(
                        word_at,
                        "Nozomi has no `#define`",
                        &format!("write `const {name} = {value}`"),
                        vec![(hash.start..to, new)],
                    );
                }
            }
            "ifdef" | "ifndef" | "endif" | "undef" | "pragma" | "elif" | "error" => {
                let help = "leave it out: each file is read once, and `#[cfg(…)]` isn't needed";
                self.mistake(word_at, "nothing goes over the text before Nozomi reads it", help, Vec::new());
            }
            _ => return false,
        }

        true
    }
}
