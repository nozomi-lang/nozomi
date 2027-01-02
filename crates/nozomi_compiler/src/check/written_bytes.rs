//! A written ASCII character where a `u8` is wanted, as in `out.push 'T'`.

use super::*;

impl<'a> Checker<'a> {
    /// Says that `e` has to be a `wanted`, before `e` gets its type: the characters that are
    /// written in it are bytes where that asks for a `u8`, and an error about a variant that is
    /// written in it knows the enum.
    pub(super) fn wants(&mut self, e: &'a Expr, wanted: &Ty) {
        if can_hold_wanted(e) {
            self.mark_wanted(e, wanted);
        }
    }

    fn mark_wanted(&mut self, e: &'a Expr, wanted: &Ty) {
        let wanted = self.resolve(wanted);

        let is_enum = |name: &str| self.enums.contains_key(name) && !matches!(name, "Option" | "Result");

        match (&e.kind, &wanted) {
            (ExprKind::Variant(_) | ExprKind::Struct { .. }, Ty::Con(name, _)) if is_enum(name) => {
                self.wanted_enums.insert(e.span.clone(), wanted);
            }
            (ExprKind::Call(f, _), Ty::Con(name, _)) if matches!(f.kind, ExprKind::Variant(_)) && is_enum(name) => {
                self.wanted_enums.insert(f.span.clone(), wanted);
            }
            (ExprKind::Char(_), Ty::Con(name, _)) if name == "u8" => _ = self.wanted_bytes.insert(e.span.clone()),
            (ExprKind::Ref { expr: of, .. } | ExprKind::Move(of) | ExprKind::Unsafe(of), t) => self.mark_wanted(of, t),
            (ExprKind::Array(items), Ty::Con(name, of)) if name == "Vector" => {
                items.iter().for_each(|item| self.mark_wanted(item, &of[0]));
            }
            (ExprKind::Tuple(items), Ty::Tuple(types)) => {
                items.iter().zip(types).for_each(|(item, t)| self.mark_wanted(item, t));
            }
            (ExprKind::Call(f, args), Ty::Con(name, of)) => {
                let inside = match (&f.kind, name.as_str()) {
                    (ExprKind::Name(made), "Option") if made == "Some" => &of[0],
                    (ExprKind::Name(made), "Result") if made == "Ok" => &of[0],
                    (ExprKind::Name(made), "Result") if made == "Err" => &of[1],
                    _ => return,
                };

                args.iter().for_each(|a| self.mark_wanted(&a.value, inside));
            }
            (ExprKind::Closure { body, .. }, Ty::Fn(_, gives)) => self.mark_wanted(body, gives),
            (ExprKind::Function(arms), Ty::Fn(_, gives)) => {
                arms.iter().for_each(|arm| self.mark_wanted(&arm.body, gives))
            }
            (ExprKind::Match { arms, .. }, t) => arms.iter().for_each(|arm| self.mark_wanted(&arm.body, t)),
            (ExprKind::If { then, else_: Some(other), .. } | ExprKind::IfLet { then, else_: Some(other), .. }, t) => {
                self.mark_wanted(then, t);
                self.mark_wanted(other, t);
            }
            (ExprKind::Block(stmts), t) => {
                if let Some(Stmt::Expr(last)) = stmts.last() {
                    self.mark_wanted(last, t);
                }
            }
            _ => {}
        }
    }

    /// The same for what `f` gets if that is an `xs.extend`, which takes any items.
    pub(super) fn wants_items(&mut self, f: &Span, args: &'a [Arg]) {
        let Some(Deferred::Items { elem, span, .. }) = self.deferred.last() else { return };

        if span == f {
            let items = Ty::Con("Vector".into(), vec![elem.clone()]);
            args.iter().for_each(|a| self.wants(&a.value, &items));
        }
    }

    /// The type of a written character.
    pub(super) fn written_char(&mut self, c: char, span: &Span) -> Ty {
        if !self.wanted_bytes.contains(span) {
            return con("char");
        }

        self.fits_byte(c, span);
        self.int_ops.push((span.clone(), con("u8")));
        con("u8")
    }

