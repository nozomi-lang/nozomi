//! The parser: the one place that knows Nozomi's grammar.
//!
//! It gives two results from one reading. The compiler gets a [`File`], which
//! holds what the program means. The formatter gets a [`crate::tree::Tree`],
//! which keeps every byte: while a rule reads its tokens, [`Parser::node`]
//! notes which part of the tree they belong to.
//!
//! Nothing stops the parse. A rule that fails reports its error and returns
//! `Err`, and the statement around it skips to the end of its line.

mod braces;
mod counting;
mod expressions;
mod foreign;
mod function_types;
mod functions;
mod items;
mod literals;
mod of_c;
mod one_line;
mod optional;
mod patterns;
mod postfix;
mod printing;
mod records;
mod select;
mod statements;
mod switch;
#[cfg(test)]
mod tests;
mod tokens;
mod types;
mod uses;
mod values;

use crate::ast::*;
use crate::lexer::{Keyword, Lexed, Punct};
use crate::tree::{Builder, NodeKind, ParseError};
use tokens::{join_habits, layout, layout_lexed, Tok, FAT_ARROW, K};

pub use crate::lexer::hole_end;
pub use expressions::{as_operator, how_to_stop, is_made_up, DEFAULT_VALUE};
pub(crate) use literals::suffix_start;
pub use literals::{spec_help, split_spec};
pub use select::{EVENT, SELECT};
pub use statements::{own_line, CHANGE_IN_CLOSURE};
pub use tokens::debug_tokens;
pub use uses::{capitalised, own_of_rust, IMPORT_HELP, STANDARD_OF_PYTHON};

pub fn parse_file(source: &str) -> (File, Vec<ParseError>) {
    parse_part(source, 0)
}

/// Parse the part of `source` from `start` on. Spans are in the whole.
pub fn parse_part(source: &str, start: usize) -> (File, Vec<ParseError>) {
    let mut errors = Vec::new();
    let toks = layout(&source[start..], start, &mut errors);
    let mut p = Parser::new(source, toks, errors);
    let items = p.statements_until_end();
    p.name_structs(&items);
    join_habits(&mut p.errors);
    (File { items, ..File::default() }, p.errors)
}

/// Where the types that `source` writes have their names.
pub fn names_of_types(source: &str) -> Vec<Span> {
    let mut errors = Vec::new();
    let toks = layout(source, 0, &mut errors);
    let mut p = Parser::new(source, toks, errors);
    p.statements_until_end();
    p.type_names.sort_by_key(|name| name.start);
    p.type_names.dedup();
    p.type_names
}

/// Parse the indented statements that `source` has from `start` on.
pub fn parse_indented(source: &str, start: usize) -> (Option<Expr>, Vec<ParseError>) {
    let mut errors = Vec::new();
    let toks = layout(&source[start..], start, &mut errors);
    let mut p = Parser::new(source, toks, errors);
    p.skip_newlines();
    let block = p.block_expr().ok();
    (block, p.errors)
}

/// Parse `source` into a tree that keeps every byte, for the formatter.
pub(crate) fn build_tree(source: &str, lexed: &Lexed, builder: &mut Builder) {
    let mut errors = Vec::new();
    let toks = layout_lexed(lexed, source, 0, &mut errors);
    let mut p = Parser::new(source, toks, errors);
    p.keeps_tokens = true;
    p.statements_until_end();
    builder.open(NodeKind::File);

    for step in p.steps {
        match step {
            Step::Open(kind) => builder.open(kind),
            Step::Token(token) => builder.token(token),
            Step::Close => drop(builder.close()),
        }
    }

    builder.close();
    p.errors.into_iter().for_each(|e| builder.error(e.range, e.message));
}

/// What an error says about a word like `move` where a name belongs.
const NO_NAME: &str = "is a word of the language, so it can't be a name";

/// The syntax tree, in the order the parser meets its parts.
#[derive(Clone, Copy)]
enum Step {
    Open(NodeKind),
    Token(u32),
    Close,
}

/// How many parts of a program can be inside each other. Each one takes some
/// of the stack, here and in all that reads the program later.
const MOST_NESTED: usize = 128;
/// The same for a chain, whose start is inside all of its steps: an operator counts as one, and a
/// step as `STEP`. `rustc` takes very long for a thousand calls inside each other, and its stack is
/// full after some thousand operators.
const LONGEST: usize = 2000;
const STEP: usize = 4;

