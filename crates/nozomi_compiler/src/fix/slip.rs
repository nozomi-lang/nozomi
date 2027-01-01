//! One sign or some spaces too many or too few can break a whole file, and then the errors are
//! about what the parser made of the rest. So this tries what may be missing around the first
//! error. If the program is right with one of these edits, that is the only error. The same goes
//! for a `0` that should be a `0.0`: it can make each float after it an error.

use super::tried::{Edited, Found};
use super::{Applies, Edit, Fix};
use crate::ast::Span;
use crate::check::CheckError;
use crate::link::Sources;
use nozomi_syntax::lexer::{lex, Keyword, Punct, Token, TokenKind};
use nozomi_syntax::parser::parse_file;
use std::collections::BTreeSet;

/// So many programs are checked. It is a number and not a time, so that a program always gets
/// the same messages.
const MOST_CHECKS: usize = 30;
/// It takes longer if crates are used.
const MOST_WITH_CRATES: usize = 6;
/// And they have so many bytes together.
const MOST_BYTES: usize = 600_000;
/// A longer file would only be read for the edits, and that very often.
const LONGEST: usize = 100_000;
/// So many bytes are read for all edits: a line can have thousands of places for one.
const MOST_READ: usize = 20_000_000;
/// So many lines below an open bracket can have its end.
const MOST_LINES: usize = 12;

const OUTSIDE: &str = "only a method has a `self`";

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Missing(&'static str),
    TooMany(&'static str),
    /// A line should start with so many spaces.
    Spaces(usize),
    /// `0` among floats
    Point,
}

struct Slip {
    kind: Kind,
    /// What the error is about.
    at: Span,
    edit: (Span, String),
}

struct Line {
    start: usize,
    spaces: usize,
    /// Its first token and the one after its last.
    tokens: (usize, usize),
}

struct Text<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    lines: Vec<Line>,
}

/// The one mistake that all of these errors come from. `check` finds the errors with some files
/// edited, or nothing if nobody waits for them any more.
pub(crate) fn one_slip(
    errors: &[CheckError],
    sources: &Sources,
    check: &dyn Fn(Edited) -> Option<Found>,
) -> Option<CheckError> {
    // An `impl` without its method has the first error, if that starts too far left.
    let is_outside = |e: &&CheckError| e.message.starts_with(OUTSIDE);
    let first = errors.iter().find(is_outside).or(errors.first())?;
    let (path, text, at) = sources.locate(&first.span);
    let offset = first.span.start - at.start;

    if text.len() > LONGEST || errors.iter().any(|e| sources.locate(&e.span).0 != path) {
        return None;
    }

    let is_read = parse_file(text).1.is_empty();
    let own = Text::new(text);

    if own.lines.is_empty() {
        return None;
    }

    let mut slips = if is_read { own.slips_when_read(first, at.start) } else { own.slips(at.start) };

    if is_read && errors.iter().any(is_about_whole_number) {
        let places: Vec<Span> = errors.iter().map(|e| sources.locate(&e.span).2).collect();
        let mut points = own.points(&places);
        // In `"#{half 8}"`, only the error knows where the `8` is.
        let inside = errors.iter().zip(places).filter(|(e, at)| {
            e.message.ends_with("found a whole number") && is_number(&text[at.clone()]) && !points.contains(at)
        });
        let inside: Vec<Span> = inside.map(|(_, at)| at).collect();
        points.extend(inside);
        slips.extend(points.into_iter().map(point));
    }

    // Its own edit is enough.
    let own_edit = first.fix.as_ref().filter(|fix| fix.applies == Applies::Machine);

    if own_edit.is_some() && check(super::tried::edited(&own_edit?.edits, sources))?.errors.is_empty() {
        // But a line of its own isn't an argument of the one above it.
        slips.retain(|slip| is_read && matches!(slip.kind, Kind::Spaces(_)));
    }

    if slips.is_empty() {
        return None;
    }

    // A file with spaces before its first line would be a script, also if it has a `main`.
    let first_line = own.lines[0].start..own.lines[0].start + own.lines[0].spaces;
    slips.retain(|slip| first_line.is_empty() || slip.edit == (first_line.clone(), String::new()));

    if slips.len() * text.len() > MOST_READ {
        return None;
    }

    slips.retain(|slip| {
        let new = edited(text, &slip.edit);
        !is_needless_pair(&new, slip) && parse_file(&new).1.is_empty()
    });
    let has_crates = text.contains("use Crate.") || text.contains("use Rust.");
    let most = if has_crates { MOST_WITH_CRATES } else { MOST_CHECKS.min(MOST_BYTES / text.len().max(1)) };

    if slips.len() > most {
        return None;
    }

    let mut right: Vec<(Slip, String)> = Vec::new();
    // The first one of those that give the same program is shown.
    slips.sort_by_key(|slip| own.rank(slip));

    for slip in slips {
        let new = edited(text, &slip.edit);
        let program = without_places(&new);

        if right.iter().any(|(_, known)| *known == program) || !check(vec![(path.into(), new)])?.errors.is_empty() {
            continue;
        }

        // Two places that have nothing to do with each other.
        if right.iter().any(|(known, _)| !known.is_like(&slip)) {
            return None;
        }

        right.push((slip, program));
    }

    let (slip, _) = right.first()?;
    let (message, help) = own.words(slip, right.len() > 1);
    let span = |at: &Span| at.start + offset..at.end + offset;
    let code = if slip.kind == Kind::Point { "type-mismatch" } else { "syntax" };
    let mut error = CheckError { help, ..CheckError::new(code, &span(&slip.at), message) };

    // It names the type that is needed.
    if let Some(own) = errors
        .iter()
        .find(|e| slip.kind == Kind::Point && e.span == error.span && e.message.ends_with("found a whole number"))
    {
        (error.message, error.label) = (own.message.clone(), own.label.clone());
    }

    // The line above needs one, and this error says so.
    if matches!(slip.kind, Kind::Spaces(_)) && first.message.starts_with("expected an indented block") {
        (error.message, error.span) = (first.message.clone(), first.span.clone());
        error.help = error.help.map(|help| help.replacen("start it", "start the line below", 1));
    }

    if right.len() == 1 {
        let edit = Edit { span: span(&slip.edit.0), new: slip.edit.1.clone(), from: None, after: None };
        error.fix = Some(Fix { applies: Applies::Machine, edits: vec![edit] });
    }

    Some(error)
}

