//! Statements, loops and local functions.

use super::ownership::{A_PART_OF_RUST, READ_TEXTS};
use super::*;
use crate::rust::is_checkable;

impl<'a> Lowerer<'a> {
    /// An expression whose value is a branch's or a body's result.
    pub(super) fn tail(&mut self, e: E<'a>, want: &Ty) -> Expr {
        if self.crates.is_used() && rust_calls::has_lent_text(want) {
            self.lend_texts(e, want);
        }

        let x = match &e.kind {
            ExprKind::Block(stmts) => return self.block(stmts, want, &e.span),
            _ => self.expr(e, Some(want)),
        };

        if *want == Ty::Unit && x.ty != Ty::Unit {
            return ex(Kind::Block(vec![Stmt::Expr(self.discard(x))], None), Ty::Unit, &e.span);
        }

        self.own_as(x, want)
    }
    /// Keeps the written type of this value for the calls that it can come from.
    pub(super) fn annotate(&mut self, value: &ast::Expr, is: &Ty) {
        match &value.on_its_own_line().kind {
            ExprKind::Block(stmts) => {
                if let Some(ast::Stmt::Expr(e)) = stmts.last() {
                    self.annotate(e, is);
                }
            }
            ExprKind::If { then, else_, .. } | ExprKind::IfLet { then, else_, .. } => {
                self.annotate(then, is);
                else_.iter().for_each(|e| self.annotate(e, is));
            }
            ExprKind::Match { arms, .. } => arms.iter().for_each(|arm| self.annotate(&arm.body, is)),
            ExprKind::Call(f, args) if matches!(&f.kind, ExprKind::Name(n) if n == "Some" || n == "Ok") => {
                if let (Ty::Option(is) | Ty::Result(is, _), [arg]) = (is, args.as_slice()) {
                    self.annotate(&arg.value, is);
                }
            }
            _ => {
                let (call, taken) = call_inside(value);
                self.annotated.insert(rust_calls::end_of(call).span.clone(), (taken, is.clone()));
            }
        }
    }
    pub(super) fn discard(&mut self, x: Expr) -> Expr {
        if is_place(&x) {
            self.borrow(x)
        } else {
            x
        }
    }

    pub(super) fn block(&mut self, stmts: &'a [ast::Stmt], want: &Ty, span: &Span) -> Expr {
        self.scoped(|l| {
            let mut out = Vec::new();
            let mut tail = None;

            for (i, s) in stmts.iter().enumerate() {
                match s {
                    ast::Stmt::Expr(e) if i + 1 == stmts.len() => tail = Some(bx(l.tail(e, want))),
                    _ => l.stmt(s, &mut out),
                }
            }

            // One of several functions is stored, though a `fun` alone isn't.
            let chosen = tail.as_ref().map(|x| &x.ty).filter(|t| matches!(t, Ty::Stored(_)));
            let ty = chosen.unwrap_or(want).clone();
            ex(Kind::Block(out, tail), ty, span)
        })
    }

    pub(super) fn guarded(&mut self, guard: &'a Option<ast::Expr>, body: Expr, out: &mut Vec<Stmt>) {
        let span = body.span.clone();
        out.push(Stmt::Expr(match guard {
            Some(g) => {
                let c = self.scalar(g);
                ex(Kind::If(bx(c), bx(body), None), Ty::Unit, &span)
            }
            None => body,
        }));
    }

