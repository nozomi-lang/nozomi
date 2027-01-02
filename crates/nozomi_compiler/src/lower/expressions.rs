//! Expressions, operators and closures.

use super::rust_calls::{opened, with_own_iterator};
use super::walks::locals;
use super::*;
use crate::check::missing_fields;
use crate::rust_crates::{has_future, has_unnamed, is_error_trait, why_private};
use nozomi_syntax::parser::{as_operator, spec_help};

impl<'a> Lowerer<'a> {
    /// A number, a bool or a char, by value.
    pub(super) fn scalar(&mut self, e: E<'a>) -> Expr {
        let x = self.expr(e, None);
        let t = x.ty.strip().clone();
        self.own_as(x, &t)
    }

    /// Lower an expression. The result is a place (not read yet) or a value.
    /// `want` guides closures and branches; it isn't enforced here.
    pub(super) fn expr(&mut self, e: E<'a>, want: Option<&Ty>) -> Expr {
        let span = &e.span;

        match &e.kind {
            ExprKind::Unit => unit(span),
            ExprKind::Bool(b) => ex(Kind::Bool(*b), Ty::Bool, span),
            ExprKind::Int(n, _) => ex(Kind::Int(*n), self.type_of(e), span),
            ExprKind::Float(double, single, _) => {
                let ty = match self.type_of(e) {
                    Ty::Unit => Ty::Float("f64"),
                    t => t,
                };

                let f = if ty == Ty::Float("f32") { f64::from(*single) } else { *double };
                ex(Kind::Float(f), ty, span)
            }
            ExprKind::Char(c) => match self.type_of(e) {
                byte @ Ty::Int(_) => ex(Kind::Int(u32::from(*c).into()), byte, span),
                _ => ex(Kind::Char(*c), Ty::Char, span),
            },
            ExprKind::Str(parts) => self.string(parts, span),
            ExprKind::Bytes(b) => {
                let items = b.iter().map(|b| ex(Kind::Int((*b).into()), Ty::Int("u8"), span)).collect();
                ex(Kind::Vector(items), vector(Ty::Int("u8")), span)
            }
            ExprKind::Tagged { .. } => {
                self.unsupported(span, "a tagged string");
                unit(span)
            }
            ExprKind::Await(x) => {
                let x = self.expr(x, None);
                self.awaited(x, span)
            }
            ExprKind::Name(_) | ExprKind::Variant(_) | ExprKind::Field(..) => self.apply(e, vec![], None, e, want),
            ExprKind::Call(f, args) => {
                let args = args.iter().map(|a| (a.label.clone(), Arg::Ast(&a.value))).collect();
                self.apply(f, args, None, e, want)
            }
            ExprKind::Binary(op, a, b) => self.binary(*op, a, b, e, want),
            ExprKind::Unary(op, a) => match op {
                UnOp::Neg => {
                    if let ExprKind::Int(n, _) = &a.kind {
                        return ex(Kind::Int(-*n), self.type_of(a), span);
                    }

                    let x = self.expr(a, None);

                    if self.has_rust_operator(NEG, &x.ty) {
                        return self.rust_operator(NEG, vec![x], span);
                    }

                    let t = x.ty.strip().clone();
                    let x = self.own_as(x, &t);
                    ex(Kind::Neg(bx(x)), t, span)
                }
                UnOp::Not => {
                    let x = self.expr(a, None);

                    if self.has_rust_operator(NOT, &x.ty) {
                        return self.rust_operator(NOT, vec![x], span);
                    }

                    let t = x.ty.strip().clone();
                    let x = self.own_as(x, &t);
                    ex(Kind::Not(bx(x)), t, span)
                }
                UnOp::Deref => {
                    let x = self.expr(a, None);

                    if let Some(target) = self.rust_target(&x, false, span) {
                        return deref_all(target);
                    }

                    if let Ty::Ptr(t, mutable) = x.ty.strip().clone() {
                        let x = self.own_as(x, &Ty::Ptr(t.clone(), mutable));
                        let ty = if mutable { Ty::RefMut(t) } else { Ty::Ref(t) };
                        return deref(ex(
                            Kind::Std(if mutable { "ptr.place_mut" } else { "ptr.place" }, vec![x]),
                            ty,
                            span,
                        ));
                    }

                    deref(x)
                }
            },
            ExprKind::Ref { mutable, expr } => {
                let x = if *mutable { self.changing(expr) } else { self.expr(expr, None) };

                if !matches!(x.ty.strip(), Ty::Stored(_)) {
                    self.by_name_alone(expr, "&", span);
                }

                self.and_signs.insert(x.span.start, span.start..x.span.start);

                match want {
                    Some(Ty::RefMut(to)) if *mutable => self.borrow_mut_to(x, to),
                    _ if *mutable => self.borrow_mut_of_place(x),
                    _ => self.borrow(x),
                }
            }
            ExprKind::Dyn(x) => {
                let to = self.type_of(e);
                let x = self.expr(x, None);
                self.as_dyn(x, to)
            }
            ExprKind::Unsafe(x) => self.expr(x, want),
            ExprKind::Move(x)
                if matches!(x.kind, ExprKind::Closure { .. } | ExprKind::Function(_)) && as_operator(x).is_none() =>
            {
                self.move_closure(x, want)
            }
            ExprKind::Move(x) => {
                self.by_name_alone(x, "move", span);
                let x = self.expr(x, None);
                let x = if matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)) { deref_all(x) } else { x };
                self.take(x)
            }
            ExprKind::Index(base, idx) => {
                let b = self.expr(base, None);

                if is_rust(b.ty.strip()) {
                    let i = self.places(idx);
                    return self.rust_index(b, i, false, span);
                }

                let b = deref_all(b);

                // Numbers in a list of Rust are lent, and anything else is copied.
                if let Some((there, item)) = list_in_rust(&b).filter(|(_, t)| !matches!(t, RustTy::Prim(_))) {
                    let i = self.places(idx);
                    return self.part_in_rust(there, &item, i, span);
                }

                if let (ExprKind::Range { start, end, .. }, Ty::Vector(_)) = (&idx.kind, b.ty.clone()) {
                    if matches!(end.kind, ExprKind::End) {
                        let start = self.scalar(start);
                        return self.part_of(b, start, true, span);
                    }
                }

                let i = self.scalar(idx);

                if i.span.start != idx.span.start {
                    self.notes.piped_indexes.insert(i.span.clone(), idx.span.clone());
                }

                if let Ty::Lanes(of, _) = b.ty {
                    let (x, of) = (self.take(b), self.named(of, vec![]));
                    return ex(Kind::Std("lanes.at", vec![x, i]), of, &idx.span);
                }

                if let Ty::Named(n, _) = &b.ty {
                    if self.indexes_text(n) {
                        return self.index_text(b, i, span);
                    }

                    if let Some(&(def, _)) =
                        self.t.methods.get(n).and_then(|ms| ms.iter().find(|m| m.0.name == "index_place"))
                    {
                        let actual = vec![b.ty.clone(), i.ty.clone()];
                        let (name, params, _) = self.instance(def, Some(n.clone().into()), None, actual, None);
                        let i = self.same_borrows(i, &params[1]);
                        self.notes.index_places.insert(b.ty.clone(), name);
                        return ex(Kind::Index(bx(b), bx(i)), self.type_of(e), span);
                    }
                }

                let Ty::Vector(t) = b.ty.clone() else {
                    self.unsupported(span, "this index");
                    return unit(span);
                };

                if let Ty::Range(_) = i.ty {
                    return self.part_of(b, i, false, span);
                }

                let b = if b.is_list_of_numbers() { deref(self.borrow(b)) } else { b };

                if is_place(&b) {
                    return ex(Kind::Index(bx(b), bx(i)), *t, span);
                }

                // An element of a temporary. `constants.rs` reads it where it is, if it can.
                let list = Expr { span: span.clone(), ..self.temp_mut(b) };
                ex(Kind::Std("vector.remove", vec![list, i]), *t, &idx.span)
            }
            ExprKind::Tuple(items) => {
                let xs: Vec<Expr> = items
                    .iter()
                    .enumerate()
                    .map(|(i, x)| {
                        let w = match want {
                            Some(Ty::Tuple(ts)) => ts.get(i).cloned(),
                            _ => self.part_starts_with(x),
                        };

                        if let Some(w @ Ty::RefMut(_)) = &w {
                            return self.put(x, w, Inside::Tuple);
                        }

                        let y = self.expr(x, w.as_ref());

                        if w.is_none() {
                            self.keep_guard(x);
                        }

                        match w {
                            Some(w) => self.own_as(y, &w),
                            // The same without a written type.
                            None if matches!(&y.ty, Ty::RefMut(t) if !self.is_copy(t)) => {
                                self.put(x, &y.ty, Inside::Tuple)
                            }
                            None => {
                                let t = match &y.ty {
                                    // A number behind a name is copied, as in `let x = n`.
                                    Ty::RefMut(t) if matches!(x.kind, ExprKind::Name(_)) && self.is_copy(t) => {
                                        (**t).clone()
                                    }
                                    t => t.clone().stored(),
                                };
                                self.own_as(y, &t)
                            }
                        }
                    })
                    .collect();
                let ty = Ty::Tuple(xs.iter().map(|x| x.ty.clone()).collect());
                ex(Kind::Tuple(xs), ty, span)
            }
            ExprKind::Array(items) => {
                let elem = match want {
                    Some(Ty::Vector(t)) => (**t).clone(),
                    _ => match self.held_type(e) {
                        Ty::Vector(t) => *t,
                        _ => Ty::Unit,
                    },
                };

                self.note_borrows_beside(&items.iter().collect::<Vec<_>>());
                let xs = items.iter().map(|i| self.put(i, &elem, Inside::List)).collect();
                ex(Kind::Vector(xs), vector(elem), span)
            }
            ExprKind::Struct { name, fields } => {
                let ty = match want {
                    Some(_) => self.wanted(e, want).unwrap_or_else(|| self.type_of(e)),
                    None => self.held_type(e),
                };

                if is_rust(&ty) {
                    return self.rust_record(name[0].strip_prefix('.'), fields, ty, span);
                }

                let vs = self.variants(&ty);
                let variant = name[0].strip_prefix('.');
                let Some(def) = vs.into_iter().find(|v| variant.is_none_or(|n| v.name == n)) else { return unit(span) };
                let mut out = Vec::new();

                for (f, fe) in fields {
                    let Some(fd) = def.fields.iter().find(|d| d.name == *f) else { continue };
                    let x = self.put(fe, &fd.ty, Inside::Field(&ty, def.name.as_str(), f));
                    out.push((f.clone(), x));
                }

                self.can_be_kept(&ty, span);

                if variant.is_none() {
                    return ex(Kind::Struct(out), ty, span);
                }

                // Evaluate in the order written, store in the order declared.
                let mut stmts = Vec::new();
                let mut names = HashMap::new();

                for (f, x) in out {
                    let n = self.fresh("field");
                    self.cx.vars.insert(n.clone(), Var { ty: x.ty.clone(), mutable: false, param: None });
                    stmts.push(Stmt::Let { pat: Pat::Bind(n.clone(), x.ty.clone(), false), value: x, else_: None });
                    names.insert(f, n);
                }

                let declared = def.fields.iter().map(|f| f.name.as_str());
                let missing: Vec<&str> = declared.filter(|f| !names.contains_key(*f)).collect();

                if !missing.is_empty() {
                    self.error("type-mismatch", span, missing_fields(&missing, None));
                    return unit(span);
                }

                let mut payload = Vec::new();

                for f in &def.fields {
                    let Some(n) = names.get(&f.name) else { continue };
                    let p = self.local(n, span);
                    payload.push(self.own_as(p, &f.ty));
                }

                let v = ex(Kind::Variant(def.name.clone(), payload), ty.clone(), span);
                ex(Kind::Block(stmts, Some(bx(v))), ty, span)
            }
            ExprKind::RecordUpdate { base, fields } => {
                let b = self.expr(base, None);
                let ty = b.ty.strip().clone();
                let mut b = self.own_as(b, &ty);

                if is_rust(&ty) {
                    return self.rust_update(b, fields, span);
                }

                let def = self.variants(&ty).into_iter().next();
                let mut out = Vec::new();

                for (f, fe) in fields {
                    let Some(fd) = def.as_ref().and_then(|d| d.fields.iter().find(|d| d.name == *f)) else { continue };
                    let x = self.put(fe, &fd.ty, Inside::Field(&ty, "", f));
                    out.push((f.clone(), x));
                }

                let before = self.read_before(&mut b, &mut out);
                after(before, ex(Kind::Update(bx(b), out), ty, span))
            }
            ExprKind::Closure { params, body, .. } => self.closure(e, want, |l, ps, ret| {
                let mut stmts = Vec::new();

                for (p, x) in params.iter().zip(ps) {
                    let value = match x.ty.clone() {
                        Ty::RefMut(to) => l.borrow_mut_to(x, &to),
                        _ => l.take(x),
                    };
                    let pat = l.pat(p, &value.ty.clone());
                    stmts.push(Stmt::Let { pat, value, else_: None });
                }

                let b = l.tail(body, ret);
                ex(Kind::Block(stmts, Some(bx(b))), ret.clone(), &body.span)
            }),
            ExprKind::Function(arms) => self.closure(e, want, |l, mut ps, ret| {
                let subject = l.take(ps.remove(0));
                l.arms(subject, false, arms, ret, span)
            }),
            ExprKind::If { cond, then, else_ } => {
                let ty = self.branch_type(e, want);
                let c = self.scalar(cond);
                let t = self.tail(then, &ty);
                let el = else_.as_ref().map(|x| bx(self.tail(x, &ty)));
                ex(Kind::If(bx(c), bx(t), el), ty, span)
            }
            ExprKind::IfLet { pat, value, then, else_ } => {
                let ty = self.branch_type(e, want);
                let mut subject = self.subject(value, names_a_rest(pat));
                let there = self.named_in_some(&mut subject, &[pat]);
                self.while_in_rust(subject, |l, subject| {
                    let is_copy = is_looked_at(value, &subject);
                    l.names_from(pat, value);
                    let mut arms = Vec::new();

                    for p in alternatives(pat) {
                        let sty = subject.ty.clone();
                        arms.push(l.scoped(|l| {
                            l.from = l.lent_by(&subject, "`if let`");
                            l.from_text = l.whole_of(&subject);
                            l.sees_lent = has_lent_copy(&subject, matches!(p.kind, PatKind::Slice { .. }));
                            let pat = l.with_place(&there, |l| l.arm_pat(&p, &sty, is_copy));
                            (l.from, l.from_text, l.sees_lent) = (None, None, false);
                            crate::core::Arm { pat, guard: None, body: l.tail(then, &ty) }
                        }));
                    }

                    let body = match else_ {
                        Some(x) => l.tail(x, &ty),
                        None => unit(span),
                    };

                    arms.push(crate::core::Arm { pat: Pat::Wild, guard: None, body });
                    ex(Kind::Match(bx(subject), arms), ty, span)
                })
            }
            ExprKind::Match { scrutinee, arms } => {
                let ty = self.branch_type(e, want);
                let mut subject = self.subject(scrutinee, arms.iter().any(|arm| names_a_rest(&arm.pat)));
                let has_guard = arms.iter().any(|arm| arm.guard.is_some());
                let pats: Vec<&APat> = arms.iter().map(|arm| &arm.pat).collect();
                let there = if has_guard { None } else { self.named_in_some(&mut subject, &pats) };
                self.while_in_rust(subject, |l, subject| {
                    let is_copy = is_looked_at(scrutinee, &subject);
                    arms.iter().for_each(|arm| l.names_from(&arm.pat, scrutinee));
                    l.arms_with(subject, is_copy, arms, &there, &ty, span)
                })
            }
            ExprKind::Block(stmts) => {
                let ty = self.branch_type(e, want);
                self.block(stmts, &ty, span)
            }
            ExprKind::Try { expr, label } => {
                let x = self.expr(expr, None);
                self.try_(x, label.as_ref(), span)
            }
            ExprKind::End => {
                self.unsupported(span, "a range without an end here");
                unit(span)
            }
            ExprKind::Range { start, end, inclusive } => {
                let (a, b) = (self.scalar(start), self.scalar(end));
                let t = a.ty.clone();

                if matches!(t.strip(), Ty::Float(_) | Ty::Str) && !self.rust_ranges.contains(&span.start) {
                    self.error("type-mismatch", span, format!("a range needs an integer, found `{}`", t.strip()));
                    return unit(span);
                }

                ex(Kind::Range(bx(a), bx(b), *inclusive), Ty::Range(bx(t)), span)
            }
            ExprKind::Todo => ex(Kind::Todo, want.cloned().unwrap_or(Ty::Unit), span),
            ExprKind::Exit(code) => {
                let code = self.expr(code, Some(&Ty::Int("u8".into())));
                ex(Kind::Exit(bx(code)), want.cloned().unwrap_or(Ty::Unit), span)
            }
        }
    }

    pub(super) fn branch_type(&mut self, e: E<'a>, want: Option<&Ty>) -> Ty {
        match want {
            Some(t) => t.clone(),
            None => {
                let ty = self.held_type(e);
                let sides = sides_of(e);
                self.note_borrows_beside(&sides);

                if ty == Ty::Str {
                    self.sides(e);
                }

                ty
            }
        }
        .stored()
    }

    /// The value of a `match`: a place is borrowed, `&mut` and `move` do as
    /// they say. With a `..rest` in a pattern a new value is borrowed too.
    pub(super) fn subject(&mut self, e: E<'a>, has_rest: bool) -> Expr {
        if let ExprKind::Tuple(items) = &e.kind {
            let xs: Vec<Expr> = items.iter().map(|i| self.subject(i, has_rest)).collect();
            let ty = Ty::Tuple(xs.iter().map(|x| x.ty.clone()).collect());
            return ex(Kind::Tuple(xs), ty, &e.span);
        }

        let x = self.changed_in_rust(e).unwrap_or_else(|| self.expr(e, None));
        let x = self.borrow_place(x);
        if has_rest {
            self.lent_whole(x, e)
        } else {
            x
        }
    }

    /// A new value stays whole for the parts of it that a pattern names.
    pub(super) fn lent_whole(&mut self, x: Expr, written: E<'a>) -> Expr {
        let is_moved = matches!(written.kind, ExprKind::Move(_));
        let is_new = !matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)) && !self.is_copy(&x.ty);
        if is_new && !is_moved {
            self.borrow(x)
        } else {
            x
        }
    }

    pub(super) fn temp_mut(&mut self, e: Expr) -> Expr {
        let (ty, span) = (Ty::RefMut(bx(e.ty.clone())), e.span.clone());
        ex(Kind::RefMut(bx(e)), ty, &span)
    }

    pub(super) fn string(&mut self, parts: &'a [StrPart], span: &Span) -> Expr {
        match parts {
            [] => return ex(Kind::Str(String::new()), Ty::Str, span),
            [StrPart::Text(s)] => return ex(Kind::Str(s.clone()), Ty::Str, span),
            _ => {}
        }

        let mut out = Vec::new();

        for p in parts {
            match p {
                StrPart::Text(s) => out.push(Part::Text(s.clone())),
                StrPart::Hole { expr, .. } if matches!(self.type_of(expr), Ty::Fn(..)) => {
                    out.push(Part::Text("<function>".into()));
                }
                StrPart::Hole { expr, spec } => {
                    let x = self.expr(expr, None);

                    if let Some(s) = spec.as_deref().filter(|s| s.ends_with(['x', 'X'])) {
                        let t = x.ty.strip();

                        // For a type of a crate, it is up to Rust.
                        if !matches!(t, Ty::Int(_) | Ty::Error) && !is_rust(t) {
                            let message = format!("`{s}` in a format spec needs an integer, found `{t}`");
                            self.error("type-mismatch", &expr.span, message);
                        }
                    }

                    let x = if spec.as_deref().is_some_and(|s| s.ends_with('?')) {
                        self.showable(&x);
                        self.borrow(x)
                    } else {
                        self.displayed(x)
                    };

                    if let Some(s) = spec {
                        if parse_spec(s).is_none() {
                            let e = self.error("format-spec", &expr.span, format!("`{s}` is not a format spec"));
                            e.help = Some(spec_help().into());
                        }
                    }

                    out.push(Part::Hole(x, spec.clone()));
                }
            }
        }

        ex(Kind::Format(out), Ty::Str, span)
    }

    /// A borrow of something with a built-in text form: a type with its own
    /// `Display` is turned into a string first.
    pub(super) fn displayed(&mut self, x: Expr) -> Expr {
        self.showable(&x);
        let Some(fmt) = self.own_display(&x.ty) else { return self.borrow(x) };
        let text = self.shown_by(fmt, x);
        self.borrow(text)
    }

    /// Rust writes the types in a struct, so each needs a name.
    pub(super) fn can_be_kept(&mut self, of: &Ty, span: &Span) {
        if has_unnamed(of) {
            let why = why_private(of).unwrap_or("a part of its type has no name".into());
            let message = format!("a `{of}` can't be made, because {why}");
            self.error("unsupported", span, message).help =
                Some("use such a value in the function that makes it".into());
        }
    }

    fn showable(&mut self, x: &Expr) {
        self.showable_type(&x.ty, &x.span);
    }

    pub(super) fn showable_type(&mut self, t: &Ty, span: &Span) {
        if has_unnamed(t) || has_future(t) {
            let why = why_private(t).unwrap_or("a part of its type has no name".into());
            let message = format!("a `{}` can't be shown, because {why}", t.strip());
            self.error("unsupported", span, message);
        }
    }

    /// The `fmt` of a type's own `Display`.
    pub(super) fn own_display(&self, t: &Ty) -> Option<&'a FnDef> {
        let Ty::Named(n, _) = t.strip() else { return None };
        let methods = self.t.methods.get(n)?;
        methods.iter().find(|(f, tr)| f.name == "fmt" && tr.as_deref() == Some("Display")).map(|m| m.0)
    }

    pub(super) fn shown_by(&mut self, fmt: &'a FnDef, x: Expr) -> Expr {
        let span = x.span.clone();
        let of = x.ty.strip().clone();
        let owner = if let Ty::Named(n, _) = &of { Some(n.clone().into()) } else { None };

        if is_foreign(fmt) {
            return self.call_rust(fmt, owner, Some(x), vec![], None, None, &span);
        }

        let (fmt, params, text) = self.instance(fmt, owner, None, vec![of], None);
        let arg = self.own_as(x, &params[0]);
        ex(Kind::Call(fmt, vec![arg]), text, &span)
    }

    // ------------------------------------------------------------- operators

    pub(super) fn operate(&mut self, op: BinOp, a: Expr, b: Expr, span: &Span) -> Expr {
        use BinOp::*;

        match op {
            Eq | Ne
                if a.ty.strip() != b.ty.strip()
                    && (is_rust(a.ty.strip()) || is_rust(b.ty.strip()))
                    && self.has_operator(EQ, &[&a, &b], span) =>
            {
                let same = self.rust_operator(EQ, vec![a, b], span);
                if op == Eq {
                    same
                } else {
                    ex(Kind::Not(bx(same)), Ty::Bool, span)
                }
            }
            Eq | Ne | Lt | Le | Gt | Ge => {
                let (a, b) = (self.borrow(a), self.borrow(b));
                ex(Kind::Compare(op, bx(a), bx(b)), Ty::Bool, span)
            }
            _ if self.has_rust_operator(op.text(), &a.ty) || is_rust(b.ty.strip()) => {
                self.rust_operator(op.text(), vec![a, b], span)
            }
            Sub if matches!(a.ty.strip(), Ty::Named(name, _) if name == crate::link::INSTANT) => {
                let t = a.ty.strip().clone();
                let (args, actual) = (vec![self.own_as(a, &t), self.own_as(b, &t)], vec![t.clone(), t]);
                let duration = self.named(crate::link::DURATION, vec![]);
                self.library_method(crate::link::INSTANT, "since", args, actual, &duration.clone(), duration, span)
            }
            Mul | Div if [&a, &b].iter().any(|x| is_duration(x.ty.strip())) => {
                let [x, y] = [&a, &b].map(|x| x.ty.strip().clone());
                let t = if is_duration(&x) { x.clone() } else { y.clone() };
                let (a, b) = (self.own_as(a, &x), self.own_as(b, &y));
                ex(Kind::Arith(op, bx(a), bx(b), false), t, span)
            }
            _ => {
                let t = a.ty.strip().clone();
                let (a, b) = (self.own_as(a, &t), self.own_as(b, &t));

                match op {
                    And if t == Ty::Bool => ex(Kind::And(bx(a), bx(b)), t, span),
                    Or if t == Ty::Bool => ex(Kind::Or(bx(a), bx(b)), t, span),
                    _ => ex(Kind::Arith(op, bx(a), bx(b), false), t, span),
                }
            }
        }
    }

    pub(super) fn binary(&mut self, op: BinOp, a: E<'a>, b: E<'a>, e: E<'a>, want: Option<&Ty>) -> Expr {
        let span = &e.span;

        if op == BinOp::Pipe {
            let (awaiting, label) = match &b.kind {
                ExprKind::Try { expr, label } => (&**expr, Some(label.as_ref())),
                _ => (b, None),
            };

            let (step, awaits) = match &awaiting.kind {
                ExprKind::Await(step) => (&**step, true),
                _ => (awaiting, false),
            };

            // `x |> f a` is `f x a`.
            let (f, mut args): (E<'a>, Args<'a>) = match &step.kind {
                ExprKind::Call(f, args) => (f, args.iter().map(|x| (x.label.clone(), Arg::Ast(&x.value))).collect()),
                _ => (step, vec![]),
            };

            args.insert(0, (None, Arg::Ast(a)));
            let is_made = self.is_made(f);

            let mut r = match (awaits, label) {
                (true, _) => self.apply(f, args, None, step, None),
                (false, Some(_)) => self.apply(f, args, None, b, None),
                (false, None) => self.apply(f, args, None, e, want),
            };

            if is_made {
                self.left_first(&mut r, &a.span);
            }

            if awaits {
                r = self.awaited(r, span);
            }

            return match label {
                Some(l) => self.try_(r, l, span),
                None => r,
            };
        }

        if matches!(op, BinOp::Shr | BinOp::Compose) && matches!(self.type_of(e), Ty::Fn(..)) {
            return self.joined(a, b, e, want);
        }

        if matches!(op, BinOp::Eq | BinOp::Ne) {
            // `ages.get name == Some age`, where `age` is a borrow too.
            let is_some =
                |e: E| matches!(&e.kind, ExprKind::Call(f, _) if matches!(&f.kind, ExprKind::Name(n) if n == "Some"));
            // A tuple with texts can't become one with borrows: `line.split_once "=" == Some pair`.
            let like = |l: &mut Self, e: E<'a>, x: &Expr| {
                let is_pair = match &e.kind {
                    ExprKind::Call(_, args) if is_some(e) => args.iter().any(|a| {
                        !matches!(a.value.kind, ExprKind::Tuple(_)) && matches!(l.type_of(&a.value), Ty::Tuple(_))
                    }),
                    _ => false,
                };
                (!is_pair).then(|| x.ty.strip().clone())
            };

            let (x, y) = if is_some(a) {
                let y = self.expr(b, None);
                let want = like(self, a, &y);
                (self.expr(a, want.as_ref()), y)
            } else {
                let x = self.expr(a, None);
                let want = like(self, b, &x);
                let y = self.expr(b, want.as_ref());
                (x, y)
            };

            if matches!((x.ty.strip(), y.ty.strip()), (Ty::Float(_), Ty::Float(_))) {
                self.equal_floats(span);
            }

            return self.operate(op, x, y, span);
        }

        let (x, y) = (self.expr(a, None), self.expr(b, None));
        self.operate(op, x, y, span)
    }

    pub(super) fn try_(&mut self, x: Expr, label: Option<&'a TryLabel>, span: &Span) -> Expr {
        let x = if matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)) { deref_all(x) } else { x };
        let x = self.take(x);
        let (x, iterator) = with_own_iterator(x);
        let ret = self.cx.ret.last().cloned().unwrap_or(Ty::Unit);

        let (good, bad, ok, failure) = match &x.ty {
            Ty::Option(t) => ("Some", "None", (**t).clone(), None),
            Ty::Result(t, e) => ("Ok", "Err", (**t).clone(), Some((**e).clone())),
            _ => {
                self.unsupported(span, "this `try`");
                return unit(span);
            }
        };

        let vs = self.variants(&x.ty);
        let variant = |n: &str| vs.iter().find(|v| v.name == n).unwrap().clone();
        let value = self.fresh("value");
        let error = self.fresh("error");
        let good_arm = crate::core::Arm {
            pat: Pat::Variant(x.ty.clone(), variant(good), vec![Pat::Bind(value.clone(), ok.clone(), false)]),
            guard: None,
            body: ex(Kind::Move(bx(ex(Kind::Local(value), ok.clone(), span))), ok.clone(), span),
        };
        let err_value = failure
            .as_ref()
            .map(|t| ex(Kind::Move(bx(ex(Kind::Local(error.clone()), t.clone(), span))), t.clone(), span));
        let target = match &ret {
            Ty::Result(_, e) => (**e).clone(),
            _ => Ty::Unit,
        };

        let returned = match (label, err_value) {
            (None, None) => ex(Kind::Variant("None".into(), vec![]), ret.clone(), span),
            (None, Some(e)) => {
                let e = self.convert_error(e, &target, span);
                ex(Kind::Variant("Err".into(), vec![e]), ret.clone(), span)
            }
            (Some(TryLabel::Context(c)), e) => {
                let c = self.expr(c, Some(&Ty::Str));
                let mut parts = vec![Part::Hole(self.displayed(c), None)];

                if let Some(e) = e {
                    parts.push(Part::Text(": ".into()));
                    parts.push(Part::Hole(self.displayed(e), None));
                }

                let m = ex(Kind::Format(parts), Ty::Str, span);
                let e = if target == Ty::Str { m } else { ex(Kind::Std("error.new", vec![m]), Ty::Error, span) };
                ex(Kind::Variant("Err".into(), vec![e]), ret.clone(), span)
            }
            (Some(TryLabel::Error(e)), _) => {
                let e = self.made_error(e, &target, span);
                ex(Kind::Variant("Err".into(), vec![e]), ret.clone(), span)
            }
            (Some(TryLabel::Variant { name, payload }), e) => {
                let def = self.variants(&target).into_iter().find(|v| v.name == *name);
                let field = def.and_then(|d| d.fields.first().map(|f| f.ty.clone()));

                let payload = match (payload, e, field) {
                    (Some(p), _, Some(t)) => vec![self.tail(p, &t)],
                    (None, Some(e), Some(_)) => vec![e],
                    _ => vec![],
                };

                let v = ex(Kind::Variant(name.clone(), payload), target.clone(), span);
                ex(Kind::Variant("Err".into(), vec![v]), ret.clone(), span)
            }
        };

        let subs = failure.map(|t| vec![Pat::Bind(error, t, false)]).unwrap_or_default();
        let bad_arm = crate::core::Arm {
            pat: Pat::Variant(x.ty.clone(), variant(bad), subs),
            guard: None,
            body: ex(Kind::Return(bx(returned)), ok.clone(), span),
        };
        opened(ex(Kind::Match(bx(x), vec![good_arm, bad_arm]), ok, span), iterator)
    }

    /// The error of a `fail`, or of a call after `try … else`. A text becomes an `Error`.
    pub(super) fn made_error(&mut self, e: E<'a>, target: &Ty, span: &Span) -> Expr {
        let own = self.type_of(e).strip().clone();

        if *target != Ty::Error || own == Ty::Error {
            return self.tail(e, target);
        }

        let made = self.tail(e, &own);
        self.convert_error(made, target, span)
    }

    /// `try` turns an error into the function's error type.
    pub(super) fn convert_error(&mut self, e: Expr, target: &Ty, span: &Span) -> Expr {
        if &e.ty == target {
            return e;
        }

        if *target == Ty::Error {
            let causes = self.causes(&e.ty);
            let help = self.t.plain_errors.get(span).map(|name| Part::Text(crate::lower::no_display(name)));
            let shown = Part::Hole(self.displayed(e), causes);
            let m = ex(Kind::Format([shown].into_iter().chain(help).collect()), Ty::Str, span);
            return ex(Kind::Std("error.new", vec![m]), Ty::Error, span);
        }

        if let Some(variant) = self.variant_from(&e.ty, target) {
            return ex(Kind::Variant(variant, vec![e]), target.clone(), span);
        }

        let e = if self.has_only_its_text(&e.ty) { self.convert_error(e, &Ty::Error, span) } else { e };

        if let Some(def) = self.rust_impl(FROM, &[&e], Some(target), span) {
            return self.call_rust(def, None, None, vec![(None, Arg::Core(e))], None, None, span);
        }

        self.unsupported(span, "this error conversion");
        e
    }
    /// How the text of an error ends up in a place where nothing can ask for its causes any more.
    pub(super) fn causes(&self, error: &Ty) -> Option<String> {
        self.crates.has_causes(error).then(|| WITH_CAUSES.to_string())
    }

    /// Is this an error of ours that Rust doesn't know as one? It gets the text of it.
    fn has_only_its_text(&self, t: &Ty) -> bool {
        let Ty::Named(name, _) = t else { return false };
        let is_ours = !name.starts_with("Rust.") && (self.enums.contains_key(name) || self.structs.contains_key(name));
        is_ours && !self.t.impls.get(name).is_some_and(|all| all.iter().any(is_error_trait))
    }

    /// The variant with `from` that an error of this type becomes.
    pub(super) fn variant_from(&mut self, error: &Ty, target: &Ty) -> Option<String> {
        let Ty::Named(n, _) = target else { return None };
        let froms = self.enums.get(n)?.variants.iter().filter(|v| v.from);
        let froms: Vec<&String> = froms.map(|v| &v.name).collect();
        let vs = self.variants(target);
        let is_it = |v: &&Variant| froms.contains(&&v.name) && v.fields.first().is_some_and(|f| f.ty == *error);
        vs.iter().find(is_it).map(|v| v.name.clone())
    }

    // ------------------------------------------------------------- closures

    fn by_name_alone(&mut self, f: E<'a>, word: &str, span: &Span) {
        if matches!(self.type_of(f), Ty::Fn(..)) {
            let e = self.error("type-mismatch", span, "a function is passed on by its name alone");
            e.help = Some(format!("leave out the `{word}`"));
            e.fix = Fix::replace(Applies::Machine, span.start..f.span.start, "");
        }
    }

    /// The types that are written for the parameters of a function: a `fun`, or the name of one.
    pub(super) fn written_params(&self, f: E<'a>) -> Vec<Option<Type>> {
        let def = match &f.kind {
            ExprKind::Closure { types, .. } => return types.clone(),
            ExprKind::Name(n) => match self.lookup(n) {
                Some(Entry::Fn(local)) => Some(local.def),
                Some(Entry::Var(_) | Entry::Const(_)) => None,
                None => self.t.free_fns.get(n).copied(),
            },
            ExprKind::Field(of, name) => match &of.kind {
                ExprKind::Name(of) => self.method_of(of, name),
                _ => None,
            },
            _ => None,
        };
        let Some(def) = def else { return Vec::new() };
        let lent = |mutable| Some(Type::Ref { mutable, inner: Box::new(Type::Infer) });
        let own = def.receiver.map(|r| match r {
            Receiver::Ref => lent(false),
            Receiver::RefMut => lent(true),
            Receiver::Value => None,
        });
        own.into_iter().chain(def.params.iter().map(|p| p.ty.clone())).collect()
    }

    /// A closure of the type wanted, or the type the checker found.
    pub(super) fn closure(
        &mut self,
        e: E<'a>,
        want: Option<&Ty>,
        body: impl FnOnce(&mut Self, Vec<Expr>, &Ty) -> Expr,
    ) -> Expr {
        let is_for_rust = std::mem::take(&mut self.is_for_rust);
        let mut found = self.type_of(e);

        if let Ty::Fn(ps, _) = &mut found {
            for (p, written) in ps.iter_mut().zip(self.written_params(e)) {
                if let Some(written) = written {
                    *p = self.with_borrows(&written, p.clone());
                }
            }
        }

        let is_wanted = want.is_some();
        let want_stored = want.map(Ty::strip);
        let want = want
            .map(|t| match t.strip() {
                Ty::Stored(f) => *f.clone(),
                t => t.clone(),
            })
            .filter(|t| matches!(t, Ty::Fn(..)))
            .unwrap_or(found);
        let Ty::Fn(mut ps, ret) = want else {
            self.unsupported(&e.span, "this function value");
            return unit(&e.span);
        };
        self.note_fun_params(e);
        self.given_to_fun(e, &mut ps);
        // A closure that isn't stored can give a borrow the checker has no type for:
        // `let find = fun name -> people.get name` gives a `&Person?`.
        let is_stored = matches!(want_stored, Some(Ty::Stored(_)));

        if let ExprKind::Closure { body, .. } = &e.kind {
            if !is_stored {
                super::last_values(body, &mut self.fun_results);
            }
        }

        let is_exact = is_stored || self.gives_this.is_some_and(|f| std::ptr::eq(f, e));
        // The checker doesn't say either what a function in it borrows: `fun () -> len`.
        let is_known = is_exact || self.holds(&ret);
        let ret = match is_known && (is_exact || is_wanted || !has_function(&ret)) {
            true => ret,
            false => {
                let own = self.own_result(e, &ps, &ret);
                // A function that is kept only lends if its type says so.
                if is_known && functions_in(&own).iter().any(|f| matches!(f, Ty::Fn(_, ret) if self.holds(ret))) {
                    ret
                } else {
                    bx(own)
                }
            }
        };
        let want = Ty::Fn(ps.clone(), ret.clone());

        if ps.iter().any(|p| matches!(p.strip(), Ty::Fn(_, ret) if self.holds(ret))) {
            let what = "a function value that takes a function which gives a borrow or a function";
            self.unsupported_so(&e.span, what, "write a function outside of this one, which can take it");
            // Its calls are fine.
            return Expr { ty: want, ..unit(&e.span) };
        }

        // What a stored function does with it is known where it is made.
        let moves_borrow = !is_stored && ps.iter().any(|p| matches!(p, Ty::RefMut(t) if self.holds(t)));

        if moves_borrow && !(is_for_rust && ps.len() == 1) {
            let what = "a `fun` that can change where borrows are kept";
            self.unsupported_so(&e.span, what, "write a function outside of this one");
            return Expr { ty: want, ..unit(&e.span) };
        }

        let errors = self.notes.errors.len();
        let before = number(&self.fresh("fun"));
        let names: Vec<(String, Ty)> = ps.into_iter().map(|t| (self.fresh("arg"), t)).collect();
        self.cx.ret.push((*ret).clone());
        let b = self.scoped(|l| {
            for (n, t) in &names {
                l.cx.vars.insert(n.clone(), Var { ty: t.clone(), mutable: true, param: None });
            }

            let mut args: Vec<Expr> = names.iter().map(|(n, _)| l.local(n, &e.span)).collect();

            // Nothing calls `fun x -> x`, so `x` can be `()`, and Rust's closure takes nothing.
            if args.is_empty() && takes_one(e) {
                args.push(unit(&e.span));
            }

            let b = body(l, args, &ret);
            let b = l.own_as(b, &ret);

            if matches!(*ret, Ty::Future(_)) {
                l.kept(b, Some(before))
            } else {
                b
            }
        });
        self.cx.ret.pop();

        // Rust would keep what comes from around the function.
        if moves_borrow && self.uses_borrow_around(&b, before) {
            let what = "a `fun` that can change where borrows are kept";
            self.unsupported_so(&e.span, what, "write a function outside of this one");
        }

        if is_stored {
            self.offer_lending_type(e, errors);
        }

        ex(Kind::Closure { params: names, body: bx(b), moves: false }, want, &e.span)
    }

    /// Does this body, whose own names come after `before`, use a value from around it that it
    /// could borrow?
    fn uses_borrow_around(&mut self, body: &Expr, before: usize) -> bool {
        let around = super::walks::locals(body).into_iter().filter(|name| number(name) < before);
        let types: Vec<Option<Ty>> = around.map(|name| self.cx.vars.get(&name).map(|var| var.ty.clone())).collect();
        types.into_iter().any(|t| t.is_none_or(|t| self.holds(&t) || !self.is_copy(&t)))
    }

    /// `x |> steps[i]` and `x |> (rule 2).add`: `x` runs before what makes the function or the
    /// rule, as it is written. In the call it is the other way around.
    fn left_first(&mut self, e: &mut Expr, left: &Span) -> bool {
        let is_left = |x: Option<&Expr>| x.is_some_and(|x| left.start <= x.span.start && x.span.end <= left.end);

        let (f, x) = match &mut e.kind {
            Kind::CallValue(f, xs) if is_left(xs.first()) => (&mut **f, &mut xs[0]),
            Kind::Call(_, xs) | Kind::Std(_, xs) | Kind::Rust(_, xs) if is_left(xs.get(1)) => {
                let [of, x, ..] = xs.as_mut_slice() else { return false };
                (of, x)
            }
            _ => {
                let mut is_found = false;
                e.parts(&mut |part| is_found = is_found || self.left_first(part, left));
                return is_found;
            }
        };

        if runs_nothing(x) {
            return true;
        }

        // A function in a list is only lent to the call.
        let f = match &mut f.kind {
            Kind::Deref(lent) => &mut **lent,
            _ => f,
        };
        let is_lent = is_place(f);
        let values = [x.clone(), if is_lent { self.borrow(f.clone()) } else { f.clone() }];
        let [(x_name, x_there), (f_name, f_there)] = values.each_ref().map(|value| {
            let (name, ty) = (self.fresh("first"), value.ty.clone());
            self.cx.vars.insert(name.clone(), Var { ty: ty.clone(), mutable: true, param: None });
            let there = bx(self.local(&name, &value.span));
            let there = if self.is_copy(&ty) { Kind::Copy(there) } else { Kind::Move(there) };
            (Pat::Bind(name, ty.clone(), false), ex(there, ty, &value.span))
        });
        *x = x_there;
        *f = if is_lent { deref(f_there) } else { f_there };

        let types = values.each_ref().map(|value| value.ty.clone()).to_vec();
        let pat = Pat::Tuple(types.clone(), vec![x_name, f_name]);
        let head = ex(Kind::Std(crate::core::IN_ORDER, values.to_vec()), Ty::Tuple(types), &e.span);
        let arm = crate::core::Arm { pat, guard: None, body: e.clone() };
        e.kind = Kind::Match(bx(head), vec![arm]);
        true
    }

    /// `f >> g` is `fun x -> g (f x)`. What makes one of them, as in `above 1 >> g`, runs once.
    fn joined(&mut self, a: E<'a>, b: E<'a>, e: E<'a>, want: Option<&Ty>) -> Expr {
        let Ty::Fn(_, mid) = self.type_of(a) else { return unit(&e.span) };
        let mut first = Vec::new();
        let is_made = self.is_made(a) || self.is_made(b);
        let [f, g] = [a, b].map(|side| if is_made { self.made_first(side, &mut first) } else { None });

        let closure = self.closure(e, want, |l, mut ps, ret| {
            let mut call = |side: E<'a>, made: Option<Expr>, x: Expr, ret: Ty| {
                let args = vec![(None, Arg::Core(x))];

                match made {
                    Some(made) => l.call_value(made, args, &side.span),
                    None => l.apply(side, args, Some(ret), side, None),
                }
            };

            let m = call(a, f, ps.remove(0), *mid);
            let r = call(b, g, m, ret.clone());
            l.own_as(r, ret)
        });
        keeping(first, closure)
    }

    /// The name for a function that is made before the closure which calls it. A function that
    /// needs nothing from around it stays where it is.
    fn made_first(&mut self, f: E<'a>, first: &mut Vec<Stmt>) -> Option<Expr> {
        let before = number(&self.fresh("made"));
        let is_alone = self.tried(|l| {
            let x = l.expr(f, None);
            let is_own = matches!(x.kind, Kind::Closure { .. }) && locals(&x).iter().all(|name| number(name) > before);
            is_own.then_some(Ty::Unit)
        });

        if is_alone.is_some() {
            return None;
        }

        let x = self.expr(f, None);
        Some(self.named_first(x, first))
    }

    /// A name for a value that is there before the closure which uses it.
    fn named_first(&mut self, x: Expr, first: &mut Vec<Stmt>) -> Expr {
        let (name, span) = (self.fresh("made"), x.span.clone());
        let x = self.borrow_place(x);
        first.push(self.let_name(&name, x));
        self.local(&name, &span)
    }

    /// Does something run to get this function or value, and not only when it is called?
    fn is_made(&mut self, e: E<'a>) -> bool {
        match &e.kind {
            ExprKind::Variant(_) | ExprKind::Closure { .. } | ExprKind::Function(_) => false,
            ExprKind::Int(..) | ExprKind::Float(..) | ExprKind::Char(_) | ExprKind::Bool(_) => false,
            ExprKind::Str(parts) => parts.iter().any(|part| !matches!(part, StrPart::Text(_))),
            ExprKind::Move(x) | ExprKind::Unsafe(x) | ExprKind::Ref { expr: x, .. } => self.is_made(x),
            ExprKind::Binary(BinOp::Shr | BinOp::Compose, a, b) => self.is_made(a) || self.is_made(b),
            ExprKind::Name(n) => {
                let def = match self.lookup(n) {
                    Some(Entry::Var(_) | Entry::Const(_)) => None,
                    Some(Entry::Fn(f)) => Some(f.def),
                    None => self.t.free_fns.get(n).copied(),
                };
                def.is_some_and(|def| def.params.is_empty())
            }
            ExprKind::Field(of, name) => self.is_made(of) || self.is_call(e, of, name),
            _ => true,
        }
    }

    /// `list.first.unwrap` and `Rule.standard` are calls, and `rule.add` isn't.
    fn is_call(&mut self, e: E<'a>, of: E<'a>, name: &str) -> bool {
        let needs_nothing = |def: &FnDef| def.params.is_empty();

        if let ExprKind::Name(n) = &of.kind {
            if self.lookup(n).is_none() && !self.consts.contains_key(n) {
                return self.method_of(n, name).is_some_and(|def| def.receiver.is_none() && needs_nothing(def));
            }
        }

        if let Ty::Named(n, _) = self.type_of(of).strip() {
            return self.method_of(n, name).is_some_and(needs_nothing);
        }

        let found = self.tried(|l| {
            let x = l.expr(e, None);
            let is_there = is_place(&x) || matches!(x.kind, Kind::Closure { .. });
            (!is_there).then_some(Ty::Unit)
        });
        found.is_some()
    }

    /// A named function used as a value.
    pub(super) fn function_value(&mut self, f: E<'a>, want: Option<&Ty>) -> Expr {
        // `let show = print`, which nothing calls: what it takes isn't known.
        if self.value_of.is_some_and(|v| std::ptr::eq(v, f)) {
            let what = "a function whose type isn't known";
            self.unsupported_so(&f.span, what, "write a `fun` with the types: `fun (x: u32) -> print x`");
            return unit(&f.span);
        }

        // `(rule 2).add`: the rule is made once, and not for each call.
        if let ExprKind::Field(of, name) = &f.kind {
            if self.is_made(of) {
                let name = self.t.versions.get(&f.span).unwrap_or(name).clone();
                let mut first = Vec::new();
                let of = self.expr(of, None);
                let of = self.named_first(of, &mut first);

                let around = self.value_of.replace(f);
                let closure = self.closure(f, want, |l, ps, ret| {
                    let args = l.passed_on(f, ps);
                    l.member(of, &name, f, args, Some(ret.strip().clone()), f, None)
                });
                self.value_of = around;
                return keeping(first, closure);
            }
        }

        let around = self.value_of.replace(f);
        let value = self.closure(f, want, |l, ps, ret| {
            let args = l.passed_on(f, ps);
            l.apply(f, args, Some(ret.strip().clone()), f, None)
        });
        self.value_of = around;
        value
    }

    /// The arguments of `f` in a closure for it, whose parameters are `ps`. A `()` is none of
    /// them, and `all.push` needs it for a `Vector<()>`.
    fn passed_on(&mut self, f: E<'a>, ps: Vec<Expr>) -> Args<'a> {
        let types = Rc::clone(&self.types_of);
        let needs_unit = match types.get(&std::ptr::from_ref(f)) {
            Some(check::Ty::Fn(written, _)) if ps.is_empty() => match &written[..] {
                [check::FnParam { ty: check::Ty::Var(v), .. }] => self.cx.subst.vars.contains_key(v),
                [_] => true,
                _ => false,
            },
            _ => false,
        };

        let passed = if needs_unit { vec![unit(&f.span)] } else { ps };
        passed.into_iter().map(|p| (None, Arg::Core(p))).collect()
    }
}

