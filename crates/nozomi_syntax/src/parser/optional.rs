//! `T | null`, `name?: T` and a name that gets its value later: an Option in other languages.

use super::tokens::K;
use super::{PResult, Parser};
use crate::ast::*;
use crate::lexer::Punct;

const MESSAGE: &str = "what can be missing has a `?` after its type";

fn is_nothing(word: &str) -> bool {
    matches!(word, "null" | "undefined" | "nil" | "None")
}

impl Parser<'_> {
    /// Is there a `| null` after a type, or a `null |` before it? The variants of an `enum` have a
    /// `|` too, which starts their line.
    fn is_nothing_beside(&self, pipe: usize, word: usize) -> bool {
        let line = self.toks[..=self.pos].iter().rfind(|t| t.first_on_line);
        self.peek_at(pipe).kind == K::P(Punct::Pipe)
            && self.peek_at(word).kind == K::Ident
            && is_nothing(self.text_of(self.peek_at(word)))
            && line.is_none_or(|first| first.kind != K::P(Punct::Pipe))
            && !self.keeps_tokens
    }

    /// `null | string`
    pub(super) fn starts_with_nothing(&self) -> bool {
        self.is_nothing_beside(1, 0)
    }

    pub(super) fn ends_with_nothing(&self) -> bool {
        self.is_nothing_beside(0, 1)
    }

    /// The type without its `null`s, one of which comes first.
    #[inline(never)]
    pub(super) fn type_after_nothing(&mut self) -> PResult<Type> {
        let first = self.peek().span.start;

        while self.starts_with_nothing() {
            (0..2).for_each(|_| drop(self.bump()));
        }

        let start = self.peek().span.start;
        let errors = self.errors.len();
        let t = self.nested(|p| p.ty_atom())?;
        let end = self.span_from(start).end;
        self.optional(first..end, errors, vec![(first..start, String::new()), (end..end, "?".into())]);
        Ok(Type::Option(Box::new(t)))
    }

    /// The rest of `string | null | undefined`, whose `string` is `t` and starts at `start`.
    #[inline(never)]
    pub(super) fn type_before_nothing(&mut self, start: usize, t: Type) -> Type {
        let end = self.span_from(start).end;

        while self.ends_with_nothing() {
            (0..2).for_each(|_| drop(self.bump()));
        }

        let is_option = matches!(t, Type::Option(_));
        let all = self.span_from(start);
        let new = if is_option { "" } else { "?" };
        self.optional(all.clone(), self.errors.len(), vec![(end..all.end, new.to_string())]);
        if is_option {
            t
        } else {
            Type::Option(Box::new(t))
        }
    }

    /// Says so before the errors after the first `at`, which are about the type in it.
    fn optional(&mut self, all: Span, at: usize, edits: Vec<(Span, String)>) {
        self.mistake(all, MESSAGE, "write `String?` for a text that can be missing, which is then `None`", edits);
        self.errors[at..].rotate_right(1);
    }

    /// `let best: Item?` and `let total: number` without a value.
    #[inline(never)]
    pub(super) fn value_that_comes_later(&mut self, pat: &mut Pat, ty: &Option<Type>) -> Option<Expr> {
        let (PatKind::Bind { mutable, name }, Some(ty)) = (&mut pat.kind, ty) else { return None };

        if !self.at_line_end() && !self.at_p(Punct::Semicolon) {
            return None;
        }

        let end = self.toks[self.pos - 1].span.end;
        let written = self.src[pat.span.end..end].trim_start_matches([':', ' ']);
        let nothing = if matches!(ty, Type::Option(_)) { "None" } else { super::of_c::nothing_of(written)? };
        let mut edits = vec![(end..end, format!(" = {nothing}"))];

        if !*mutable {
            edits.insert(0, (pat.span.start..pat.span.start, "mut ".to_string()));
            *mutable = true;
        }

        let help = format!("write `let mut {name}: … = {nothing}`, and change it later");
        self.mistake(pat.span.clone(), "a name has a value from the start", &help, edits);
        Some(Expr { kind: ExprKind::Todo, span: end..end })
    }
}