    pub(super) fn stmt(&mut self, s: &'a ast::Stmt, out: &mut Vec<Stmt>) {
        match s {
            ast::Stmt::Let { pat, ty, value, else_, .. } => {
                if matches!(pat.kind, PatKind::Slice { .. } | PatKind::Tuple(_)) {
                    self.taken_apart = Some((last_call(value).span.clone(), pat));
                }

                if let ExprKind::Ref { mutable: true, expr } = &value.kind {
                    if self.is_in_rust(expr) {
                        let place = self.changing(expr);

                        if let Some(named) = self.name_in_rust(pat, &place, value) {
                            return out.push(named);
                        }

                        if !matches!(pat.kind, PatKind::Bind { .. }) {
                            let help = "look at it with `if let` or `match`: the change goes back to Rust after those";
                            self.unsupported_so(&place.span, A_PART_OF_RUST, help);
                        }
                    }
                }

                self.name_fun(pat, value, ty.is_some());

                if ty.is_none() && matches!(pat.kind, PatKind::Bind { mutable: false, .. }) {
                    self.notes.named_values.insert(value.span.end, value.span.start);
                }

                let x = match ty {
                    Some(ty) => {
                        if borrows::has_borrow(ty) {
                            self.notes.typed_borrows.insert(value.span.clone());
                        }

                        let found = self.type_of(value);
                        // `let g: () -> () = f` is only another name for `f`, as `let g = f` is.
                        let is_name = matches!(value.kind, ExprKind::Name(_))
                            && matches!(pat.kind, PatKind::Bind { .. })
                            && matches!(found, Ty::Fn(..) | Ty::Stored(_));
                        let want =
                            self.starts_with(pat, Some(ty), value).unwrap_or_else(|| self.with_borrows(ty, found));
                        // Here a `&u32` isn't a `u32`.
                        let exact = self.in_brackets("Rust.", |l| l.with_borrows(ty, want.clone()));
                        self.annotate(value, &exact);

                        match is_name {
                            true => self.expr(value, None),
                            false => self.tail(value, &want),
                        }
                    }
                    None => match self.starts_with(pat, None, value) {
                        Some(ty) => self.tail(value, &ty),
                        None => {
                            self.parts_start_with(pat, value);
                            self.expr(value, None)
                        }
                    },
                };

                self.names_from(pat, value);

                if let Some(named) = self.name_in_rust(pat, &x, value) {
                    return out.push(named);
                }

                let mut x = x;
                let there = if else_.is_some() { self.named_in_some(&mut x, &[pat]) } else { None };
                let x = match self.type_of(value) {
                    Ty::Lazy(_) => self.kept_lazy(x),
                    _ if matches!(x.ty, Ty::Future(_)) => self.kept(x, None),
                    _ => x,
                };
                let simple = matches!(pat.kind, PatKind::Bind { .. });

                let value = if simple {
                    // `let mut x = &mut xs[0]`, where the item is a borrow: `x`
                    // is that borrow, and can become another one.
                    if borrow_there(&x.ty).is_some() {
                        self.take(deref(x))
                    } else if matches!(self.type_of(value), t @ Ty::RefMut(_) if t == x.ty) {
                        // In a generic function, where this is a whole `T`.
                        self.own_as(x.clone(), &x.ty)
                    } else {
                        self.take(x)
                    }
                } else {
                    match &value.kind {
                        ExprKind::Move(_) => self.take(x),
                        _ => {
                            let x = self.borrow_place(x);
                            if names_a_rest(pat) {
                                self.lent_whole(x, value)
                            } else {
                                x
                            }
                        }
                    }
                };

                // What `url.query_pairs_mut |> .append_pair "page" "1"` lends ends with the statement, as
                // what it is lent from does.
                let is_lent_by_call = matches!(value.ty, Ty::Ref(_) | Ty::RefMut(_))
                    && matches!(value.kind, Kind::Rust(..) | Kind::Call(..));
                let is_borrow = matches!(value.ty, Ty::Ref(_) | Ty::RefMut(_) | Ty::Fn(..) | Ty::Future(_));

                if matches!(pat.kind, PatKind::Wild) && else_.is_none() && (!is_borrow || is_lent_by_call) {
                    let span = value.span.clone();
                    return out.push(Stmt::Expr(ex(Kind::Std("drop", vec![value]), Ty::Unit, &span)));
                }

                if let (Kind::Copy(from), Ty::Ref(_)) = (&value.kind, &value.ty) {
                    if !matches!(from.kind, Kind::Local(_)) {
                        self.stored_borrows.insert(pat.span.start);
                    }
                }

                // The `else` can't see the names the pattern binds.
                let else_ = else_.as_ref().map(|e| self.tail(e, &Ty::Unit));
                self.note_made(pat, &value);
                self.from_text = self.whole_of(&value);
                self.from = if simple { None } else { self.lent_by(&value, "`let`") };
                self.sees_lent = has_lent_copy(&value, matches!(pat.kind, PatKind::Slice { .. }));
                let pat = self.with_place(&there, |l| l.pat(pat, &value.ty.clone()));
                (self.from, self.from_text, self.sees_lent) = (None, None, false);
                self.same_start(&pat, &value);
                out.push(Stmt::Let { pat, value, else_ });
            }
            ast::Stmt::Fns { fns, .. } => self.local_fns(fns),
            ast::Stmt::Const { name, ty, value, .. } => {
                out.extend(self.local_constant(name, ty.as_ref(), value));
            }
            ast::Stmt::Struct(_) | ast::Stmt::Enum(_) | ast::Stmt::Impl(_) | ast::Stmt::Trait(_) => {
                self.unsupported(&stmt_span(s), "a type or an impl inside a function");
            }
            ast::Stmt::Type(_)
            | ast::Stmt::Extern(_)
            | ast::Stmt::Decl { .. }
            | ast::Stmt::Mod { .. }
            | ast::Stmt::Use { .. }
            | ast::Stmt::Val(_) => {}
            ast::Stmt::Assign { target, op, value, span } => self.assign(target, *op, value, span, out),
            ast::Stmt::For { par, mutable, pat, iter, body, .. } => self.for_loop(*par, *mutable, pat, iter, body, out),
            ast::Stmt::While { cond, body, .. } => {
                let c = self.scalar(cond);
                let b = self.tail(body, &Ty::Unit);
                out.push(Stmt::While(c, b));
            }
            ast::Stmt::Return { value, guard, span } => {
                let ret = self.cx.ret.last().cloned().unwrap_or(Ty::Unit);

                let v = match value {
                    Some(v) if self.is_asked(v) => unit(span),
                    Some(v) => {
                        // A closure can run again.
                        if self.cx.ret.len() == 1 {
                            last_steps(v, &mut self.last_steps);
                            last_values(v, &mut self.results);
                        }

                        self.tail(v, &ret)
                    }
                    None => unit(span),
                };

                self.guarded(guard, ex(Kind::Return(bx(v)), Ty::Unit, span), out);
            }
            ast::Stmt::Fail { value, guard, span } => {
                let ret = self.cx.ret.last().cloned().unwrap_or(Ty::Unit);
                let Ty::Result(_, err) = &ret else { return self.unsupported(span, "this `fail`") };
                let v = self.made_error(value, err, span);
                let r = ex(Kind::Variant("Err".into(), vec![v]), ret.clone(), span);
                self.guarded(guard, ex(Kind::Return(bx(r)), Ty::Unit, span), out);
            }
            ast::Stmt::Continue { guard, span, .. } => self.guarded(guard, ex(Kind::Continue, Ty::Unit, span), out),
            ast::Stmt::Break { guard, span } => self.guarded(guard, ex(Kind::Break, Ty::Unit, span), out),
            ast::Stmt::Expr(e) => {
                let x = self.tail(e, &Ty::Unit);
                out.push(Stmt::Expr(x));
            }
        }
    }

