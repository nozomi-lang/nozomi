//! The parts of a program, for colours. A program that doesn't parse has them
//! too, so this looks only at the tokens, as the grammars in `editors/` do.

use crate::diagnostics::Units;
use crate::{object, text};
use nozomi_compiler::json::Json;
use nozomi_syntax::lexer::{lex, Keyword, Lexed, Punct, Token, TokenKind};
use nozomi_syntax::parser::{hole_end, split_spec, SELECT};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Keyword,
    Type,
    Function,
    Variable,
    Number,
    String,
    Escape,
    Comment,
    Operator,
    Punctuation,
}

/// In the order of `Kind`.
const KINDS: [&str; 10] =
    ["keyword", "type", "function", "variable", "number", "string", "escape", "comment", "operator", "punctuation"];

/// Names that have a meaning of their own almost everywhere.
const WORDS: [&str; 7] = ["as", "assert", "break", "deriving", "dyn", "fail", "mod"];
const PRIMITIVES: [&str; 16] = [
    "bool", "char", "f32", "f64", "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128",
    "usize",
];
/// A text in a hole of a text in a hole, and so on. Nobody writes so many.
const MOST_HOLES: usize = 16;

pub fn tokens(source: &str) -> String {
    let mut found = Vec::new();
    code(source, 0..source.len(), 0, &mut found);
    let units = Units::of(source);
    let number = |n: usize| Json::Int(n as i64);
    let token = |(at, kind): (Range<usize>, Kind)| {
        Json::Array(vec![number(units.at(at.start)), number(units.at(at.end)), number(kind as usize)])
    };
    let kinds = KINDS.iter().map(|kind| text(kind)).collect();
    object([("kinds", Json::Array(kinds)), ("tokens", Json::Array(found.into_iter().map(token).collect()))])
}

/// Reading what a crate has needs `cargo`, so this only looks for `Rust.`.
pub fn uses_crates(source: &str) -> bool {
    let mut found = Vec::new();
    code(source, 0..source.len(), 0, &mut found);
    found.windows(2).any(|next| {
        let [(name, kind), (dot, _)] = next else { return false };
        *kind != Kind::String && &source[name.clone()] == "Rust" && &source[dot.clone()] == "."
    })
}

type Found = Vec<(Range<usize>, Kind)>;

/// Adds the tokens of `source[part]`, in order.
fn code(source: &str, part: Range<usize>, holes: usize, found: &mut Found) {
    let lexed = lex(&source[part.clone()]);
    let mut comments = lexed.trivia.iter().filter(|t| t.kind.is_comment()).peekable();
    let mut names = Names { lexed: &lexed, place: Place::Code, depth: 0 };
    let moved = |at: &Range<usize>| part.start + at.start..part.start + at.end;

    let comment = |at: &Range<usize>| {
        let length = lexed.source[at.clone()].trim_end().len();
        (moved(&(at.start..at.start + length)), Kind::Comment)
    };

    for (i, token) in lexed.tokens.iter().enumerate() {
        while let Some(before) = comments.next_if(|c| c.range.start < token.range.start) {
            found.push(comment(&before.range));
        }

        let kind = names.kind(i);

        match kind {
            Kind::String => string(source, moved(&token.range), holes, found),
            _ => found.push((moved(&token.range), kind)),
        }
    }

    found.extend(comments.map(|c| comment(&c.range)));
}

/// A text, with what is special in it.
fn string(source: &str, all: Range<usize>, holes: usize, found: &mut Found) {
    let bytes = &source.as_bytes()[..all.end];
    let mut start = all.start;
    let mut i = all.start;
    let is_plain = source[all.clone()].starts_with(['r', '\'']) && !source[all.clone()].starts_with("'\\");

    let until = |from: usize, to: usize, found: &mut Found| {
        if from < to {
            found.push((from..to, Kind::String));
        }
    };

    while i < all.end && !is_plain {
        if bytes[i] == b'\\' {
            let end = escape_end(source, i, all.end);
            until(start, i, found);
            found.push((i..end, Kind::Escape));
            (start, i) = (end, end);
        } else if bytes[i..].starts_with(b"#{") && holes < MOST_HOLES {
            let end = hole_end(bytes, i + 2);
            let (inside, spec) = split_spec(&source[i + 2..end]);
            let spec = spec.map_or(end, |_| i + 2 + inside.len());
            until(start, i, found);
            found.push((i..i + 2, Kind::Punctuation));
            code(source, i + 2..spec, holes + 1, found);
            until(spec, end, found);

            if end < all.end {
                found.push((end..end + 1, Kind::Punctuation));
            }

            i = (end + 1).min(all.end);
            start = i;
        } else {
            i += 1;
        }
    }

    until(start, all.end, found);
}

