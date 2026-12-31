//! `for (int i = 0; i < n; i++)` of C, Go and TypeScript.

use super::tokens::K;
use super::{is_layout, PResult, Parser};
use crate::ast::*;
use crate::lexer::Punct;

const C_LOOP: &str = "Nozomi has no C-style `for (…; …; …)` loop";

/// What the three parts between the `;` say.
struct Counted {
    name: String,
    /// Is the name new here, as in `int i = 0`?
    is_new: bool,
    is_float: bool,
    from: String,
    /// `i < n`, and its `<` and `n` if it is that simple.
    goes_on: String,
    until: Option<(Punct, String)>,
    /// `i += 1`, and its `+=` and `1`.
    step: String,
    by: (Punct, String),
}

/// What the loop does again and again.
struct Body {
    span: Span,
    /// The first edit makes the lines of a body that has none, and the last one adds a line to it.
    before: Option<(Span, String)>,
    after: (Span, String),
}

impl Parser<'_> {
    /// `for (int i = 0; i < n; i++)`, with the parentheses or without
    pub(super) fn counting_for(&mut self, start: usize) -> Option<PResult<Stmt>> {
        let has_parens = self.at_p(Punct::LParen);
        let from = self.pos + usize::from(has_parens);
        let (mut depth, mut parts) = (0, vec![from]);

        let end = (from..self.toks.len()).find(|&i| {
            match self.toks[i].kind {
                K::P(Punct::LParen | Punct::LBracket) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket) => depth -= 1,
                K::P(Punct::Semicolon) if depth == 0 => parts.push(i + 1),
                K::P(Punct::LBrace) if depth == 0 => return true,
                kind => return is_layout(kind) || kind == K::Eof,
            }

            depth < 0
        })?;

        let [first, second, third] = parts[..] else { return None };
        let range = self.peek().span.start..self.toks[end - 1].span.end;
        let range = if has_parens { range.start..self.toks[end].span.end } else { range };
        let body = end + usize::from(has_parens);

        let counted = self.counted([first, second, third, end]);
        let block = self.block_of_c(body, start);

        if let Some(header) = counted.as_ref().and_then(|loop_| self.range_of(loop_, start, body)) {
            while self.pos < body {
                self.bump();
            }

            return Some(self.for_with(start, range, C_LOOP, &header));
        }

        let (help, edits) = match counted {
            Some(counted) => self.while_of(&counted, start..range.end, block),
            None => ("write `for i in 0i32..10` (or `while i < 10`)".into(), vec![]),
        };
        let is_repaired = !edits.is_empty();
        self.mistake(self.peek().span.clone(), C_LOOP, &help, edits);

        if is_repaired {
            while self.pos < body {
                self.bump();
            }

            return Some(self.repeated(start));
        }

        self.skip_foreign_block();
        Some(Ok(Stmt::Decl { kind: "foreign", span: self.span_from(start) }))
    }

    /// The text of the tokens from `from` up to `to`.
    fn text_between(&self, from: usize, to: usize) -> &str {
        if from < to {
            &self.src[self.toks[from].span.start..self.toks[to - 1].span.end]
        } else {
            ""
        }
    }

    fn counted(&self, [first, second, third, end]: [usize; 4]) -> Option<Counted> {
        let equals = (first..second - 1).find(|&i| self.toks[i].kind == K::P(Punct::Assign))?;
        let is_short = equals > first && self.toks[equals - 1].kind == K::P(Punct::Colon);
        let before = equals.checked_sub(1 + usize::from(is_short)).filter(|&i| i >= first)?;
        let name = self.text_of(&self.toks[before]).to_string();
        let types = self.text_between(first, before);
        let from = self.text_between(equals + 1, second - 1).to_string();
        let goes_on = self.text_between(second, third - 1).to_string();
        let step = self.text_between(third, end).trim().to_string();
        let is_word = |i: usize| matches!(self.toks[i].kind, K::Ident | K::Kw(_));

        if self.toks[before].kind != K::Ident
            || !(first..before).all(is_word)
            || [&from, &goes_on, &step].iter().any(|part| part.is_empty() || part.contains(['\n', ',']))
        {
            return None;
        }

        let packed: String = step.split_whitespace().collect();
        let (sign, by) = if packed == format!("{name}++") || packed == format!("++{name}") {
            (Punct::PlusAssign, "1".to_string())
        } else if packed == format!("{name}--") || packed == format!("--{name}") {
            (Punct::MinusAssign, "1".into())
        } else if packed == format!("{name}={name}+1") {
            (Punct::PlusAssign, "1".into())
        } else {
            let K::P(sign) = self.toks.get(third + 1)?.kind else { return None };
            let changes = matches!(
                sign,
                Punct::PlusAssign | Punct::MinusAssign | Punct::StarAssign | Punct::SlashAssign | Punct::Assign
            );

            if !changes || self.text_of(&self.toks[third]) != name || third + 2 >= end {
                return None;
            }

            (sign, self.text_between(third + 2, end).to_string())
        };

        let is_compared = self.text_of(&self.toks[second]) == name && second + 2 < third;
        let until = match self.toks[second + 1].kind {
            K::P(sign) if is_compared => Some((sign, self.text_between(second + 2, third - 1).to_string())),
            _ => None,
        };

        Some(Counted {
            is_new: is_short || !types.is_empty(),
            is_float: matches!(types, "double" | "float") || is_number(&from) && from.contains('.'),
            step: format!("{name} {} {by}", sign.text()),
            by: (sign, by),
            name,
            from,
            goes_on,
            until,
        })
    }

    /// `i in 0..n`, if that counts the same. A range doesn't see what the loop does to `n`, and its
    /// `i` is gone after the loop.
    fn range_of(&self, counted: &Counted, start: usize, body: usize) -> Option<String> {
        let Counted { name, from, until, by, .. } = counted;
        let (sign, until) = until.as_ref()?;
        let dots = match sign {
            Punct::Lt => "..",
            Punct::LtEq => "..=",
            _ => return None,
        };

        let end = self.end_of_loop(body);
        let inside = &self.src[self.toks[body].span.start..end];
        let mut names = words(until).map(|(at, word)| (word, until[at + word.len()..].starts_with('(')));
        let is_fixed = names.all(|(word, is_called)| match is_called {
            true => matches!(word, "len" | "strlen" | "size" | "length" | "count"),
            false => !is_changed(inside, word),
        });
        let is_used_after = !counted.is_new && has_word(&self.src[end..self.function_around(start, end).end], name);

        if by.0 != Punct::PlusAssign || counted.is_float || !is_fixed || is_used_after || is_changed(inside, name) {
            return None;
        }

        match by.1.as_str() {
            "1" => Some(format!("{name} in {from}{dots}{until}")),
            by if is_number(by) && !by.contains('.') && by != "0" && is_number(from) => {
                Some(format!("{name} in ({from}{dots}{until}).step_by {by}"))
            }
            _ => None,
        }
    }

    /// What to say about a loop that is a `while` here, and the edits if they mean the same.
    fn while_of(&self, counted: &Counted, header: Span, body: Option<Body>) -> (String, Vec<(Span, String)>) {
        let Counted { name, from, goes_on, step, by, .. } = counted;
        let from =
            if counted.is_float && is_number(from) && !from.contains('.') { format!("{from}.0") } else { from.clone() };

        // `i >= 0` is always true for a `usize`.
        if by.0 == Punct::MinusAssign
            && (by.1 != "1" || !matches!(counted.until, None | Some((Punct::Gt | Punct::NotEq, _))))
        {
            let help = match &counted.until {
                Some((Punct::GtEq, until)) if by.1 == "1" => {
                    format!("write `for {name} in ({until}..={from}).rev`, which goes down to `{until}`")
                }
                _ => format!("write `while {goes_on}`, with `{step}` as its last line"),
            };
            return (help, vec![]);
        }

        let first = if counted.is_new { format!("let mut {name} = {from}") } else { format!("{name} = {from}") };
        let help = format!("write `{first}`, and then `while {goes_on}` with `{step}` as its last line");
        let Some(body) = body else { return (help, vec![]) };
        let inside = &self.src[body.span.clone()];

        if has_word(inside, "continue") {
            return (format!("{help}, and also before each `continue`"), vec![]);
        }

        let end = body.after.0.end.max(body.span.end);
        let around = self.function_around(header.start, end);
        let [before, after] = [around.start..header.start, end..around.end].map(|part| has_word(&self.src[part], name));
        let starts_line = self.src[self.line_start(header.start)..header.start].trim().is_empty();

        // Behind the loop, the name would be that of the loop.
        if !starts_line || counted.is_new && before && after || is_new_in(inside, name) {
            return (help, vec![]);
        }

        let first = format!("{first}{}while {goes_on}", self.line_like(header.start));
        let last = (body.after.0, body.after.1.replace(STEP, step));
        (help, [(header, first)].into_iter().chain(body.before).chain([last]).collect())
    }

    /// The function that a loop is in. One that is in none has the whole file around it.
    fn function_around(&self, start: usize, end: usize) -> Span {
        let is_first = |at: usize| self.src[at..].starts_with(|c: char| c.is_alphabetic() || c == '#');
        let starts = || self.src.match_indices('\n').map(|(i, _)| i + 1).filter(|&at| is_first(at));

        if self.line_start(start) == start {
            return 0..self.src.len();
        }

        let before = starts().take_while(|at| *at <= start).last().unwrap_or(0);
        before..starts().find(|at| *at >= end).unwrap_or(self.src.len())
    }

    /// Where the loop ends whose body starts at this token.
    fn end_of_loop(&self, body: usize) -> usize {
        let (mut depth, mut end) = (0, self.toks[body].span.start);

        for tok in &self.toks[body..] {
            match tok.kind {
                K::P(Punct::LBrace) | K::Indent => depth += 1,
                K::P(Punct::RBrace) | K::Dedent => depth -= 1,
                K::Newline if depth == 0 => break,
                _ => {}
            }

            if depth < 0 || tok.kind == K::Eof {
                break;
            }

            end = tok.span.end.max(end);

            if depth == 0 && matches!(tok.kind, K::P(Punct::RBrace | Punct::Semicolon) | K::Dedent) {
                break;
            }
        }

        end
    }

    /// The body that starts at this token, if one more line can be written at its end.
    fn block_of_c(&self, body: usize, start: usize) -> Option<Body> {
        let end = self.end_of_loop(body);
        let last = self.toks[body..].partition_point(|t| t.span.end <= end && t.kind != K::Eof) + body;
        let real = |t: &&super::Tok| !is_layout(t.kind) && t.kind != K::Eof;
        let tokens = self.toks[body..last].iter().filter(real);

        match self.toks[body].kind {
            K::P(Punct::LBrace) => {
                let close = tokens.clone().last().filter(|t| t.kind == K::P(Punct::RBrace))?;
                let mut inside = tokens.skip(1);
                let first = inside.next().filter(|t| t.span != close.span)?;
                let last = inside.filter(|t| t.span != close.span).last().unwrap_or(first);
                let span = first.span.start..last.span.end;

                if close.first_on_line && first.first_on_line {
                    let line = self.line_start(close.span.start);
                    let indent = &self.src[self.line_start(first.span.start)..first.span.start];
                    return Some(Body { span, before: None, after: (line..line, format!("{indent}{STEP}\n")) });
                }

                let between = if last.kind == K::P(Punct::Semicolon) { " " } else { "; " };
                let is_one_line = !self.src[span.clone()].contains('\n') && !close.first_on_line;
                let after = (last.span.end..last.span.end, format!("{between}{STEP}"));
                is_one_line.then_some(Body { span, before: None, after })
            }
            kind if is_layout(kind) => {
                let first = tokens.clone().next()?;
                let span = first.span.start..tokens.last()?.span.end;
                let indent = &self.src[self.line_start(first.span.start)..first.span.start];
                let line = self.src[span.end..].find('\n').map_or(self.src.len(), |i| span.end + i);
                Some(Body { span, before: None, after: (line..line, format!("\n{indent}{STEP}")) })
            }
            _ => {
                let first = tokens.clone().next()?;
                let span = first.span.start..tokens.last()?.span.end;
                let rest = self.src[span.end..].lines().next().unwrap_or("").trim();

                if self.src[span.clone()].contains(['\n', '{']) || !rest.is_empty() || span.len() < 2 {
                    return None;
                }

                let line = format!("{}  ", self.line_like(start));
                let before = Some((self.toks[body - 1].span.end..span.start, line.clone()));
                Some(Body { before, after: (span.end..span.end, format!("{line}{STEP}")), span })
            }
        }
    }
}