    pub(super) fn assign(&mut self, target: E<'a>, op: Option<BinOp>, value: E<'a>, span: &Span, out: &mut Vec<Stmt>) {
        if let ExprKind::Index(base, _) = &target.kind {
            let of = self.type_of(base).strip().clone();

            if matches!(&of, Ty::Named(n, _) if self.indexes_text(n)) {
                self.error("not-mutable", &target.span, "an indexed text can only be read").help =
                    Some(READ_TEXTS.into());
                return;
            }

            if matches!(of, Ty::Map(..)) || self.is_map_behind(&of) {
                let mut m = self.holder(base);

                if is_rust(&of) {
                    m = self.rust_target(&m, true, span).unwrap_or(m);
                }

                if let (None, ExprKind::Index(_, key)) = (op, &target.kind) {
                    let args = vec![(None, Arg::Ast(key)), (None, Arg::Ast(value))];

                    if let Some(done) = self.changed_there(&m, "insert", &args, span) {
                        return out.push(Stmt::Expr(done));
                    }
                }

                let done = self.in_rust(m, None, |l, m| {
                    let mut out = Vec::new();
                    l.assign_entry(m, target, op, value, span, &mut out);
                    ex(Kind::Block(out, None), Ty::Unit, span)
                });

                match done {
                    Ok(x) => out.push(Stmt::Expr(x)),
                    Err(m) => self.assign_entry(m, target, op, value, span, out),
                }

                return;
            }

            if self.entries_of(&of).is_some() {
                let m = self.holder(base);
                return self.assign_entry(m, target, op, value, span, out);
            }
        }

        let is_borrow = matches!(value.kind, ExprKind::Ref { .. });
        let mut place = self.changing(target);

        // A name for a `&mut` is the place itself, unless it gets another one.
        while matches!(&place.ty, Ty::RefMut(_)) && !is_borrow
            || matches!(&place.ty, Ty::RefMut(t) if matches!(**t, Ty::Ref(_)))
        {
            place = deref(place);
        }

        if text_parts::has_borrow_in(&place.ty) {
            self.notes.typed_borrows.insert(value.span.clone());
        }

        if op.is_some() {
            place = deref_all(place);
        }

        if is_rust(&place.ty) && !self.changes_itself(&place, op, value, span) {
            if let Some(held) = self.rust_target(&place, true, span) {
                place = deref_all(held);
            }
        }

        let by = self.wanted_by(op, value, &place.ty);

        if starts_in_rust(&mut place) {
            if let Some(set) = op.is_none().then(|| self.set_in_rust(&place, value, span, out)).flatten() {
                return out.push(Stmt::Expr(set));
            }

            // The value first: it may use what is about to change.
            let mut x = self.tail(value, &by);
            self.indices_first(&mut place, &mut x, out);
            let name = self.fresh("new");
            self.cx.vars.insert(name.clone(), Var { ty: x.ty.clone(), mutable: false, param: None });
            let new = self.local(&name, span);
            let done = self.in_rust(place, None, |l, place| {
                let new = l.take(new);

                let change = match op {
                    Some(op) => Stmt::Update(place, op, new, span.clone(), false),
                    None => Stmt::Assign(place, new),
                };

                ex(Kind::Block(vec![change], None), Ty::Unit, span)
            });

            match done {
                Ok(change) => {
                    let pat = Pat::Bind(name, x.ty.clone(), false);
                    out.extend([Stmt::Let { pat, value: x, else_: None }, Stmt::Expr(change)]);
                }
                Err(_) => self.unsupported(span, "a change of something that isn't a place"),
            }

            return;
        }

        if self.changes_guard(&place) {
            return;
        }

        if !is_place(&place) && !matches!(place.kind, Kind::Unit) {
            return self.not_a_place(&place);
        }

        let before = self.notes.errors.len();

        // Another value for the name itself.
        let is_name = |n: &&String| op.is_none() && self.cx.lent_copies.contains(*n);
        let name = if let Kind::Local(n) = &place.kind { Some(n).filter(is_name).cloned() } else { None };
        self.cx.lent_copies.retain(|n| Some(n) != name.as_ref());
        self.need_mut(&place);
        self.cx.lent_copies.extend(name);

        let is_refused = self.notes.errors.len() > before;

        if op.is_none() {
            self.fill_whole(&place, value);
        }

        let changes = op.map(|op| format!("{}=", op.text())).unwrap_or_default();
        let has_operator =
            |op: &BinOp| self.has_rust_operator(&changes, &place.ty) || self.has_rust_operator(op.text(), &place.ty);

        if let Some(op) = op.filter(has_operator) {
            let mut x = self.expr(value, None);
            self.indices_first(&mut place, &mut x, out);
            let there = self.borrow_mut(place.clone());

            if self.has_operator(&changes, &[&there, &x], span) {
                let call = self.rust_operator(&changes, vec![there, x], span);
                return out.push(Stmt::Expr(call));
            }

            let x = self.rust_operator(op.text(), vec![place.clone(), x], span);
            let x = self.own_as(x, &place.ty.clone());
            return out.push(Stmt::Assign(place, x));
        }

        self.assigned = if let Kind::Local(name) = &place.kind { Some(name.clone()) } else { None };
        let errors = self.notes.errors.len();
        let mut x = self.tail(value, &by);
        self.assigned = None;

        // `p = &other` may mean the name, and not the value that it has a `&mut` of.
        if is_borrow && matches!(place.kind, Kind::Local(_)) {
            let fixes = self.notes.errors[errors..].iter_mut().filter_map(|e| e.fix.as_mut());
            fixes.for_each(|fix| fix.applies = Applies::Maybe);
        }

        if is_refused && op.is_none() && matches!(place.kind, Kind::Local(_)) {
            let is_new = matches!(&x.kind, Kind::Ref(of) if !is_place(of));
            let changed = self.notes.errors[before].changes.iter_mut();
            changed.for_each(|c| c.gets_borrow = x.ty == place.ty && !is_new);
        }

        self.indices_first(&mut place, &mut x, out);

        out.push(match op {
            Some(op) => Stmt::Update(place, op, x, span.clone(), false),
            None => Stmt::Assign(place, x),
        });
    }

    /// The type of the value in `place op= value`. `time *= 2` has a number there.
    fn wanted_by(&mut self, op: Option<BinOp>, value: E<'a>, place: &Ty) -> Ty {
        match op {
            Some(BinOp::Mul | BinOp::Div) if is_duration(place) => self.type_of(value).strip().clone(),
            _ => place.clone(),
        }
    }

    /// In `place = value` and `place += value`, the indices of the place come before the value. An
    /// assignment runs its value first, so they get names before it, if anyone could tell.
    pub(super) fn indices_first(&mut self, place: &mut Expr, value: &mut Expr, out: &mut Vec<Stmt>) {
        let mut all = Vec::new();
        indices_of(place, &mut all);
        let is_nested = all.len() > 1;
        let mut indices = Seen::default();
        all.into_iter().for_each(|i| indices.add(seen_when_run(i)));
        // They come before what the place is in, too.
        let has_more = is_nested || is_from_call(place);

        if !has_more && self.is_known(value) {
            return;
        }

        let value = seen_when_run(value);

        if value.acts || indices.acts || indices.stops && (value.stops || has_more) {
            self.name_indices(place, out);
        }
    }

    pub(super) fn name_indices(&mut self, place: &mut Expr, out: &mut Vec<Stmt>) {
        match &mut place.kind {
            Kind::Field(b, _) | Kind::Deref(b) | Kind::RefMut(b) => self.name_indices(b, out),
            Kind::Index(b, i) => {
                self.name_indices(b, out);
                let i = start_of(i);

                if self.is_fixed(i) {
                    return;
                }

                let (name, ty, span) = (self.fresh("index"), i.ty.clone(), i.span.clone());
                self.cx.vars.insert(name.clone(), Var { ty: ty.clone(), mutable: false, param: None });
                let named = self.local(&name, &span);
                let mut value = std::mem::replace(i, self.take(named));

                // It still can't change the Vector that it is for.
                if seen_when_run(&mut value).acts && is_checkable(b) {
                    let of = ex(Kind::Ref(b.clone()), b.ty.clone().by_ref(), &b.span);
                    value = ex(Kind::Std("index.first", vec![of, value]), ty.clone(), &span);
                }

                out.push(Stmt::Let { pat: Pat::Bind(name, ty, false), value, else_: None });
            }
            _ => {}
        }
    }

