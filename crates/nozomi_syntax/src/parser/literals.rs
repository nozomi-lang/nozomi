//! Numbers and texts, with the `#{…}` holes in them.

use super::tokens::{layout, Tok, K};
use super::{is_layout, PResult, Parser};
use crate::ast::*;
use crate::lexer::{hole_end, Punct};
use std::num::IntErrorKind;

impl Parser<'_> {
    pub(super) fn literal(&mut self, t: Tok) -> PResult<ExprKind> {
        let text = &self.src[t.span.clone()];
        let first = text.as_bytes()[0];

        if self.errors.iter().any(|e| e.range.start == t.span.start) {
            return Err(()); // the lexer has said what is wrong
        }

        if let Some(text) = self.quotes_inside(&t) {
            return Ok(ExprKind::Str(vec![StrPart::Text(text)]));
        }

        if first == b'"' {
            return Ok(ExprKind::Str(self.string_parts(t.span.start + 1, t.span.end - 1, true)?));
        }

        if text.starts_with("r\"") {
            let inner = text.get(2..text.len() - 1).ok_or(())?;
            return Ok(ExprKind::Str(vec![StrPart::Text(inner.replace("\r\n", "\n"))]));
        }

        if text.starts_with("b\"") {
            let parts = self.string_parts(t.span.start + 2, t.span.end - 1, true)?;
            let mut bytes = Vec::new();

            for p in parts {
                if let StrPart::Text(s) = p {
                    bytes.extend(s.bytes());
                }
            }

            return Ok(ExprKind::Bytes(bytes));
        }

        if first == b'\'' {
            let inner = text.get(1..text.len() - 1).ok_or(())?;
            let s = unescape(inner).map_err(|m| self.error(t.span.clone(), m))?;
            let mut chars = s.chars();
            let c = chars.next().unwrap_or('\0');

            if chars.next().is_some() {
                self.error(t.span.clone(), "a character literal has one character: a text is in `\"`");
                return Err(());
            }

            return Ok(ExprKind::Char(c));
        }

        self.number(t.span.clone(), text)
    }

    /// `"{"a": 1}"` is a text, a name and another text to the lexer. If it is clear where all of it
    /// ends, this takes it as the one text that was meant.
    fn quotes_inside(&mut self, first: &Tok) -> Option<String> {
        let goes_on = |next: &Tok| match next.kind {
            K::P(p) => {
                !matches!(p, Punct::RParen | Punct::RBracket | Punct::RBrace | Punct::Comma | Punct::Colon | Punct::Dot)
            }
            _ => true,
        };
        let is_text = |t: &Tok| {
            let text = &self.src[t.span.clone()];
            t.kind == K::Lit && text.starts_with('"') && !text.starts_with("\"\"\"")
        };
        let next = self.peek();
        let is_word = self.text_of(next).starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '#');

        if !is_text(first) || !is_word || matches!(next.kind, K::Kw(_)) {
            return None;
        }

        let (mut last, mut at, mut quotes) = (first, self.pos, Vec::new());

        while self.toks[at].token.is_some() && self.toks[at].span.start == last.span.end && goes_on(&self.toks[at]) {
            at += self.toks[at..].iter().position(is_text)?;
            let text = &self.toks[at];

            if self.src[last.span.end..text.span.start].contains('\n') {
                return None;
            }

            quotes.extend([last.span.end - 1, text.span.start]);
            (last, at) = (text, at + 1);
        }

        let text = self.src[first.span.start + 1..last.span.end - 1].to_string();
        let mark = *quotes.first()?..first.span.end;

        while self.pos < at {
            self.bump();
        }

        let edits = quotes.into_iter().map(|at| (at..at, "\\".to_string())).collect();
        self.mistake(mark, "the text ends at this quote", "write `\\\"` for a quote inside a text", edits);
        Some(text)
    }

    /// `1_000`, `0xff`, `1.5e-3`, `10u8`
    fn number(&mut self, span: Span, text: &str) -> PResult<ExprKind> {
        let (radix, digits_of) = match text.get(..2) {
            Some("0x" | "0X") => (16, "0 to 9 and a to f"),
            Some("0b") => (2, "0 and 1"),
            Some("0o") => (8, "0 to 7"),
            _ => (10, ""),
        };

        let (number, suffix) = text.split_at(suffix_start(text).unwrap_or(text.len()));
        let suffix = suffix.trim_start_matches('_');
        let ty = NUMBER_TYPES.into_iter().find(|t| *t == suffix);

        if !suffix.is_empty() && ty.is_none() {
            let message = format!("`{text}` is not a number: `{suffix}` is no type of a number");
            let help = "only a type can follow the digits, as in `5u32` or `2.5f32`";
            self.mistake(span, &message, help, Vec::new());
            return Err(());
        }

        let is_float_type = ty.is_some_and(|t| t.starts_with('f'));
        let digits = number[if radix == 10 { 0 } else { 2 }..].replace('_', "");
        let has_point = radix == 10 && digits.contains(['.', 'e', 'E']);

        if has_point && ty.is_some() && !is_float_type {
            let message = format!("`{number}` is no whole number, so it can't be a `{suffix}`");
            self.mistake(span, &message, "leave out the type, or write `f32` or `f64`", Vec::new());
            return Err(());
        }

        if radix == 10 && (has_point || is_float_type) {
            // Each from the text: an `f64` made into an `f32` is rounded twice.
            if let (Ok(double), Ok(single)) = (digits.parse(), digits.parse()) {
                return Ok(ExprKind::Float(double, single, ty));
            }
        }

        let why = match u128::from_str_radix(&digits, radix) {
            Ok(n) if !is_float_type => return Ok(ExprKind::Int(n.into(), ty)),
            Err(e) if *e.kind() == IntErrorKind::PosOverflow => "is too large: a `u128` has 128 bits".to_string(),
            _ if radix == 10 => "is not a number".to_string(),
            _ => format!("is not a number: after `{}` come the digits {digits_of}", &text[..2]),
        };

        self.error(span, format!("`{text}` {why}"));
        Err(())
    }

    /// The text between a string's quotes, with `#{expr:spec}` holes. In a text
    /// over several lines, the indentation that its lines share isn't part of it,
    /// and neither are the line breaks next to the quotes.
    pub(super) fn string_parts(&mut self, start: usize, end: usize, escapes: bool) -> PResult<Vec<StrPart>> {
        // Without a closing quote, which the lexer has reported, `end` can be anywhere.
        let s = self.src.get(start..end).ok_or(())?;
        let bytes = s.as_bytes();
        let mut parts = Vec::new();
        let mut text = String::new();
        let (first, last, margin) = inner_lines(s);
        let bytes = &bytes[..last];
        let margin_at = |at: usize| s[at..].bytes().take(margin).take_while(|&b| b == b' ').count();
        let mut i = if first > 0 { first + margin_at(first) } else { 0 };

        while i < bytes.len() {
            if bytes[i] == b'\n' {
                text.push('\n');
                i += 1 + margin_at(i + 1);
                continue;
            }

            if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                text.push('\n');
                i += 2 + margin_at(i + 2);
                continue;
            }

            if bytes[i] == b'\\' && escapes {
                let len = s[i + 1..].chars().next().map(|c| c.len_utf8()).unwrap_or(0);
                let mut esc_end = i + 1 + len;

                if s[i + 1..].starts_with("u{") {
                    esc_end = s[i..].find('}').map(|p| i + p + 1).unwrap_or(bytes.len());
                }

                match unescape(&s[i..esc_end]) {
                    Ok(u) => text.push_str(&u),
                    Err(m) => self.error(start + i..start + esc_end, m),
                }

                i = esc_end;
                continue;
            }

            if bytes[i] == b'#' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                let hole_start = i + 2;
                let j = hole_end(bytes, hole_start);

                if j >= bytes.len() {
                    self.error(start + i..end, "unclosed `#{` in string");
                    return Err(());
                }

                let inner = &s[hole_start..j];
                let (expr_text, mut spec) = split_spec(inner);

                // `{:#?}` and `{:#}` of Rust.
                if let Some(wrong @ ("#?" | "#")) = spec {
                    let at = start + hole_start + expr_text.len()..start + j;
                    let message = format!("`{wrong}` is not a format spec");
                    spec = Some("?").filter(|_| wrong == "#?");

                    match spec {
                        Some(_) => self.mistake(at.clone(), &message, "write `?`", vec![(at, ":?".to_string())]),
                        None => self.mistake(at, &message, NO_HASH, vec![]),
                    }
                }

                if !text.is_empty() {
                    parts.push(StrPart::Text(std::mem::take(&mut text)));
                }

                let expr = self.sub_expr(start + hole_start, start + hole_start + expr_text.len())?;
                parts.push(StrPart::Hole { expr, spec: spec.map(|s| s.to_string()) });
                i = j + 1;
                continue;
            }

            let c = s[i..].chars().next().unwrap();
            text.push(c);
            i += c.len_utf8();
        }

        if !text.is_empty() || parts.is_empty() {
            parts.push(StrPart::Text(text));
        }

        Ok(parts)
    }

    /// Parse the expression in `src[start..end]` (a string hole).
    pub(super) fn sub_expr(&mut self, start: usize, end: usize) -> PResult<Expr> {
        let mut errors = Vec::new();
        let mut toks = layout(&self.src[start..end], start, &mut errors);
        // A hole is one line: drop the layout's line events before EOF.
        toks.retain(|t| !is_layout(t.kind));
        let mut p = Parser { depth: self.depth, keeps_tokens: true, ..Parser::new(self.src, toks, errors) };
        let e = p.expr();

        if e.is_ok() && p.at_p(Punct::Colon) {
            let spec = &self.src[p.peek().span.end..end];
            let message = format!("`{spec}` is not a format spec");
            p.mistake(p.peek().span.start..end, &message, spec_help(), vec![]);
        } else if e.is_ok() && p.kind() != K::Eof {
            let _ = p.error_here("expected the end of the hole");
        }

        if !p.toks.iter().any(|t| self.is_told_word(t)) {
            self.errors.append(&mut p.errors);
        }

        self.length = self.length.max(p.length);
        e
    }
}

