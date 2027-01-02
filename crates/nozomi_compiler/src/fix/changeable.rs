//! What to write where a name gets its value, so that the program can change it.

use super::{Applies, Edit, Fix};
use crate::ast::Span;
use crate::check::CheckError;
use crate::link::Sources;
use nozomi_syntax::lexer::{lex, Token, TokenKind};
use std::collections::{BTreeMap, BTreeSet};

/// A name that the program changes, and can't.
#[derive(Debug, Clone)]
pub struct Changed {
    /// From where it gets its value to where the function ends.
    pub of: Span,
    pub held: Held,
    /// Is its new value a borrow, as the one that it has? A `mut` is enough then too.
    pub gets_borrow: bool,
    /// For a `self`: its field that several threads can change at once, and whether that is an
    /// `Atomic` or a `Mutex`.
    pub shared: Option<(String, &'static str)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Held {
    /// It has the value itself, so that a `mut` is enough.
    Itself,
    /// The same for a parameter without a type, which the calls can give a `&mut` too.
    Inferred,
    /// The pattern or the `let` only borrows the value.
    Borrow,
    /// The value was a `&` already, before it got this name.
    StoredBorrow,
}

/// The parameter of a function that takes a value.
#[derive(Debug, Clone)]
pub struct GivenTo {
    pub function: String,
    pub param: usize,
    /// Where the function is, and the name of the parameter, if that is only read there.
    pub reads: Option<(Span, String)>,
}

/// `let size (text: String) = text.len` doesn't need a text of its own, so nobody has to copy one.
pub fn write_readers(errors: &mut [CheckError], sources: &Sources) {
    for error in errors {
        let Some((of, param)) = error.given_to.take().and_then(|g| g.reads) else { continue };

        if sources.locate(&of).0 != sources.locate(&error.span).0 {
            continue;
        }

        let Some((function, fix)) = reads(sources.whole(), of, &param) else { continue };
        let there = if param == "self" { "take `&self`" } else { "take a `&`" };

        error.help = Some(match (error.code, &param[..]) {
            ("borrow-outlives-value", "self") => {
                format!("let `{function}` {there}, or give back a copy, made with `.clone`")
            }
            ("borrow-outlives-value", _) => {
                format!("`{function}` owns `{param}` until it ends: let it {there}, or give back a copy, made with `.clone`")
            }
            (_, "self") => {
                format!("`{function}` only reads its value: let it {there}, or copy the value here with `.clone`")
            }
            _ => format!("`{function}` only reads `{param}`: let it {there}, or copy the value here with `.clone`"),
        });
        error.fix = Some(fix);
    }
}

/// The name of a function, and what lets it borrow this parameter.
fn reads(text: &str, of: Span, param: &str) -> Option<(String, Fix)> {
    // What an `impl` of a trait takes is written in the trait.
    let is_top = |l: &&str| !l.is_empty() && !l.starts_with([' ', '/', '#']);
    let line = text.get(..of.start)?.rfind('\n').map_or(0, |i| i + 1);
    let around = text[..line].lines().rev().find(is_top).filter(|_| text[line..].starts_with(' '));

    if around.is_some_and(|l| l.starts_with("trait") || l.starts_with("impl") && l.contains(" for ")) {
        return None;
    }

    let tokens = lex(text.get(line..of.end)?).tokens;
    let mut name = Name { text, start: line, tokens, at: 0, held: Held::Itself, gets_borrow: false, shared: None };
    let first = (0..name.tokens.len()).find(|&i| name.word(i) == "let")?;
    let function = name.word((first..).find(|&i| !matches!(name.word(i), "let" | "async" | "unsafe"))?);
    let end = (first..name.tokens.len()).find(|&i| name.word(i) == "=")?;
    name.at = (first + 2..end).find(|&i| name.word(i) == param)?;

    let fix = if param == "self" {
        insert(name.starts(name.at), "&")
    } else if name.word(name.at + 1) == ":" && name.word(name.at - 1) != "mut" {
        name.lent(name.at + 2, "&")
    } else {
        return None;
    };
    Some((function.to_string(), fix))
}

pub fn write(errors: &mut [CheckError], text: &str) {
    let mut names: BTreeMap<usize, Vec<usize>> = BTreeMap::new();

    for (i, error) in errors.iter().enumerate() {
        if let Some(changed) = &error.changes {
            names.entry(changed.of.start).or_default().push(i);
        }
    }

    for changes in names.into_values() {
        let Some(name) = errors[changes[0]].changes.take() else { continue };
        let changed = changes.iter().map(|&i| errors[i].span.start).collect();
        let Some((help, fix)) = Name::find(text, name).and_then(|n| n.way(&changed)) else { continue };

        for i in changes {
            errors[i].help = Some(help.clone());
            errors[i].fix = fix.clone();
        }
    }
}

struct Name<'a> {
    text: &'a str,
    start: usize,
    tokens: Vec<Token>,
    /// The token of the name itself.
    at: usize,
    held: Held,
    gets_borrow: bool,
    shared: Option<(String, &'static str)>,
}

impl<'a> Name<'a> {
    fn find(text: &'a str, Changed { of, held, gets_borrow, shared }: Changed) -> Option<Name<'a>> {
        let start = super::declaration_before(text.get(..of.start)?);
        let tokens = lex(text.get(start..of.end)?).tokens;
        let first = tokens.iter().position(|t| start + t.range.start >= of.start)?;
        let mut name = Name { text, start, tokens, at: first, held, gets_borrow, shared };
        // A method has its `self` somewhere behind its start.
        name.at = if name.word(first) == "let" || name.word(first) == "async" || name.word(first) == "unsafe" {
            (first..name.tokens.len()).find(|&i| name.word(i) == "self")?
        } else {
            first + usize::from(name.word(first) == "mut")
        };
        Some(name)
    }

    fn word(&self, i: usize) -> &'a str {
        self.tokens.get(i).map_or("", |t| &self.text[self.start + t.range.start..self.start + t.range.end])
    }