    /// How many entries of maps `e` goes through: 2 for `m[i][j]`.
    fn entries_in(&mut self, e: E<'a>) -> usize {
        match &e.kind {
            ExprKind::Index(base, _) => {
                let of = self.type_of(base);
                self.entries_of(&of).map_or(0, |_| 1 + self.entries_in(base))
            }
            _ => 0,
        }
    }

    /// In `m[j][k] = value`, the keys and the value come before the entry of `j`: it isn't made if
    /// the value stops, and the value can still read `m`. `m[k] += value` runs its value first, so
    /// only the keys get names then.
    fn keys_first(
        &mut self,
        m: &mut Expr,
        count: usize,
        key: &mut Expr,
        value: &mut Expr,
        is_update: bool,
        out: &mut Vec<Stmt>,
    ) {
        let mut keys = Vec::new();
        let mut seen = Seen::default();
        let mut indices = Vec::new();
        indices_of(innermost(m, count), &mut indices);
        let is_one = indices.is_empty() && count == 0;
        indices.into_iter().for_each(|i| seen.add(seen_when_run(i)));
        keys_of_entries(m, count, &mut keys);

        if is_update {
            if is_one && self.is_known(value) {
                return;
            }

            keys.iter_mut().for_each(|k| seen.add(seen_when_run(k)));
            seen.add(seen_when_run(key));
            let value = seen_when_run(value);

            if !(value.acts || seen.acts || seen.stops && value.stops) {
                return;
            }
        } else if keys.is_empty() || seen_when_run(key).is_nothing() && seen_when_run(value).is_nothing() {
            return;
        }

        self.name_indices(innermost(m, count), out);
        let mut keys = Vec::new();
        keys_of_entries(m, count, &mut keys);

        for x in keys.into_iter().chain([key]).chain(Some(value).filter(|_| !is_update)) {
            if matches!(&x.kind, Kind::Ref(of) if self.is_known(of)) {
                continue;
            }

            // A copy, so that the value can change the variable it is from.
            let is_new = matches!(&x.kind, Kind::Ref(of) if !is_place(of) || self.is_copy(&of.ty));
            let x = match &mut x.kind {
                Kind::Ref(of) if is_new => of,
                _ => x,
            };
            let (name, ty, span) = (self.fresh("first"), x.ty.clone(), x.span.clone());
            self.cx.vars.insert(name.clone(), Var { ty: ty.clone(), mutable: false, param: None });
            let named = self.local(&name, &span);
            let named = if is_new { named } else { self.take(named) };
            let value = std::mem::replace(x, named);
            let value = if is_new && is_place(&value) { self.take(value) } else { value };
            out.push(Stmt::Let { pat: Pat::Bind(name, ty, false), value, else_: None });
        }
    }

    /// Is this the same whenever it is worked out?
    fn is_known(&self, e: &Expr) -> bool {
        matches!(e.kind, Kind::Str(_) | Kind::Float(_) | Kind::Bool(_) | Kind::Char(_)) || self.is_fixed(e)
    }

    /// Is this index a number that nothing can change?
    fn is_fixed(&self, index: &Expr) -> bool {
        match &index.kind {
            Kind::Int(_) => true,
            Kind::Copy(x) => self.is_fixed(x),
            Kind::Local(name) => self.cx.vars.get(name).is_some_and(|v| !v.mutable && matches!(v.ty, Ty::Int(_))),
            _ => false,
        }
    }

    pub(super) fn not_a_place(&mut self, value: &Expr) {
        if self.refuse_constant(value) {
            return;
        }

        let e = self.error("not-mutable", &value.span, "this is a value, so it can't be changed");
        e.help = Some("a variable, a field, an item or what a `&mut` borrows can be".into());
    }

    /// `map[key] = value` and `map[key] += value`, of a Map or a SortedMap
    fn assign_entry(
        &mut self,
        mut m: Expr,
        place: E<'a>,
        op: Option<BinOp>,
        value: E<'a>,
        span: &Span,
        out: &mut Vec<Stmt>,
    ) {
        let ExprKind::Index(base, key) = &place.kind else { return };

        if op.is_none() {
            self.fill_with(&m, &[(0, key), (1, value)]);
        }

        let Some((k, v)) = self.entries_of(&m.ty) else { return };
        let by = self.wanted_by(op, value, &v);
        let mut x = self.tail(value, &by);
        let mut key = self.expr(key, None);
        let count = self.entries_in(base);

        match op {
            // `m[k] += v`: the owned key is only made when it's new.
            Some(op) => {
                let mut key = self.borrow(key);
                self.keys_first(&mut m, count, &mut key, &mut x, true, out);
                let m = self.borrow_mut(m);
                let entry = self.map_entry(m, key, &v, span);
                out.push(Stmt::Update(entry, op, x, span.clone(), false));
            }
            None => {
                key = self.own_as(key, &k);
                self.keys_first(&mut m, count, &mut key, &mut x, false, out);
                let m = self.borrow_mut(m);
                out.push(Stmt::Expr(self.map_method("insert", vec![m, key, x], option(v), span)));
            }
        }
    }

    /// Is this about the Rust value itself, and not what it leads to?
    fn changes_itself(&mut self, place: &Expr, op: Option<BinOp>, value: E<'a>, span: &Span) -> bool {
        let Some(op) = op else { return self.type_of(value) == place.ty };
        let x = self.expr(value, None);
        [format!("{}=", op.text()), op.text().to_string()].iter().any(|n| self.has_operator(n, &[place, &x], span))
    }