struct Parser<'s> {
    /// The whole file's text; spans index into it.
    src: &'s str,
    toks: Vec<Tok>,
    pos: usize,
    errors: Vec<ParseError>,
    steps: Vec<Step>,
    /// Inside a node whose tokens the tree keeps in one flat list.
    flat: bool,
    /// Blocks that only hold the rest of a type (see `arrow`).
    type_lines: usize,
    /// Where the last statement started: an `if` or `match` there is a
    /// statement in the tree, not an operand.
    statement_at: usize,
    /// The next `else` belongs to the `if` or `let` being parsed, not to a
    /// `try` inside it.
    else_taken: bool,
    /// Between the brackets of `xs[…]`, where a range needs no end.
    in_index: bool,
    /// Between an `if`, `while` or `in` and its block, where `x = 5` can't be a change.
    in_condition: bool,
    /// None can be put in or left out: the tree has each token, and a hole in a text is one line.
    keeps_tokens: bool,
    /// How many parts of the program are around this one.
    depth: usize,
    /// How long the chains are that the last expression has inside each other.
    length: usize,
    /// Where the names of the types read so far are.
    type_names: Vec<Span>,
    /// The structs that were written without their names.
    nameless: Vec<records::Nameless>,
    /// In a `function` of JavaScript: each `const` in it that holds more than a literal.
    consts: Option<Vec<Span>>,
}

type PResult<T> = Result<T, ()>;

fn is_layout(kind: K) -> bool {
    matches!(kind, K::Newline | K::Indent | K::Dedent)
}
fn is_upper(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_uppercase())
}

/// Parse a type written in Nozomi syntax (`Vector<T> -> (T -> U) -> Vector<U>`).
pub fn parse_type(src: &str) -> Result<Type, Vec<ParseError>> {
    let mut errors = Vec::new();
    let mut toks = layout(src, 0, &mut errors);
    toks.retain(|t| !is_layout(t.kind));
    let mut p = Parser::new(src, toks, errors);
    let t = p.ty();

    if p.kind() != K::Eof {
        let _ = p.error_here("expected the end of the type");
    }

    match t {
        Ok(t) if p.errors.is_empty() => Ok(t),
        _ => Err(p.errors),
    }
}

/// The end of a line, or of what is in brackets.
fn is_end(kind: K) -> bool {
    matches!(kind, K::Newline | K::Dedent | K::Eof | K::P(Punct::RParen | Punct::RBracket | Punct::RBrace))
}

impl<'s> Parser<'s> {
    fn new(src: &'s str, toks: Vec<Tok>, errors: Vec<ParseError>) -> Self {
        Parser {
            src,
            toks,
            pos: 0,
            errors,
            steps: Vec::new(),
            flat: false,
            type_lines: 0,
            statement_at: usize::MAX,
            else_taken: false,
            in_index: false,
            in_condition: false,
            keeps_tokens: false,
            depth: 0,
            length: 0,
            type_names: Vec::new(),
            nameless: Vec::new(),
            consts: None,
        }
    }

    /// Everything `parse` reads becomes one node of the tree.
    fn node<T>(&mut self, kind: NodeKind, parse: impl FnOnce(&mut Self) -> T) -> T {
        if self.flat {
            return parse(self);
        }

        self.steps.push(Step::Open(kind));
        let r = parse(self);
        self.steps.push(Step::Close);
        r
    }

    /// A node with nothing but tokens in it.
    fn flat_node<T>(&mut self, kind: NodeKind, parse: impl FnOnce(&mut Self) -> T) -> T {
        self.node(kind, |p| {
            let before = std::mem::replace(&mut p.flat, true);
            let r = parse(p);
            p.flat = before;
            r
        })
    }

    /// A rule that can hold itself goes through here on its way.
    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        if self.depth == MOST_NESTED {
            return self.too_deep();
        }

