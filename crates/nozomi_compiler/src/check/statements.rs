//! Statements.

use super::*;
use crate::lower::last_call;

impl<'a> Checker<'a> {
    /// A variable or a field, and not a method without arguments.
    fn is_plain_place(&mut self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Name(n) => self.lookup(n).is_some_and(|b| !b.auto_call && !matches!(b.scheme.ty, Ty::Fn(..))),
            ExprKind::Field(base, field) if self.is_plain_place(base) => {
                let ExprKind::Name(n) = &base.kind else { return false };
                let Some(Ty::Con(of, _)) = self.lookup(n).map(|b| b.scheme.ty.clone()).map(|t| self.resolve(&t)) else {
                    return false;
                };
                self.structs.get(&of).is_some_and(|s| s.fields.iter().any(|f| f.0 == *field))
            }
            _ => false,
        }
    }

    /// Notes the methods in this place that have an index before them. That belongs to the call, and
    /// so it isn't worked out before it.
    fn note_calls(&mut self, place: &Expr) {
        let mut calls = Vec::new();
        let mut at = place;

        while let ExprKind::Index(base, _) | ExprKind::Field(base, _) | ExprKind::Ref { expr: base, .. } = &at.kind {
            if let ExprKind::Index(..) = &at.kind {
                self.calls_in_places.extend(calls.drain(..));
            }

            if let ExprKind::Field(_, name) = &at.kind {
                let of = self.expr_types.get(&std::ptr::from_ref(&**base)).cloned().map(|t| self.resolve(&t));
                let is_field = match of {
                    Some(Ty::Con(of, _)) => {
                        self.structs.get(&of).is_some_and(|s| s.fields.iter().any(|f| f.0 == *name))
                    }
                    Some(Ty::Param(_)) => false,
                    _ => true,
                };

                if !is_field {
                    calls.push(at.span.clone());
                }
            }

            at = base;
        }
    }

    /// Notes a `place += value` if someone could tell whether the indices of the place come first.
    fn note_order(&mut self, place: &Expr, value: &Expr) {
        let (mut at, mut list, mut indices) = (place, None, Vec::new());

        while let ExprKind::Index(base, _) | ExprKind::Field(base, _) | ExprKind::Ref { expr: base, .. } = &at.kind {
            if let ExprKind::Index(_, index) = &at.kind {
                indices.push(&**index);
                list = Some(&**base);
            }

            at = base;
        }

        let Some(list) = list else { return };
        let is_written = self.is_plain(value) && !matches!(value.kind, ExprKind::Name(_));
        // A Map comes before its key.
        let is_behind_call = !self.is_plain_place(list) && !self.map_targets.contains(&place.span);
        let has_more = indices.len() > 1 || is_behind_call;

        if is_written && !has_more {
            return;
        }

        let indices: Option<Vec<bool>> = indices.into_iter().map(|index| self.only_stops(index)).collect();
        let is_ordered = match (indices, self.only_stops(value)) {
            (Some(indices), Some(value)) => indices.contains(&true) && (value || has_more),
            _ => true,
        };

        if is_ordered {
            self.ordered_updates.insert(place.span.clone());
        }
    }

    /// Can this stop the program? `None` if it could do more than that.
    fn only_stops(&mut self, e: &Expr) -> Option<bool> {
        match &e.kind {
            ExprKind::Binary(_, a, b) => self.only_stops(a).and(self.only_stops(b)).and(Some(true)),
            ExprKind::Unary(_, a) => self.only_stops(a).and(Some(true)),
            _ => (self.is_plain(e) || self.is_plain_place(e)).then_some(false),
        }
    }

    pub(super) fn stmt(&mut self, s: &'a Stmt) {
        match s {
            Stmt::Let { pat, ty, value, else_, span } => {
                self.takes_chain(value);
                let written = ty.as_ref().map(|t| self.whole_type(t, &HashMap::new(), &pat.span));
                written.iter().for_each(|t| self.wants(value, t));
                let mut vt = self.infer(value);

                if ty.is_none() && matches!(pat.kind, PatKind::Bind { .. }) {
                    self.untyped.push((pat.span.clone(), vt.clone()));
                }

                if let Some(at) = written {
                    let errors = self.errors.len();
                    self.give(&at, &vt, &value.span);
                    self.needs_point(errors, value);

                    // What comes after it was written for the type that it says.
                    if self.errors.len() > errors {
                        vt = at;
                    }
                }

                if ty.is_none() {
                    vt = self.taken_apart(value, vt, &[pat]);
                }

                // The `let _ = …` of `nozomi eval` has no pattern span, and is a value to print.
                if matches!(pat.kind, PatKind::Wild) && !pat.span.is_empty() && self.is_plain_place(value) {
                    let e = self.error("unused-result", span, "this does nothing: `_ =` is for what a call gives");
                    e.help = Some("leave it out, or end the value early with `drop`".into());
                }

                // `_ = f x` has no place for a type.
                if span.start < pat.span.start {
                    self.note_open(Place::Name, &pat.span, &vt);
                    self.note_borrows_of(value);
                }

                let mut binds = Vec::new();
                self.pat(pat, &vt, &mut binds);

                if let Some(e) = else_ {
                    if has_sides(pat) {
                        self.only_patterns.push(OnlyPattern { pat, ty: vt.clone(), help: None });
                    }

                    let before = self.errors.len();
                    self.infer(e);

                    // An error in it may be why, as with `next` for `continue`.
                    if self.errors.len() == before && !crate::lint::leaves(e) && !is_todo(e) {
                        let message = "the `else` of a `let … else` has to leave the block";
                        let error = self.error("non-exhaustive", &e.span, message);
                        error.help = Some("end it with `return`, `fail`, `continue` or `break`".into());
                    }
                } else {
                    let help = "add an `else` that leaves the block, or use `match`";

                    let parts = self.rust_source(value).and_then(|name| self.parts_there(pat, &vt, &name));
                    let parts = parts.unwrap_or_else(|| vec![(pat, vt.clone())]);
                    self.only_patterns.extend(parts.into_iter().map(|(pat, ty)| OnlyPattern {
                        pat,
                        ty,
                        help: Some(help),
                    }));
                }

                self.bind_all(binds, &pat.span);

                if ty.is_none() {
                    self.note_let(pat, &vt, value, else_.is_some());
                }
            }
            Stmt::Fns { fns, .. } => {
                // Local functions are monomorphic: one type per scope.
                let mut types = Vec::new();

                for f in fns {
                    self.no_self(f);
                    self.not_assert(f);
                    let t = self.def_mono_type(f, HashMap::new());
                    self.scopes.last_mut().unwrap().insert(
                        f.name.clone(),
                        Binding {
                            scheme: Scheme::mono(t.clone()),
                            auto_call: f.unit_param && f.params.is_empty(),
                            constant: None,
                            of_let: None,
                            number: 0,
                        },
                    );
                    self.local_fns.push((f, t.clone()));
                    self.local_defs.insert(&f.name, (f, t.clone()));
                    types.push(t);
                }

                for (f, t) in fns.iter().zip(types) {
                    if let Ty::Fn(ps, r) = &t {
                        self.check_fn_body(f, ps, r, None);
                    }

                    self.check_chain_passed(f, &t, false);
                }
            }
            Stmt::Const { name, ty, value, span } => {
                self.local_constant(name, ty.as_ref(), value, span);
            }
            Stmt::Struct(_)
            | Stmt::Enum(_)
            | Stmt::Impl(_)
            | Stmt::Trait(_)
            | Stmt::Type(_)
            | Stmt::Extern(_)
            | Stmt::Decl { .. }
            | Stmt::Mod { .. }
            | Stmt::Use { .. }
            | Stmt::Val(_) => {}
            Stmt::Assign { target, op, value, span } => {
                if !self.append_of_go(target, *op, value) && !self.first_value(target, *op, value) {
                    // The value has the error, and not its place.
                    self.takes_chain(target);
                    let errors = self.errors.len();
                    self.assign(target, *op, value, span);
                    self.change_in_closure(errors, target, value);

                    self.note_calls(target);

                    if op.is_some() {
                        self.note_order(target, value);
                    }
                }
            }
            Stmt::For { par, pat, iter, body, .. } => {
                if !*par {
                    self.takes_chain(iter);
                }

                let items = if *par { None } else { self.items_of_python(iter) };
                let ct = items.unwrap_or_else(|| self.infer(iter));
                let elem = self.fresh(Kind::Any, &iter.span);
                let errors = self.errors.len();
                let is_moved = matches!(iter.kind, ExprKind::Move(_));
                let span = iter.span.clone();
                self.deferred.push(Deferred::Iter { coll: ct, elem: elem.clone(), is_moved, span });
                self.solve(false);
                self.goes_over_characters(errors, pat, iter);
                let outside = (self.par_depth, self.jumps, self.breaks);

                if *par {
                    self.is_parallel = true;
                    (self.par_depth, self.jumps) = (self.scopes.len(), Jumps::InPar);
                    // Each thread runs the tasks of its items.
                    self.ret.push(RetCtx {
                        ret: Ty::Error,
                        is_written: false,
                        is_open_main: false,
                        is_main: false,
                        awaits: Awaits::Yes,
                    });
                } else {
                    self.jumps = self.jumps.in_loop();
                }

                self.scopes.push(HashMap::new());
                let mut binds = Vec::new();
                self.pat(pat, &elem, &mut binds);
                let help = "give each item a name, and `match` it in the loop";
                self.only_patterns.push(OnlyPattern { pat, ty: elem.clone(), help: Some(help) });
                self.bind_all(binds, &pat.span);

                if matches!(pat.kind, PatKind::Wild) {
                    self.never_seen.push(elem);
                }

                self.note_unused(body);
                let t = self.infer(body);
                self.ignore(body, t);
                self.scopes.pop();

                if *par {
                    self.ret.pop();
                }

                (self.par_depth, self.jumps, self.breaks) = outside;
            }
            Stmt::While { cond, body, .. } => {
                self.condition(cond);
                let outside = (self.jumps, self.breaks);
                (self.jumps, self.breaks) = (self.jumps.in_loop(), false);
                self.note_unused(body);
                let t = self.infer(body);
                self.ignore(body, t);
                self.is_endless = matches!(cond.kind, ExprKind::Bool(true)) && !self.breaks;
                (self.jumps, self.breaks) = outside;
            }
            Stmt::Return { value, guard, span } => {
                self.check_jump("return", span);
                self.not_in_constant("return", span);
                self.guard(guard);

                let r = self.ret.last().map(|r| r.ret.clone()).unwrap_or(Ty::Error);
                value.iter().for_each(|v| self.wants(v, &r));

                if let Some(Expr { kind: ExprKind::Call(f, _), span: call }) = value {
                    if matches!(&f.kind, ExprKind::Name(n) if n == "Err") {
                        self.errs.insert(call.clone(), span.start..f.span.end);
                    }
                }

                let vt = match value {
                    Some(v) => self.infer(v),
                    None => unit(),
                };

                let at = value.as_ref().map(|v| v.span.clone()).unwrap_or(span.clone());
                self.give(&r, &vt, &at);
            }
            Stmt::Continue { guard, span, is_old } => {
                if *is_old {
                    self.old_next(span);
                } else {
                    self.check_jump("continue", span);
                }

                self.guard(guard);
            }
            Stmt::Break { guard, span } => {
                self.check_jump("break", span);
                self.breaks = true;
                self.guard(guard);
            }
            Stmt::Fail { value, guard, span } => {
                self.check_jump("fail", span);
                self.not_in_constant("fail", span);
                self.guard(guard);
                let r = self.ret.last().map(|r| r.ret.clone()).unwrap_or(Ty::Error);
                let wanted = match self.resolve(&r) {
                    Ty::Con(n, args) if n == "Result" => args[1].clone(),
                    _ => Ty::Error,
                };
                let ok = self.fresh(Kind::Any, &value.span);
                let made = self.made_error(value, &wanted);
                let error = self.error_of_main(made, &value.span, span);

                match self.resolve(&r) {
                    // Only the errors differ, so only those are named.
                    Ty::Con(n, _) if n == "Result" => self.expect(&wanted, &error, &value.span),
                    Ty::Con(n, _) if n != "Result" => self.cant_fail(&r, &error, span),
                    Ty::Tuple(_) | Ty::Fn(..) => self.cant_fail(&r, &error, span),
                    _ => self.expect(&r, &Ty::Con("Result".into(), vec![ok, error]), &value.span),
                }
            }
            Stmt::Expr(e) => {
                if !self.is_old_next(e) {
                    self.note_unused(e);
                    let t = self.infer(e);
                    self.ignore(e, t);
                }
            }
        }
    }

    /// A `fail` in a function that gives a `ret`, and no Result.
    fn cant_fail(&mut self, ret: &Ty, error: &Ty, span: &Span) {
        let (shown, error) = (self.show(ret), self.show(error));
        let help = match self.resolve(ret) {
            Ty::Con(name, args) if name == "Option" => {
                format!("write `return None`, or let it return a `Result<{}, {error}>`", self.show(&args[0]))
            }
            _ => format!("let it return a `Result<{shown}, {error}>`"),
        };
        let message = format!("`fail` needs the function to return a Result, but it returns `{shown}`");
        self.error("type-mismatch", span, message).help = Some(help);
    }

    /// Nothing takes this value, so there shouldn't be one.
    /// A bare `next` that names nothing, in a loop: the old `continue`.
    pub(super) fn is_old_next(&mut self, e: &Expr) -> bool {
        let is_old = matches!(&e.kind, ExprKind::Name(n) if n == "next")
            && matches!(self.jumps, Jumps::InLoop | Jumps::InInnerLoop)
            && self.lookup("next").is_none();
        if is_old {
            self.old_next(&e.span);
        }

        is_old
    }

    fn old_next(&mut self, span: &Span) {
        // The fix is certain where `next` can't be anything else.
        let is_certain = matches!(self.jumps, Jumps::InLoop | Jumps::InInnerLoop) && self.lookup("next").is_none();
        let e = self.error("unknown-name", span, "`next` doesn't go on with a loop: that is `continue`");
        e.help = Some("write `continue`".into());

        if is_certain {
            e.fix = Fix::replace(Applies::Machine, span.start..span.start + "next".len(), "continue");
        }
    }

    pub(super) fn ignore(&mut self, e: &Expr, t: Ty) {
        if let ExprKind::Binary(BinOp::Eq, lhs, _) = &e.kind {
            if Self::is_place(lhs) {
                let err = self.error("unused-result", &e.span, "`==` compares two values; it doesn't assign");
                err.help = Some("write `=` to change it, or `_ = …` to ignore the comparison".into());
                return;
            }
        }

        let span = last_expr_span(e);
        // A value that nothing takes is `()`: an untyped callback that gives one
        // has the type `u32 -> ()`, not a result that any caller may pick.
        if let Ty::Var(v) = self.resolve(&t) {
            if self.vars[v as usize].kind == Kind::Any {
                self.expect(&unit(), &t, &span);
            }
        }

        let mut calls = Vec::new();
        last_calls(e, &mut calls);
        self.ignored.push((span, t, calls, self.ret.last().cloned()));
    }

    pub(super) fn guard(&mut self, g: &'a Option<Expr>) {
        if let Some(g) = g {
            let t = self.infer(g);
            self.expect(&con("bool"), &t, &g.span);
        }
    }

    /// Is `m[k]` a place on a value of this type?
    pub(super) fn has_entries(&self, ty: &str) -> bool {
        ty == "Map" || self.sorted_map.as_deref() == Some(ty)
    }

    fn note_map_key(&mut self, map: &str, key: &Ty, span: &Span) {
        if map == "Map" {
            self.map_keys.push((span.clone(), key.clone(), None));
        }
    }

    /// This place is about to be changed, which the error for an `m[k]` in it says. `method`
    /// changes the place itself, and not a part of it.
    pub(super) fn note_change(&mut self, place: &Expr, method: Option<&str>) {
        let mut e = place;

        while let ExprKind::Field(base, _) | ExprKind::Index(base, _) = &e.kind {
            if matches!(e.kind, ExprKind::Index(..)) {
                let method = method.filter(|_| std::ptr::eq(e, place));
                self.changed_entries.insert(e.span.clone(), method.map(Into::into));
            }

            e = base;
        }

        self.changes_first_value(e);
    }

    /// Is there a method with this name that changes its value?
    pub(super) fn can_change(&self, name: &str) -> bool {
        self.changing.contains(name) || ["Vector", "Map", "String"].iter().any(|of| changes_builtin(of, name))
    }

    /// `x = 1` or `x += 1`
    fn assign(&mut self, target: &'a Expr, op: Option<BinOp>, value: &'a Expr, span: &Span) {
        self.note_change(target, None);
        let tt = self.place(target);
        self.check_race(target, &target.span);
        self.wants(value, &tt);
        let vt = self.infer(value);
        let tt = self.assigned(tt, op, &vt, span);

        if let Some(op) = op.filter(|op| self.has_changing(*op, &tt)) {
            let given = [tt.clone(), vt.clone()];
            let changes = operator_key(&format!("Rust.{}=.0", op.text())).unwrap_or("");

            if self.rust_impls(changes, &given, None, span).is_empty() {
                let t = self.rust_operator(op.text(), &given, span);
                self.expect(&tt, &t, span);
            } else {
                self.rust_operator(changes, &given, span);
            }

            return;
        }

        if let Some(op) = op.map(BinOp::text) {
            let changes = format!("{op}=");

            if self.is_operator_of_derive(&changes, &tt, span) || self.is_operator_of_derive(op, &tt, span) {
                return;
            }
        }

        if op.is_some_and(|op| self.lanes_operator(op, &tt, &vt, span).is_some()) {
            return;
        }

        if let Some(t) = op.and_then(|op| self.scales_duration(op, (target, &tt), (value, &vt), span)) {
            self.int_ops.push((span.clone(), t.clone()));
            return self.expect(&tt, &t, &value.span);
        }

        if let Some(op) = op.filter(|op| !self.adds_durations(*op, &tt, &vt)) {
            if op == BinOp::Add && self.resolve(&tt) == con("String") {
                let method = match self.resolve(&vt) {
                    Ty::Con(n, _) if n == "String" => Some("push_str"),
                    Ty::Con(n, _) if n == "char" => Some("push"),
                    _ => None,
                };
                let e = self.error("type-mismatch", span, "`+=` doesn't join strings");
                e.help = Some(match method {
                    Some("push") => "write `s.push c`, which adds a character".into(),
                    _ => "write `s.push_str \"!\"` or `s = \"#{s}!\"`".into(),
                });
                e.fix = method.and_then(|name| {
                    let line = format!("$a.{name} $b");
                    Fix::as_line(Applies::Machine, span, &target.span, &value.span, &line)
                });

                return;
            }

            self.require_kind(&tt, Kind::Num, span, &format!("`{}=`", op.text()));
            self.int_ops.push((span.clone(), tt.clone()));
        }

        if op.is_some_and(|op| self.adds_durations(op, &tt, &vt)) {
            self.int_ops.push((span.clone(), tt.clone()));
        }

        let errors = self.errors.len();
        self.give(&tt, &vt, &value.span);
        self.needs_point(errors, value);
    }

    fn is_place(mut e: &Expr) -> bool {
        while let ExprKind::Field(base, _) | ExprKind::Index(base, _) = &e.kind {
            e = base;
        }
        matches!(&e.kind, ExprKind::Name(_))
    }

    /// What is in `code` would have got its types from a line with an error.
    pub(super) fn forget_types(&mut self, code: &Span) {
        let is_open = |v: &&mut VarInfo| v.link.is_none() && code.contains(&v.born_at.start);
        self.vars.iter_mut().filter(is_open).for_each(|v| v.link = Some(Ty::Error));
    }

    /// `f fun x -> sum += x` is read as a change of `f fun x -> sum`. That is right only for
    /// an `f` that gives a `&mut`.
    fn change_in_closure(&mut self, errors: usize, target: &Expr, value: &Expr) {
        let Some(closure) = target.open_closure() else { return };
        let ExprKind::Closure { params, body, .. } = &closure.kind else { return };
        let uses_param = |e: &CheckError| {
            let is_param =
                |p: &Pat| matches!(&p.kind, PatKind::Bind { name, .. } if e.message.starts_with(&format!("`{name}` ")));
            e.code == "unknown-name" && e.span.start >= value.span.start && params.iter().any(is_param)
        };

        if self.errors[errors..].iter().any(|e| e.span == closure.span || params.is_empty() || uses_param(e)) {
            self.errors.truncate(errors);
            let change = body.span.start..value.span.end;
            self.forget_types(&change);
            let e = self.error("type-mismatch", &change, "a change can't be the value of something");
            e.help = Some(CHANGE_IN_CLOSURE.into());
            e.fix = Fix::own_line(change);
        }
    }

    /// The type of an assignment target. `m[k]` is a place on a Map or a
    /// SortedMap, unlike a read.
    pub(super) fn place(&mut self, target: &'a Expr) -> Ty {
        if let ExprKind::Index(base, idx) = &target.kind {
            let bt = self.holder(base);

            if self.is_open(&bt) {
                self.solve(false);
            }

            let mut held = self.resolve(&bt);

            if let Some(t) = Some(&held).filter(|t| self.is_rust(t)).and_then(|t| self.rust_target(t, &base.span)) {
                let map = self.resolve(&t);

                if matches!(&map, Ty::Con(n, _) if n == "Map") {
                    held = map;
                }
            }

            if let Ty::Con(n, args) = held {
                if lanes(&n).is_some() {
                    self.error("type-mismatch", &target.span, "one lane can't be changed on its own");
                }

                if self.has_entries(&n) {
                    self.map_targets.insert(target.span.clone());
                    self.note_map_key(&n, &args[0], &idx.span);
                    self.wants(idx, &args[0]);
                    let it = self.infer(idx);
                    self.expect(&args[0], &it, &idx.span);
                    return args[1].clone();
                }
            }

            return self.item(target, bt, idx);
        }

        self.infer(target)
    }

    /// The type of `e` in `e[k] = x` and `e[k].push x`. If that is an `m[j]`, it starts as an
    /// empty Map when `j` is new.
    fn holder(&mut self, e: &'a Expr) -> Ty {
        let t = self.entry(e);

        if self.map_entries.last().is_none_or(|(span, _)| *span != e.span) {
            return t;
        }

        match self.resolve(&t) {
            Ty::Con(n, _) if self.has_entries(&n) => return t,
            Ty::Var(_) => {
                let what = "the type of this value isn't known here, so it can't be indexed";
                self.error("annotation-needed", &e.span, what).help = Some("write the type of the map".into());
            }
            // An empty Vector has no item to change.
            _ => self.no_entry(&e.span),
        }

        self.map_entries.pop();
        self.expr_types.insert(e, Ty::Error);
        Ty::Error
    }

    /// `base[idx]`, which is no entry of a map
    fn item(&mut self, e: &'a Expr, base: Ty, idx: &'a Expr) -> Ty {
        let it = self.infer(idx);

        let t = match self.resolve(&base) {
            Ty::Var(_) => {
                let r = self.fresh(Kind::Any, &e.span);
                self.deferred.push(Deferred::Index { base, idx: it, result: r.clone(), span: e.span.clone() });
                r
            }
            known => self.index_type(&known, &it, &e.span),
        };

        self.expr_types.insert(e, t.clone());
        t
    }

    /// Is there a `+=` for this type, or a `+` that does for it, which is one of Rust?
    fn has_changing(&self, op: BinOp, t: &Ty) -> bool {
        self.has_rust_operator(op.text(), t) || self.has_rust_operator(&format!("{}=", op.text()), t)
    }

    /// The type an assignment changes: `held += 1` on a `MutexGuard<i32>`
    /// changes the `i32`, because a name stands for its place.
    fn assigned(&mut self, target: Ty, op: Option<BinOp>, value: &Ty, span: &Span) -> Ty {
        if self.is_open(&target) {
            self.solve(false);
        }

        if !self.is_rust(&target) {
            return target;
        }

        let given = [target.clone(), value.clone()];

        let itself = match op {
            Some(op) => [format!("{}=", op.text()), op.text().to_string()].iter().any(|name| {
                let key = operator_key(&format!("Rust.{name}.0")).unwrap_or("");
                !self.rust_impls(key, &given, None, span).is_empty()
            }),
            None => self.could_be(&target, value),
        };

        if itself {
            return target;
        }

        self.rust_target(&target, span).unwrap_or(target)
    }

    /// The receiver of a method that changes it: `m[k].push x` starts with
    /// an empty Vector when `k` is new.
    pub(super) fn entry(&mut self, e: &'a Expr) -> Ty {
        let ExprKind::Index(base, idx) = &e.kind else { return self.infer(e) };
        self.takes_chain(base);
        let bt = self.holder(base);

        match self.resolve(&bt) {
            Ty::Con(n, args) if self.has_entries(&n) => {
                let it = self.infer(idx);
                self.expect(&args[0], &it, &idx.span);
                self.note_map_key(&n, &args[0], &idx.span);
                self.map_entries.push((e.span.clone(), args[1].clone()));
                self.expr_types.insert(e, args[1].clone());
                args[1].clone()
            }
            _ => self.item(e, bt, idx),
        }
    }

    /// The function or the field that this value comes from, as `File::lengths` has it.
    fn rust_source(&self, value: &Expr) -> Option<String> {
        let value = last_call(value);
        // `text |> parts`
        let value = if let ExprKind::Binary(BinOp::Pipe, _, step) = &value.kind { step } else { value };
        let f = if let ExprKind::Call(f, _) = &value.kind { f } else { value };

        match &f.kind {
            ExprKind::Name(n) => Some(n.clone()),
            ExprKind::Field(of, name) => {
                let name = self.versions.get(&f.span).unwrap_or(name);

                match (self.known(of), &of.kind) {
                    (Some(Ty::Con(n, _)), _) => Some(format!("{n}.{name}")),
                    (_, ExprKind::Name(n)) => Some(format!("{n}.{name}")),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The parts of `let [a, b] = layout.areas area` that still have to match, if `source` gives
    /// a list with that many items. A `[T; N]` has as many as the pattern says.
    fn parts_there(&self, pat: &'a Pat, ty: &Ty, source: &str) -> Option<Vec<(&'a Pat, Ty)>> {
        match (&pat.kind, self.resolve(ty)) {
            (PatKind::Slice { before, rest, after }, Ty::Con(_, args)) => {
                let items = before.len() + after.len();

                let fits = match (self.lengths?.get(source)?.parse::<usize>(), rest) {
                    (Ok(len), None) => items == len,
                    (Ok(len), Some(_)) => items <= len,
                    (Err(_), rest) => rest.is_none(),
                };

                fits.then(|| before.iter().chain(after).map(|pat| (pat, args[0].clone())).collect())
            }
            (PatKind::Tuple(pats), Ty::Tuple(types)) => {
                let each = pats.iter().zip(&types).enumerate();
                let parts: Vec<_> = each.map(|(i, (p, t))| self.parts_there(p, t, &format!("{source}.{i}"))).collect();

                parts.iter().any(Option::is_some).then(|| {
                    let whole = pats.iter().zip(types).map(|part| vec![part]);
                    parts.into_iter().zip(whole).flat_map(|(known, whole)| known.unwrap_or(whole)).collect()
                })
            }
            _ => None,
        }
    }
}

/// `...`, which stands for code that isn't written yet.
fn is_todo(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Block(stmts) => matches!(stmts.last(), Some(Stmt::Expr(e)) if is_todo(e)),
        kind => matches!(kind, ExprKind::Todo),
    }
}