    pub(super) fn for_loop(
        &mut self,
        par: bool,
        in_place: bool,
        pat: &'a APat,
        iter: E<'a>,
        body: E<'a>,
        out: &mut Vec<Stmt>,
    ) {
        if let ExprKind::Range { start, end, inclusive } = &iter.kind {
            let (a, b) = (self.scalar(start), self.scalar(end));
            let elem = a.ty.clone();
            let iter = Iter::Range(a, b, *inclusive);
            let stmt = self.for_body(par, pat, &elem, iter, body);
            out.push(stmt);
            return;
        }

        let of = self.type_of(iter).strip().clone();
        let mut changed = None;

        if in_place && !par && self.crates.is_used() && (is_rust(&of) || matches!(of, Ty::Vector(_))) {
            let mut place = self.changing(iter);

            if is_rust(&of) {
                place = self.rust_target(&place, true, &iter.span).unwrap_or(place);
            }

            if matches!(place.ty.strip(), Ty::Vector(_)) && starts_in_rust(&mut place) {
                let done = self.in_rust(place, None, |l, there| {
                    let Ty::Vector(elem) = there.ty.clone() else { unreachable!("it was one just now") };
                    let items = l.borrow_mut(there);
                    let stmt = l.for_body(false, pat, &Ty::RefMut(elem), Iter::Items(items), body);
                    ex(Kind::Block(vec![stmt], None), Ty::Unit, &iter.span)
                });
                let (Ok(x) | Err(x)) = done;
                return out.push(Stmt::Expr(x));
            }

            // `state.sites` of a lock's guard has to be the one that can change.
            changed = Some(place).filter(|place| matches!(place.kind, Kind::Field(..)));
        }

        self.notes.named_values.insert(iter.span.end, iter.span.start);
        let x = changed.unwrap_or_else(|| self.expr(iter, None));
        let x = self.used_lazy(x);
        self.names_from(pat, iter);

        if in_place {
            self.keep_guard(iter);
        }

        if let Ty::Named(n, _) = x.ty.strip() {
            if self.indexes_text(n) {
                if in_place || matches!(iter.kind, ExprKind::Move(_)) {
                    self.error("move-out-of-borrow", &iter.span, "a loop can only read these texts");
                    return;
                }

                // Evaluate the collection once, then borrow a fresh header on each round.
                let at = &iter.span;
                let list = self.fresh("list");
                let value = self.borrow(x);
                let held = ex(Kind::Local(list.clone()), value.ty.clone(), at);
                out.push(Stmt::Let { pat: Pat::Bind(list, value.ty.clone(), false), value, else_: None });
                let Ty::Named(n, _) = held.ty.strip() else { unreachable!() };
                let def = self.method_of(n, "len").unwrap();
                let (len, _, _) = self.instance(def, Some(n.clone().into()), None, vec![held.ty.strip().clone()], None);
                let size = Ty::Int("usize");
                let start = ex(Kind::Int(0.into()), size.clone(), at);
                let end = ex(Kind::Call(len, vec![held.clone()]), size.clone(), at);
                let index = self.fresh("index");
                let i = ex(Kind::Local(index.clone()), size.clone(), at);
                let word = self.index_text(held, i, at);
                let mut stmt = self.for_body(par, pat, &word.ty, Iter::Range(start, end, false), body);

                if let Stmt::For { pat, body, .. } = &mut stmt {
                    let pat = std::mem::replace(pat, Pat::Bind(index, size, false));
                    let bind = Stmt::Let { pat, value: word, else_: None };
                    *body = ex(Kind::Block(vec![bind], Some(bx(body.clone()))), Ty::Unit, at);
                }

                return out.push(stmt);
            }
        }

        if !par && !in_place {
            if let Some(items) = lent_items(&x) {
                let stmt = self.for_in_rust(x, items, pat, body);
                return out.push(stmt);
            }
        }

        if let Some(each) = Self::one_by_one(&x).filter(|_| !par && !in_place) {
            let Ty::Vector(elem) = &x.ty else { unreachable!() };

            if self.is_copy(elem) {
                let mut stmt = self.for_body(par, pat, elem, Iter::Items(each), body);
                self.only_lines_with(&mut stmt);
                return out.push(stmt);
            }
        }

        if in_place {
            self.refuse_constant(&x);
        }

        let mut x = match &iter.kind {
            ExprKind::Move(_) => self.take(x),
            _ if in_place && is_place(&x) => self.borrow_mut(x),
            _ if par => self.borrow_place(x),
            _ => super::library::lazy(self.borrow_place(x)),
        };

        let is_kept = is_place(&x) || matches!(x.ty, Ty::RefMut(_));
        let is_changed = in_place && is_kept || matches!(iter.kind, ExprKind::Ref { mutable: true, .. });

        // `for mut (key, value) in map`: the keys stay, and the values can change.
        if let (true, ref t @ Ty::Named(ref n, _)) = (is_changed, x.ty.strip().clone()) {
            if self.t.sorted_map.as_ref() == Some(n) {
                let map = if matches!(x.ty, Ty::RefMut(_)) { x } else { self.borrow_mut(x) };
                let def = self.method_of(n, "changing").expect("a method of the library");
                let (name, _, entries) = self.instance(def, Some(n.clone().into()), None, vec![t.clone()], None);
                x = ex(Kind::Call(name, vec![map]), entries, &iter.span);
            }
        }

        // What has to last as long as the loop.
        let mut kept = Vec::new();

        while let Some(items) = self.lasting_items(&mut x, &mut kept) {
            if in_place || matches!(iter.kind, ExprKind::Move(_)) {
                let has = |name: &str| matches!(x.ty.strip(), Ty::Named(n, _) if self.method_of(n, name).is_some());
                let word = if in_place { "mut" } else { "move" };

                let help = if in_place && has("ids") {
                    "a loop over the ids can change them: `for id in nodes.ids`, and then `nodes[id]`".into()
                } else if in_place && has("pop_front") && has("push_back") {
                    "to change each one, take it out and put it back: `for _ in 0..line.len`, with `line.pop_front` \
                     and `line.push_back x`. A Vector can change them in their place"
                        .into()
                } else {
                    format!("leave out the `{word}`")
                };

                let e = self.error(
                    "move-out-of-borrow",
                    &iter.span,
                    "the `iter` of this type only lends its items to a loop",
                );
                e.help = Some(help);
                return;
            }

            x = items;
        }

        while is_rust(x.ty.strip()) {
            let t = x.ty.strip().clone();

            if in_place || par {
                return self.unsupported(&iter.span, "this kind of loop over a Rust collection");
            }

            let errors = self.notes.errors.len();

            if let Some((x, item)) = self.rust_loop(x.clone(), &t) {
                let is_moved = matches!(iter.kind, ExprKind::Move(_));

                if let Some(e) =
                    self.notes.errors.get_mut(errors).filter(|e| !is_moved && e.code == "move-out-of-borrow")
                {
                    e.help = Some("the loop uses it up: write `move` before it, as in `for x in move xs`".into());
                    e.fix = Fix::insert(Applies::Maybe, iter.span.start, "move ");
                }

                let elem = self.taken(&item, &iter.span);
                let stmt = self.for_body(par, pat, &elem, Iter::Rust(x, item), body);
                return out.push(with_kept(kept, stmt, &iter.span));
            }

            // What a `Deref` leads to: the list of a guard.
            let Some(target) = self.rust_target(&x, false, &iter.span) else { break };
            x = target;
        }

        if let Some(items) = items_in_rust(&x).filter(|_| !par && !in_place) {
            let stmt = self.for_in_rust(x, items, pat, body);
            return out.push(with_kept(kept, stmt, &iter.span));
        }

        let wrap: fn(Ty) -> Ty = match &x.ty {
            Ty::Ref(_) => |t| t.by_ref(),
            Ty::RefMut(_) => |t| Ty::RefMut(Box::new(t)),
            _ => |t| t,
        };

        let (written, span) = (iter, iter.span.clone());
        let (iter, elem) = match x.ty.strip().clone() {
            Ty::Vector(t) => (Iter::Items(x), wrap(*t)),
            Ty::Range(t) => (Iter::Items(x), *t),
            Ty::Map(k, v) => {
                let k = if matches!(x.ty, Ty::Map(..)) { *k } else { k.by_ref() };
                (Iter::Items(x), Ty::Tuple(vec![k, wrap(*v)]))
            }
            ref t @ Ty::Named(ref n, _) => {
                let Some((def, _)) =
                    self.t.methods.get(n).and_then(|ms| ms.iter().find(|(f, _)| f.name == "next")).cloned()
                else {
                    return self.unsupported(&iter.span, "this loop");
                };

                // `for mut item in walk` goes on where the last loop stopped.
                let errors = self.notes.errors.len();
                let x = if matches!(x.ty, Ty::RefMut(_)) {
                    self.notes.changed_names.insert(pat.span.start);
                    x
                } else {
                    self.own_as(x, t)
                };

                let is_moved = matches!(iter.kind, ExprKind::Move(_));

                if let Some(e) =
                    self.notes.errors.get_mut(errors).filter(|e| !is_moved && e.code == "move-out-of-borrow")
                {
                    e.help = Some("the loop uses it up: write `move` before it, as in `for x in move xs`".into());
                    e.fix = Fix::insert(Applies::Maybe, span.start, "move ");
                }

                let (name, _, ret) = self.instance(def, Some(n.clone().into()), None, vec![t.clone()], None);
                let Ty::Option(item) = ret else { return };
                (Iter::User(x, name), *item)
            }
            _ => return self.unsupported(&iter.span, "this loop"),
        };

        if let Iter::Items(x @ Expr { kind: Kind::Std(..), .. }) = &iter {
            let from = copied_from(x).map(|name| {
                let is_map = self.cx.vars.get(name).is_some_and(|v| matches!(v.ty.strip(), Ty::Map(..)));
                (Items { name: shown(name), is_map }, in_place)
            });
            self.chain_of = from;
        }

        self.moves_all = match &written.kind {
            ExprKind::Move(x) => Some(written.span.start..x.span.start),
            _ => None,
        };
        let mut stmt = self.for_body(par, pat, &elem, iter, body);
        self.list_copies(&mut stmt);
        out.push(with_kept(kept, stmt, &span));
    }
    /// If all that a loop over `text.lines` does is behind `if line.contains word`, it needs only
    /// the lines with the word. To look for it in the whole text is faster than in each line.
    fn only_lines_with(&self, stmt: &mut Stmt) {
        let Stmt::For { pat: Pat::Bind(line, ..), iter: Iter::Items(lines), body, .. } = stmt else { return };
        let Kind::Std(each @ "string.each_line", from) = &mut lines.kind else { return };

        let inside = match &body.kind {
            Kind::Block(stmts, Some(x)) if stmts.is_empty() => x,
            Kind::Block(stmts, None) => match &stmts[..] {
                [Stmt::Expr(x)] => x,
                _ => return,
            },
            _ => body,
        };
        let Kind::If(test, then, None) = &inside.kind else { return };
        let (first, rest) = match &test.kind {
            Kind::And(first, rest) => (first, Some(rest)),
            _ => (test, None),
        };
        let Kind::Call(name, given) = &first.kind else { return };
        let (true, [of, word]) = (name == "string_contains", &given[..]) else { return };

        // The word has to stay the same for the whole loop.
        let stays = match borrowed_name(word) {
            Some(name) => {
                let is_lent = |var: &Var| !var.mutable && matches!(var.ty, Ty::Ref(_));
                name != line && self.cx.vars.get(name).is_some_and(is_lent)
            }
            None => matches!(&word.kind, Kind::Ref(x) if matches!(x.kind, Kind::Str(_))),
        };

        if !stays || borrowed_name(of) != Some(line) {
            return;
        }

        *each = "string.each_line_with";
        from.push(word.clone());

        let inside = match rest {
            Some(rest) => ex(Kind::If(rest.clone(), then.clone(), None), Ty::Unit, &inside.span),
            None => (**then).clone(),
        };
        *body = inside;
    }
    /// What a loop over `x` goes over, if `x` has an `iter`.
    fn lasting_items(&mut self, x: &mut Expr, out: &mut Vec<Stmt>) -> Option<Expr> {
        let has_iter = matches!(x.ty.strip(), Ty::Named(n, _) if self.method_of(n, "iter").is_some());

        if !has_iter {
            return self.items_of(x);
        }

        if matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)) {
            self.keep_owner(x, out);
            return self.items_of(x);
        }

        let name = self.fresh("items");
        let kept = ex(Kind::Local(name.clone()), x.ty.clone(), &x.span);
        let items = self.items_of(&kept)?;
        out.push(Stmt::Let { pat: Pat::Bind(name, x.ty.clone(), false), value: x.clone(), else_: None });
        Some(items)
    }

    /// Gives the value that `borrow` borrows from a name, if it has none, such as the
    /// guard in `all.lock.value`.
    fn keep_owner(&mut self, borrow: &mut Expr, out: &mut Vec<Stmt>) {
        let is_borrow = matches!(borrow.ty, Ty::Ref(_) | Ty::RefMut(_));

        match &mut borrow.kind {
            Kind::Local(_) => {}
            Kind::Ref(x) | Kind::RefMut(x) | Kind::Deref(x) | Kind::Field(x, _) | Kind::Index(x, _) => {
                self.keep_owner(x, out)
            }
            Kind::Call(_, xs) if is_borrow => xs.first_mut().into_iter().for_each(|x| self.keep_owner(x, out)),
            _ if is_borrow => {}
            _ => {
                let name = self.fresh("owner");
                let kept = ex(Kind::Local(name.clone()), borrow.ty.clone(), &borrow.span);
                let value = std::mem::replace(borrow, kept);
                out.push(Stmt::Let { pat: Pat::Bind(name, value.ty.clone(), false), value, else_: None });
            }
        }
    }

    /// A loop over the items that Rust lends. With `for s in held.sites`, all that the lock `held`
    /// leads to is borrowed, so if the body changes a part of that, the loop goes over a copy.
    fn for_in_rust(&mut self, x: Expr, (items, item): (Expr, RustTy), pat: &'a APat, body: E<'a>) -> Stmt {
        if let Some(stmt) = self.loop_in_place(&x, &items, pat, body) {
            return stmt;
        }

        let elem = self.taken(&item, &x.span);
        let mut stmt = self.for_body(false, pat, &elem, Iter::Rust(items, item), body);
        let Stmt::For { iter, body, .. } = &mut stmt else { return stmt };

        if let Some((_, item)) = list_in_rust(&x).filter(|_| is_behind(&x) && is_changed_in(body, &owners(&x))) {
            // Numbers in a list of Rust are lent, and anything else is a copy by now.
            let list = x.ty.strip().clone();
            let copy = if item.is_same() { ex(Kind::Std("clone", vec![self.borrow(x)]), list, &body.span) } else { x };
            *iter = Iter::Items(copy);
        }

        stmt
    }

    pub(super) fn for_body(&mut self, par: bool, pat: &'a APat, elem: &Ty, iter: Iter, body: E<'a>) -> Stmt {
        let outside = par.then(|| std::mem::replace(&mut self.cx.shared, self.cx.vars.keys().cloned().collect()));

        if matches!((&iter, elem), (Iter::Items(x), Ty::Ref(_)) if matches!(x.ty, Ty::Vector(_))) {
            self.stored_borrows.insert(pat.span.start);
        }

        let over = match &iter {
            Iter::Items(x) | Iter::Rust(x, _) | Iter::User(x, _) => Some(x.span.clone()),
            _ => None,
        };
        let is_map = matches!(&iter, Iter::Items(x) if matches!(x.ty.strip(), Ty::Map(..)));
        let moves_all = self.moves_all.take();
        let way = match &iter {
            Iter::Items(x) | Iter::User(x, _) if !par => {
                self.lent_by(x, "").and_then(|lent| lent.way).or_else(|| self.first_of_steps(x, moves_all))
            }
            _ => None,
        };
        let over = over.map(|span| Lent { span, by: "`match` or `for`", way, is_loop: true, is_map });

        let whole = if let Iter::Items(x) = &iter { self.whole_of(x) } else { None };

        let sees_lent = match &iter {
            Iter::Items(x) => has_lent_copy(x, true),
            Iter::Rust(_, item) => is_lent_copy(item, true),
            _ => false,
        };

        let chain_of = self.chain_of.take();
        let stmt = self.scoped(|l| {
            let is_part = !matches!(pat.kind, PatKind::Bind { .. });
            let is_borrowed_copy = matches!(&iter, Iter::Items(x) if matches!(x.ty, Ty::Ref(_)) && l.is_copy(elem));
            (l.from, l.from_text, l.chain_of, l.sees_lent) = (over, whole, chain_of, sees_lent);
            let pat = l.arm_pat(pat, elem, (is_part && matches!(elem, Ty::Ref(_))) || is_borrowed_copy);
            (l.from, l.from_text, l.chain_of, l.sees_lent) = (None, None, None, false);

            Stmt::For { par, pat, iter, body: l.tail(body, &Ty::Unit) }
        });

        if let Some(outside) = outside {
            self.cx.shared = outside;
        }

        stmt
    }

    /// Local functions: remember them with the variables they capture.
    pub(super) fn local_fns(&mut self, fns: &'a [FnDef]) {
        let mut names = Vec::new();

        for f in fns {
            check::names_in_fn(f, &mut names);
        }

        let mut captures: Vec<(String, String)> = Vec::new();
        let mut siblings: Vec<(String, &'a FnDef)> = Vec::new();
        let mut constants = Vec::new();

        for n in names {
            match self.lookup(&n) {
                Some(Entry::Var(core)) if !captures.iter().any(|c| c.1 == core) => {
                    if self.cx.in_rust.contains_key(&core) {
                        let what = "a function inside another one that uses a part of a Rust value";
                        self.unsupported(&fns[0].span, what);
                    }

                    captures.push((n, core))
                }
                Some(Entry::Fn(f)) if !siblings.iter().any(|s| s.0 == n) => {
                    // Calling it needs what it captured.
                    for c in f.captures {
                        if !captures.iter().any(|d| d.1 == c.1) {
                            captures.push(c);
                        }
                    }

                    siblings.push((n, f.def));
                }
                Some(constant @ Entry::Const(_)) => constants.push((n, constant)),
                _ => {}
            }
        }

        for f in fns {
            siblings.retain(|s| s.0 != f.name);
            siblings.push((f.name.clone(), f));
        }

        for f in fns {
            let (captures, constants) = (captures.clone(), constants.clone());
            let entry = Entry::Fn(LocalFn { def: f, captures, constants, fns: siblings.clone() });
            self.cx.scopes.last_mut().unwrap().insert(f.name.clone(), entry);
        }
    }
}