/// Where the last step of a loop goes in the text of an edit.
const STEP: &str = "(+)";

fn is_number(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit()) && text.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// The names in a text, and where they are. The `d` of `%d` and of `.d` is none.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let mut at = 0;

    std::iter::from_fn(move || {
        at += text[at..].find(is_part)?;
        let rest = &text[at..];
        let word = &rest[..rest.find(|c| !is_part(c)).unwrap_or(rest.len())];
        at += word.len();
        Some((at - word.len(), word))
    })
    .filter(|(at, word)| !text[..*at].ends_with(['%', '.']) && !word.starts_with(|c: char| c.is_ascii_digit()))
}

fn has_word(text: &str, name: &str) -> bool {
    words(text).any(|(_, word)| word == name)
}

/// Does this code give the name a new value, or change what it holds?
fn is_changed(code: &str, name: &str) -> bool {
    const METHODS: [&str; 17] = [
        "push",
        "push_back",
        "push_str",
        "append",
        "add",
        "insert",
        "extend",
        "pop",
        "pop_back",
        "remove",
        "erase",
        "delete",
        "clear",
        "splice",
        "shift",
        "unshift",
        "truncate",
    ];

    words(code).filter(|(_, word)| *word == name).any(|(at, _)| {
        let before = code[..at].trim_end();
        let after = code[at + name.len()..].trim_start();
        let is_set = after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>");
        let with = ["+=", "-=", "*=", "/=", "%=", "++", "--", ":=", "<<=", ">>=", "|=", "&=", "^="];
        let method = after.strip_prefix('.').and_then(|after| words(after).next()).map(|(_, word)| word);
        let is_lent = before.ends_with(['&', '*']) && !before.ends_with("&&") || before.ends_with("&mut");

        is_set
            || with.iter().any(|sign| after.starts_with(sign))
            || ["++", "--", ">>"].iter().any(|sign| before.ends_with(sign))
            || is_lent
            || method.is_some_and(|method| METHODS.contains(&method))
    })
}

/// `int i = …` in the loop is another `i`.
fn is_new_in(code: &str, name: &str) -> bool {
    words(code).filter(|(_, word)| *word == name).any(|(at, _)| {
        let before = &code[..at];
        let after = code[at + name.len()..].trim_start();
        let is_behind_a_word = before.trim_end().len() < at && before.trim_end().ends_with(char::is_alphanumeric);
        let is_made = after.starts_with(['=', ':', ',']) && !after.starts_with("==");
        after.starts_with(":=") || is_behind_a_word && is_made
    })
}