    fn starts(&self, i: usize) -> usize {
        self.start + self.tokens[i].range.start
    }

    fn way(&self, changed: &BTreeSet<usize>) -> Option<(String, Option<Fix>)> {
        let name = self.word(self.at);
        let before = self.at.checked_sub(1).map_or("", |i| self.word(i));
        let is_lost = self.is_lost(changed);

        if let Some((field, kind)) = &self.shared {
            let help = format!(
                "its `{field}` is {} `{kind}`, so several threads may have it at the same time. Make this field an \
                 `Atomic` if it is a number or a `bool`, and put it in a `Mutex` if not. A `&mut self` is only for a \
                 value that nothing shares",
                if *kind == "Atomic" { "an" } else { "a" }
            );
            return Some((help, None));
        }

        if name == "self" {
            let help = "write `&mut self`, so that the method can change it".to_string();

            return match before {
                "&" => Some((help, Some(insert(self.starts(self.at), "mut ")))),
                _ if is_lost => Some((help, Some(insert(self.starts(self.at), "&mut ")))),
                _ => Some(("give it a name that can change, as in `let mut changed = self`".into(), None)),
            };
        }

        if self.word(self.at + 1) != ":" || matches!(before, "let" | "mut" | "~") {
            return match self.held {
                Held::Itself | Held::Inferred => self.untyped(is_lost),
                Held::Borrow | Held::StoredBorrow => self.at_the_value(),
            };
        }

        let ty = self.at + 2;

        if self.word(ty) == "&" && self.word(ty + 1) != "mut" && (is_lost || !self.gets_borrow) {
            let help = format!("write `&mut` in the type of `{name}` to change what the caller has");
            return Some((help, Some(insert(self.starts(ty + 1), "mut "))));
        }

        if self.word(ty).is_empty() || self.word(ty) == "&" && self.word(ty + 1) == "mut" {
            return None;
        }

        if !is_lost {
            let applies = if self.word(ty) == "&" { Applies::Maybe } else { Applies::Machine };
            let fix = Fix::insert(applies, self.starts(self.at), "mut ");
            return Some((format!("write `mut {name}`"), fix));
        }

        let help = format!(
            "nothing uses `{name}` after this. Write `&mut` before its type to change what the caller has, \
             or `mut {name}` to change only a copy"
        );
        Some((help, Some(self.lent(ty, "&mut "))))
    }

    /// `let grow x =`, where only the calls or a trait say what `x` is.
    fn untyped(&self, is_lost: bool) -> Option<(String, Option<Fix>)> {
        let name = self.word(self.at);
        let start = (0..self.at).rev().find(|&i| matches!(self.word(i), "let" | "for" | "fun" | "|" | "="))?;
        let is_name = |i: usize| matches!(self.tokens[i].kind, TokenKind::Ident);
        let is_param = self.word(start) == "let" && is_name(start + 1) && start + 1 < self.at;
        let help = match self.held {
            Held::Inferred => "write `&mut` before the argument in the call to change what is there".to_string(),
            _ => format!(
                "nothing uses `{name}` after this: write its type, with a `&mut`, to change what the caller has"
            ),
        };
        (is_param && is_lost).then_some((help, None))
    }