/// The loop, in a block with what it needs until its end.
fn with_kept(mut kept: Vec<Stmt>, stmt: Stmt, span: &Span) -> Stmt {
    if kept.is_empty() {
        return stmt;
    }

    kept.push(stmt);
    Stmt::Expr(ex(Kind::Block(kept, None), Ty::Unit, span))
}

/// The variable whose items a chain gives, as copies or borrows, such as `xs` in `xs.zip ys |> .skip 1`.
/// What a `map` gives is new.
fn copied_from(chain: &Expr) -> Option<&str> {
    match &chain.kind {
        Kind::Std("items.collect" | "items.copied" | "items.borrowed", xs) => copied_from(&xs[0]),
        Kind::Std(step, xs) if step.starts_with("steps.") && !step.contains("map") => copied_from(&xs[0]),
        Kind::Ref(x) if is_place(x) => root(x),
        _ => None,
    }
}

/// What tells when an expression runs.
#[derive(Default)]
pub(super) struct Seen {
    /// It may change or print something.
    acts: bool,
    /// It may stop the program.
    stops: bool,
}
impl Seen {
    fn add(&mut self, other: Seen) {
        self.acts |= other.acts;
        self.stops |= other.stops;
    }
    pub(super) fn is_nothing(&self) -> bool {
        !self.acts && !self.stops
    }
}