        self.depth += 1;
        let r = parse(self);
        self.depth -= 1;
        r
    }

    fn too_deep<T>(&mut self) -> PResult<T> {
        let help = "give a part of it a name with `let`, or make it a function";
        self.mistake(self.peek().span.clone(), "this is nested too deeply", help, Vec::new());
        Err(())
    }

    /// An expression with a length of its own. What it is a part of is at least as long.
    fn measured<T>(&mut self, parse: impl FnOnce(&mut Self) -> T) -> T {
        let before = std::mem::take(&mut self.length);
        let r = parse(self);
        self.length = self.length.max(before);
        r
    }

    /// The chain that is being read has one more step or operator.
    fn longer(&mut self, by: usize) -> PResult<()> {
        self.length += by;
        if self.length > LONGEST {
            self.too_deep()
        } else {
            Ok(())
        }
    }

    fn peek(&self) -> &Tok {
        &self.toks[self.pos]
    }
    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i]
    }
    fn kind(&self) -> K {
        self.peek().kind
    }
    fn text_of(&self, t: &Tok) -> &'s str {
        &self.src[t.span.clone()]
    }
    fn text(&self) -> &'s str {
        self.text_of(self.peek())
    }
    fn bump(&mut self) -> Tok {
        let t = self.toks[self.pos].clone();
        self.steps.extend(t.token.map(Step::Token));

        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }

        t
    }
    fn at_p(&self, p: Punct) -> bool {
        self.kind() == K::P(p) && !(p == Punct::Pipe && self.text() == "||")
    }
    /// `=>`, as in Rust.
    fn at_fat_arrow(&self) -> bool {
        let next = self.peek_at(1);
        self.at_p(Punct::Assign) && next.kind == K::P(Punct::Gt) && next.touches
    }
    fn at_kw(&self, k: Keyword) -> bool {
        self.kind() == K::Kw(k)
    }
    fn at_ident_text(&self, s: &str) -> bool {
        self.kind() == K::Ident && self.text() == s
    }
    fn eat_p(&mut self, p: Punct) -> bool {
        if self.at_p(p) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn eat_kw(&mut self, k: Keyword) -> bool {
        if self.at_kw(k) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn error(&mut self, span: Span, msg: impl Into<String>) {
        self.errors.push(ParseError::new(span, msg));
    }
    /// A mistake that the parser understands, so it can go on after it.
    fn mistake(&mut self, range: Span, message: &str, help: &str, mut edits: Vec<(Span, String)>) {
        edits.sort_by_key(|(at, _)| (at.start, at.end));
        self.errors.push(ParseError { help: Some(help.into()), edits, ..ParseError::new(range, message) });
    }
    /// Is this a word of the language that stands where only a name makes sense?
    fn at_word_as_name(&self) -> bool {
        use Keyword::*;
        let goes_on = matches!(self.kind(), K::Kw(If | When | Then | Else | With | In | And | True | False | Mut));
        matches!(self.kind(), K::Kw(_)) && !goes_on
    }
    fn starts_line(&self) -> bool {
        self.pos.checked_sub(1).is_none_or(|last| self.toks[last].token.is_none())
    }
    /// Is what comes next on another line? In a bracket no NEWLINE says so, but a `let` does.
    fn is_line_over(&self) -> bool {
        use Keyword::*;
        let starts = |k| matches!(k, Let | Struct | Enum | Impl | Trait | Use | Const | Type | For | While | Return);

        match self.kind() {
            K::Newline | K::Indent | K::Dedent | K::Eof => true,
            K::Kw(k) => self.peek().first_on_line && starts(k) && !self.starts_line(),
            _ => false,
        }
    }
    /// Where something is missing: at the next word, or right behind the last one of a line that is
    /// over. The next line has nothing to do with it.
    fn place_here(&self) -> Span {
        let last = self.toks[..self.pos].iter().rfind(|t| t.token.is_some());

        match last.filter(|_| self.is_line_over()) {
            Some(last) => last.span.end..last.span.end,
            None => self.peek().span.clone(),
        }
    }
    fn error_here(&mut self, msg: impl Into<String>) -> PResult<()> {
        let span = self.place_here();
        let msg = msg.into();

        let is_name = match msg.as_str() {
            "expected a name" | "expected a pattern" => true,
            "expected `->`" => self.at_kw(Keyword::Continue) || self.at_kw(Keyword::Then),
            _ => false,
        };

        if let (K::Kw(_), true, false) = (self.kind(), is_name, self.is_line_over()) {
            self.error(span, format!("`{}` {NO_NAME}", self.text()));
            return Err(());
        }

        let found = match self.kind() {
            K::Indent => "an indented block".to_string(),
            K::Dedent => "the end of the block".to_string(),
            K::Eof => "the end of the file".to_string(),
            _ if self.is_line_over() => "the end of the line".to_string(),
            K::Kw(Keyword::Then) => "`then`, which is reserved and can't be a name".to_string(),
            _ => format!("`{}`", self.text()),
        };

        let around = &self.toks[self.pos.saturating_sub(1)..=self.pos];

        if self.errors.iter().any(|e| e.range == span) || around.iter().any(|t| self.is_told_word(t)) {
            return Err(());
        }

        if msg == "expected the end of the line" && self.peek().first_on_line {
            self.deeper_line(span);
            return Err(());
        }

        if let Some((help, edits)) = self.sign_of_others(&msg, &span) {
            self.mistake(span, &format!("{msg}, found {found}"), &help, edits);
            return Err(());
        }

        self.error(span, format!("{msg}, found {found}"));
        Err(())
    }
    /// What to write for a `|`, a `;` or a `=` at `span` that other languages have in such a place.
    fn sign_of_others(&self, expected: &str, span: &Span) -> Option<(String, Vec<(Span, String)>)> {
        let is_end_of_line = expected == "expected the end of the line";
        let is_behind_value = is_end_of_line || matches!(expected, "expected `)`" | "expected `then`");
        let before = &self.toks[self.pos.checked_sub(1)?];

        match self.text() {
            _ if self.peek().first_on_line => None,
            // `a | b`
            "|" if is_behind_value => Some(match self.is_joined_otherwise() {
                true => {
                    let help =
                        "write `||`, with parentheses around what belongs together: `==` and `&&` come before it";
                    (help.into(), Vec::new())
                }
                false => {
                    let edits = self.single_bars().into_iter().map(|at| (at, "||".into()));
                    ("write `||`, which also joins the bits of two numbers".into(), edits.collect())
                }
            }),
            // `f(key=x)`
            "=" if expected == "expected `)`" && before.kind == K::Ident => {
                Some(("an argument with a name is `~name:value`, and the others need none".into(), Vec::new()))
            }
            ";" if is_end_of_line || expected == "expected `|` and a match arm" => {
                let line = self.src[..span.start].rfind('\n').map_or(0, |i| i + 1);
                let written = &self.src[line..span.start];
                let indent = &written[..written.len() - written.trim_start().len()];
                // Behind these, the next statement belongs further to the right.
                let is_whole = !["|", " then", "->", "fun ", "{", "("].iter().any(|sign| written.contains(sign));
                let rest = (self.pos..self.toks.len()).map(|i| (&self.toks[i], &self.toks[i + 1..]));
                let line = rest.take_while(|(t, _)| t.token.is_some() && !t.first_on_line);
                let edit = |(sign, next): (&Tok, &[Tok])| match next.first() {
                    Some(next) if next.token.is_some() && !next.first_on_line => {
                        (sign.span.start..next.span.start, format!("\n{indent}"))
                    }
                    _ => (sign.span.clone(), String::new()),
                };
                let edits = line.filter(|(t, _)| t.kind == K::P(Punct::Semicolon)).map(edit);
                let help = "each statement has a line of its own, without a `;`";
                Some((help.into(), if is_end_of_line && is_whole { edits.collect() } else { Vec::new() }))
            }
            _ => None,
        }
    }
    /// Is there an operator beside this `|` that other languages can read after it?
    fn is_joined_otherwise(&self) -> bool {
        let is_on_line = |t: &&Tok| t.token.is_some();
        let (before, after) = (&self.toks[..self.pos], &self.toks[self.pos + 1..]);
        let sides: [&mut dyn Iterator<Item = &Tok>; 2] =
            [&mut before.iter().rev().take_while(is_on_line), &mut after.iter().take_while(is_on_line)];

        for side in sides {
            let mut open = 0;

            for t in side {
                match t.kind {
                    K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => open += 1,
                    K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => open -= 1,
                    _ => {}
                }

                // One that only closes, or only opens, is around both sides.
                let is_around = match t.span.start < self.peek().span.start {
                    true => open > 0,
                    false => open < 0,
                };

                match t.kind {
                    _ if is_around => break,
                    _ if open != 0 => {}
                    K::P(Punct::Comma | Punct::Arrow) => break,
                    K::P(Punct::Assign) if !self.in_condition => break,
                    K::P(Punct::Pipe) if &self.src[t.span.clone()] == "||" => break,
                    K::P(Punct::Pipe | Punct::Dot | Punct::Bang | Punct::Colon | Punct::Tilde) => {}
                    K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => {}
                    K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => {}
                    K::P(_) | K::Kw(Keyword::And | Keyword::Try) => return true,
                    K::Kw(Keyword::True | Keyword::False) => {}
                    K::Kw(_) => break,
                    _ => {}
                }
            }
        }

        false
    }
    /// This `|` and those after it, if only names stand behind them: `||` leaves out a call there.
    fn single_bars(&self) -> Vec<Span> {
        let (mut bars, mut at) = (Vec::new(), self.pos);

        loop {
            bars.push(self.toks[at].span.clone());
            at += 1;

            while self.toks[at].kind == K::P(Punct::Bang) {
                at += 1;
            }

            if !matches!(self.toks[at].kind, K::Ident | K::Kw(Keyword::True | Keyword::False)) {
                return Vec::new();
            }

            at += 1;
            let next = &self.toks[at];

            match next.kind {
                K::P(Punct::Pipe) if &self.src[next.span.clone()] == "|" => {}
                K::P(Punct::Pipe | Punct::Comma | Punct::RParen | Punct::RBracket | Punct::RBrace) => return bars,
                K::Kw(Keyword::Then | Keyword::Else) => return bars,
                _ if next.token.is_none() => return bars,
                _ => return Vec::new(),
            }
        }
    }
    /// Is this a word like `move`, which has an error because the program uses it as a name? Then each
    /// use of the name has the same mistake.
    fn is_told_word(&self, t: &Tok) -> bool {
        if !matches!(t.kind, K::Kw(_)) || self.errors.is_empty() {
            return false;
        }

        let message = format!("`{}` {NO_NAME}", &self.src[t.span.clone()]);
        self.errors.iter().any(|e| e.message == message)
    }
    /// Does the line end here? Editors close a bracket as soon as it is opened.
    fn is_cut_off(&self) -> bool {
        is_end(self.kind())
    }
    /// What is missing at the end of a line that isn't finished is a `...` in the program, after the
    /// error. So the rest of the line stays there, and an editor knows its names and types.
    fn missing(&mut self, msg: impl Into<String>) -> PResult<Expr> {
        let (is_cut_off, span) = (self.is_cut_off(), self.place_here());

        if self.at_p(Punct::At) && self.peek().first_on_line && self.peek_at(1).kind == K::Ident {
            return self.decorator();
        }

        let error = self.error_here(msg);

        if !is_cut_off {
            error?;
        }

        Ok(Expr { kind: ExprKind::Todo, span: span.start..span.start })
    }
    /// `@derive Debug` and `@test` above something.
    fn decorator(&mut self) -> PResult<Expr> {
        let name = self.text_of(self.peek_at(1)).to_string();
        let span = self.peek().span.start..self.peek_at(1).span.end;
        let help = match name.as_str() {
            "derive" => "write it behind the name of the type: `struct Order deriving Debug`".to_string(),
            "test" | "Test" => "write `#[test]` above a function without parameters".to_string(),
            _ => "nothing wraps a function from outside: call what it should do in the function itself".to_string(),
        };
        self.mistake(span, &format!("Nozomi has no `@{name}`"), &help, vec![]);
        Err(())
    }
    fn expect_p(&mut self, p: Punct) -> PResult<Tok> {
        if self.at_p(p) {
            Ok(self.bump())
        } else if p == Punct::Arrow && self.at_fat_arrow() {
            let start = self.bump().span.start;
            let last = self.bump();
            let span = start..last.span.end;
            self.mistake(span.clone(), FAT_ARROW, "write `->`", vec![(span, "->".to_string())]);
            Ok(last)
        } else {
            self.error_here(format!("expected `{}`", p.text()))?;
            unreachable!()
        }
    }
    fn expect_kw(&mut self, k: Keyword) -> PResult<Tok> {
        if self.at_kw(k) {
            Ok(self.bump())
        } else {
            self.error_here(format!("expected `{}`", k.text()))?;
            unreachable!()
        }
    }
    /// A line that goes on with the one above it, which was over.
    fn deeper_line(&mut self, start: Span) {
        let message = "this line is indented further than the one above, so it belongs to it";
        self.mistake(start, message, "for a line of its own, begin both in the same column", Vec::new());
    }

    /// The bracket for the one that opened at `start`.
    fn close(&mut self, start: usize, p: Punct) -> PResult<()> {
        let is_over = matches!(self.kind(), K::Newline | K::Indent | K::Dedent | K::Eof);

        // Lines go on in a bracket, so this can be far below.
        if self.at_p(p) || !is_over && !self.peek().first_on_line {
            return self.expect_p(p).map(drop);
        }

        let end = self.place_here();

        // `(1 +` lacks the number first.
        if self.errors.iter().any(|e| e.range == end) {
            return Ok(());
        }

        let open = &self.src[start..start + 1];
        let line = self.src[start..].lines().next().unwrap_or_default();
        let help = match line.split_once("//") {
            Some((before, _)) if !before.contains(p.text()) => {
                "`//` starts a comment. Between two whole numbers, `/` gives a whole number".into()
            }
            _ => format!("write a `{}` where it ends", p.text()),
        };
        self.mistake(start..start + 1, &format!("nothing closes this `{open}`"), &help, Vec::new());
        // What is far below isn't a part of this.
        if is_over {
            Ok(())
        } else {
            Err(())
        }
    }

    /// The `then` or `with` between what started at `start` and its block.
    fn expect_word_before_block(&mut self, start: usize, word: Keyword) -> PResult<()> {
        if self.at_p(Punct::LBrace) {
            let span = self.peek().span.clone();
            let msg = "`match` uses `with` and indentation, not `{ ... }`";
            let help = "write `match value with` and indented `| pattern -> body` arms";
            let edits = self.parts_in_braces("with", true);
            let is_known = edits.is_some();
            self.mistake(span, msg, help, edits.unwrap_or_default());

            if is_known {
                self.bump();
                return Ok(());
            }

            self.skip_braces();
            return Err(());
        }

        let next = self.peek_at(1);

        if self.at_p(Punct::Colon) && next.first_on_line && matches!(self.text_of(next), "case" | "default") {
            self.python_match(self.span_from(start));
            return Err(());
        }

        let has_colon = self.at_p(Punct::Colon) && next.kind == K::Indent;

        if self.kind() != K::Indent && !has_colon {
            return self.expect_kw(word).map(drop);
        }

        let (range, word) = (self.span_from(start), word.text());
        let end = if has_colon { self.bump().span.end } else { range.end };
        let starter = if word == "then" { "if" } else { "match" };
        let message = format!("`{starter}` needs `{word}` at the end of its line");
        let help = format!("write `{starter} … {word}`, and the block on the lines below it");
        self.mistake(range.clone(), &message, &help, vec![(range.end..end, format!(" {word}"))]);
        Ok(())
    }
    /// `match x:` or `switch x`, with a `case` on each line below it.
    fn python_match(&mut self, place: Span) {
        let message = "a `match` has a `with`, and a `|` before each case";
        let help = "write `match x with`, and below it arms such as `| 1 -> …`, and `| _ -> …` for the rest";
        self.mistake(place, message, help, Vec::new());
    }

    fn ident(&mut self) -> PResult<String> {
        if self.kind() == K::Ident {
            Ok(self.bump_text())
        } else {
            self.error_here("expected a name")?;
            unreachable!()
        }
    }
    /// A name after `.`: any word, keywords included (`counts.with`).
    fn member_name(&mut self) -> PResult<String> {
        if matches!(self.kind(), K::Ident | K::Kw(_)) {
            Ok(self.bump_text())
        } else {
            self.error_here("expected a name after `.`")?;
            unreachable!()
        }
    }

    fn bump_text(&mut self) -> String {
        let t = self.bump();
        self.src[t.span].to_string()
    }
    fn span_from(&self, start: usize) -> Span {
        let end = self.toks[..self.pos]
            .iter()
            .rev()
            .find(|t| !matches!(t.kind, K::Newline | K::Indent | K::Dedent | K::Eof))
            .map(|t| t.span.end)
            .unwrap_or(start);
        start..end.max(start)
    }
    fn at_line_end(&self) -> bool {
        matches!(self.kind(), K::Newline | K::Dedent | K::Eof)
    }
    /// A NEWLINE followed by `tok`: the statement continues on the next
    /// line (`else` after a block, the next `| arm`, `and`).
    fn newline_then(&self, pred: impl Fn(K, &str) -> bool) -> bool {
        let mut n = 0;

        while self.peek_at(n).kind == K::Newline {
            n += 1;
        }

        let t = self.peek_at(n);
        pred(t.kind, self.text_of(t))
    }
    fn skip_newlines(&mut self) {
        while self.kind() == K::Newline {
            self.bump();
        }
    }
    /// Skip to the end of the logical line, over any nested blocks.
    fn skip_line(&mut self) {
        let mut depth = 0usize;

        loop {
            match self.kind() {
                K::Eof => return,
                K::Indent => depth += 1,
                K::Dedent => {
                    if depth == 0 {
                        return;
                    }

                    depth -= 1;

                    if depth == 0 {
                        self.bump();

                        if self.kind() == K::Newline {
                            return;
                        }

                        continue;
                    }
                }
                K::Newline if depth == 0 => return,
                _ => {}
            }

            self.bump();
        }
    }
}