    /// `let first = &all[0]`, `for page in &pages` and `if let Some n = ages.get "ann"`.
    fn at_the_value(&self) -> Option<(String, Option<Fix>)> {
        let name = self.word(self.at);
        let is_start = |&i: &usize| matches!(self.word(i), "let" | "for" | "fun" | "|");
        let start = (0..self.at).rev().find(is_start)?;
        let (from, to) = match self.word(start) {
            "let" => ((self.at..self.tokens.len()).find(|&i| self.word(i) == "=")? + 1, "then"),
            "for" => ((self.at..self.tokens.len()).find(|&i| self.word(i) == "in")? + 1, ""),
            "|" => {
                let is_around = |&i: &usize| self.word(i) == "match" && self.width(i) <= self.width(start);
                ((0..start).rev().find(is_around)? + 1, "with")
            }
            _ => return None,
        };
        let is_inside = |&i: &usize| self.tokens[i].line == self.tokens[from].line && self.word(i) != to;
        let end = (from..self.tokens.len()).take_while(is_inside).last()? + 1;

        if self.word(from) == "&" && self.held == Held::Borrow {
            let sign = self.starts(from)..self.starts(from + 1);
            let help = format!("write `&mut` where `{name}` gets its borrow");
            let is_place = self.word(from + 1) != "mut" && self.path(from + 1, end) == end;
            return is_place.then(|| (help, Fix::replace(Applies::Maybe, sign, "&mut ")));
        }

        let last = self.path(from, end);

        if self.word(start) == "for" && self.held == Held::StoredBorrow {
            return None;
        }

        if self.word(start) == "for" && last == end {
            return Some(match self.at - start {
                // `for mut page in pages` changes them already.
                2 if self.word(self.at - 1) == "mut" => return None,
                1 => {
                    let help = format!("write `for mut {name}`, which changes the items in their places");
                    (help, Some(insert(self.starts(self.at), "mut ")))
                }
                _ => ("write `&mut` before what the loop goes over".into(), Some(insert(self.starts(from), "&mut "))),
            });
        }

        let mutable = |i: usize| self.start + self.tokens[i].range.end;

        match self.word(last - 1) {
            "get" if self.word(last).starts_with('"') => Some((
                "write `.get_mut` to change the value in its place".into(),
                Some(insert(mutable(last - 1), "_mut")),
            )),
            "last" => Some((
                "write `.last_mut` to change the item in its place".into(),
                Some(insert(mutable(last - 1), "_mut")),
            )),
            _ => None,
        }
    }

    /// Where a path such as `book.pages[i].lines` ends.
    fn path(&self, from: usize, end: usize) -> usize {
        let mut depth = 0;
        let goes_on = |i: &usize| {
            let word = self.word(*i);
            let touches = *i == from || self.tokens[*i].range.start == self.tokens[*i - 1].range.end;
            depth += (word == "[") as i32;
            let is_in = depth > 0;
            depth -= (word == "]") as i32;
            is_in || touches && (word == "." || matches!(self.tokens[*i].kind, TokenKind::Ident))
        };
        (from..end).take_while(goes_on).last().map_or(from, |i| i + 1)
    }

    /// How far to the right the line of this token starts.
    fn width(&self, i: usize) -> usize {
        let line = self.text[..self.starts(i)].rfind('\n').map_or(0, |at| at + 1);
        self.text[line..].len() - self.text[line..].trim_start_matches(' ').len()
    }

    /// `&mut u32`, and `&mut (u32?)`
    fn lent(&self, ty: usize, sign: &str) -> Fix {
        let mut depth = 0;
        let ends = |i: &usize| {
            depth += matches!(self.word(*i), "(" | "[" | "{" | "<") as i32;
            depth -= matches!(self.word(*i), ")" | "]" | "}" | ">") as i32;
            depth < 0 || depth == 0 && self.word(*i) == "="
        };
        let end = (ty..self.tokens.len()).find(ends).unwrap_or(self.tokens.len());
        let mut fix = insert(self.starts(ty), sign);

        if (ty..end).any(|i| matches!(self.word(i), "?" | "->")) {
            let last = self.start + self.tokens[end - 1].range.end;
            fix.edits[0].new.push('(');
            fix.edits.push(Edit { span: last..last, new: ")".into(), from: None, after: None });
        }

        fix
    }

    /// Is the new value gone, since nothing looks at the name after it is changed? In a loop, what
    /// is before the change comes after it too.
    fn is_lost(&self, changed: &BTreeSet<usize>) -> bool {
        let name = self.word(self.at);
        let is_name = |i: &usize| self.word(*i) == name && !matches!(self.word(i.wrapping_sub(1)), ".");
        let names: Vec<usize> = (self.at + 1..self.tokens.len()).filter(is_name).collect();
        let Some(first) = names.iter().copied().find(|&i| changed.contains(&self.starts(i))) else { return false };
        let is_again = (self.at..first).any(|i| matches!(self.word(i), "for" | "while" | "fun"));

        // `n = n + 1` looks at `n` before it changes it.
        let is_own = |i: usize| {
            let of = names.iter().filter(|&&n| n < i && self.tokens[n].line == self.tokens[i].line);
            of.copied().any(|n| changed.contains(&self.starts(n)) && self.word(n + 1).ends_with('='))
        };
        let is_read = |&&i: &&usize| !changed.contains(&self.starts(i)) && !is_own(i) && (is_again || i > first);

        // `"#{n}"` is one token.
        let is_in_text = |t: &Token| {
            let words = self.text[self.start + t.range.start..self.start + t.range.end]
                .split(|c: char| !c.is_alphanumeric() && c != '_');
            matches!(t.kind, TokenKind::Literal) && words.into_iter().any(|w| w == name)
        };

        !names.iter().any(|i| is_read(&i)) && !self.tokens[self.at..].iter().any(is_in_text)
    }
}

fn insert(at: usize, new: &str) -> Fix {
    Fix { applies: Applies::Maybe, edits: vec![Edit { span: at..at, new: new.into(), from: None, after: None }] }
}