pub(super) fn seen_when_run(e: &mut Expr) -> Seen {
    let is_float = matches!(e.ty, Ty::Float(_));

    let mut seen = match e.kind {
        Kind::Index(..) => Seen { acts: false, stops: true },
        Kind::Arith(..) | Kind::Neg(_) => Seen { acts: false, stops: !is_float },
        Kind::Unit | Kind::Bool(_) | Kind::Int(_) | Kind::Float(_) | Kind::Char(_) | Kind::Str(_) => Seen::default(),
        Kind::Limit(_) | Kind::Local(_) | Kind::Field(..) | Kind::Deref(_) | Kind::Copy(_) => Seen::default(),
        Kind::Ref(_)
        | Kind::RefMut(_)
        | Kind::FromRust(..)
        | Kind::And(..)
        | Kind::Or(..)
        | Kind::Not(_)
        | Kind::Tuple(_) => Seen::default(),
        Kind::Vector(_) | Kind::Struct(_) | Kind::Variant(..) => Seen::default(),
        Kind::Std("int.from" | "int.truncate_from" | "int.min" | "int.max", _) => Seen::default(),
        _ => Seen { acts: true, stops: true },
    };

    e.parts(&mut |x| seen.add(seen_when_run(x)));
    seen
}

/// The `2` of `xs[2..]`, or else the index itself.
fn start_of(index: &mut Expr) -> &mut Expr {
    if !matches!(index.kind, Kind::Std("places.from", _)) {
        return index;
    }

    let Kind::Std(_, xs) = &mut index.kind else { unreachable!("just seen") };
    &mut xs[0]
}