    /// `e` gives this written character, and nothing has said yet that it has to be a byte.
    pub(super) fn note_char(&mut self, e: &'a Expr, t: &Ty) {
        let last = last_expr(e);

        if matches!(last.kind, ExprKind::Char(_)) && *t == con("char") {
            self.written_chars_of.entry(last.span.clone()).or_default().push(e);
        }
    }

    /// Is a `char` at this place a written one that can be the `u8` that is wanted there?
    pub(super) fn becomes_byte(&mut self, expected: &Ty, found: &Ty, span: &Span) -> bool {
        if !matches!(found, Ty::Con(name, _) if name == "char") || self.resolve(expected) != con("u8") {
            return false;
        }

        let Some(all) = self.written_chars_of.remove(span) else { return false };

        for e in all {
            self.expr_types.insert(e, con("u8"));

            if let ExprKind::Char(c) = e.kind {
                self.fits_byte(c, span);
            }
        }

        self.int_ops.push((span.clone(), con("u8")));
        true
    }

    /// Has `e` the type of a written character only because nothing beside it has another? `of` is
    /// what all of them have to be.
    pub(super) fn waits_as_char(&self, e: &Expr, t: &Ty, of: &Ty) -> bool {
        let is_written = matches!(last_expr(e).kind, ExprKind::Char(_)) && *t == con("char");
        is_written && matches!(self.resolve(of), Ty::Var(v) if self.vars[v as usize].kind == Kind::Any)
    }

    /// The written characters before a value of this type wait no longer, unless it is a byte:
    /// beside that, they will be bytes too.
    pub(super) fn chars_before(&mut self, chars: &mut Vec<Span>, next: &Ty, of: &Ty) {
        if self.resolve(next) != con("u8") {
            chars.drain(..).for_each(|span| self.expect_beside(of, &con("char"), &span));
        }
    }

    fn fits_byte(&mut self, c: char, span: &Span) {
        if !c.is_ascii() {
            let message = format!("`{c:?}` takes {} bytes, so it can't be a `u8`", c.len_utf8());
            self.error("type-mismatch", span, message).help = Some(format!("`\"{c}\".bytes` gives its bytes"));
        }
    }

    /// Is this a written character that is compared with a `u8`, as in `byte == '*'`? Then it
    /// is a byte too.
    pub(super) fn is_byte(&mut self, written: &'a Expr, other: &Ty) -> bool {
        let ExprKind::Char(c) = written.kind else { return false };

        if self.resolve(other) != con("u8") {
            return false;
        }

        if !c.is_ascii() {
            let message = format!("`{c:?}` takes {} bytes, so it can't be compared with a `u8`", c.len_utf8());
            self.error("type-mismatch", &written.span, message).help =
                Some("compare characters, which `text.chars` gives, or look for it with `text.find`".into());
        }

        self.expr_types.insert(written, con("u8"));
        self.int_ops.push((written.span.clone(), con("u8")));
        true
    }
}

/// Is a character written in `e` or in what it can give? Most have none, which is seen without
/// a look at their type.
fn can_hold_wanted(e: &Expr) -> bool {
    use ExprKind::*;
    let any = |items: &[Expr]| items.iter().any(can_hold_wanted);
    let in_arms = |arms: &[Arm]| arms.iter().any(|arm| can_hold_wanted(&arm.body));

    match &e.kind {
        Char(_) | Variant(_) => true,
        Struct { name, .. } => name[0].starts_with('.'),
        Ref { expr: of, .. } | Move(of) | Unsafe(of) | Closure { body: of, .. } => can_hold_wanted(of),
        Array(items) | Tuple(items) => any(items),
        Call(f, _) if matches!(f.kind, Variant(_)) => true,
        Call(f, args) => matches!(f.kind, Name(_)) && args.iter().any(|a| can_hold_wanted(&a.value)),
        Function(arms) | Match { arms, .. } => in_arms(arms),
        If { then, else_: Some(other), .. } | IfLet { then, else_: Some(other), .. } => {
            can_hold_wanted(then) || can_hold_wanted(other)
        }
        Block(stmts) => matches!(stmts.last(), Some(Stmt::Expr(last)) if can_hold_wanted(last)),
        _ => false,
    }
}