const NO_HASH: &str =
    "leave it out. For an `Error` of `anyhow`, `#{why:?}` shows the causes too, and `why.chain` has them";

/// What can be after the `:` in a hole.
pub fn spec_help() -> &'static str {
    "there can be a width (`8`, `<8`, `>8`, `^8` or `08`), then places after the point (`.2`), and then `x` or `X` \
     for hexadecimal or `?` for how it looks in the code"
}

/// Where the text between two quotes starts and ends, without the line breaks
/// next to the quotes, and how many spaces all its lines start with.
fn inner_lines(s: &str) -> (usize, usize, usize) {
    let bytes = s.as_bytes();
    let mut breaks = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'#' if bytes.get(i + 1) == Some(&b'{') => i = hole_end(bytes, i + 2),
            b'\n' => breaks.push(i),
            _ => {}
        }

        i += 1;
    }

    let Some(&last) = breaks.last() else { return (0, s.len(), 0) };
    let spaces = |at: usize| s[at + 1..].bytes().take_while(|&b| b == b' ').count();
    let is_blank = |at: usize| {
        let rest = &s[at + 1 + spaces(at)..];
        rest.starts_with('\n') || rest.starts_with("\r\n")
    };
    let margin = breaks.iter().filter(|&&at| !is_blank(at)).map(|&at| spaces(at)).min().unwrap_or(0);
    let first = if breaks[0] == 0 || (breaks[0] == 1 && bytes[0] == b'\r') { breaks[0] + 1 } else { 0 };
    let last_start = if last > 0 && bytes[last - 1] == b'\r' { last - 1 } else { last };
    let ends_alone = last + 1 + spaces(last) == s.len();
    (first, if ends_alone { last_start.max(first) } else { s.len() }, margin)
}

