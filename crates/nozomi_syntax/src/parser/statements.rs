//! Statements, and how the parser goes on after a mistake.

use super::patterns::MUT_TWICE;
use super::tokens::K;
use super::uses::IMPORT_HELP;
use super::{is_upper, PResult, Parser};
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
        let (before, start, errors, steps) = (self.pos, self.peek().span.start, self.errors.len(), self.steps.len());

        match self.statement() {
            Ok(mut stmt) => {
                let mut had_tail_error = false;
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
                    if self.at_p(Punct::Assign) && self.peek_at(1).kind == K::P(Punct::Gt) && self.peek_at(1).touches {
                        let arrow = op.start..self.peek_at(1).span.end;
                        self.rest_of_line();
                        self.mistake(
                            arrow,
                            "arrow functions are written `fun a -> ...`, not `(a) => ...`",
                            "write `let f a = ...` or `let f = fun a -> ...`",
                            Vec::new(),
                        );
                    } else {
                        self.rest_of_line();

                        match &stmt {
                            Stmt::Let { value, .. } if let Some(closure) = value.open_closure() => {
                                self.change_as_value(op, closure);
                            }
                            Stmt::Fns { fns, .. } if self.default_of_python(fns) => {}
                            _ => {
                                let help = "put it on a line of its own, below the `=` or `->`";
                                let body = match &stmt {
                                    Stmt::Fns { fns, .. } => fns.last().map(|f| &f.body),
                                    _ => None,
                                };
                                let edits = body.map_or(vec![], |body| self.on_own_line(body));
                                self.mistake(op, "a change can't be the value of something", help, edits);
                            }
                        }
                    }
                }

                if !self.at_line_end() {
                    had_tail_error = true;
                }

                if (had_tail_error || self.errors.len() > errors)
                    && self.try_foreign_statement(before, start, errors, steps, out)
                {
                    return;
                }

                out.push(stmt);

                if had_tail_error {
                    // `show {"a": 1}`
                    if self.at_p(Punct::LBrace) && self.at_map_in_braces() {
                        self.map_in_braces();
                    } else if !self.type_after_value(out.last()) && !self.print_of_several(out.last()) {
                        let _ = self.error_here("expected the end of the line");
                    }

                    self.rest_of_line();
                }
            }
            Err(()) => {
                if !self.try_foreign_statement(before, start, errors, steps, out) {
                    self.skip_line();

                    // What is left out of a program is never silent.
                    if self.errors.is_empty() {
                        self.error(start..self.span_from(start).end, "this line can't be read");
                    }
                }
            }
        }

        if self.pos == before {
            self.bump();
        }
    }

    /// `let f length=16 = …`, where `= 16` was read as the body.
    fn default_of_python(&mut self, fns: &[FnDef]) -> bool {
        let Some((param, body)) = fns.last().and_then(|f| Some((f.params.last()?, &f.body))) else { return false };
        let PatKind::Bind { name, .. } = &param.pat.kind else { return false };
        let range = param.pat.span.start..body.span.end;

        if param.label.is_some()
            || fns[fns.len() - 1].ret.is_some()
            || self.src[param.pat.span.end..body.span.start] != *"="
        {
            return false;
        }

        let new = format!("~({name} = {})", &self.src[body.span.clone()]);
        let help = format!("write `{new}`. A call gives another one by its name: `~{name}:…`");
        self.mistake(range.clone(), "a parameter with a default has a `~` and parentheses", &help, vec![(range, new)]);
        true
    }

    /// `fun x -> sum += x`
    pub(super) fn change_as_value(&mut self, op: Span, closure: &Expr) {
        let ExprKind::Closure { body, .. } = &closure.kind else { return };
        let edits = self.on_own_line(body);
        self.mistake(op, "a change can't be the value of something", CHANGE_IN_CLOSURE, edits);
    }

    /// The edit for a `body` that goes on up to here, if that is all on one line.
    fn on_own_line(&self, body: &Expr) -> Vec<(Span, String)> {
        let end = self.toks[self.pos - 1].span.end;
        let is_one_line = !self.src[body.span.start..end].contains('\n');
        if is_one_line {
            vec![own_line(self.src, body.span.start)]
        } else {
            vec![]
        }
    }

    /// `"12".parse : u32`, where the value of `stmt` or of a pair of parentheses has just ended.
    pub(super) fn type_after_value(&mut self, stmt: Option<&Stmt>) -> bool {
        if !self.at_p(Punct::Colon) || self.is_line_over() {
            return false;
        }

        let (before, errors, steps) = (self.pos, self.errors.len(), self.steps.len());
        let colon = self.bump().span;
        let start = self.peek().span.start;
        let is_type = self.ty().is_ok() && self.errors.len() == errors;
        let is_over = if stmt.is_some() { self.at_line_end() } else { self.at_p(Punct::RParen) };

        if !is_type || !is_over {
            self.pos = before;
            self.errors.truncate(errors);
            self.steps.truncate(steps);
            return false;
        }

        let ty = self.src[start..self.span_from(start).end].to_string();

        let (help, edits) = match stmt {
            Some(Stmt::Let { pat, ty: None, value, .. })
                if matches!(pat.kind, PatKind::Bind { .. })
                    && !matches!(value.kind, ExprKind::Binary(..))
                    && value.open_closure().is_none() =>
            {
                let name = self.src[pat.span.clone()].trim_end();
                let after = pat.span.start + name.len();
                let left_out = value.span.end..self.span_from(start).end;
                let help = format!("the type goes behind the name: `let {name}: {ty} = …`");
                (help, vec![(after..after, format!(": {ty}")), (left_out, String::new())])
            }
            _ => (format!("give the value a name first, with its type: `let x: {ty} = …`"), vec![]),
        };

        self.mistake(colon, "a value can't have its type behind it", &help, edits);
        true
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
        let braces = self.braces_of_loop();
        let first = braces.as_ref().map_or(format!("{:indent$}  ", ""), |braces| braces.2.clone());
        let mut edits = vec![(start..bound, format!("while true\n{first}"))];

        match braces {
            Some((open, close, _)) => {
                edits.push((range.end..open, " else break".to_string()));
                edits.push((close, String::new()));
            }
            None => edits.push((range.end..range.end, " else break".to_string())),
        }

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
                return self.use_group(path, start);
            }

            if self.eat_p(Punct::Star) {
                path.push(EVERYTHING.to_string());
                break;
            }

            path.push(self.ident()?);
        }

        let span = self.toks[self.pos - 1].span.clone();
        self.not_a_word(&path, &span);

        Ok(vec![UsedName { path, span: self.span_from(start) }])
    }

    /// `use Rust.syn.token.move`: the last name is the one that the program would write.
    fn not_a_word(&mut self, path: &[String], span: &Span) {
        let Some(name) = path.last().filter(|name| Keyword::of(name).is_some()) else { return };
        let message = format!("`{name}` is a word of the language, so it can't be a name");
        let help = format!("write `{}` where you need it", path.join("."));
        self.mistake(span.clone(), &message, &help, Vec::new());
    }

    /// `use Rust.toml.de.Error as TomlError`
    fn other_name(&mut self, names: &[UsedName]) {
        let start = self.bump().span.start;
        let name = if self.kind() == K::Ident { self.bump_text() } else { "Name".into() };
        let path = names.first().map_or(String::new(), |n| n.path.join("."));

        let short = path.rsplit('.').next().unwrap_or(&path);

        let help = match is_upper(&name) {
            true if path.starts_with("Rust.") => format!("give a type another one with `type {name} = {path}`"),
            true => format!("write `use {path}`, and give a type another one with `type {name} = {short}`"),
            false => "use it by its own name, or write the whole path where you need it".into(),
        };
        self.mistake(self.span_from(start), "a `use` can't give another name", &help, vec![]);
    }

    /// `{open, close}`, from the module at `module`, whose path starts at `start`.
    fn use_group(&mut self, module: Vec<String>, start: usize) -> PResult<Vec<UsedName>> {
        let (mut names, mut itself) = (Vec::new(), None);
        let open = self.peek().span.start;
        self.expect_p(Punct::LBrace)?;

        while !self.at_p(Punct::RBrace) {
            let span = self.peek().span.clone();
            let name = self.ident()?;

            if name == "self" {
                let is_last = !self.eat_p(Punct::Comma);
                itself = Some((span, self.peek().span.start));

                if is_last {
                    break;
                }

                continue;
            }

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

        if names.is_empty() && itself.is_none() {
            self.error_here("expected a name")?;
        }

        self.expect_p(Punct::RBrace)?;

        // `use Rust.std.fs.{self, File}`
        if let Some((span, next)) = itself {
            let module = module.join(".");
            let edits = match names.last() {
                None => vec![(open - 1..self.span_from(start).end, String::new())],
                Some(last) => {
                    let from = if last.span.end < span.start { last.span.end } else { span.start };
                    vec![(start..start, format!("{module}\nuse ")), (from..next, String::new())]
                }
            };
            let help = format!("write `use {module}` on a line of its own");
            self.mistake(span, "a `use` has no `self`", &help, edits);
        }

        Ok(names)
    }

    pub(super) fn statement(&mut self) -> PResult<Stmt> {
        let start = self.peek().span.start;
        self.statement_at = self.pos;
        let is_condition = std::mem::replace(&mut self.in_condition, false);
        let stmt = self.statement_inner(start);
        self.in_condition = is_condition;
        stmt
    }

    /// Blocks can be in blocks many times, so what holds one needs little of the stack here.
    fn statement_inner(&mut self, start: usize) -> PResult<Stmt> {
        if let Some(stmt) = self.statement_of_others(start) {
            return stmt;
        }

        let read: Option<(NodeKind, fn(&mut Self, usize) -> PResult<Stmt>)> = match self.kind() {
            K::Kw(Keyword::Type) => Some((NodeKind::TypeAlias, Self::type_item)),
            K::Kw(Keyword::Struct) => Some((NodeKind::StructItem, Self::struct_item)),
            K::Kw(Keyword::Enum) => Some((NodeKind::EnumItem, Self::enum_item)),
            K::Kw(Keyword::Impl) => Some((NodeKind::ImplItem, Self::impl_item)),
            K::Kw(Keyword::Trait) => Some((NodeKind::TraitItem, Self::trait_item)),
            K::Kw(Keyword::Const) => Some((NodeKind::ConstItem, Self::const_item)),
            K::Kw(Keyword::For | Keyword::Par) => Some((NodeKind::ForStmt, |p, _| p.for_statement())),
            K::Kw(Keyword::While) => Some((NodeKind::WhileStmt, Self::while_statement)),
            K::Ident if self.text() == "select" && self.peek_at(1).kind == K::Indent => {
                Some((NodeKind::SelectStmt, |p, start| {
                    p.bump();
                    p.select(start).map(Stmt::Expr)
                }))
            }
            _ => None,
        };

        if let Some((kind, read)) = read {
            return self.node(kind, |p| read(p, start));
        }

        if let Some(stmt) = self.statement_with_word(start)? {
            return Ok(stmt);
        }

        let target = self.expr()?;
        self.starts_with(target, start)
    }

    /// What other languages start with a word that says at once what it is.
    #[inline(never)]
    fn statement_of_others(&mut self, start: usize) -> Option<PResult<Stmt>> {
        match self.kind() {
            K::Kw(Keyword::Type) | K::Ident if self.at_foreign_struct() => Some(self.foreign_struct(start)),
            K::Ident if self.at_import_of_go() => Some(self.import_of_go(start)),
            K::Ident if self.at_switch() => Some(self.switch(start)),
            K::Ident if self.at_needless_word() => Some(self.after_needless_words()),
            K::Ident if self.at_do_while() => Some(self.do_while(start)),
            K::Kw(Keyword::Struct) if self.at_struct_value() => Some(self.struct_value(start)),
            K::Ident if self.at_static_of_rust() => Some(self.static_of_rust(start)),
            K::Ident if self.at_var_of_go() => Some(self.foreign_binding(start, true)),
            K::Ident if self.at_typedef() => Some(self.typedef(start)),
            K::Ident if self.at_block_of_rust_module() => Some(self.module_of_rust(start)),
            K::Kw(Keyword::Const) | K::Ident if self.at_declaration_of_cpp().is_some() => {
                Some(self.declaration_of_cpp(start))
            }
            K::Kw(Keyword::Const) | K::Ident if self.at_declaration_of_c() => Some(self.declaration_of_c(start)),
            K::Kw(Keyword::Const | Keyword::Let) | K::Ident if self.at_arrow_binding() => {
                Some(self.arrow_binding(start))
            }
            _ => None,
        }
    }

    /// Any other statement that isn't an expression, or a change of one.
    #[inline(never)]
    fn statement_with_word(&mut self, start: usize) -> PResult<Option<Stmt>> {
        let stmt = match self.kind() {
            K::P(Punct::Hash) if self.peek_at(1).kind != K::P(Punct::LBracket) => {
                let hash = self.peek().span.clone();

                if !self.line_for_the_preprocessor(hash.clone()) {
                    let edits = vec![(hash.clone(), "//".into())];
                    self.mistake(hash, "comments start with `//`, not `#`", "write `// ...`", edits);
                }

                self.skip_line();
                Ok(Stmt::Decl { kind: "foreign", span: self.span_from(start) })
            }
            K::P(Punct::Hash) => {
                // `#[attr]` on its own line: kept as a declaration.
                self.flat_node(NodeKind::Attribute, |p| p.skip_brackets_after_hash());
                Ok(Stmt::Decl { kind: "attribute", span: self.span_from(start) })
            }
            K::Kw(Keyword::Use) => {
                if let Some(stmt) = self.use_of_rust(start) {
                    return stmt.map(Some);
                }

                let mut names = self.node(NodeKind::UseItem, |p| {
                    p.bump();
                    p.node(NodeKind::Path, Self::use_path)
                })?;
                let span = self.span_from(start);

                if self.at_ident_text("as") {
                    self.other_name(&names);
                }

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
            K::Kw(Keyword::Val)
                if self.peek_at(1).kind == K::Ident
                    && !self.peek_at(1).first_on_line
                    && self.peek_at(2).kind == K::P(Punct::Assign) =>
            {
                self.foreign_binding(start, false)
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
            // A function can have the name `extern` too.
            K::Ident if self.text() == "extern" && self.text_of(self.peek_at(1)).starts_with('"') => {
                self.node(NodeKind::ExternItem, |p| p.extern_item(start))
            }
            K::Kw(Keyword::Let) => self.let_statement(),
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
            K::Ident
                if self.text() == "loop" && self.peek_at(1).kind == K::P(Punct::LBrace) && !self.brace_has_with(1) =>
            {
                let body = self.node(NodeKind::WhileStmt, |p| {
                    let edits = vec![(p.bump().span, "while true".to_string())];
                    let help = "write `while true`, and indent the lines of the loop below it";
                    p.block_without_braces(p.peek().span.clone(), "", "there is no `loop { … }`", help, edits)
                })?;
                let cond = Expr { kind: ExprKind::Bool(true), span: start..start };
                Ok(Stmt::While { cond, body: Box::new(body), span: self.span_from(start) })
            }
            K::Kw(Keyword::Return) | K::Kw(Keyword::Continue) => self.jump(),
            K::Ident if matches!(self.text(), "break" | "fail") => self.jump(),
            K::Ident if self.text() == "next" && self.peek_at(1).kind == K::Kw(Keyword::If) => self.jump(),
            _ => {
                let other = self.reserved_foreign_statement(start);
                return other.or_else(|| self.several_names(start)).transpose();
            }
        };
        stmt.map(Some)
    }

    /// What an expression at the start of a line is: also a change of it, or a new name without a `let`.
    /// A block in the expression is read before, and so needs no room for this on the stack.
    #[inline(never)]
    fn starts_with(&mut self, target: Expr, start: usize) -> PResult<Stmt> {
        if self.is_short_let(0) {
            let op = self.bump().span.start..self.bump().span.end;
            let mut edits = vec![(op.clone(), "=".into())];
            if let ExprKind::Name(name) = target.kind {
                edits.insert(0, (target.span.start..target.span.start, "let ".into()));
                self.mistake(
                    op,
                    "variables are bound with `let`, not `:=`",
                    &format!("write `let {name} = ...`"),
                    edits,
                );
                let pat = Pat { kind: PatKind::Bind { name, mutable: false }, span: target.span };
                let value = self.expr_or_block()?;
                return Ok(Stmt::Let { pat, ty: None, value, else_: None, span: self.span_from(start) });
            }
            self.mistake(op, "variables are bound with `let`, not `:=`", "write `let x = ...`", Vec::new());
            let _ = self.expr_or_block()?;
            return Ok(Stmt::Decl { kind: "foreign", span: self.span_from(start) });
        }

        // `x: int = 5`
        if let (ExprKind::Name(name), true, K::Ident) = (&target.kind, self.at_p(Punct::Colon), self.peek_at(1).kind) {
            let (name, at) = (name.clone(), target.span.start);
            let help = format!("write `let {name}: … = …`, or only `let {name} = …`");
            self.mistake(target.span.clone(), "a new name starts with `let`", &help, vec![(at..at, "let ".into())]);
            let ty = self.annotation()?;
            self.expect_p(Punct::Assign)?;
            let value = self.expr_or_block()?;
            let pat = Pat { kind: PatKind::Bind { name, mutable: false }, span: target.span };
            return Ok(Stmt::Let { pat, ty, value, else_: None, span: self.span_from(start) });
        }

        if let Some(op) = self.assign_op() {
            let value = self.assignment()?;

            if op.is_none() && matches!(&target.kind, ExprKind::Name(n) if n == "_") {
                // `_ = queue.pop` throws a result away.
                let pat = Pat { kind: PatKind::Wild, span: target.span };
                return Ok(Stmt::Let { pat, ty: None, value, else_: None, span: self.span_from(start) });
            }

            // `var x = 5`: a function call can never be assigned to in Nozomi.
            if op.is_none() {
                if let ExprKind::Call(f, args) = &target.kind {
                    if matches!(&f.kind, ExprKind::Name(n) if n == "var") && args.len() == 1 && args[0].label.is_none()
                    {
                        if let ExprKind::Name(name) = &args[0].value.kind {
                            self.mistake(
                                f.span.clone(),
                                "mutable variables are bound with `let mut`, not `var`",
                                &format!("write `let mut {name} = ...`"),
                                vec![(f.span.clone(), "let mut".into())],
                            );
                            let pat = Pat {
                                kind: PatKind::Bind { name: name.clone(), mutable: true },
                                span: args[0].value.span.clone(),
                            };
                            return Ok(Stmt::Let { pat, ty: None, value, else_: None, span: self.span_from(start) });
                        }
                    }
                }
            }

            return Ok(Stmt::Assign { target, op, value, span: self.span_from(start) });
        }

        Ok(Stmt::Expr(target))
    }

    /// `var x = 5` or `val x = 5`: bind it as a `let` so later lines don't cascade.
    fn foreign_binding(&mut self, start: usize, mutable: bool) -> PResult<Stmt> {
        let word = self.bump().span;
        let (msg, help, replacement) = if mutable {
            ("mutable variables are bound with `let mut`, not `var`", "write `let mut x = ...`", "let mut")
        } else {
            (
                "variables are bound with `let`, not `val`",
                "write `let x = ...` (`val` is only for `.nzi` interface files)",
                "let",
            )
        };
        self.mistake(word.clone(), msg, help, vec![(word, replacement.into())]);
        let name_start = self.peek().span.start;
        let name = self.ident()?;
        let mut pat = Pat { kind: PatKind::Bind { name, mutable }, span: name_start..self.peek().span.start };
        let ty = if self.at_type_of_go() { Some(self.type_of_go()?) } else { self.annotation()? };

        if let Some(value) = self.value_that_comes_later(&mut pat, &ty) {
            return Ok(Stmt::Let { pat, ty, value, else_: None, span: self.span_from(start) });
        }

        self.expect_p(Punct::Assign)?;
        let value = self.expr_or_block()?;
        Ok(Stmt::Let { pat, ty, value, else_: None, span: self.span_from(start) })
    }

    /// Foreign headers starting with a reserved Nozomi keyword (so they can never be a user identifier).
    fn reserved_foreign_statement(&mut self, start: usize) -> Option<PResult<Stmt>> {
        if matches!(self.kind(), K::Kw(Keyword::Function | Keyword::Fun | Keyword::Async)) {
            return self.foreign_function(start);
        }

        let next = self.peek_at(1);
        let same_line = !next.first_on_line;

        let (msg, help) = match self.kind() {
            K::Kw(Keyword::When) => (
                "Nozomi has `match`, not `when`",
                "write `match x with` and indented `| 1 -> ...` arms (`when` is only for match guards)",
            ),
            K::Kw(Keyword::With) => (
                "Nozomi has no `with` statement: a file closes by itself",
                "`try Fs.read \"notes.txt\"` gives the text of a file, and `try Fs.write \"notes.txt\" text` writes one",
            ),
            K::Kw(Keyword::Try) if same_line && next.kind == K::P(Punct::LBrace) => (
                "Nozomi has no `try / catch` blocks: errors are `Result` values",
                "write `try expr` to propagate an error, or `match expr with` and `| Ok v -> ...` / `| Err e -> ...`",
            ),
            K::Kw(Keyword::Try) if same_line && next.kind == K::P(Punct::Colon) || self.at_try_with_except() => (
                "Nozomi has no `try / except` blocks: errors are `Result` values",
                "write `try expr` to propagate an error, or `match expr with` and `| Ok v -> ...` / `| Err e -> ...`",
            ),
            _ => return None,
        };

        let span = self.peek().span.clone();
        self.mistake(span, msg, help, Vec::new());
        self.skip_foreign_block();
        Some(Ok(Stmt::Decl { kind: "foreign", span: self.span_from(start) }))
    }

    /// Only called AFTER normal Nozomi parsing failed on this line: checks whether the line
    /// starts with a non-reserved declaration or block header from another language.
    fn try_foreign_statement(
        &mut self,
        before: usize,
        start: usize,
        errors: usize,
        steps: usize,
        out: &mut Vec<Stmt>,
    ) -> bool {
        let at = std::mem::replace(&mut self.pos, before);

        if self.at_foreign_function() {
            let found = (self.errors.split_off(errors), self.steps.split_off(steps));

            if let Some(stmt) = self.foreign_function(start) {
                match stmt {
                    Ok(stmt) => out.push(stmt),
                    Err(()) => self.skip_line(),
                }

                return true;
            }

            self.errors.extend(found.0);
            self.steps.extend(found.1);
        }

        let is_told = self.at_foreign_struct() || self.at_import_of_go();
        self.pos = at;

        if is_told {
            return false;
        }

        let tok0 = &self.toks[before];
        let (Some(next), Some(after)) = (self.toks.get(before + 1), self.toks.get(before + 2)) else {
            return false;
        };
        let same_line = !next.first_on_line;
        let same_line_after = same_line && !after.first_on_line;
        let t0 = &self.src[tok0.span.clone()];
        let t1 = &self.src[next.span.clone()];

        let found: Option<(String, &'static str)> = match tok0.kind {
            K::Ident if t0 == "var" && same_line && next.kind == K::Ident && after.kind == K::P(Punct::Colon) => {
                self.pos = before;
                self.errors.truncate(errors);
                self.steps.truncate(steps);
                if let Ok(stmt) = self.foreign_binding(start, true) {
                    out.push(stmt);
                    return true;
                }
                return false;
            }
            K::Ident
                if t0 == "class"
                    && same_line
                    && next.kind == K::Ident
                    && matches!(after.kind, K::P(Punct::Colon | Punct::LBrace | Punct::LParen)) =>
            {
                Some((
                    "Nozomi has `struct` and `impl`, not `class`".into(),
                    "write `struct Name` with indented fields, and `impl Name` for its methods",
                ))
            }
            K::Ident
                if matches!(t0, "data" | "public" | "private")
                    && same_line
                    && next.kind == K::Ident
                    && t1 == "class"
                    && same_line_after
                    && after.kind == K::Ident =>
            {
                Some((
                    format!("Nozomi has `struct` and `impl`, not `{t0} class`"),
                    "write `struct Name` with indented fields, and `impl Name` for its methods",
                ))
            }
            K::Ident
                if t0 == "interface"
                    && same_line
                    && next.kind == K::Ident
                    && matches!(after.kind, K::P(Punct::LBrace | Punct::Colon) | K::Indent) =>
            {
                Some(("Nozomi has `trait`, not `interface`".into(), "write `trait Name` with indented `val` methods"))
            }
            K::Ident
                if t0 == "switch" && same_line && !self.line_has_brace_from(before) && self.has_cases_below(before) =>
            {
                self.pos = before;
                self.errors.truncate(errors);
                self.steps.truncate(steps);
                self.python_match(self.peek().span.clone());
                self.skip_line();
                out.push(Stmt::Decl { kind: "foreign", span: self.span_from(start) });
                return true;
            }
            K::Ident if matches!(t0, "import" | "from") && same_line => {
                Some((format!("imports use `use`, not `{t0}`"), IMPORT_HELP))
            }
            K::Kw(Keyword::Type)
                if same_line_after && next.kind == K::Ident && self.src[after.span.clone()] == *"interface" =>
            {
                Some(("Nozomi has `trait`, not `interface`".into(), "write `trait Name` with indented `val` methods"))
            }
            _ => None,
        };

        let Some((msg, help)) = found else { return false };
        self.pos = before;
        self.errors.truncate(errors);
        self.steps.truncate(steps);
        let span = self.peek().span.clone();
        let edits = self.import_of_python(start);
        self.mistake(span, &msg, help, edits);
        self.skip_foreign_block();
        out.push(Stmt::Decl { kind: "foreign", span: self.span_from(start) });
        true
    }

    /// Does the line below the one that starts at `from` begin with a `case`?
    fn has_cases_below(&self, from: usize) -> bool {
        let below = self.toks[from + 1..].iter().find(|t| t.first_on_line);
        below.is_some_and(|t| matches!(&self.src[t.span.clone()], "case" | "default"))
    }

    fn line_has_brace_from(&self, from: usize) -> bool {
        let mut i = from + 1;
        while let Some(t) = self.toks.get(i) {
            match t.kind {
                K::P(Punct::LBrace) => return true,
                K::Newline | K::Indent | K::Dedent | K::Eof => return false,
                _ => i += 1,
            }
        }
        false
    }

    /// A `try` alone in its line, and an `except` below what is further to the right.
    fn at_try_with_except(&self) -> bool {
        if !self.peek_at(1).first_on_line {
            return false;
        }

        let start = self.peek().span.start;
        let line = self.src[..start].rfind('\n').map_or(0, |i| i + 1);
        let width = |text: &str| text.len() - text.trim_start().len();
        let mut below = self.src[start..].lines().skip(1).filter(|l| !l.trim().is_empty());
        let next = below.find(|l| width(l) <= start - line);
        next.is_some_and(|l| ["except", "catch", "finally"].iter().any(|word| l.trim_start().starts_with(word)))
    }

    /// Skips a foreign declaration or block (either `{ ... }` or indented) so it doesn't cascade.
    pub(super) fn skip_foreign_block(&mut self) {
        let mut braces = 0usize;
        let mut had_brace = false;

        while self.kind() != K::Eof {
            match self.kind() {
                K::P(Punct::LBrace) => {
                    braces += 1;
                    had_brace = true;
                    self.bump();
                }
                K::P(Punct::RBrace) if braces > 0 => {
                    braces -= 1;
                    self.bump();
                    if braces == 0 {
                        // Also consume trailing `catch (...) { ... }`, `finally { ... }`, or `while (...)` on the same line.
                        while !matches!(self.kind(), K::Newline | K::Indent | K::Dedent | K::Eof) {
                            if self.kind() == K::P(Punct::LBrace) {
                                braces += 1;
                                self.bump();
                                break;
                            }
                            self.bump();
                        }
                        if braces == 0 {
                            break;
                        }
                    }
                }
                K::Newline | K::Indent | K::Dedent if !had_brace => break,
                _ => {
                    self.bump();
                }
            }
        }

        if !had_brace {
            if self.kind() == K::Indent {
                self.bump();
                self.skip_block();
            }
            // Consume following `except:` / `finally:` indented blocks after `try:`.
            while self.newline_then(|k, text| k == K::Ident && matches!(text, "except" | "catch" | "finally")) {
                self.skip_newlines();
                self.skip_line();
                if self.kind() == K::Indent {
                    self.bump();
                    self.skip_block();
                }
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
                let value = p.expr()?;
                Some(p.several_values(value))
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
            || self.at_p(Punct::Semicolon)
            || self.at_kw(Keyword::If)
            || self.at_kw(Keyword::Else)
            || [RParen, RBracket, RBrace, Comma, Pipe].into_iter().any(|p| self.at_p(p))
    }

    fn while_statement(&mut self, start: usize) -> PResult<Stmt> {
        self.bump();
        let cond = if self.at_kw(Keyword::Let) {
            self.while_let(start)?
        } else {
            self.block_after_parens();
            self.condition()?
        };
        let body = Box::new(self.loop_body(start)?);
        Ok(Stmt::While { cond, body, span: self.span_from(start) })
    }

    pub(super) fn for_statement(&mut self) -> PResult<Stmt> {
        let start = self.peek().span.start;
        let par = self.eat_kw(Keyword::Par);
        self.expect_kw(Keyword::For)?;

        if let Some(result) = self.foreign_for(start) {
            return result;
        }

        if let Some(result) = self.for_as_while(start) {
            return result;
        }

        let first = self.peek().span.start;
        let mutable = self.eat_mut();
        let mut pat = self.node(NodeKind::Pattern, |p| p.pattern_without_commas())?;

        if let (true, PatKind::Bind { mutable, .. }) = (mutable, &mut pat.kind) {
            let is_twice = std::mem::replace(mutable, true);
            pat.span.start = first;

            if is_twice {
                self.mistake(pat.span.clone(), MUT_TWICE, "leave one out", Vec::new());
            }
        }

        if self.at_line_end() {
            let iter = self.missing("expected `in`")?;
            let body = Box::new(iter.clone());
            return Ok(Stmt::For { par, mutable, pat, iter, body, span: self.span_from(start) });
        }

        self.expect_kw(Keyword::In)?;
        let before = std::mem::replace(&mut self.in_condition, true);
        let iter = self.expr();
        self.in_condition = before;
        let iter = iter?;
        let body = self.loop_body(start)?;
        Ok(Stmt::For { par, mutable, pat, iter, body: Box::new(body), span: self.span_from(start) })
    }

    /// `for { … }` and `for i < 5 { … }` of Go.
    #[inline(never)]
    fn for_as_while(&mut self, start: usize) -> Option<PResult<Stmt>> {
        let word = start..start + "for".len();

        if self.toks[self.pos - 1].span != word {
            return None;
        }

        let is_endless = self.at_p(Punct::LBrace) && self.closing_brace().is_some();
        let compares =
            |k| matches!(k, K::P(Punct::Lt | Punct::Gt | Punct::EqEq | Punct::NotEq | Punct::LtEq | Punct::GtEq));

        if is_endless {
            let edits = vec![(word, "while true".to_string())];
            let help = "write `while true`, and indent the lines of the loop below it";
            let brace = self.peek().span.clone();
            let body = self.block_without_braces(brace, "", "a loop without an end is a `while true`", help, edits);
            let cond = Expr { kind: ExprKind::Bool(true), span: start..start };
            return Some(body.map(|body| Stmt::While { cond, body: Box::new(body), span: self.span_from(start) }));
        }

        if self.kind() != K::Ident || !compares(self.peek_at(1).kind) {
            return None;
        }

        let edits = vec![(word.clone(), "while".to_string())];
        self.mistake(word, "a loop with a condition starts with `while`", "write `while`", edits);
        let parts = self.condition().and_then(|cond| Ok((cond, Box::new(self.loop_body(start)?))));
        Some(parts.map(|(cond, body)| Stmt::While { cond, body, span: self.span_from(start) }))
    }

    /// Does a block start `n` tokens from here, or a `:` before one?
    pub(super) fn at_block_after(&self, n: usize) -> bool {
        let has_colon = self.peek_at(n).kind == K::P(Punct::Colon);
        self.peek_at(if has_colon { n + 1 } else { n }).kind == K::Indent
    }

    /// The block of the loop that starts at `start`. Ruby and OCaml have a
    /// `do` before it, and Python a `:`.
    pub(super) fn loop_body(&mut self, start: usize) -> PResult<Expr> {
        if self.at_ident_text("do") || self.at_p(Punct::Colon) || self.at_kw(Keyword::Then) {
            self.leave_out_before_block(self.span_from(start).end, "a loop");
        }

        if self.at_p(Punct::LBrace) {
            return self.block_in_braces("", NO_BRACES, "leave them out, and indent the lines of the loop below it");
        }

        self.block_on_line();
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
            self.missing("expected an indented block")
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

const NO_BRACES: &str = "a loop has no `{ … }` around its lines";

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