/// Where `\n` or `\u{41}` ends.
fn escape_end(source: &str, start: usize, end: usize) -> usize {
    let after = &source[start + 1..end];

    if after.starts_with("u{") {
        let is_number = |c: char| c.is_ascii_hexdigit();
        let digits = after[2..].find(|c| !is_number(c)).unwrap_or(after.len() - 2);
        return start + 3 + digits + after[2 + digits..].starts_with('}') as usize;
    }

    start + 1 + after.chars().next().map_or(0, char::len_utf8)
}

/// Where a name is that isn't in code: it can't be a call there.
#[derive(PartialEq)]
enum Place {
    Code,
    /// Between the name of a function and its `=`.
    Parameters,
    /// Between `fun` and `->`.
    Closure,
    /// Between `|` and `->`, on one line.
    Arm,
    /// The type of a `val` line.
    Signature,
    /// `#[…]`
    Attribute,
}

struct Names<'a> {
    lexed: &'a Lexed,
    place: Place,
    /// The open brackets in this place.
    depth: usize,
}

impl Names<'_> {
    fn before(&self, i: usize) -> Option<&Token> {
        self.lexed.tokens.get(i.checked_sub(1)?)
    }
    fn after(&self, i: usize) -> Option<&Token> {
        self.lexed.tokens.get(i + 1)
    }
    fn is(&self, token: Option<&Token>, kind: Punct) -> bool {
        token.is_some_and(|t| t.kind == TokenKind::Punct(kind))
    }
    fn is_first(&self, i: usize) -> bool {
        self.before(i).is_none_or(|b| self.lexed.last_line(b) < self.lexed.tokens[i].line)
    }
    fn is_last(&self, i: usize) -> bool {
        self.after(i).is_none_or(|a| a.line > self.lexed.tokens[i].line)
    }
    fn go(&mut self, place: Place) {
        (self.place, self.depth) = (place, 0);
    }

    fn kind(&mut self, i: usize) -> Kind {
        let token = &self.lexed.tokens[i];

        if matches!(self.place, Place::Arm | Place::Signature) && self.is_first(i) {
            self.go(Place::Code);
        }

        match token.kind {
            TokenKind::Lifetime => Kind::Type,
            TokenKind::Literal if token.text(&self.lexed.source).starts_with(|c: char| c.is_ascii_digit()) => {
                Kind::Number
            }
            TokenKind::Literal => Kind::String,
            TokenKind::Punct(punct) => self.punct(i, punct),
            TokenKind::Keyword(_) if self.is_member(i) => self.member(i),
            TokenKind::Keyword(keyword) => {
                match keyword {
                    Keyword::Let | Keyword::And => self.go(Place::Code),
                    Keyword::Fun => self.go(Place::Closure),
                    Keyword::Val => self.go(Place::Signature),
                    Keyword::When if self.place == Place::Arm => self.go(Place::Code),
                    _ => {}
                }

                Kind::Keyword
            }
            TokenKind::Ident => self.name(i),
        }
    }

    fn punct(&mut self, i: usize, punct: Punct) -> Kind {
        let token = &self.lexed.tokens[i];
        let touches = |other: Option<&Token>| other.is_some_and(|o| token.touches(o) || o.touches(token));
        let is_beside = |kind| {
            let sides = [self.before(i), self.after(i)];
            sides.into_iter().any(|side| self.is(side, kind) && touches(side))
        };

        match punct {
            Punct::Hash if self.is(self.after(i), Punct::LBracket) => {
                self.go(Place::Attribute);
                Kind::Punctuation
            }
            Punct::LParen | Punct::LBracket | Punct::LBrace => {
                self.depth += 1;
                Kind::Punctuation
            }
            Punct::RParen | Punct::RBracket | Punct::RBrace => {
                self.depth = self.depth.saturating_sub(1);

                if self.place == Place::Attribute && self.depth == 0 {
                    self.go(Place::Code);
                }

                Kind::Punctuation
            }
            _ if self.place == Place::Attribute => Kind::Punctuation,
            Punct::Dot if is_beside(Punct::Dot) => Kind::Operator,
            Punct::Comma | Punct::Semicolon | Punct::Colon | Punct::ColonColon | Punct::Dot | Punct::Hash => {
                Kind::Punctuation
            }
            // `Vector<u32>`, and not `a < b`.
            Punct::Lt | Punct::Gt if touches(self.before(i)) => Kind::Punctuation,
            Punct::Pipe if !is_beside(Punct::Pipe) => {
                self.go(Place::Arm);
                Kind::Operator
            }
            Punct::Assign if self.place == Place::Parameters && self.depth == 0 => {
                self.go(Place::Code);
                Kind::Operator
            }
            Punct::Arrow if matches!(self.place, Place::Closure | Place::Arm) && self.depth == 0 => {
                self.go(Place::Code);
                Kind::Operator
            }
            _ => Kind::Operator,
        }
    }

    /// `name` in `x.name`. In `0..n`, `n` isn't one.
    fn is_member(&self, i: usize) -> bool {
        let is_dot = |i: usize| self.is(self.lexed.tokens.get(i), Punct::Dot);
        i > 0 && is_dot(i - 1) && self.lexed.tokens[i].touches(&self.lexed.tokens[i - 1]) && !(i > 1 && is_dot(i - 2))
    }

    fn member(&self, i: usize) -> Kind {
        if self.has_argument(i) {
            Kind::Function
        } else {
            Kind::Variable
        }
    }

    fn name(&mut self, i: usize) -> Kind {
        let token = &self.lexed.tokens[i];
        let name = token.text(&self.lexed.source);
        let is_constant =
            name.len() > 1 && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');

        if self.place == Place::Attribute {
            return Kind::Keyword;
        }

        if name.starts_with(char::is_uppercase) {
            return if is_constant { Kind::Variable } else { Kind::Type };
        }

        if self.is_member(i) {
            return self.member(i);
        }

        if PRIMITIVES.contains(&name) {
            return Kind::Type;
        }

        if WORDS.contains(&name) || self.is_word_here(i, name) {
            return Kind::Keyword;
        }

        if self.is_defined(i) {
            self.go(Place::Parameters);
            return Kind::Function;
        }

        if self.before(i).is_some_and(|b| b.kind == TokenKind::Keyword(Keyword::Val)) {
            return Kind::Function;
        }

        let is_call = self.place == Place::Code && !self.is_argument(i) && self.has_argument(i);
        // The tag of a text: `sql"…"`.
        let is_tag = self.after(i).is_some_and(|a| a.touches(token) && a.text(&self.lexed.source).starts_with('"'));

        if is_call || is_tag {
            Kind::Function
        } else {
            Kind::Variable
        }
    }

    /// Words that are only sometimes keywords.
    fn is_word_here(&self, i: usize, name: &str) -> bool {
        match name {
            SELECT => self.is_first(i) && self.is_last(i),
            "from" => self.place == Place::Arm && self.is_last(i),
            "distinct" => self.is(self.before(i), Punct::Assign) && !self.is_last(i),
            "default" | "package" => self.after(i).is_some_and(|a| a.kind == TokenKind::Keyword(Keyword::Val)),
            _ => false,
        }
    }

    /// Is this the name of a function that starts here? `let f x =` is one, and
    /// `let x =` isn't.
    fn is_defined(&self, i: usize) -> bool {
        let words = self.lexed.tokens[..i].iter().rev();
        let start = words.map(|t| t.kind).find(|k| !matches!(k, TokenKind::Keyword(Keyword::Async | Keyword::Rec)));
        let is_named = matches!(start, Some(TokenKind::Keyword(Keyword::Let | Keyword::And)));
        let is_value = self.is_last(i)
            || [Punct::Assign, Punct::Colon, Punct::Comma].into_iter().any(|p| self.is(self.after(i), p));
        let is_renamed = self.after(i).is_some_and(|a| a.text(&self.lexed.source) == "as");
        is_named && !is_value && !is_renamed
    }

    /// `b` in `f b c`.
    fn is_argument(&self, i: usize) -> bool {
        let is_end = |b: &Token| match b.kind {
            TokenKind::Ident => !WORDS.contains(&b.text(&self.lexed.source)),
            TokenKind::Literal => true,
            TokenKind::Punct(p) => matches!(p, Punct::RParen | Punct::RBracket | Punct::RBrace),
            _ => false,
        };
        !self.is_first(i) && self.before(i).is_some_and(is_end)
    }

    /// Does an argument follow?
    fn has_argument(&self, i: usize) -> bool {
        use Keyword::*;
        let token = &self.lexed.tokens[i];
        let Some(next) = self.after(i).filter(|_| !self.is_last(i)) else { return false };
        let has_gap = !next.touches(token);
        match next.kind {
            TokenKind::Ident => has_gap && !WORDS.contains(&next.text(&self.lexed.source)),
            TokenKind::Literal => has_gap,
            TokenKind::Keyword(word) => matches!(word, Fun | Function | Move | Unsafe | True | False),
            TokenKind::Punct(Punct::LParen) => true,
            TokenKind::Punct(Punct::LBracket | Punct::LBrace | Punct::Tilde) => has_gap,
            // `&x` and `.Red`, and not `a & b`.
            TokenKind::Punct(Punct::Amp | Punct::Dot) => {
                has_gap && self.after(i + 1).is_some_and(|a| a.touches(next)) && !self.is(self.after(i + 1), Punct::Dot)
            }
            _ => false,
        }
    }
}