/// `n:>5` → (`n`, `>5`). A spec is the text after the last `:` when it
/// looks like one: alignment, width, precision, `?`. A `:` right after
/// `~name` gives the label its value.
pub fn split_spec(inner: &str) -> (&str, Option<&str>) {
    if let Some(pos) = inner.rfind(':') {
        let spec = &inner[pos + 1..];
        let looks = !spec.is_empty()
            && spec.chars().all(|c| {
                c.is_ascii_digit()
                    || matches!(c, '<' | '>' | '^' | '.' | '?' | 'x' | 'X' | 'b' | 'o' | 'e' | '+' | '#' | '0')
            });
        if looks && !inner[..pos].ends_with(':') && !ends_in_label(&inner[..pos]) {
            return (&inner[..pos], Some(spec));
        }
    }

    (inner, None)
}

/// Does the text end in `~name`?
fn ends_in_label(s: &str) -> bool {
    let before = s.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');
    before.len() < s.len() && before.ends_with('~')
}

fn unescape(s: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = s.chars();

    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }

        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some('#') => out.push('#'),
            Some('u') => {
                let (c, rest) = unicode_escape(chars.as_str())?;
                out.push(c);
                chars = rest.chars();
            }
            Some(other @ ('x' | 'e' | 'a' | 'b' | 'f' | 'v' | 'U')) => {
                let help = "a character with a number is written as in `\\u{1b}`";
                return Err(format!("unknown escape `\\{other}`: {help}"));
            }
            Some(other) => return Err(format!("unknown escape `\\{other}`")),
            None => return Err("a string ends in `\\`".into()),
        }
    }

    Ok(out)
}

