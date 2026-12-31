//! The `switch` of C, TypeScript and Go, as a `match`.

use super::tokens::{virt, Tok, K};
use super::{is_layout, PResult, Parser};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};

const MESSAGE: &str = "Nozomi has `match`, not `switch`";
const HELP: &str = "write `match x with` and indented `| 1 -> ...` arms";
const FALLS: &str = "write `match x with` and indented `| 1 -> ...` arms. One arm never goes on into the next: give \
                     them one arm, as in `| 1 | 2 -> …`, or write it in both";
const CONDITIONS: &str = "write `if … then` and `else if … then`: a `match` compares one value";

/// One `case 1, 2:`, or several that share what is below them.
struct Case {
    /// From the first `case` to the `:` before the body, or to the `{` around it.
    head: Span,
    values: Vec<Vec<Tok>>,
    is_default: bool,
    body: Vec<Tok>,
    /// The braces and the `break` that go.
    left_out: Vec<Span>,
    /// Does it end with a `break` or a `return`?
    leaves: bool,
}

impl Parser<'_> {
    /// `switch (x) {` with a `case` on the line below
    #[inline(never)]
    pub(super) fn at_switch(&self) -> bool {
        if !self.at_ident_text("switch") || self.peek_at(1).first_on_line {
            return false;
        }

        let line = self.toks[self.pos + 1..].iter().take_while(|t| !is_layout(t.kind) && t.kind != K::Eof);
        let brace = line.take_while(|t| t.kind != K::P(Punct::LBrace)).count() + self.pos + 1;
        let mut inside = self.toks[brace..].iter().skip(1).filter(|t| !is_layout(t.kind));
        let is_brace = self.toks[brace].kind == K::P(Punct::LBrace);
        is_brace && inside.next().is_some_and(|t| matches!(self.text_of(t), "case" | "default")) && self.is_no_name()
    }

    /// Does the word here only start lines in this file, so that nothing has it as its name?
    pub(super) fn is_no_name(&self) -> bool {
        let word = self.text();
        let is_after_word = |i: usize| i > 0 && self.text_of(&self.toks[i - 1]) == "export";
        let mut places = self.toks.iter().enumerate().filter(|(_, t)| t.kind == K::Ident && self.text_of(t) == word);
        places.all(|(i, t)| t.first_on_line || is_after_word(i))
    }

    #[inline(never)]
    pub(super) fn switch(&mut self, start: usize) -> PResult<Stmt> {
        let word = self.bump().span;

        if self.at_p(Punct::LBrace) {
            self.mistake(word, MESSAGE, CONDITIONS, Vec::new());
            return Ok(self.skipped_switch(start));
        }

        let has_parens = self.at_p(Punct::LParen);
        let before = self.pos;
        let value = self.condition()?;

        if !self.at_p(Punct::LBrace) || self.keeps_tokens {
            self.mistake(word, MESSAGE, HELP, Vec::new());
            return Ok(self.skipped_switch(start));
        }

        let cases = self.closing_brace().and_then(|close| Some((close, self.cases(close)?)));

        let Some((close, cases)) = cases else {
            self.mistake(word, MESSAGE, HELP, Vec::new());
            return Ok(self.skipped_switch(start));
        };

        let falls = |case: &Case| !case.leaves && has_parens;

        if cases.split_last().is_some_and(|(_, others)| others.iter().any(falls)) {
            self.mistake(word, MESSAGE, FALLS, Vec::new());
            return Ok(self.skipped_switch(start));
        }

        let (open, last) = (self.peek().span.clone(), self.toks[close].span.clone());
        let mut edits = vec![(word.clone(), "match".to_string())];

        // `(x)`, and not `(a) + b`
        if has_parens && self.toks[self.pos - 1].kind == K::P(Punct::RParen) && self.is_in_parens(before) {
            edits.push((self.toks[before].span.clone(), String::new()));
            edits.push((self.toks[self.pos - 1].span.clone(), String::new()));
        }

        edits.push((self.text_end_before(open.start)..open.end, " with".to_string()));
        let is_literal = |case: &Case| case.values.iter().flatten().any(|t| t.kind == K::Lit);
        let first_case = cases[0].head.start;
        let needs_rest = cases.iter().any(is_literal) && !cases.iter().any(|case| case.is_default);
        // Go has its cases as far in as the `switch`.
        let step = match self.indent_at(word.start) < self.indent_at(first_case) {
            true => "",
            false if self.src[..first_case].ends_with('\t') => "\t",
            false => "  ",
        };
        let rest = self.line_like(first_case) + step + "| _ -> ()";
        let end = if needs_rest { rest } else { String::new() };
        let mut toks = vec![virt(K::Indent, open.end)];

        for case in cases {
            edits.push((case.head.clone(), self.arm_of(&case)));
            edits.extend(case.left_out.iter().map(|at| (at.clone(), String::new())));

            if case.body.is_empty() {
                let at = case.left_out.last().map_or(case.head.end, |at| at.end);
                edits.push((at..at, " ()".to_string()));
            }

            self.lay_out_case(case, &mut toks);
        }

        if !step.is_empty() {
            let is_kept = |at: usize| !edits.iter().any(|(cut, _)| cut.start < at && at < cut.end);
            let lines = self.toks[self.pos + 1..close].iter().filter(|t| t.first_on_line).map(|t| t.span.start);
            let further: Vec<_> = lines.filter(|at| is_kept(*at)).map(|at| (at..at, step.to_string())).collect();
            edits.extend(further);
        }

        toks.push(virt(K::Dedent, last.start));
        edits.push((self.text_end_before(last.start)..last.end, end));
        self.mistake(word, MESSAGE, HELP, edits);
        self.toks.splice(self.pos + 1..close, toks);
        self.bump();
        let arms = self.arms()?;

        while self.peek().span.start <= last.start && self.kind() != K::Eof {
            self.bump();
        }

        let span = self.span_from(start);
        Ok(Stmt::Expr(Expr { kind: ExprKind::Match { scrutinee: Box::new(value), arms }, span }))
    }

    fn skipped_switch(&mut self, start: usize) -> Stmt {
        self.skip_foreign_block();
        Stmt::Decl { kind: "foreign", span: self.span_from(start) }
    }

    /// Does the `(` at `open` close right before here?
    fn is_in_parens(&self, open: usize) -> bool {
        let mut depth = 0;

        let close = (open..self.pos).find(|&i| {
            match self.toks[i].kind {
                K::P(Punct::LParen) => depth += 1,
                K::P(Punct::RParen) => depth -= 1,
                _ => {}
            }

            depth == 0
        });

        close == Some(self.pos - 1)
    }

    /// `| 1 | 2 ->`
    fn arm_of(&self, case: &Case) -> String {
        if case.is_default {
            return "| _ ->".to_string();
        }

        let value = |toks: &Vec<Tok>| &self.src[toks[0].span.start..toks[toks.len() - 1].span.end];
        let values: Vec<_> = case.values.iter().map(value).collect();
        format!("| {} ->", values.join(" | "))
    }

    /// The cases between the `{` here and its `}`, if all of them can be arms.
    #[inline(never)]
    fn cases(&self, close: usize) -> Option<Vec<Case>> {
        let toks: Vec<Tok> = self.toks[self.pos + 1..close].iter().filter(|t| !is_layout(t.kind)).cloned().collect();
        let mut cases: Vec<Case> = Vec::new();
        let mut at = 0;

        while at < toks.len() {
            let mut case = self.case_at(&toks, &mut at)?;
            let end = at + self.body_len(&toks[at..]);
            case.body = toks[at..end].to_vec();
            at = end;
            self.trim_case(&mut case)?;
            cases.push(case);
        }

        // A `default` that is not the last one would take what the others are for.
        let is_last = cases.iter().rev().skip(1).all(|case| !case.is_default);
        (is_last && !cases.is_empty()).then_some(cases)
    }

    /// `case 1:` and all those right below it
    fn case_at(&self, toks: &[Tok], at: &mut usize) -> Option<Case> {
        let start = toks[*at].span.start;
        let mut case = Case {
            head: start..start,
            values: Vec::new(),
            is_default: false,
            body: Vec::new(),
            left_out: Vec::new(),
            leaves: false,
        };

        while toks.get(*at).is_some_and(|t| self.starts_case(t)) {
            let word = self.text_of(&toks[*at]);
            let colon = *at + toks[*at..].iter().position(|t| t.kind == K::P(Punct::Colon))?;
            let between = &toks[*at + 1..colon];

            if word == "default" {
                between.is_empty().then_some(())?;
                case.is_default = true;
            } else {
                case.values.extend(between.split(|t| t.kind == K::P(Punct::Comma)).map(<[Tok]>::to_vec));
            }

            case.head.end = toks[colon].span.end;
            *at = colon + 1;
        }

        let has_comment = self.src[case.head.clone()].contains("//") || self.src[case.head.clone()].contains("/*");
        let is_known = !has_comment && case.values.iter().all(|value| self.is_value_of_case(value));
        (case.head.end > start && is_known).then_some(case)
    }

    fn starts_case(&self, t: &Tok) -> bool {
        t.first_on_line && matches!(self.text_of(t), "case" | "default")
    }

    /// `1`, `-1`, `"a"` and `Color.Red`. A name alone would take every value here.
    fn is_value_of_case(&self, value: &[Tok]) -> bool {
        let is_name = |t: &Tok| t.kind == K::Ident && self.text_of(t).starts_with(char::is_uppercase);

        match value {
            [t] => matches!(t.kind, K::Lit | K::Kw(Keyword::True | Keyword::False)),
            [minus, t] => minus.kind == K::P(Punct::Minus) && t.kind == K::Lit,
            [of, dot, name] => is_name(of) && dot.kind == K::P(Punct::Dot) && is_name(name),
            _ => false,
        }
    }

    /// How many tokens there are up to the next `case`.
    fn body_len(&self, toks: &[Tok]) -> usize {
        let mut depth = 0;

        let next = toks.iter().position(|t| {
            match t.kind {
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                _ => {}
            }

            depth == 0 && self.starts_case(t)
        });

        next.unwrap_or(toks.len())
    }

    /// Takes the `break` at the end of its body away, and the braces around it.
    fn trim_case(&self, case: &mut Case) -> Option<()> {
        self.take_break(case);
        let in_braces = |body: &[Tok]| {
            let (first, last) = (body.first()?, body.last()?);
            (first.kind == K::P(Punct::LBrace) && !first.first_on_line && last.kind == K::P(Punct::RBrace))
                .then_some(())
        };

        if in_braces(&case.body).is_some() {
            let last = case.body.pop()?.span;
            case.head.end = case.body.remove(0).span.end;
            self.take_break(case);
            case.left_out.push(self.text_end_before(last.start)..last.end);
            case.left_out.sort_by_key(|at| at.start);
        }

        let is_loop = |t: &Tok| matches!(t.kind, K::Kw(Keyword::For | Keyword::While));
        let word = |t: &Tok, word: &str| self.text_of(t) == word;
        let first_break = case.body.iter().position(|t| word(t, "break"));

        // One that leaves only this `switch` would leave a loop around it here.
        if first_break.is_some_and(|at| !case.body[..at].iter().any(is_loop))
            || case.body.iter().any(|t| word(t, "fallthrough"))
        {
            return None;
        }

        let mut depth = 0;
        let mut statement = None;
        let mut has_more = false;

        for (i, t) in case.body.iter().enumerate() {
            let is_after = i == 0 || case.body[i - 1].kind == K::P(Punct::Semicolon);

            if depth == 0 && (t.first_on_line || is_after) && t.kind != K::P(Punct::Semicolon) {
                has_more |= statement.is_some();
                statement = Some(t);
            }

            match t.kind {
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                _ => {}
            }
        }

        case.leaves |= statement.is_some_and(|t| matches!(self.text_of(t), "return" | "continue" | "throw"));
        let is_on_line = case.body.first().is_some_and(|t| !t.first_on_line);
        (!is_on_line || !has_more).then_some(())
    }

    fn take_break(&self, case: &mut Case) {
        let is_semicolon = |t: &&Tok| t.kind == K::P(Punct::Semicolon);
        let semicolons = case.body.iter().rev().take_while(is_semicolon).count();
        let Some(at) = (case.body.len() - semicolons).checked_sub(1) else { return };
        let (word, before) = (&case.body[at], at.checked_sub(1).map(|at| case.body[at].kind));

        if self.text_of(word) != "break"
            || !word.first_on_line && !matches!(before, None | Some(K::P(Punct::Semicolon | Punct::RBrace)))
        {
            return;
        }

        let end = case.body[case.body.len() - 1].span.end;
        let mut start = word.span.start;
        case.body.truncate(at);

        while let Some(semicolon) = case.body.pop_if(|t| t.kind == K::P(Punct::Semicolon)) {
            start = semicolon.span.start;
        }

        case.left_out.push(self.text_end_before(start)..end);
        case.leaves = true;
    }

    /// The tokens of an arm.
    fn lay_out_case(&mut self, case: Case, toks: &mut Vec<Tok>) {
        let at = case.head.end;

        // Its name stands for everything here, as a `_` does.
        if case.is_default {
            let word = Tok { kind: K::Ident, ..virt(K::Ident, case.head.start) };
            toks.extend([virt(K::P(Punct::Pipe), at), Tok { span: case.head.start..case.head.start + 1, ..word }]);
        } else {
            for value in case.values {
                toks.push(virt(K::P(Punct::Pipe), at));
                toks.extend(value);
            }
        }

        toks.push(virt(K::P(Punct::Arrow), at));

        match &case.body[..] {
            [] => toks.extend([virt(K::P(Punct::LParen), at), virt(K::P(Punct::RParen), at)]),
            [first, ..] => {
                let end = case.body[case.body.len() - 1].span.end;
                let start = if first.first_on_line { at } else { first.span.start };
                let mut body = self.laid_out(start..end);
                body.pop_if(|t| t.kind == K::Newline);
                let is_block = first.first_on_line;
                toks.extend(is_block.then(|| virt(K::Indent, first.span.start)));
                toks.extend(body);
                toks.extend(is_block.then(|| virt(K::Dedent, end)));
            }
        }

        toks.push(virt(K::Newline, at));
    }
}