fn is_number(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit()) && text.bytes().all(|b| b.is_ascii_digit() || b == b'_')
}

/// `0.0` for `0`
fn point(at: Span) -> Slip {
    Slip { kind: Kind::Point, edit: (at.end..at.end, ".0".into()), at }
}

fn is_about_whole_number(error: &CheckError) -> bool {
    error.code == "type-mismatch" && error.message.contains("whole number")
}

fn edited(text: &str, (at, new): &(Span, String)) -> String {
    [&text[..at.start], new, &text[at.end..]].concat()
}

/// Did this edit make `((a))` of `(a))`, or `(a)()`?
fn is_needless_pair(new: &str, slip: &Slip) -> bool {
    let tokens = lex(new).tokens;
    let mut open = Vec::new();
    let mut pairs = Vec::new();

    for (i, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::Punct(Punct::LParen) => open.push(i),
            TokenKind::Punct(Punct::RParen) => pairs.extend(open.pop().map(|start| (start, i))),
            _ => {}
        }
    }

    let is_new = |i: usize| tokens[i].range.start == slip.edit.0.start;
    matches!(slip.kind, Kind::Missing("(" | ")"))
        && pairs.iter().any(|(start, end)| {
            (is_new(*start) || is_new(*end)) && (*end == start + 1 || pairs.contains(&(start + 1, end - 1)))
        })
}

/// What the parser reads, without the places in the text, which are `12..15`.
fn without_places(text: &str) -> String {
    let read = format!("{:?}", parse_file(text).0.items);
    let mut parts = read.split("..");
    let mut all = parts.next().unwrap_or_default().to_string();

    for part in parts {
        all.truncate(all.trim_end_matches(|c: char| c.is_ascii_digit()).len());
        all += part.trim_start_matches(|c: char| c.is_ascii_digit());
    }

    all
}