/// The indices in a place, from left to right.
fn indices_of<'e>(place: &'e mut Expr, all: &mut Vec<&'e mut Expr>) {
    match &mut place.kind {
        Kind::Field(b, _) | Kind::Deref(b) | Kind::RefMut(b) => indices_of(b, all),
        Kind::Index(b, i) => {
            indices_of(b, all);
            all.push(start_of(i));
        }
        _ => {}
    }
}

/// Is this place in what a call gives, and not in a variable?
pub fn is_from_call(place: &Expr) -> bool {
    match &place.kind {
        Kind::Field(of, _) | Kind::Index(of, _) | Kind::Deref(of) | Kind::Ref(of) | Kind::RefMut(of) => {
            is_from_call(of)
        }
        kind => !matches!(kind, Kind::Local(_)),
    }
}

/// The `m` in `m[i][j]`, which has `count` keys.
fn innermost(m: &mut Expr, count: usize) -> &mut Expr {
    if count == 0 || !matches!(m.kind, Kind::Deref(_) | Kind::RefMut(_) | Kind::Call(..)) {
        return m;
    }

    match &mut m.kind {
        Kind::Deref(m) | Kind::RefMut(m) => innermost(m, count),
        Kind::Call(_, args) => innermost(&mut args[0], count - 1),
        _ => unreachable!("just seen"),
    }
}

/// The keys in `m[i][j]`, which has `count` of them, from left to right.
fn keys_of_entries<'e>(m: &'e mut Expr, count: usize, all: &mut Vec<&'e mut Expr>) {
    match &mut m.kind {
        Kind::Deref(m) | Kind::RefMut(m) => keys_of_entries(m, count, all),
        Kind::Call(_, args) if count > 0 => {
            if let [m, key, ..] = args.as_mut_slice() {
                keys_of_entries(m, count - 1, all);
                all.push(key);
            }
        }
        _ => {}
    }
}

/// The variable, if it is nothing but that, or what that borrows.
fn borrowed_name(e: &Expr) -> Option<&str> {
    match &e.kind {
        Kind::Local(name) => Some(name),
        Kind::Ref(x) | Kind::Deref(x) | Kind::Copy(x) => borrowed_name(x),
        _ => None,
    }
}

/// The call that a value comes from, and how many Options and Results are taken off what it gives.
pub(super) fn call_inside(value: &ast::Expr) -> (&ast::Expr, usize) {
    match &value.on_its_own_line().kind {
        ExprKind::Try { expr, .. } => {
            let (call, taken) = call_inside(expr);
            (call, taken + 1)
        }
        ExprKind::Field(of, name) if name == "unwrap" => {
            let (call, taken) = call_inside(of);
            (call, taken + 1)
        }
        ExprKind::Await(of) => call_inside(of),
        _ => (value.on_its_own_line(), 0),
    }
}

/// Does this come from a call such as the `Deref` of a lock, or is it a part of a type with a Rust
/// derive? Only in a value of a crate itself, each field is borrowed alone.
pub(super) fn is_behind(list: &Expr) -> bool {
    match &list.kind {
        Kind::Rust(..) => true,
        Kind::Field(of, _) => of.ty == Ty::hidden() || is_behind(of),
        Kind::FromRust(_, x) | Kind::Ref(x) | Kind::Deref(x) | Kind::Index(x, _) => is_behind(x),
        _ => false,
    }
}

/// The variables that a list of Rust is reached through, and not the ones that are only copied,
/// such as the `i` of `held.rows[i]`.
pub(super) fn owners(list: &Expr) -> HashSet<&str> {
    let mut names = HashSet::new();
    let mut left = vec![list];

    while let Some(x) = left.pop() {
        match &x.kind {
            Kind::Local(name) => {
                names.insert(name.as_str());
            }
            Kind::Copy(_) => {}
            _ => x.parts_ref(&mut |part| left.push(part)),
        }
    }

    names
}

/// Does something in `body` change one of these variables, or move it?
pub(super) fn is_changed_in(body: &Expr, names: &HashSet<&str>) -> bool {
    let is_one = |place: &Expr| root(place).is_some_and(|name| names.contains(name));
    let mut left = vec![body];

    while let Some(x) = left.pop() {
        let is_changed = match &x.kind {
            Kind::Ref(place) | Kind::Copy(place) if is_one(place) => continue,
            Kind::RefMut(place) | Kind::Move(place) => is_one(place),
            Kind::Local(_) => is_one(x) && matches!(x.ty, Ty::RefMut(_)),
            Kind::Block(stmts, _) => {
                stmts.iter().any(|s| matches!(s, Stmt::Assign(place, _) | Stmt::Update(place, ..) if is_one(place)))
            }
            _ => false,
        };

        if is_changed {
            return true;
        }

        x.parts_ref(&mut |part| left.push(part));
    }

    false
}
