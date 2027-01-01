//! Types: `&T`, `[T]`, `Vector<T>`, `A -> B`, `T?`.

use super::tokens::K;
use super::{is_end, PResult, Parser, MOST_NESTED};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};
use crate::tree::NodeKind;

impl Parser<'_> {
    pub(super) fn ty(&mut self) -> PResult<Type> {
        let first = self.ty_atom()?;

        if self.at_p(Punct::Arrow) {
            let mut params = vec![first];

            while self.at_p(Punct::Arrow) {
                params.push(self.node(NodeKind::TypeArrow, |p| {
                    p.bump();
                    p.ty_atom()
                })?);
            }

            let ret = params.pop().unwrap();
            return Ok(Type::Fn { params, ret: Box::new(ret) });
        }

        Ok(first)
    }

    /// A `?` is for the whole type before it, so `&T?` can be left out and
    /// `&(T?)` can't.
    pub(super) fn ty_atom(&mut self) -> PResult<Type> {
        // `async T` is what a call of an `async` function gives.
        if self.eat_kw(Keyword::Async) {
            return Ok(Type::Path { segments: vec![ASYNC.into()], args: vec![self.nested(|p| p.ty_atom())?] });
        }

        if self.starts_with_nothing() {
            return self.type_after_nothing();
        }

        let start = self.peek().span.start;
        let mut t = self.ty_whole()?;
        let first = self.pos;

        while self.at_p(Punct::Question) && self.peek().touches {
            if self.pos - first == MOST_NESTED {
                return self.too_deep();
            }

            self.node(NodeKind::TypeOptional, |p| p.bump());
            t = Type::Option(Box::new(t));
        }

        Ok(if self.ends_with_nothing() { self.type_before_nothing(start, t) } else { t })
    }

    fn ty_whole(&mut self) -> PResult<Type> {
        if self.at_function_type() {
            return self.type_of_function();
        }

        self.nested(|p| p.ty_whole_inner())
    }

    fn ty_whole_inner(&mut self) -> PResult<Type> {
        Ok(match self.kind() {
            K::P(Punct::Amp) => self.node(NodeKind::TypeRef, |p| {
                p.bump();

                p.eat_lifetime();
                let mutable = p.eat_kw(Keyword::Mut);
                Ok(Type::Ref { mutable, inner: Box::new(p.ty_whole()?) })
            })?,
            K::P(Punct::LParen) => self.node(NodeKind::TypeTuple, |p| {
                p.bump();
                let mut items = Vec::new();

                while !p.at_p(Punct::RParen) {
                    items.push(p.ty()?);

                    if !p.eat_p(Punct::Comma) {
                        break;
                    }
                }

                p.expect_p(Punct::RParen)?;
                Ok(if items.len() == 1 { items.pop().unwrap() } else { Type::Tuple(items) })
            })?,
            K::P(Punct::LBracket) => self.node(NodeKind::TypeArray, |p| {
                let start = p.bump().span.start;

                if p.at_p(Punct::RBracket) {
                    return p.type_of_go_list(start);
                }

                let elem = Box::new(p.ty()?);
                let len = if p.eat_p(Punct::Semicolon) { Some(Box::new(p.expr()?)) } else { None };
                p.expect_p(Punct::RBracket)?;
                Ok(if len.is_some() { Type::Array { elem, len } } else { Type::Slice(elem) })
            })?,
            // `*mut T`, `*const T`: raw pointers.
            K::P(Punct::Star) => self.node(NodeKind::TypePtr, |p| {
                let star = p.bump().span;
                let mutable = p.eat_kw(Keyword::Mut);

                if !mutable && !p.at_kw(Keyword::Const) {
                    let edits = vec![(star.end..star.end, "const ".to_string())];
                    let help = "write `*const`, or `*mut` to change what is there";
                    p.mistake(star, "a pointer is a `*const` or a `*mut`", help, edits);
                } else if p.at_kw(Keyword::Const) {
                    let range = p.bump().span.start..p.peek().span.start;

                    if mutable {
                        let edits = vec![(range.clone(), String::new())];
                        p.mistake(range, "a pointer is a `*const` or a `*mut`", "leave one out", edits);
                    }
                }

                Ok(Type::Ptr { mutable, inner: Box::new(p.ty_whole()?) })
            })?,
            K::Lifetime => {
                self.eat_lifetime();
                return self.ty_whole();
            }
            K::Ident if self.text() == "_" => {
                self.bump();
                Type::Infer
            }
            K::Ident if self.text() == "dyn" => {
                self.bump();
                let mut name = self.ident()?;

                while self.eat_p(Punct::Dot) {
                    name = format!("{name}.{}", self.ident()?);
                }

                Type::Dyn(name)
            }
            K::Ident => {
                let at = self.peek().span.start;
                self.type_names.push(self.peek().span.clone());
                let mut segments = vec![self.bump_text()];

                while self.at_p(Punct::Dot) && self.peek().touches && self.peek_at(1).kind == K::Ident {
                    self.bump();
                    segments.push(self.bump_text());
                }

                let mut args = Vec::new();

                if self.at_p(Punct::Lt) && self.peek().touches {
                    args = self.type_args()?;
                }

                if self.at_p(Punct::LBracket) && self.peek().touches {
                    return self.type_in_brackets(segments, at);
                }

                Type::Path { segments, args }
            }
            K::P(Punct::Hash) => {
                let help =
                    "for Rust's `#[from]`, write `from` after the type: `| Name Type from`. Any other goes above \
                            the field, if it has a name: `| Name { … }`";
                self.mistake(self.peek().span.clone(), "a type can't have an attribute", help, vec![]);
                return Err(());
            }
            _ => {
                self.error_here("expected a type")?;
                unreachable!()
            }
        })
    }

    /// `list[int]` and `number[]`.
    fn type_in_brackets(&mut self, segments: Vec<String>, start: usize) -> PResult<Type> {
        let open = self.bump().span;
        let name = Type::Path { segments, args: vec![] };

        if self.at_p(Punct::RBracket) {
            let end = self.bump().span.end;
            let new = format!("Vector<{}>", &self.src[start..open.start]);
            self.mistake(start..end, "a list is a `Vector`", &format!("write `{new}`"), vec![(start..end, new)]);
            return Ok(Type::Path { segments: vec!["Vector".into()], args: vec![name] });
        }

        let mut args = vec![self.ty()?];

        while self.eat_p(Punct::Comma) {
            args.push(self.ty()?);
        }

        let close = self.expect_p(Punct::RBracket)?.span;
        let Type::Path { segments, .. } = name else { unreachable!() };

        // `map[string]int`
        if segments == ["map"] && args.len() == 1 && self.peek().touches && !is_end(self.kind()) {
            return self.type_of_go_map(start, args.remove(0), close);
        }

        let help = format!("write `{}<{}>`", &self.src[start..open.start], &self.src[open.end..close.start]);
        let edits = vec![(open.clone(), "<".into()), (close.clone(), ">".into())];
        self.mistake(open.start..close.end, "what a type is made of stands between `<` and `>`", &help, edits);
        Ok(Type::Path { segments, args })
    }

    /// `'a` or `'a: 'b`, which Rust writes. `link` says that there are none.
    pub(super) fn eat_lifetime(&mut self) -> bool {
        if self.kind() != K::Lifetime {
            return false;
        }

        self.bump();

        while matches!(self.kind(), K::P(Punct::Colon | Punct::Plus)) && self.peek_at(1).kind == K::Lifetime {
            self.bump();
            self.bump();
        }

        true
    }

    /// The `<>` whose `<` was just read.
    pub(super) fn not_empty(&mut self) {
        if self.at_p(Punct::Gt) {
            let range = self.toks[self.pos - 1].span.start..self.peek().span.end;
            let edits = vec![(range.clone(), String::new())];
            self.mistake(range, "there is nothing between `<` and `>`", "leave them out", edits);
        }
    }

    /// `<T, U>` after a type's or a function's name.
    pub(super) fn type_args(&mut self) -> PResult<Vec<Type>> {
        self.flat_node(NodeKind::Generics, |p| {
            p.bump(); // <
            p.not_empty();
            let mut args = Vec::new();

            while !p.at_p(Punct::Gt) {
                if p.eat_lifetime() {
                } else if p.kind() == K::Lit && p.text().chars().all(|c| c.is_ascii_digit()) {
                    // The `3` of a Rust crate's `Matrix<f64, 3>`.
                    args.push(Type::Path { segments: vec![p.bump_text()], args: vec![] });
                } else {
                    args.push(p.ty()?);
                }

                if !p.eat_p(Punct::Comma) {
                    break;
                }
            }

            p.expect_p(Punct::Gt)?;
            Ok(args)
        })
    }
}