/// What follows `\u`: `{41}`. Gives the character, and the text behind the `}`.
fn unicode_escape(s: &str) -> Result<(char, &str), String> {
    let number = s.strip_prefix('{').and_then(|s| s.split_once('}'));
    let is_hex = |hex: &str| !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit());
    let Some((hex, rest)) = number.filter(|(hex, _)| is_hex(hex)) else {
        return Err("write the number of a character in hex, as in `\\u{41}`".into());
    };
    let c = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
    let c = c.ok_or_else(|| format!("no character has the number `\\u{{{hex}}}`"))?;
    Ok((c, rest))
}

/// Where the type of a number starts: at the `u` of `0u32`, or the `_` of `0_u32`. The `e` of
/// `1e5` and the letters of `0xff` belong to the number.
pub(crate) fn suffix_start(number: &str) -> Option<usize> {
    let bytes = number.as_bytes();
    let is_prefixed = matches!(bytes, [b'0', b'x' | b'X' | b'o' | b'b', ..]);
    let from = if is_prefixed { 2 } else { 0 };

    let is_exponent = |i: usize| {
        let after = bytes.get(i + 1).filter(|c| !matches!(c, b'+' | b'-')).or(bytes.get(i + 2));
        !is_prefixed && matches!(bytes[i], b'e' | b'E') && after.is_some_and(u8::is_ascii_digit)
    };

    let is_digit = |i: usize| match bytes[i] {
        b'_' | b'.' | b'+' | b'-' => true,
        c if is_prefixed => c.is_ascii_hexdigit(),
        c => c.is_ascii_digit() || is_exponent(i),
    };

    let start = (from..bytes.len()).find(|&i| !is_digit(i))?;
    Some(number[..start].trim_end_matches('_').len().max(from))
}