impl Slip {
    /// Is it the same mistake with another place for its edit?
    fn is_like(&self, other: &Slip) -> bool {
        let is_kind = match (self.kind, other.kind) {
            (Kind::Spaces(_), Kind::Spaces(_)) => true,
            (a, b) => a == b,
        };
        is_kind && self.at == other.at
    }
}

impl<'a> Text<'a> {
    fn new(text: &'a str) -> Text<'a> {
        let lexed = lex(text);
        let mut lines: Vec<Line> = Vec::new();
        let mut last = 0;

        for (i, token) in lexed.tokens.iter().enumerate() {
            match lines.last_mut() {
                Some(line) if token.line == last => line.tokens.1 = i + 1,
                _ => {
                    let start = text[..token.range.start].rfind('\n').map_or(0, |n| n + 1);
                    lines.push(Line { start, spaces: token.range.start - start, tokens: (i, i + 1) });
                }
            }

            last = token.line + token.text(text).matches('\n').count() as u32;
        }

        Text { text, lines, tokens: lexed.tokens }
    }

    fn is(&self, i: usize, punct: Punct) -> bool {
        self.tokens[i].kind == TokenKind::Punct(punct)
    }

    /// `((a + b)` has a `(` too many, and `(a + b` lacks a `)`.
    fn rank(&self, slip: &Slip) -> usize {
        let i = self.tokens.partition_point(|t| t.range.start < slip.edit.0.start);
        let is_next = |i: Option<usize>, punct| i.is_some_and(|i| i < self.tokens.len() && self.is(i, punct));

        match slip.kind {
            Kind::TooMany("(") if is_next(Some(i + 1), Punct::LParen) || is_next(i.checked_sub(1), Punct::LParen) => 0,
            Kind::TooMany(")") if is_next(Some(i + 1), Punct::RParen) || is_next(i.checked_sub(1), Punct::RParen) => 0,
            Kind::TooMany(_) => 3,
            Kind::Missing("(") if self.tokens[i].kind == TokenKind::Keyword(Keyword::Fun) => 1,
            Kind::Spaces(n)
                if self.line_at(slip.at.start).checked_sub(1).is_some_and(|i| self.lines[i].spaces == n) =>
            {
                0
            }
            _ => 2,
        }
    }

    /// The line with code that has `at`, or the one above it.
    fn line_at(&self, at: usize) -> usize {
        self.lines.iter().rposition(|line| line.start <= at).unwrap_or(0)
    }

    /// All small edits around `at`.
    fn slips(&self, at: usize) -> Vec<Slip> {
        let mut found = Vec::new();
        let line = self.line_at(at);
        let around = line.saturating_sub(1)..(line + 2).min(self.lines.len());

        for i in around.clone() {
            found.extend(self.spaces(i));
        }

        for i in around.start..(line + 1).min(self.lines.len()) {
            self.signs(self.lines[i].tokens, &mut found);
        }

        for i in around.start..line + 1 {
            self.missing_ends(i, &mut found);
        }

        // `let main ()` goes on with all lines below it.
        let mut spaces = self.lines[line].spaces;

        for above in self.lines[..around.start].iter().rev() {
            if above.spaces < spaces {
                spaces = above.spaces;
                self.missing_at_end(above.tokens, &mut found);
            }
        }

        found
    }

    /// What can be too many or missing in one line.
    fn signs(&self, (first, end): (usize, usize), found: &mut Vec<Slip>) {
        let whole = self.tokens[first].range.start..self.tokens[end - 1].range.end;
        let last_arrow = (first..end).rev().find(|i| self.is(*i, Punct::Arrow));
        let missing = |at: &Span, new: &'static str| {
            let text = if new == "(" { "(".to_string() } else { format!("{new} ") };
            Slip { kind: Kind::Missing(new), at: whole.clone(), edit: (at.start..at.start, text) }
        };

        for i in first..end {
            let at = &self.tokens[i].range;

            for (punct, text) in [(Punct::LParen, "("), (Punct::RParen, ")")] {
                if self.is(i, punct) {
                    found.push(Slip { kind: Kind::TooMany(text), at: at.clone(), edit: (at.clone(), String::new()) });
                }
            }

            found.push(missing(at, "("));

            if last_arrow.is_some_and(|arrow| i < arrow) {
                found.push(missing(at, "fun"));
            }

            if i > first && !self.is(i, Punct::Assign) && !self.is(i - 1, Punct::Assign) {
                found.push(missing(at, "="));
                found.push(missing(at, "->"));
            }
        }

        self.missing_at_end((first, end), found);
    }