/// Is it a name, a borrow of one, or written out?
fn runs_nothing(x: &Expr) -> bool {
    match &x.kind {
        Kind::Local(_) | Kind::Int(_) | Kind::Float(_) | Kind::Char(_) | Kind::Bool(_) | Kind::Str(_) => true,
        Kind::Field(x, _) | Kind::Deref(x) | Kind::Ref(x) | Kind::RefMut(x) | Kind::Move(x) => runs_nothing(x),
        _ => false,
    }
}

/// A closure that takes what was made before it along.
fn keeping(first: Vec<Stmt>, mut closure: Expr) -> Expr {
    if let (false, Kind::Closure { moves, .. }) = (first.is_empty(), &mut closure.kind) {
        *moves = true;
    }

    after(first, closure)
}

/// Does this function value have one parameter, by how it is written?
fn takes_one(f: E) -> bool {
    match &f.kind {
        ExprKind::Closure { params, .. } => params.len() == 1,
        ExprKind::Function(_) | ExprKind::Binary(BinOp::Shr | BinOp::Compose, ..) => true,
        _ => false,
    }
}

/// Is there a function in this type?
fn has_function(t: &Ty) -> bool {
    !functions_in(t).is_empty()
}
fn functions_in(t: &Ty) -> Vec<&Ty> {
    match t {
        Ty::Fn(..) => vec![t],
        Ty::Stored(t) | Ty::Ref(t) | Ty::RefMut(t) | Ty::Vector(t) | Ty::Option(t) | Ty::Future(t) | Ty::Lazy(t) => {
            functions_in(t)
        }
        Ty::Map(a, b) | Ty::Result(a, b) => [functions_in(a), functions_in(b)].concat(),
        Ty::Tuple(ts) | Ty::Named(_, ts) => ts.iter().flat_map(functions_in).collect(),
        _ => Vec::new(),
    }
}
