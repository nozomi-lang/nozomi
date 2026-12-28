//! Statements, and how the parser goes on after a mistake.

use super::tokens::K;
use super::{PResult, Parser};
use crate::ast::*;
use crate::lexer::{Keyword, Punct};
use crate::tree::NodeKind;

impl Parser<'_> {
    pub(super) fn statements_until_end(&mut self) -> Vec<Stmt> {
        let mut out = Vec::new();

        loop {
            self.skip_newlines();

            match self.kind() {
                K::Eof => break,
                K::Dedent => {
                    // A stray dedent at the top level.
                    self.bump();
                    continue;
                }
                K::Indent => {
                    // A stray indented block: parse it as a block statement.
                    let start = self.peek().span.start;
                    self.bump();
                    let stmts = self.node(NodeKind::Block, |p| p.block_body());
                    out.push(Stmt::Expr(Expr { kind: ExprKind::Block(stmts), span: self.span_from(start) }));
                    continue;
                }
                _ => {}
            }

            self.statement_into(&mut out);
        }

        out
    }

    /// After an INDENT: statements until the matching DEDENT.
    pub(super) fn block_body(&mut self) -> Vec<Stmt> {
        self.nested(|p| Ok(p.block_statements())).unwrap_or_else(|()| {
            self.skip_block();
            Vec::new()
        })
    }

    /// Skip to the end of the block that this is in, over the blocks in it.
    fn skip_block(&mut self) {
        let mut depth = 1;

        while depth > 0 && self.kind() != K::Eof {
            match self.bump().kind {
                K::Indent => depth += 1,
                K::Dedent => depth -= 1,
                _ => {}
            }
        }
    }

    fn block_statements(&mut self) -> Vec<Stmt> {
        let mut out = Vec::new();

        loop {
            self.skip_newlines();

            match self.kind() {
                K::Eof => break,
                K::Dedent => {
                    self.bump();
                    break;
                }
                K::Indent => {
                    let start = self.peek().span.start;
                    self.bump();
                    let stmts = self.node(NodeKind::Block, |p| p.block_body());
                    out.push(Stmt::Expr(Expr { kind: ExprKind::Block(stmts), span: self.span_from(start) }));
                    continue;
                }
                _ => {}
            }

            self.statement_into(&mut out);
        }

        out
    }

    pub(super) fn statement_into(&mut self, out: &mut Vec<Stmt>) {
        let (before, start) = (self.pos, self.peek().span.start);

        match self.statement() {
            Ok(mut stmt) => {
                match &mut stmt {
                    Stmt::Struct(d) => self.type_attributes(out, &mut d.attributes),
                    Stmt::Enum(d) => self.type_attributes(out, &mut d.attributes),
                    _ => {}
                }

                if self.at_kw(Keyword::If) {
                    self.if_after(start, &stmt);
                }

                if self.assign_op().is_some() {
                    let op = self.peek().span.clone();
                    self.rest_of_line();
                    let end = self.peek().span.start;

                    match &stmt {
                        Stmt::Let { value, .. } if let Some(closure) = value.open_closure() => {
                            self.change_as_value(op, closure, end);
                        }
                        _ => {
                            let help = "put it on a line of its own, below the `=` or `->`";
                            self.mistake(op, "a change can't be the value of something", help, vec![]);
                        }
                    }
                }

                out.push(stmt);

                if !self.at_line_end() {
                    let _ = self.error_here("expected the end of the line");
                    self.rest_of_line();
                }
            }
            Err(()) => self.skip_line(),
        }

        if self.pos == before {
            self.bump();
        }
    }

    /// `fun x -> sum += x`, up to `end`
    pub(super) fn change_as_value(&mut self, op: Span, closure: &Expr, end: usize) {
        let ExprKind::Closure { body, .. } = &closure.kind else { return };
        let is_one_line = !self.src[body.span.start..end].trim_end().contains('\n');
        let edits = if is_one_line { vec![own_line(self.src, body.span.start)] } else { vec![] };
        self.mistake(op, "a change can't be the value of something", CHANGE_IN_CLOSURE, edits);
    }

    /// `x = 5 if late`
    fn if_after(&mut self, start: usize, stmt: &Stmt) {
        let end = self.span_from(start).end;
        let word = self.bump().span;
        let Ok(cond) = self.expr() else { return };
        let mut edits = Vec::new();

        if matches!(stmt, Stmt::Expr(_) | Stmt::Assign { .. }) {
            edits.push((start..start, format!("if {} then ", &self.src[cond.span.clone()])));
            edits.push((end..cond.span.end, String::new()));
        }

        let message = "only `return`, `fail`, `break` and `continue` can have an `if` behind them";
        self.mistake(word, message, "write `if … then …`", edits);
    }

    /// `while let Some x = queue.pop`
    fn while_let(&mut self, start: usize) -> PResult<Expr> {
        let bound = self.bump().span.start;
        self.node(NodeKind::Pattern, |p| p.pattern())?;
        self.expect_p(Punct::Assign)?;
        let value = self.expr()?;
        let range = self.span_from(start);
        let line = self.src[..start].rfind('\n').map_or(0, |at| at + 1);
        let indent = self.src[line..].len() - self.src[line..].trim_start_matches(' ').len();
        let edits = vec![
            (start..bound, format!("while true\n{:indent$}  ", "")),
            (range.end..range.end, " else break".to_string()),
        ];
        let help = "loop with `while true`, and leave it with `let … else break`";
        self.mistake(range, "there is no `while let`", help, edits);
        Ok(value)
    }

    /// What is left on a line that should have ended. It goes in the tree as
    /// what it looks like, so that the formatter can still space it.
    pub(super) fn rest_of_line(&mut self) {
        let errors = self.errors.len();

        while !self.at_line_end() {
            let before = self.pos;

            if self.assign_op().is_some() {
                let _ = self.assignment();
            } else if self.statement().is_err() {
                self.skip_line();
            }

            if self.pos == before {
                break;
            }
        }

        self.errors.truncate(errors);
        self.skip_line();
    }

    /// `=` is `Some(None)`, and `+=` names its operator.
    pub(super) fn assign_op(&self) -> Option<Option<BinOp>> {
        Some(match self.kind() {
            K::P(Punct::Assign) => None,
            K::P(Punct::PlusAssign) => Some(BinOp::Add),
            K::P(Punct::MinusAssign) => Some(BinOp::Sub),
            K::P(Punct::StarAssign) => Some(BinOp::Mul),
            K::P(Punct::SlashAssign) => Some(BinOp::Div),
            K::P(Punct::PercentAssign) => Some(BinOp::Rem),
            _ => return None,
        })
    }

    /// The operator of an assignment and its value.
    pub(super) fn assignment(&mut self) -> PResult<Expr> {
        self.node(NodeKind::AssignStmt, |p| {
            p.bump();
            p.expr_or_block()
        })
    }

    /// `Crate.Order`, `Crate.Order.{open, close}` or `Crate.Order.*`
    fn use_path(&mut self) -> PResult<Vec<UsedName>> {
        let start = self.peek().span.start;
        let mut path = vec![self.ident()?];

        while self.eat_p(Punct::Dot) {
            if self.at_p(Punct::LBrace) {
                return self.use_group(path);
            }

            if self.eat_p(Punct::Star) {
                path.push(EVERYTHING.to_string());
                break;
            }

            path.push(self.ident()?);
        }

        Ok(vec![UsedName { path, span: self.span_from(start) }])
    }

    /// `{open, close}`, from the module at `module`.
    fn use_group(&mut self, module: Vec<String>) -> PResult<Vec<UsedName>> {
        let mut names = Vec::new();
        self.expect_p(Punct::LBrace)?;

        while !self.at_p(Punct::RBrace) {
            let span = self.peek().span.clone();
            let name = self.ident()?;

            if self.at_p(Punct::Dot) {
                let message = format!("what is in `{name}` needs a `use` line of its own");
                let help = format!("write `use {}.{name}.…`", module.join("."));
                self.mistake(span, &message, &help, Vec::new());
                return Err(());
            }

            names.push(UsedName { path: [&module[..], &[name]].concat(), span });

            if !self.eat_p(Punct::Comma) {
                break;
            }
        }

        if names.is_empty() {
            self.error_here("expected a name")?;
        }

        self.expect_p(Punct::RBrace)?;
        Ok(names)
    }

    pub(super) fn statement(&mut self) -> PResult<Stmt> {
        let start = self.peek().span.start;
        self.statement_at = self.pos;

        match self.kind() {
            K::P(Punct::Hash) => {
                // `#[attr]` on its own line: kept as a declaration.
                self.flat_node(NodeKind::Attribute, |p| p.skip_brackets_after_hash());
                Ok(Stmt::Decl { kind: "attribute", span: self.span_from(start) })
            }
            K::Kw(Keyword::Use) => {
                let mut names = self.node(NodeKind::UseItem, |p| {
                    p.bump();
                    p.node(NodeKind::Path, Self::use_path)
                })?;
                let span = self.span_from(start);

                if let [only] = &mut names[..] {
                    only.span = span.clone();
                }

                Ok(Stmt::Use { names, span })
            }
            K::Ident if self.text() == "mod" && self.peek_at(1).kind == K::Ident && !self.peek_at(1).first_on_line => {
                self.bump();
                Ok(Stmt::Mod { name: self.ident()?, span: self.span_from(start) })
            }
            // `unsafe let`, `unsafe val`.
            K::Kw(Keyword::Unsafe) if matches!(self.peek_at(1).kind, K::Kw(Keyword::Let) | K::Kw(Keyword::Val)) => {
                self.bump();
                let mut stmt = self.statement()?;

                match &mut stmt {
                    Stmt::Fns { fns, .. } => fns.iter_mut().for_each(|f| f.is_unsafe = true),
                    Stmt::Val(v) => v.is_unsafe = true,
                    _ => self.error_here("only a function can be `unsafe`: put `unsafe` before the expression")?,
                }

                Ok(stmt)
            }
            K::Kw(Keyword::Val) => Ok(self.node(NodeKind::ValLine, |p| p.val_or_skip(start, false))),
            K::Ident
                if matches!(self.text(), "package" | "default" | "ignorable")
                    && self.peek_at(1).kind == K::Kw(Keyword::Val) =>
            {
                let word = self.text().to_string();
                let mut line = self.node(NodeKind::ValLine, |p| {
                    p.bump();
                    p.val_or_skip(start, word == "default")
                });

                if let Stmt::Val(v) = &mut line {
                    v.in_package = word == "package";
                    v.is_ignorable = word == "ignorable";
                }

                Ok(line)
            }
            K::Kw(Keyword::Type) => self.node(NodeKind::TypeAlias, |p| p.type_item(start)),
            K::Ident if self.text() == "select" && self.peek_at(1).kind == K::Indent => {
                let select = self.node(NodeKind::SelectStmt, |p| {
                    p.bump();
                    p.select(start)
                })?;
                Ok(Stmt::Expr(select))
            }
            K::Ident if self.text() == "extern" => {
                self.flat_node(NodeKind::ExternItem, |p| p.skip_line());
                Ok(Stmt::Decl { kind: "extern", span: self.span_from(start) })
            }
            K::Kw(Keyword::Struct) => self.node(NodeKind::StructItem, |p| p.struct_item(start)),
            K::Kw(Keyword::Enum) => self.node(NodeKind::EnumItem, |p| p.enum_item(start)),
            K::Kw(Keyword::Impl) => self.node(NodeKind::ImplItem, |p| p.impl_item(start)),
            K::Kw(Keyword::Trait) => self.node(NodeKind::TraitItem, |p| p.trait_item(start)),
            K::Kw(Keyword::Const) => self.node(NodeKind::ConstItem, |p| p.const_item(start)),
            K::Kw(Keyword::Let) => self.let_statement(),
            K::Kw(Keyword::For) | K::Kw(Keyword::Par) => self.node(NodeKind::ForStmt, |p| p.for_statement()),
            K::Kw(Keyword::While) => {
                let (cond, body) = self.node(NodeKind::WhileStmt, |p| {
                    p.bump();
                    let cond = if p.at_kw(Keyword::Let) { p.while_let(start)? } else { p.expr()? };
                    Ok((cond, p.loop_body(start)?))
                })?;
                Ok(Stmt::While { cond, body: Box::new(body), span: self.span_from(start) })
            }
            K::Ident if self.text() == "loop" && self.at_block_after(1) => {
                let body = self.node(NodeKind::WhileStmt, |p| {
                    let word = p.bump().span;
                    let edits = vec![(word.clone(), "while true".to_string())];
                    p.mistake(word, "there is no `loop`", "write `while true`", edits);
                    p.loop_body(start)
                })?;
                let cond = Expr { kind: ExprKind::Bool(true), span: start..start };
                Ok(Stmt::While { cond, body: Box::new(body), span: self.span_from(start) })
            }
            K::Kw(Keyword::Return) | K::Kw(Keyword::Continue) => self.jump(),
            K::Ident if matches!(self.text(), "break" | "fail") => self.jump(),
            K::Ident if self.text() == "next" && self.peek_at(1).kind == K::Kw(Keyword::If) => self.jump(),
            _ => {
                let target = self.expr()?;

                if let Some(op) = self.assign_op() {
                    let value = self.assignment()?;

                    if op.is_none() && matches!(&target.kind, ExprKind::Name(n) if n == "_") {
                        // `_ = queue.pop` throws a result away.
                        let pat = Pat { kind: PatKind::Wild, span: target.span };
                        return Ok(Stmt::Let { pat, ty: None, value, else_: None, span: self.span_from(start) });
                    }

                    return Ok(Stmt::Assign { target, op, value, span: self.span_from(start) });
                }

                Ok(Stmt::Expr(target))
            }
        }
    }

    pub(super) fn skip_brackets_after_hash(&mut self) {
        self.bump(); // #
        if self.at_p(Punct::LBracket) {
            let mut depth = 0;

            loop {
                match self.kind() {
                    K::P(Punct::LBracket) => depth += 1,
                    K::P(Punct::RBracket) => {
                        depth -= 1;

                        if depth == 0 {
                            self.bump();
                            break;
                        }
                    }
                    K::Eof => break,
                    _ => {}
                }

                self.bump();
            }
        }
    }

    /// `return e`, `continue`, `break`, `fail e`, each with an optional `if`.
    pub(super) fn jump(&mut self) -> PResult<Stmt> {
        let start = self.peek().span.start;
        let (word, value, guard) = self.node(NodeKind::Jump, |p| {
            let word = p.bump_text();
            let value = if p.at_if_value(&word) {
                Some(p.if_without_parentheses(&word)?)
            } else if p.at_jump_end() {
                None
            } else {
                Some(p.expr()?)
            };
            let guard = if p.eat_kw(Keyword::If) { Some(p.node(NodeKind::Guard, |p| p.expr())?) } else { None };
            Ok((word, value, guard))
        })?;
        let span = self.span_from(start);

        if let (Some(value), "continue" | "break") = (&value, word.as_str()) {
            // No fix: `break done` may well mean `break if done`.
            let message = format!("`{word}` takes no value");
            let help = format!("a condition goes behind an `if`: `{word} if done`");
            self.mistake(value.span.clone(), &message, &help, Vec::new());
        }

        Ok(match word.as_str() {
            "return" => Stmt::Return { value, guard, span },
            "continue" => Stmt::Continue { guard, span, is_old: false },
            // The old spelling: the checker says what it is now.
            "next" => Stmt::Continue { guard, span, is_old: true },
            "break" => Stmt::Break { guard, span },
            _ => match value {
                Some(value) => Stmt::Fail { value, guard, span },
                None => {
                    self.error(span.clone(), "`fail` needs a value");
                    return Err(());
                }
            },
        })
    }

    /// The `if … then … else …` in `return if a then b else c`, where an `if` is a condition.
    fn at_if_value(&self, word: &str) -> bool {
        if !self.at_kw(Keyword::If) || !matches!(word, "return" | "fail") {
            return false;
        }

        let mut depth = 0;

        for i in 1.. {
            match self.peek_at(i).kind {
                K::Kw(Keyword::Let) if i == 1 => return true,
                K::Kw(Keyword::Then) if depth == 0 => return true,
                K::P(Punct::LParen | Punct::LBracket | Punct::LBrace) => depth += 1,
                K::P(Punct::RParen | Punct::RBracket | Punct::RBrace) => depth -= 1,
                K::Newline | K::Indent | K::Dedent | K::Eof => return false,
                _ => {}
            }
        }

        false
    }

    fn if_without_parentheses(&mut self, word: &str) -> PResult<Expr> {
        let value = self.if_expr()?;
        let range = value.span.clone();
        let edits = vec![(range.start..range.start, "(".to_string()), (range.end..range.end, ")".to_string())];
        let help = format!("put the value in parentheses: `{word} (if … then … else …)`");
        self.mistake(range, &format!("an `if` behind `{word}` is a condition, and not its value"), &help, edits);
        Ok(value)
    }

    /// Nothing that could be the value of a jump.
    fn at_jump_end(&self) -> bool {
        use Punct::{Comma, Pipe, RBrace, RBracket, RParen};
        self.at_line_end()
            || self.at_kw(Keyword::If)
            || self.at_kw(Keyword::Else)
            || [RParen, RBracket, RBrace, Comma, Pipe].into_iter().any(|p| self.at_p(p))
    }

    pub(super) fn for_statement(&mut self) -> PResult<Stmt> {
        let start = self.peek().span.start;
        let par = self.eat_kw(Keyword::Par);
        self.expect_kw(Keyword::For)?;
        let first = self.peek().span.start;
        let mutable = self.eat_kw(Keyword::Mut);
        let mut pat = self.node(NodeKind::Pattern, |p| p.pattern_without_commas())?;

        if let (true, PatKind::Bind { mutable, .. }) = (mutable, &mut pat.kind) {
            *mutable = true;
            pat.span.start = first;
        }

        self.expect_kw(Keyword::In)?;
        let iter = self.expr()?;
        let body = self.loop_body(start)?;
        Ok(Stmt::For { par, mutable, pat, iter, body: Box::new(body), span: self.span_from(start) })
    }

    /// Does a block start `n` tokens from here, or a `:` before one?
    pub(super) fn at_block_after(&self, n: usize) -> bool {
        let has_colon = self.peek_at(n).kind == K::P(Punct::Colon);
        self.peek_at(if has_colon { n + 1 } else { n }).kind == K::Indent
    }

    /// The block of the loop that starts at `start`. Ruby and OCaml have a
    /// `do` before it, and Python a `:`.
    fn loop_body(&mut self, start: usize) -> PResult<Expr> {
        if self.at_ident_text("do") || self.at_p(Punct::Colon) {
            self.leave_out_before_block(self.span_from(start).end, "a loop");
        }

        self.block_expr()
    }

    /// Skips the word that other languages have before a block. What comes
    /// before it ends at `end`.
    pub(super) fn leave_out_before_block(&mut self, end: usize, what: &str) {
        if self.peek_at(1).kind == K::Indent {
            let word = self.bump().span;
            let message = format!("{what} has no `{}` before its block", &self.src[word.clone()]);
            self.mistake(word.clone(), &message, "leave it out", vec![(end..word.end, String::new())]);
        }
    }

    /// An indented block after a header line.
    pub(super) fn block_expr(&mut self) -> PResult<Expr> {
        let start = self.peek().span.start;

        if self.kind() == K::Indent {
            self.bump();
            let stmts = self.node(NodeKind::Block, |p| p.with_else_taken(false, |p| p.block_body()));
            Ok(Expr { kind: ExprKind::Block(stmts), span: self.span_from(start) })
        } else {
            self.error_here("expected an indented block")?;
            unreachable!()
        }
    }

    pub(super) fn with_else_taken<T>(&mut self, taken: bool, parse: impl FnOnce(&mut Self) -> T) -> T {
        let before = std::mem::replace(&mut self.else_taken, taken);
        let r = parse(self);
        self.else_taken = before;
        r
    }

    /// An indented block, or an expression on the same line.
    pub(super) fn expr_or_block(&mut self) -> PResult<Expr> {
        if self.kind() == K::Indent {
            self.block_expr()
        } else {
            self.expr()
        }
    }

    /// Like `expr_or_block`, but a one-line body may be an assignment or a
    /// jump: `| .Failed n -> n += 1`, `if c then x.y = z`.
    pub(super) fn body(&mut self) -> PResult<Expr> {
        if self.kind() == K::Indent {
            return self.block_expr();
        }

        let start = self.peek().span.start;
        let stmt = self.statement()?;
        Ok(match stmt {
            Stmt::Expr(e) => keep_next(e),
            other => Expr { kind: ExprKind::Block(vec![other]), span: self.span_from(start) },
        })
    }
}

pub const CHANGE_IN_CLOSURE: &str = "put it on a line of its own, below the `->`";

/// Moves what starts at `at` to a line of its own, a step further in than its line now.
pub fn own_line(text: &str, at: usize) -> (Span, String) {
    let before = text[..at].trim_end();
    let line = &before[before.rfind('\n').map_or(0, |i| i + 1)..];
    let indent = line.len() - line.trim_start().len();
    (before.len()..at, format!("\n{:indent$}  ", ""))
}

/// A `next` that is all of a body stays a statement, so that the checker can
/// tell it from an operand: it used to mean `continue`.
pub(super) fn keep_next(e: Expr) -> Expr {
    match &e.kind {
        ExprKind::Name(n) if n == "next" => {
            let span = e.span.clone();
            Expr { kind: ExprKind::Block(vec![Stmt::Expr(e)]), span }
        }
        _ => e,
    }
}