    /// `let area w h` with its body below
    fn missing_at_end(&self, (first, end): (usize, usize), found: &mut Vec<Slip>) {
        let whole = self.tokens[first].range.start..self.tokens[end - 1].range.end;

        for new in ["=", "->"] {
            let edit = (whole.end..whole.end, format!(" {new}"));
            found.push(Slip { kind: Kind::Missing(new), at: whole.clone(), edit });
        }
    }

    /// The places for a `)` that a `(` in this line doesn't have.
    fn missing_ends(&self, i: usize, found: &mut Vec<Slip>) {
        let line = &self.lines[i];
        let below = self.lines[i + 1..].iter().take(MOST_LINES).take_while(|below| below.spaces > line.spaces).count();
        let end = self.lines[i + below].tokens.1;
        let mut open = Vec::new();

        for i in line.tokens.0..end {
            if open.is_empty() && i >= line.tokens.1 {
                break;
            }

            if self.is(i, Punct::LParen) {
                open.push(self.tokens[i].range.clone());
            }

            if let Some(at) = open.last().filter(|at| at.end < self.tokens[i].range.end) {
                let end = self.tokens[i].range.end;
                found.push(Slip { kind: Kind::Missing(")"), at: at.clone(), edit: (end..end, ")".into()) });
            }

            if self.is(i, Punct::RParen) {
                open.pop();
            }
        }
    }

    /// This line at the start of a line above it, or a step further than the one above it.
    fn spaces(&self, i: usize) -> Vec<Slip> {
        let line = &self.lines[i];
        let mut columns = vec![0];

        for above in &self.lines[..i] {
            columns.retain(|c| *c < above.spaces);
            columns.push(above.spaces);
        }

        let above = i.checked_sub(1).filter(|above| !self.lacks_value(*above));
        columns.extend(above.map(|above| self.lines[above].spaces + 2));
        columns.retain(|c| *c != line.spaces);
        let first = &self.tokens[line.tokens.0].range;
        let at = first.start..self.tokens[line.tokens.1 - 1].range.end;
        let has_tab = self.text[line.start..first.start].contains('\t');
        let columns = columns.into_iter().filter(|_| !has_tab);
        let edit = |spaces: usize| (line.start..first.start, " ".repeat(spaces));
        columns.map(|c| Slip { kind: Kind::Spaces(c), at: at.clone(), edit: edit(c) }).collect()
    }

    fn is_last_in_block(&self, i: usize) -> bool {
        self.lines.get(i + 1).is_none_or(|below| below.spaces < self.lines[i].spaces)
    }

    /// `let a =`: the line below isn't surely its value.
    fn lacks_value(&self, i: usize) -> bool {
        let tokens = &self.tokens[self.lines[i].tokens.0..self.lines[i].tokens.1];
        let mut words = tokens.iter().filter(|t| t.text(self.text) != "mut").map(|t| t.kind);
        words.next() == Some(TokenKind::Keyword(Keyword::Let))
            && words.next() == Some(TokenKind::Ident)
            && matches!(words.next(), Some(TokenKind::Punct(Punct::Assign | Punct::Colon)))
            && tokens.last().is_some_and(|t| t.kind == TokenKind::Punct(Punct::Assign))
    }

    /// The same for a program that the parser could read.
    fn slips_when_read(&self, error: &CheckError, at: usize) -> Vec<Slip> {
        let line = self.line_at(at);

        // A line that belongs to the one above it only because of its spaces.
        let says = |part: &str| error.message.contains(part);
        let is_elsewhere = says("top level of the file") || says("go at the top of the file") || says(OUTSIDE);
        // The value of the function, which became a part of the loop above it.
        let is_elsewhere = is_elsewhere || error.code == "unused-result" && self.is_last_in_block(line);

        if error.code == "statement-beside-main" || is_elsewhere {
            return self.spaces(line);
        }

        let mut signs = Vec::new();
        self.signs(self.lines[line].tokens, &mut signs);

        if error.message.starts_with("this `val` line") {
            signs.retain(|slip| slip.kind == Kind::Missing("->"));
            signs.extend(self.spaces(line));
            return signs;
        }

        // `total 5` for `total = 5`
        let is_no_call = ["can't be called", "takes no arguments", "`_` is not defined"];
        signs.retain(|slip| slip.kind == Kind::Missing("="));
        signs.retain(|_| is_no_call.iter().any(|part| error.message.contains(part)));
        let end = self.line_at(at + error.span.len()).min(line + MOST_LINES);
        let goes_on = |i: usize| {
            let (above, line) = (&self.lines[i - 1], &self.lines[i]);
            let first = &self.tokens[line.tokens.0];
            let is_start = matches!(first.kind, TokenKind::Ident | TokenKind::Punct(Punct::LParen))
                || matches!(first.kind, TokenKind::Keyword(Keyword::Let | Keyword::If | Keyword::For | Keyword::Match));
            line.spaces > above.spaces && is_start
        };
        let joined = (line.max(1)..(end + 2).min(self.lines.len())).filter(|i| goes_on(*i));
        signs.extend(joined.flat_map(|i| self.spaces(i)));
        signs
    }

    /// The whole numbers in the lines of these places.
    fn points(&self, places: &[Span]) -> Vec<Span> {
        let lines: BTreeSet<usize> = places.iter().map(|at| self.line_at(at.start)).collect();
        let tokens = lines.into_iter().flat_map(|i| self.lines[i].tokens.0..self.lines[i].tokens.1);
        tokens.map(|i| &self.tokens[i]).filter(|t| is_number(t.text(self.text))).map(|t| t.range.clone()).collect()
    }

    fn words(&self, slip: &Slip, has_more: bool) -> (String, Option<String>) {
        let (message, help) = match slip.kind {
            Kind::Missing(")") => ("nothing closes this `(`".into(), "write a `)` where it ends".into()),
            Kind::Missing("fun") => ("a closure starts with `fun`".into(), "write `fun x -> …`".into()),
            Kind::Missing(new) => {
                (format!("a `{new}` is missing in this line"), format!("write `{new}` where it belongs"))
            }
            Kind::TooMany("(") => ("this `(` is one too many".into(), "leave it out".into()),
            Kind::TooMany(old) => (format!("this `{old}` is one too many"), "leave it out".into()),
            Kind::Point => (
                "expected a number with a point, found a whole number".into(),
                format!("a float has a point: `{}.0`", &self.text[slip.at.clone()]),
            ),
            Kind::Spaces(_) => return self.words_of_spaces(slip, has_more),
        };
        (message, Some(help))
    }

    fn words_of_spaces(&self, slip: &Slip, has_more: bool) -> (String, Option<String>) {
        let i = self.line_at(slip.at.start);
        let spaces = |n: usize| match n {
            0 => "no space".to_string(),
            1 => "1 space".to_string(),
            n => format!("{n} spaces"),
        };
        let own = spaces(self.lines[i].spaces);
        let above = i.checked_sub(1).map(|above| spaces(self.lines[above].spaces));
        let message = match above {
            Some(above) if above == own => format!("this line starts with {own}, like the one above it"),
            Some(above) => format!("this line starts with {own}, and the one above it with {above}"),
            None => format!("this line starts with {own}"),
        };
        let help = match slip.kind {
            Kind::Spaces(n) if !has_more => format!("start it with {}", spaces(n)),
            _ => "start it in the same column as the line that it belongs under".into(),
        };
        (message, Some(help))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_more_is_the_same_program() {
        for (one, other) in [
            ("let add (a: i64) (b: i64) = a + b\n", "let add (a: (i64)) (b: i64) = a + b\n"),
            ("let twice x = f x.y + 1..2\n", "let twice x = (f (x.y) + 1)..2\n"),
        ] {
            assert_eq!(without_places(one), without_places(other));
        }

        assert_ne!(without_places("let a = 1..2"), without_places("let a = 1..3"));
    }
}
