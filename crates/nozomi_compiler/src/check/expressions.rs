//! Expressions.

use super::habits::WHOLE;
use super::hints::{instead, word_of_others};
use super::module::{missing_fields, values};
use super::other_languages::path;
use super::points::divides_numbers;
use super::*;
use crate::fix::{Edit, APART};
use crate::link::{is_duration, is_method_of_numbers};
use crate::lower::is_method_step;
use nozomi_syntax::parser::{how_to_stop, DEFAULT_VALUE};
use nozomi_syntax::templates::{with_percents, Part, STAYS_ON_LINE};

const TRY_NEEDS: &str = "`try` needs a Result or an Option";
pub(super) const HOW_TO_FAIL: &str = "`fail \"why\"` makes an `Error` of a text, and returns it";

impl<'a> Checker<'a> {
    pub(super) fn infer(&mut self, e: &'a Expr) -> Ty {
        let errors = self.errors.len();
        let t = self.infer_kind(e);
        self.note_chain(e, &t);
        self.note_char(e, &t);
        self.expr_types.insert(e, t.clone());

        if self.errors.len() > errors {
            self.offer_ours(e, errors);
        }

        t
    }

    pub(super) fn infer_kind(&mut self, e: &'a Expr) -> Ty {
        let span = &e.span;

        match &e.kind {
            ExprKind::Unit => unit(),
            ExprKind::Bool(_) => con("bool"),
            ExprKind::Int(n, ty) => {
                let v = ty.map_or_else(|| self.fresh(Kind::Int, span), con);
                self.int_lits.push((span.clone(), *n, v.clone()));
                v
            }
            ExprKind::Float(double, single, ty) => {
                let t = ty.map_or_else(|| self.fresh(Kind::Float, span), con);
                self.float_lits.push((span.clone(), *double, *single, t.clone()));
                self.int_ops.push((span.clone(), t.clone()));
                t
            }
            ExprKind::Char(c) => self.written_char(*c, span),
            ExprKind::Str(parts) => {
                for p in parts {
                    if let StrPart::Hole { expr, spec } = p {
                        let t = self.infer(expr);

                        // For a type of a crate, it is up to its `Display`.
                        let is_of_crate = matches!(self.resolve(&t), Ty::Con(n, _) if n.starts_with("Rust."));

                        if spec.as_deref().is_some_and(|s| s.contains('.')) && !is_of_crate {
                            self.require_kind(&t, Kind::Float, &expr.span, "a precision in a format spec");
                        }

                        self.check_shown(expr);

                        if !spec.as_deref().is_some_and(|s| s.ends_with('?')) {
                            self.need(&t, "Display", &expr.span);
                        }

                        // A negative number's hex digits depend on its type.
                        if spec.as_deref().is_some_and(|s| s.ends_with(['x', 'X'])) {
                            self.int_ops.push((expr.span.clone(), t));
                        }
                    }
                }

                con("String")
            }
            ExprKind::Tagged { parts, .. } => {
                for p in parts {
                    if let StrPart::Hole { expr, .. } = p {
                        self.infer(expr);
                    }
                }

                self.fresh(Kind::Any, span)
            }
            ExprKind::Bytes(_) => Ty::Con("Vector".into(), vec![con("u8")]),
            ExprKind::Name(n) => self.name(n, span),
            ExprKind::Variant(name) if is_ordering(name) && !self.enums_with.contains_key(name) => con("Ordering"),
            ExprKind::Variant(name) => {
                let given = std::mem::take(&mut self.variant_args);
                let t = self.fresh(Kind::Any, span);

                // The orders of an `Atomic` are in no list, so they count as one more enum.
                if self.needs_its_type(name) || is_ordering(name) {
                    let payload: Vec<Ty> = (0..given).map(|_| self.fresh(Kind::Any, span)).collect();
                    self.deferred.push(Deferred::Variant {
                        name: name.clone(),
                        ty: t.clone(),
                        payload: payload.clone(),
                        span: span.clone(),
                    });
                    return if payload.is_empty() { t } else { fn_ty(payload, t) };
                }

                match self.variant_payload(name, &t, span) {
                    None => Ty::Error,
                    Some((payload, _)) if payload.is_empty() => t,
                    Some((payload, _)) => fn_ty(payload, t),
                }
            }
            ExprKind::Field(base, name) => {
                if let ExprKind::Name(tn) = &base.kind {
                    // `Rust.shapes.Meters` is a function too.
                    let shadowed = self.lookup(tn).is_some() && !tn.starts_with("Rust.");
                    let param = self.generics.iter().rev().find_map(|g| g.get(tn)).filter(|_| !shadowed);

                    if let Some(t) = param.cloned() {
                        return self.of_param(&t, name, &base.span, span);
                    }

                    if !shadowed && self.is_type_name(tn) {
                        let is_unit_method = tn.starts_with("Rust.")
                            && self.lookup(tn).is_some_and(|b| b.auto_call)
                            && self.has_self(tn, name, span);
                        if !is_unit_method {
                            return self.associated(tn, name, &base.span, span);
                        }
                    }

                    let makes_one = matches!(name.as_str(), "new" | "default") || name.starts_with("from");

                    if !shadowed && makes_one && (tn == "Error" || self.enums_with.contains_key(tn)) {
                        return self.not_a_type(tn, name, &base.span);
                    }
                }

                if matches!(base.kind, ExprKind::Field(..) | ExprKind::Index(..)) && self.can_change(name) {
                    self.note_change(base, Some(name));
                }

                self.takes_chain(base);
                let bt = if adds(name) { self.entry(base) } else { self.infer(base) };
                let known = self.resolve(&bt);

                if self.par_depth > 0 && self.changes(&known, name) {
                    self.check_race(base, &base.span);
                }

                let before = self.errors.len();
                let t = self.member(&bt, name, span);

                if let ExprKind::Name(n) = &base.kind {
                    self.note_used_whole(before, n);
                }

                if let Some(e) = self.errors.get_mut(before).filter(|_| is_of_option(name)) {
                    let is_plain = matches!(&known, Ty::Con(n, _) if n != "Option" && n != "Result");
                    let only_lists =
                        e.help.as_ref().is_none_or(|h| h.starts_with("`nozomi guide ") || h.starts_with("it has "));

                    if is_plain && only_lists && e.fix.is_none() && e.message.contains("has no field or method") {
                        let help = format!("it is no Option, and always has a value: `.{name}` isn't needed");
                        e.help = Some(help);
                    }

                    offer_get(e, base);
                }

                t
            }
            ExprKind::Call(f, args) => {
                if let Some(asked) = self.asks_for_null(e).or_else(|| self.word_not(e)).or_else(|| self.word_xor(e)) {
                    return asked;
                }

                if let Some(first) = args.first() {
                    if first.label.is_none()
                        && matches!(&first.value.kind, ExprKind::Name(n) if n == "is")
                        && self.lookup("is").is_none()
                    {
                        let e = self.error("unknown-name", &first.value.span, "Nozomi has no `is` operator");
                        e.help = Some("write `==`, or `.is_none` / `match` for an Option".into());
                        return Ty::Error;
                    }
                }

                if args.iter().any(|a| matches!(&a.value.kind, ExprKind::Name(n) if n == "or")) && self.has_word_or(e) {
                    return Ty::Error;
                }

                if let ExprKind::Name(n) = &f.kind {
                    if let Some(result) = self.call_of_others(n, f, args) {
                        return result;
                    }
                }

                if matches!(&f.kind, ExprKind::Name(n) if n == "assert") {
                    if let [asserted] = args.as_slice() {
                        match &asserted.value.kind {
                            // `assert(ok, "why")`
                            ExprKind::Tuple(items) if matches!(items.as_slice(), [_, m] if is_text(m)) => {
                                self.infer(&items[0]);
                                self.no_message(&items[1].span, None);
                                return unit();
                            }
                            _ => self.message_of_assert = message_in(&asserted.value),
                        }
                    }
                }

                if let Some(result) = self.prints_like_others(f, args) {
                    return result;
                }

                self.variant_args = if matches!(f.kind, ExprKind::Variant(_)) { args.len() } else { 0 };
                self.note_called(f, args);
                let ft = self.infer(f);

                match &f.kind {
                    ExprKind::Field(..) if matches!(self.resolve(&ft), Ty::Var(_)) => {
                        self.called_late.insert(f.span.clone(), LateCall { f, args, span: span.clone() });
                    }
                    ExprKind::Name(n) if n == "Err" => drop(self.errs.entry(span.clone()).or_insert(f.span.clone())),
                    ExprKind::Name(n) if (n == "Some" || n == "Ok") && args.len() == 1 => {
                        self.wrapped.insert(span.clone(), f.span.start..args[0].value.span.start);
                    }
                    _ => {}
                }

                self.is_scope = is_scope(&ft) && matches!(args[0].value.kind, ExprKind::Closure { .. });
                let is_select =
                    matches!(&f.kind, ExprKind::Field(of, _) if matches!(&of.kind, ExprKind::Name(n) if n == SELECT));
                self.gives_chains(f, &ft, None, args);
                self.wants_items(&f.span, args);
                let mut argv = self.arguments(&ft, None, args);

                if is_select {
                    self.events.extend(args.iter().map(|a| &a.value));
                }

                if let [_, work] = args.as_slice() {
                    self.note_within(f, &work.value);
                }

                if is_select || self.waits_for_args(f) {
                    argv = argv.into_iter().map(|(label, t, span)| (label, self.as_future(t, &span), span)).collect();
                }

                let ft = self.search(f, ft, args.last().map(|a| &a.value), &argv);
                self.atomic_call(f, args, span);

                if let ([given], true) = (args.as_slice(), self.makes_text(f)) {
                    self.check_shown(&given.value);

                    if matches!(f.kind, ExprKind::Name(_)) {
                        self.printed.insert(f.span.start, given.value.span.clone());
                    }
                }

                self.offer_wrapping_operator(f, &argv);

                if let Some((_, first, _)) = argv.first() {
                    self.offer_method(f, args, first, false);
                }

                let is_called = self.called_already(f, &ft, args, span);
                let cuts_where = self.cuts_where(f, &ft, &argv);
                let t = self.call(if is_called { &Ty::Error } else { &ft }, argv, span);

                if let Some(e) = self.errors.last_mut().filter(|e| Some(&e.span) == cuts_where.as_ref()) {
                    e.help = Some("`split_where` cuts at the characters that pass a test".into());
                }

                self.offer_borrow_of_call(&ft, args, span);

                if let (ExprKind::Field(_, name), [by, start]) = (&f.kind, args.as_slice()) {
                    self.offer_fold(name, f.span.end, [&by.value, &start.value], span);
                }

                if self.offer_method_of_result(f, args, span) {
                    return Ty::Error;
                }

                self.offer_sort_with(f, args);

                if let (ExprKind::Field(_, name), [given]) = (&f.kind, args.as_slice()) {
                    if matches!(name.as_str(), "zip" | "extend" | "chain") {
                        self.takes_chain(&given.value);
                        self.items_given(&f.span, &given.value.span);
                    }
                }

                t
            }
            ExprKind::Binary(op, a, b) => match self.asks_for_null(e).or_else(|| self.word_not(e)) {
                Some(asked) => asked,
                None => self.binary(*op, a, b, span),
            },
            ExprKind::Unary(op, a) => {
                let t = self.infer(a);

                if let Some(t) = self.lanes_prefix(*op, &t, span) {
                    return t;
                }

                match op {
                    UnOp::Neg if self.has_rust_operator(NEG, &t) => return self.rust_operator(NEG, &[t], span),
                    UnOp::Not if self.has_rust_operator(NOT, &t) => return self.rust_operator(NOT, &[t], span),
                    UnOp::Neg if self.is_operator_of_derive(NEG, &t, span) => return Ty::Error,
                    UnOp::Not if self.is_operator_of_derive(NOT, &t, span) => return Ty::Error,
                    UnOp::Neg => {
                        let before = self.errors.len();
                        self.require_kind(&t, Kind::Num, span, "`-`");

                        if let Some(help) = self.negated(&t) {
                            self.errors[before..].iter_mut().for_each(|e| e.help = Some(help.clone()));
                        }

                        // `-128` as an `i8`: the literal fits once negated.
                        if let ExprKind::Int(n, _) = &a.kind {
                            if let Some(l) = self.int_lits.iter_mut().rev().find(|l| l.0 == a.span) {
                                l.1 = -*n;
                            }
                        }

                        self.int_ops.push((span.clone(), t.clone()));
                    }
                    UnOp::Not => {
                        if !matches!(self.resolve(&t), Ty::Con(ref n, _) if INTS.contains(&n.as_str())) {
                            self.expect(&con("bool"), &t, &a.span);
                        }

                        self.int_ops.push((span.clone(), t.clone()));
                    }
                    UnOp::Deref => {
                        if self.is_open(&t) {
                            self.solve(false);
                        }

                        if let Some(target) = self.rust_target(&t, span) {
                            let (pointer, stars) = self.behind.get(&a.span).cloned().unwrap_or((t, 0));
                            self.behind.insert(span.clone(), (pointer, stars + 1));
                            return target;
                        }

                        if let Ty::Con(n, args) = self.resolve(&t) {
                            if matches!(n.as_str(), "MutPtr" | "ConstPtr") {
                                self.need_unsafe(span, "following a raw pointer");
                                return args[0].clone();
                            }
                        }
                    }
                }

                t
            }
            ExprKind::Ref { mutable, expr } => {
                if *mutable {
                    self.note_change(expr, None);
                    self.check_race(expr, span);
                }

                let t = self.infer(expr);

                if let (false, Some(behind)) = (*mutable, self.behind.get(&expr.span).cloned()) {
                    self.behind.insert(span.clone(), behind);
                }

                t
            }
            ExprKind::Dyn(expr) => {
                let value = self.infer(expr);
                let result = self.fresh(Kind::Any, span);
                self.deferred.push(Deferred::Dyn { value, result: result.clone(), span: span.clone() });
                result
            }
            ExprKind::Move(expr) => {
                let t = self.infer(expr);
                if let Some(closure) = self.droppable.get(&expr.span).cloned() {
                    self.droppable.insert(span.clone(), closure);
                }
                t
            }
            ExprKind::Await(expr) => {
                let t = self.infer(expr);
                self.awaited(&t, span, expr)
            }
            ExprKind::Unsafe(expr) => {
                let outer = std::mem::replace(&mut self.trusted, true);
                let t = self.infer(expr);
                self.trusted = outer;
                t
            }
            ExprKind::Index(base, idx) => {
                self.takes_chain(base);
                let bt = self.infer(base);
                let it = self.infer(idx);
                let is_list = matches!(self.resolve(&bt), Ty::Con(n, _) if n == "Vector");

                if is_negative(idx) && is_list {
                    self.int_lits.retain(|l| l.0.start < idx.span.start || l.0.end > idx.span.end);
                    let e =
                        self.error("type-mismatch", &idx.span, "an index counts from the start, and can't be negative");
                    e.help = Some("`xs.last` gives the last item, as an Option".into());
                    return Ty::Error;
                }

                match self.resolve(&bt) {
                    Ty::Var(_) => {
                        let r = self.fresh(Kind::Any, span);
                        self.deferred.push(Deferred::Index {
                            base: bt,
                            idx: it,
                            result: r.clone(),
                            span: span.clone(),
                        });
                        r
                    }
                    b => self.index_type(&b, &it, span),
                }
            }
            ExprKind::Tuple(items) => Ty::Tuple(items.iter().map(|i| self.infer(i)).collect()),
            ExprKind::Array(items) => {
                let elem = self.fresh(Kind::Any, span);
                let mut first = Vec::new();

                for i in items {
                    self.wants(i, &elem);
                    let t = self.infer(i);

                    if self.waits_as_char(i, &t, &elem) {
                        first.push(last_expr_span(i));
                        continue;
                    }

                    self.chars_before(&mut first, &t, &elem);
                    self.expect_beside(&elem, &t, &i.span);
                }

                self.chars_before(&mut first, &con("char"), &elem);
                Ty::Con("Vector".into(), vec![elem])
            }
            ExprKind::Struct { name, fields } => self.struct_lit(name, fields, span),
            ExprKind::RecordUpdate { base, fields } => {
                self.given_once(fields, |x| &x.span);
                let bt = self.infer(base);

                for (f, fe) in fields {
                    let vt = self.field_value(f, fe);

                    if let Ty::Var(_) = self.resolve(&bt) {
                        self.deferred.push(Deferred::Member {
                            recv: bt.clone(),
                            name: f.clone(),
                            result: vt,
                            span: fe.span.clone(),
                            trusted: self.trusted,
                        });
                        continue;
                    }

                    let ft = self.field_type(&bt, f, &fe.span);
                    self.give(&ft, &vt, &fe.span);
                    self.misspelt_both(f, fe);
                }

                bt
            }
            ExprKind::Closure { params, types, unit: u, body } => {
                let is_scope = std::mem::take(&mut self.is_scope);
                self.scopes.push(HashMap::new());
                let mut ps = Vec::new();

                if *u {
                    ps.push(unit());
                }

                let mut wanted = std::mem::take(&mut self.closure_params).into_iter();
                let mut binds = Vec::new();

                for (p, ty) in params.iter().zip(types) {
                    let wanted = wanted.next();

                    let t = match ty {
                        Some(ty) => {
                            self.no_length_of_function(ty);
                            self.conv_type(ty, &HashMap::new(), &p.span)
                        }
                        None => {
                            let t = wanted.unwrap_or_else(|| self.fresh(Kind::Any, &p.span));

                            if !is_shorthand(p) {
                                self.note_open(Place::Parameter, &p.span, &t);
                            }

                            t
                        }
                    };

                    self.pat(p, &t, &mut binds);
                    let help =
                        "take the value by a name and `match` it, or write a `function` with an arm for each case";
                    self.only_patterns.push(OnlyPattern { pat: p, ty: t.clone(), help: Some(help) });
                    ps.push(t);
                }

                self.bind_all(binds, span);
                let r = self.fresh(Kind::Any, &body.span);
                let awaits = if is_scope { Awaits::Yes } else { Awaits::Closure };
                self.ret.push(RetCtx {
                    ret: r.clone(),
                    is_written: false,
                    is_open_main: false,
                    is_main: false,
                    awaits,
                });
                let jumps = std::mem::replace(&mut self.jumps, Jumps::OutsideLoops);
                let bt = self.infer(body);
                self.no_last_return(body);
                self.jumps = jumps;

                // A written `fun` that ends in an `ignorable val` may be used where `... -> ()` is wanted.
                let mut calls = Vec::new();
                last_calls(body, &mut calls);
                let droppable = !calls.is_empty() && calls.iter().all(|call| self.ignorable.contains(call));

                if let (true, Ty::Var(v)) = (droppable, &r) {
                    if matches!(self.resolve(&r), Ty::Var(w) if w == *v) {
                        self.pending_closures.insert(*v, (bt.clone(), body.span.clone(), span.clone()));
                        self.droppable.insert(span.clone(), (span.clone(), *v));
                    } else {
                        self.expect(&r, &bt, &last_expr_span(body));
                    }
                } else {
                    self.expect(&r, &bt, &last_expr_span(body));
                }

                self.ret.pop();
                self.scopes.pop();
                fn_ty(ps, r)
            }
            ExprKind::Function(arms) => {
                let p = self.fresh(Kind::Any, span);
                let r = self.fresh(Kind::Any, span);
                let r = self.arms(arms, &p, r, span, "`function`");
                fn_ty(vec![p], r)
            }
            ExprKind::If { cond, then, else_ } => {
                let inside = self.has_value_inside(cond, then);

                if inside.is_none() {
                    self.condition(cond);
                }

                if else_.is_none() {
                    self.note_unused(then);
                }

                let tt = self.with_value(inside, |c| c.infer(then));

                match else_ {
                    Some(el) => {
                        self.wants(el, &tt);
                        let et = self.infer(el);
                        self.sides((then, tt), (el, et))
                    }
                    None => {
                        self.lacks_else(span, &tt);
                        self.ignore(then, tt);
                        unit()
                    }
                }
            }
            ExprKind::IfLet { pat, value, then, else_ } => {
                let vt = self.infer(value);
                let vt = self.taken_apart(value, vt, &[pat]);
                self.scopes.push(HashMap::new());
                let mut binds = Vec::new();
                self.pat(pat, &vt, &mut binds);
                self.bind_all(binds, &pat.span);

                if has_sides(pat) {
                    self.only_patterns.push(OnlyPattern { pat, ty: vt, help: None });
                }

                if else_.is_none() {
                    self.note_unused(then);
                }

                let tt = self.infer(then);
                self.scopes.pop();

                match else_ {
                    Some(el) => {
                        self.wants(el, &tt);
                        let et = self.infer(el);
                        self.sides((then, tt), (el, et))
                    }
                    None => {
                        self.lacks_else(span, &tt);
                        self.ignore(then, tt);
                        unit()
                    }
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                let st = self.infer(scrutinee);
                let pats: Vec<&Pat> = arms.iter().map(|arm| &arm.pat).collect();
                let st = self.taken_apart(scrutinee, st, &pats);
                let r = self.fresh(Kind::Any, span);
                let head = scrutinee.span.start..scrutinee.span.end;
                let span = e.span.start..head.end;
                self.arms(arms, &st, r, &span, if is_event_result(scrutinee) { "`select`" } else { "`match`" })
            }
            ExprKind::Block(stmts) => {
                self.scopes.push(HashMap::new());
                let known = self.errors.len();
                let mut last = unit();

                for (i, s) in stmts.iter().enumerate() {
                    if i + 1 == stmts.len() {
                        if let Stmt::Expr(e) = s {
                            last = if self.is_old_next(e) { self.fresh(Kind::Any, span) } else { self.infer(e) };
                            continue;
                        }
                    }

                    self.stmt(s);
                }

                let is_endless = |s: &Stmt| matches!(s, Stmt::While { .. }) && self.is_endless;

                if stmts.last().is_some_and(|s| always_jumps(s) || is_endless(s)) {
                    last = self.fresh(Kind::Any, span);
                } else if let Some(end) = stmts.last() {
                    self.note_valueless(span, stmts, end);
                }

                self.note_asked(stmts);
                self.offer_drop(stmts, &[], known);
                self.scopes.pop();
                last
            }
            ExprKind::Try { expr, label } => {
                self.check_jump("try", span);
                let before = self.errors.len();
                let t = self.infer(expr);

                // `try ages.get "a" 3` has its way out already.
                for e in self.errors[before..].iter_mut().filter(|e| e.span == expr.span) {
                    if e.help.as_ref().is_some_and(|help| help.ends_with("|> .unwrap_or c`")) {
                        (e.help, e.fix) =
                            (Some("`try` needs the Option of `a.get b`: leave out the other value".into()), None);
                    }
                }

                if label.is_none() {
                    self.tries.insert(span.clone(), Tried { start: expr.span.start, ty: t.clone(), steps: None });
                }

                self.try_type(&t, label.as_ref(), span)
            }
            ExprKind::Range { start, end, .. } => {
                let a = self.infer(start);
                let b = self.infer(end);
                self.expect(&a, &b, &end.span);
                self.counted.push(a.clone());

                // A Rust function can take one of floats or texts, and only lowering knows which
                // are from Rust.
                let is_for_rust = self.is_float(&a) || self.resolve(&a) == con("String");

                if !self.range_args.contains(span) || !is_for_rust {
                    let before = self.errors.len();
                    self.require_kind(&a, Kind::Int, span, "a range");

                    if let Some(e) = self.errors.get_mut(before).filter(|_| is_for_rust && self.uses_crates) {
                        e.help = Some("a Rust function can take this one, if it is written out in the call".into());
                    }

                    // Where the range ends depends on its type.
                    self.int_ops.push((span.clone(), a.clone()));
                }

                Ty::Con("Range".into(), vec![a])
            }
            ExprKind::End => con("usize"),
            ExprKind::Todo => {
                let t = self.fresh(Kind::Any, span);
                self.holes.push((span.clone(), t.clone()));
                t
            }
            ExprKind::Exit(code) => {
                self.uses.push((span.clone(), outside::Use::Outside("Process.exit")));
                let t = self.infer(code);
                self.expect(&con("u8"), &t, &code.span);
                self.fresh(Kind::Any, span)
            }
        }
    }

    /// The types of a call's arguments. Closures come last: by then the other
    /// arguments may have told what the closures take.
    fn arguments(&mut self, f: &Ty, piped: Option<(&Ty, &Span)>, args: &'a [Arg]) -> Vec<(Option<String>, Ty, Span)> {
        let is_closure = |a: &Arg| matches!(a.value.kind, ExprKind::Closure { .. });
        let ranges = args.iter().filter(|a| matches!(a.value.kind, ExprKind::Range { .. }));
        self.range_args.extend(ranges.map(|a| a.value.span.clone()));

        if let Ty::Fn(params, _) = self.resolve(f) {
            let mut places = params.iter().filter(|p| p.label.is_none()).skip(usize::from(piped.is_some()));

            for a in args {
                let p = if a.label.is_none() { places.next() } else { params.iter().find(|p| p.label == a.label) };

                if let Some(p) = p {
                    self.wants(&a.value, &p.ty);
                }
            }
        }

        let mut types: Vec<Option<Ty>> = args.iter().map(|a| (!is_closure(a)).then(|| self.infer(&a.value))).collect();

        if args.iter().any(is_closure) {
            if self.is_open(f) {
                self.solve(false);
            }

            let params = match self.resolve(f) {
                Ty::Fn(params, _) => params,
                _ => Vec::new(),
            };

            let mut places = params.iter().filter(|p| p.label.is_none());

            if let (Some((t, span)), Some(p)) = (piped, piped.and_then(|_| places.next())) {
                let _ = self.unify(&p.ty, t, span);
            }

            let wanted: Vec<Option<&FnParam>> = args
                .iter()
                .map(|a| if a.label.is_none() { places.next() } else { params.iter().find(|p| p.label == a.label) })
                .collect();
            // `call` reports what doesn't fit.
            for ((a, t), p) in args.iter().zip(&types).zip(&wanted) {
                if let (Some(t), Some(p)) = (t, p) {
                    let _ = self.unify(&p.ty, t, &a.value.span);
                }
            }

            let known = args.iter().zip(&types).zip(&wanted).filter(|((_, t), _)| t.is_some());
            let given: Vec<_> =
                known.filter_map(|((a, _), p)| Some((p.as_ref()?.ty.clone(), a.value.span.clone()))).collect();
            self.walks_given(&given);

            for ((a, t), p) in args.iter().zip(&mut types).zip(&wanted) {
                if t.is_none() {
                    if let Some(Ty::Fn(ps, _)) = p.map(|p| self.resolve(&p.ty)) {
                        self.closure_params = ps.into_iter().map(|p| p.ty).collect();
                    }

                    *t = Some(self.infer(&a.value));
                }
            }
        }

        for a in args {
            if self.is_plain(&a.value) {
                self.plain_args.insert(a.value.span.clone());
            }
        }

        args.iter().zip(types).map(|(a, t)| (a.label.clone(), t.unwrap_or(Ty::Error), a.value.span.clone())).collect()
    }

    /// A name or a literal: it does the same wherever it stands in its call.
    pub(super) fn is_plain(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Name(n) => self.lookup(n).is_some_and(|b| !b.auto_call),
            ExprKind::Unit | ExprKind::Bool(_) | ExprKind::Int(..) | ExprKind::Float(..) | ExprKind::Char(_) => true,
            ExprKind::Str(parts) => parts.iter().all(|p| matches!(p, StrPart::Text(_))),
            ExprKind::Unary(UnOp::Neg, of) => matches!(of.kind, ExprKind::Int(..) | ExprKind::Float(..)),
            _ => false,
        }
    }

    /// Labels are written in the order of the parameters, so that each call
    /// has one spelling and evaluates its arguments in one order.
    pub(super) fn label_order(&mut self, params: &[FnParam], args: &[(Option<String>, Ty, Span)]) {
        let mut positional = params.iter().enumerate().filter(|(_, p)| p.label.is_none()).map(|p| p.0);
        let places: Option<Vec<usize>> = args
            .iter()
            .map(|a| match &a.0 {
                None => positional.next(),
                Some(_) => params.iter().position(|p| p.label == a.0),
            })
            .collect();
        // What has no place is reported already.
        let Some(places) = places else { return };
        let mut order: Vec<usize> = (0..args.len()).collect();
        order.sort_by_key(|&i| places[i]);

        if let Some(twice) = order.windows(2).find(|w| places[w[0]] == places[w[1]]) {
            let (label, _, at) = &args[twice[1]];
            let label = label.as_deref().unwrap_or_default();
            self.error("type-mismatch", at, format!("`~{label}` is given twice"));
            return;
        }

        let moved: Vec<usize> = (0..args.len()).filter(|&i| order[i] != i).collect();
        let (Some(&first), Some(&last)) = (moved.first(), moved.last()) else { return };
        let labels: Vec<String> = order.iter().filter_map(|&i| args[i].0.as_ref().map(|l| format!("`~{l}`"))).collect();
        let is_plain = args[first..=last].iter().all(|a| self.plain_args.contains(&a.2));
        let edits = moved
            .iter()
            .map(|&i| Edit {
                span: args[i].2.clone(),
                new: String::new(),
                from: Some(args[order[i]].2.clone()),
                after: None,
            })
            .collect();
        let message = "arguments are written in the order of the parameters";
        let e = self.error("type-mismatch", &args[first].2, message);
        let is_among = moved.iter().any(|&i| args[i].0.is_none());
        let first_of_all = if is_among { "the ones without a label first, then " } else { "" };
        e.help = Some(format!("write {first_of_all}{}", labels.join(", ")));
        e.fix = Some(Fix { applies: if is_plain { Applies::Machine } else { Applies::Maybe }, edits });
    }

    pub(super) fn no_last_return(&mut self, body: &'a Expr) {
        let mut found = Vec::new();
        last_returns(body, &mut found);

        for (span, value) in found {
            let e = self.error("last-return", span, "`return` is only for leaving early");
            (e.help, e.fix) = match value {
                Some(value) => (
                    Some("write the value alone: the last expression is the result".into()),
                    Fix::replace(Applies::Machine, span.start..value.start, ""),
                ),
                None => (
                    Some("nothing comes after this: leave it out, or write `()`".into()),
                    Fix::replace(Applies::Machine, span.clone(), "()"),
                ),
            };
        }
    }

    pub(super) fn arms(&mut self, arms: &'a [Arm], st: &Ty, mut r: Ty, span: &Span, what: &str) -> Ty {
        let mut rec = Vec::new();
        let mut ignorable = Vec::new();
        let mut given = Vec::new();
        let mut first = Vec::new();

        let mut is_for_another = false;

        for arm in arms {
            self.scopes.push(HashMap::new());
            let mut binds = Vec::new();
            self.pat(&arm.pat, if is_for_another { &Ty::Error } else { st }, &mut binds);
            is_for_another |= self.was_for_another(&arm.pat);
            self.bind_all(binds, &arm.pat.span);

            if let Some(g) = &arm.guard {
                let gt = self.infer(g);
                self.expect(&con("bool"), &gt, &g.span);
            }

            self.wants(&arm.body, &r);
            let bt = self.infer(&arm.body);

            if !self.waits_as_char(&arm.body, &bt, &r) {
                self.chars_before(&mut first, &bt, &r);
            }

            if self.is_ignorable(&arm.body) {
                ignorable.push((&arm.body, bt));
            } else if self.waits_as_char(&arm.body, &bt, &r) {
                first.push(last_expr_span(&arm.body));
                given.push((&arm.body, bt));
            } else if self.lacks_wrapper(&r, &bt) {
                for (body, was) in std::mem::take(&mut given) {
                    self.expect_beside(&bt, &was, &last_expr_span(body));
                }

                r = bt;
            } else {
                self.expect_beside(&r, &bt, &last_expr_span(&arm.body));
                given.push((&arm.body, bt));
            }

            self.scopes.pop();
            rec.push((&arm.pat, arm.guard.is_some()));
        }

        self.chars_before(&mut first, &con("char"), &r);

        for (body, t) in ignorable {
            if self.resolve(&r) == unit() {
                self.ignore(body, t);
            } else {
                self.expect(&r, &t, &last_expr_span(body));
            }
        }

        self.matches.push(MatchRecord { span: span.clone(), ty: st.clone(), arms: rec, what: what.to_string() });
        r
    }

    /// `if n > 0 then n else None`: the side that comes first is the wrong one.
    fn lacks_wrapper(&self, first: &Ty, second: &Ty) -> bool {
        // Beside `Ok 1`, it is the error of `Err "no"` that doesn't fit, whatever could be in an `Ok`.
        let is_same = match (self.resolve(first), self.resolve(second)) {
            (Ty::Con(a, _), Ty::Con(b, inside)) if a == b => {
                matches!(inside.first(), Some(t) if matches!(self.resolve(t), Ty::Var(_)))
            }
            _ => false,
        };

        !is_same && self.wrapper(second, first).is_some() && !self.could_be(first, second)
    }

    /// `count * 1.5`, or `small + large`: the left side is the one to convert.
    fn convert_a_side(&mut self, left: &str, right: &str, at: &Span) {
        let is_int = |t: &str| INTS.contains(&t);
        let is_float = |t: &str| FLOATS.contains(&t);
        let word = format!("{right}.from");

        if is_int(left) && is_float(right) {
            let help = format!("integers and floats aren't mixed: convert one with `{word} x`");
            self.last_help(&help, Fix::inside(at, &word));
        } else if is_int(left) && is_int(right) && !always_fits(right, left) && always_fits(left, right) {
            self.last_help(
                &format!("both sides have one type: write `{word}` before the left one"),
                Fix::inside(at, &word),
            );
        }
    }

    fn last_help(&mut self, help: &str, fix: Option<Fix>) {
        if let Some(e) = self.errors.last_mut() {
            (e.help, e.fix) = (Some(help.into()), fix);
        }
    }

    /// What an `if` with an `else` gives. If nothing uses it and one side gives nothing, the
    /// other can end with `ages.insert name 1`.
    fn sides(&mut self, then: (&Expr, Ty), else_: (&Expr, Ty)) -> Ty {
        for ((_, nothing), (side, t)) in [(&then, &else_), (&else_, &then)] {
            if self.resolve(nothing) == unit() && self.is_ignorable(side) {
                self.ignore(side, t.clone());
                return unit();
            }
        }

        if self.becomes_byte(&else_.1, &then.1, &last_expr_span(then.0)) {
            return else_.1;
        }

        if self.lacks_wrapper(&then.1, &else_.1) {
            self.expect_beside(&else_.1, &then.1, &last_expr_span(then.0));
            return else_.1;
        }

        self.expect_beside(&then.1, &else_.1, &last_expr_span(else_.0));
        then.1
    }

    /// Nothing uses what `e` gives, so nothing uses what its sides give.
    pub(super) fn note_unused(&mut self, e: &Expr) {
        self.unused.insert(e.span.clone());

        match &e.kind {
            ExprKind::Unsafe(of) => self.note_unused(of),
            ExprKind::If { then, else_, .. } | ExprKind::IfLet { then, else_, .. } => {
                self.note_unused(then);
                else_.iter().for_each(|other| self.note_unused(other));
            }
            ExprKind::Match { arms, .. } => arms.iter().for_each(|arm| self.note_unused(&arm.body)),
            ExprKind::Block(stmts) => {
                if let Some(Stmt::Expr(last)) = stmts.last() {
                    self.note_unused(last);
                }
            }
            _ => {}
        }
    }

    fn lacks_else(&mut self, span: &Span, then: &Ty) {
        let made = (self.resolve(then) != unit()).then(|| (String::new(), then.clone()));
        self.valueless.insert(span.clone(), (span.clone(), made));
    }

    fn note_valueless(&mut self, block: &Span, stmts: &[Stmt], last: &Stmt) {
        let end = crate::link::stmt_span(last).end;

        match last {
            Stmt::Expr(e) => {
                if let Some((_, made)) = self.valueless.get(&e.span) {
                    let made = made.clone().or_else(|| self.made_in(stmts));
                    self.valueless.insert(e.span.clone(), (e.span.clone(), made));
                }
            }
            _ => {
                let made = self.made_in(stmts);
                self.valueless.insert(block.clone(), (end..end, made));

                if matches!(last, Stmt::For { .. } | Stmt::While { .. }) {
                    self.loop_ends.insert(end);
                }
            }
        }
    }

    /// The variable that a block most likely makes: the one of its last line, or the last `let mut`.
    fn made_in(&self, stmts: &[Stmt]) -> Option<(String, Ty)> {
        let last = stmts.len() - 1;

        let name = stmts.iter().enumerate().rev().find_map(|(i, s)| match s {
            Stmt::Let { pat, .. } => match &pat.kind {
                PatKind::Bind { name, mutable } if *mutable || i == last => Some(name),
                _ => None,
            },
            Stmt::Assign { target, .. } if i == last => match &target.kind {
                ExprKind::Name(name) => Some(name),
                _ => None,
            },
            _ => None,
        })?;
        Some((name.clone(), self.lookup(name)?.scheme.ty))
    }

    /// Does nothing use it, and does it end with calls whose result needs no use?
    fn is_ignorable(&self, e: &Expr) -> bool {
        if !self.unused.contains(&e.span) {
            return false;
        }

        let mut calls = Vec::new();
        last_calls(e, &mut calls);
        calls.iter().all(|call| self.ignorable.contains(call))
    }

    /// What awaiting `expr`, which is a `t`, gives.
    pub(super) fn awaited(&mut self, t: &Ty, span: &Span, expr: &Expr) -> Ty {
        self.is_async = true;

        if self.is_open(t) {
            self.solve(false);
        }

        let result = match self.resolve(t) {
            Ty::Error => return Ty::Error,
            Ty::Con(n, args) if n == ASYNC => {
                // That of a `within`, which a pattern may ask for next.
                if self.uses_crates && self.is_open(&args[0]) {
                    self.solve(false);
                }

                args[0].clone()
            }
            Ty::Var(v) if self.vars[v as usize].kind == Kind::Any => {
                let result = self.fresh(Kind::Any, span);
                self.expect(&future(result.clone()), t, span);
                result
            }
            found @ Ty::Con(..) if self.becomes_future(&found) => {
                let made = self.member(&found, INTO_FUTURE, span);
                let Ty::Con(_, args) = self.resolve(&made) else { return Ty::Error };
                args[0].clone()
            }
            found => {
                let uncalled = self.uncalled(&found);
                let found = self.show(&found);
                let e = self.error("type-mismatch", span, format!("there is nothing to await: this is a `{found}`"));

                if uncalled.is_some() {
                    e.help = uncalled;
                    return Ty::Error;
                }

                e.help = Some("leave out the `await`: only what an `async` function gives needs one".into());
                // `write_fixes` finds the word: a bracket can stand before it, and a comment after it.
                e.fix = Fix::replace(Applies::Machine, span.start..expr.span.start, "await");
                return Ty::Error;
            }
        };

        let awaits = self.ret.last().map_or(Awaits::No, |r| r.awaits);
        self.awaits_at_top |= awaits == Awaits::AtTop;

        if matches!(awaits, Awaits::No | Awaits::Closure) && !self.not_in_constant("await", span) {
            let (around, help) = match awaits {
                Awaits::Closure => ("a `fun`", "use a loop, or a function made with `let async`"),
                _ => ("this function", "make it one that can: `let async name … =`"),
            };

            let e = self.error("await-outside-async", span, format!("{around} can't `await`"));
            e.help = Some(help.into());
        }

        result
    }

    /// A Rust type with `Future` or `IntoFuture`, even if it can't be used yet.
    pub(super) fn becomes_future(&self, t: &Ty) -> bool {
        let Ty::Con(n, _) = t else { return false };
        let is_refused = || self.refused.is_some_and(|r| r.contains_key(&format!("{n}.{INTO_FUTURE}")));
        n.starts_with("Rust.") && (self.has_method(n, INTO_FUTURE) || is_refused())
    }

    pub(super) fn is_future(&self, t: &Ty) -> bool {
        matches!(self.resolve(t), Ty::Con(n, _) if n == ASYNC)
    }

    /// Is it one of the language's functions that run futures?
    fn waits_for_args(&self, f: &Expr) -> bool {
        let ExprKind::Name(n) = &f.kind else { return false };
        let is_own = || self.lookup(n).is_some() || self.free_by_name.contains_key(n.as_str());
        matches!(n.as_str(), "within" | "join" | "try_join" | "race") && !is_own()
    }

    /// The future that a `Sleep` of `tokio` becomes in a `select` or a `within`, as in an `await`.
    fn as_future(&mut self, t: Ty, span: &Span) -> Ty {
        let found = self.resolve(&t);
        if self.becomes_future(&found) {
            self.member(&found, INTO_FUTURE, span)
        } else {
            t
        }
    }

    /// Something that `select` can wait for: it either happens or leaves
    /// everything as it was. The lowering looks at the functions of crates.
    pub(super) fn is_event(&self, e: &Expr) -> bool {
        let f = if let ExprKind::Call(f, _) = &e.kind { f } else { e };

        match &f.kind {
            ExprKind::Name(name) => name == "Time.sleep" || name.starts_with("Rust."),
            ExprKind::Field(of, name) => match self.known(of) {
                Some(Ty::Con(of, _)) => {
                    let events = [
                        ("Channel", "recv"),
                        ("CoreChannel", "recv"),
                        ("Net.TcpListener", "accept"),
                        ("Net.TcpStream", "read"),
                        ("Net.UdpSocket", "recv"),
                        ("Net.UdpSocket", "recv_from"),
                    ];
                    events.contains(&(of.as_str(), name)) || of.starts_with("Rust.")
                }
                _ => matches!(&of.kind, ExprKind::Name(n) if n == "Time") && name == "sleep",
            },
            _ => false,
        }
    }

    pub(super) fn unused_future(&mut self, span: &Span, help: &str) {
        let e = self.error("unused-future", span, "nothing awaits this, so it never runs");
        e.help = Some(help.into());
        e.fix = Fix::insert(Applies::Maybe, span.start, "await ");
    }

    /// The type of the error after a `fail`, or of a call after `try … else`. `wanted` is the one that
    /// the function gives. A text becomes an `Error`, as in `try … else "why"`.
    pub(super) fn made_error(&mut self, e: &'a Expr, wanted: &Ty) -> Ty {
        let t = self.infer(e);
        let is_wrapped = self.resolve(wanted) == con("Error") && self.resolve(&t) == con("String");
        if is_wrapped {
            con("Error")
        } else {
            t
        }
    }

    /// A `main` without a written type ends with an error of any kind. So what it fails with isn't
    /// the one type of its errors, and waits for the end of `main`.
    pub(super) fn error_of_main(&mut self, made: Ty, span: &Span, fails: &Span) -> Ty {
        let is_known = !matches!(self.resolve(&made), Ty::Var(_) | Ty::Error);

        if !is_known || !self.ret.last().is_some_and(|r| r.is_open_main) {
            return made;
        }

        self.main_errors.push((made, span.clone(), fails.clone()));
        self.fresh(Kind::Any, span)
    }

    pub(super) fn try_type(&mut self, t: &Ty, label: Option<&'a TryLabel>, span: &Span) -> Ty {
        let ret = self.ret.last().map(|r| r.ret.clone()).unwrap_or(Ty::Error);
        self.not_in_constant("try", span);
        let mut rt = self.resolve(t);

        // What a `timeout` of `tokio` gives depends on the future in it, which can give an Option.
        if matches!(rt, Ty::Var(_)) {
            self.solve(false);
            rt = self.resolve(t);
        }

        if let Ty::Var(_) = rt {
            let ok = self.fresh(Kind::Any, span);
            let er = self.fresh(Kind::Any, span);
            let res = Ty::Con("Result".into(), vec![ok, er]);
            self.expect(&rt, &res, span);
            rt = self.resolve(&res);
        }

        // There is an error for it already.
        if matches!(rt, Ty::Error) {
            return Ty::Error;
        }

        let Ty::Con(n, args) = rt.clone() else {
            let (s, help) = (self.show(&rt), self.uncalled(&rt));
            self.error("type-mismatch", span, format!("{TRY_NEEDS}, found `{s}`")).help = help;
            return Ty::Error;
        };

        let (out, failure) = match n.as_str() {
            "Option" => (args[0].clone(), None),
            "Result" => (args[0].clone(), Some(args[1].clone())),
            _ => {
                let s = self.show(&rt);
                let item = args.first().filter(|_| n == "Vector").map(|t| self.resolve(t));
                let help = match item {
                    _ if n == ASYNC || self.becomes_future(&rt) => Some("`await` it first: `try await …`"),
                    Some(Ty::Con(of, _)) if of == "Result" => {
                        Some("`.all_ok` gives all the values, or the first error")
                    }
                    Some(Ty::Con(of, _)) if of == "Option" => Some("`.all_some` gives all the values, or `None`"),
                    _ => None,
                };
                let e = self.error("type-mismatch", span, format!("{TRY_NEEDS}, found `{s}`"));
                e.help = help.map(String::from);
                return Ty::Error;
            }
        };

        match (label, failure) {
            (None, None) => {
                let inner = self.fresh(Kind::Any, span);
                let o = Ty::Con("Option".into(), vec![inner]);

                if self.unify(&ret, &o, span).is_err() {
                    let s = self.show(&ret);
                    let e = self.error(
                        "type-mismatch",
                        span,
                        format!("`try` on an Option needs the function to return an Option, but it returns `{s}`"),
                    );
                    e.help = Some(
                        "say which error `None` becomes: `try … else \"context\"` or `try … else .Variant`".into(),
                    );
                }
            }
            (None, Some(err)) => {
                let ok = self.fresh(Kind::Any, span);
                let fe = self.fresh(Kind::Any, span);
                let r = Ty::Con("Result".into(), vec![ok.clone(), fe.clone()]);

                if self.unify(&ret, &r, span).is_err() {
                    let s = self.show(&ret);
                    self.error(
                        "type-mismatch",
                        span,
                        format!("`try` on a Result needs the function to return a Result, but it returns `{s}`"),
                    );
                } else {
                    let is_written = self.ret.last().is_some_and(|r| r.is_written);
                    let span = span.clone();

                    if self.ret.last().is_some_and(|r| r.is_main) {
                        self.tries_in_main.insert(span.clone());
                    }

                    self.deferred.push(Deferred::Convert { from: err, to: fe, good: ok, is_written, span });
                }
            }
            (Some(TryLabel::Context(c)), _) => {
                self.infer(c);
                let ok = self.fresh(Kind::Any, span);
                let is_text = |t: &Ty| matches!(self.resolve(t), Ty::Con(name, _) if name == "String");
                let failure = match self.resolve(&ret) {
                    Ty::Con(name, args) if name == "Result" && is_text(&args[1]) => "String",
                    _ => "Error",
                };
                let r = Ty::Con("Result".into(), vec![ok, con(failure)]);
                self.expect(&ret, &r, span);
            }
            (Some(TryLabel::Error(e)), _) => {
                let ok = self.fresh(Kind::Any, span);
                let error = self.fresh(Kind::Any, span);
                self.expect(&ret, &Ty::Con("Result".into(), vec![ok, error.clone()]), span);
                let made = self.made_error(e, &error);
                let t = self.error_of_main(made, &e.span, span);

                if self.unify(&error, &t, &e.span).is_err() {
                    let (error, t) = (self.show(&error), self.show(&t));
                    let message = format!("the error of this function is `{error}`, and this is `{t}`");
                    self.error("type-mismatch", &e.span, message).help = Some(DEFAULT_VALUE.into());
                }
            }
            (Some(TryLabel::Variant { name, payload }), failure) => {
                let ok = self.fresh(Kind::Any, span);
                let fe = self.fresh(Kind::Any, span);
                let r = Ty::Con("Result".into(), vec![ok, fe.clone()]);
                self.expect(&ret, &r, span);

                if let Some((ps, _)) = self.variant_payload(name, &fe, span) {
                    let given: Vec<Ty> = match (payload, failure) {
                        (Some(p), _) => vec![self.infer(p)],
                        // `else .TooLarge` leaves out the error that was there.
                        (None, Some(e)) if !ps.is_empty() => vec![e],
                        (None, _) => vec![],
                    };

                    if ps.len() != given.len() {
                        let message =
                            format!("`.{name}` holds {}, but `try` gives it {}", values(ps.len()), given.len());
                        self.error("type-mismatch", span, message);
                    } else {
                        for (p, g) in ps.iter().zip(given) {
                            self.expect(p, &g, span);
                        }
                    }
                }
            }
        }

        out
    }

    /// `secs 1 + millis 500`
    pub(super) fn adds_durations(&mut self, op: BinOp, a: &Ty, b: &Ty) -> bool {
        matches!(op, BinOp::Add | BinOp::Sub) && (self.is_duration(a) || self.is_duration(b))
    }

    /// `time * 2`, `2 * time` and `time / 2`, with any type of a whole number.
    pub(super) fn scales_duration(
        &mut self,
        op: BinOp,
        (a, lt): (&Expr, &Ty),
        (b, rt): (&Expr, &Ty),
        span: &Span,
    ) -> Option<Ty> {
        let is_duration = [self.is_duration(lt), self.is_duration(rt)];

        if !matches!(op, BinOp::Mul | BinOp::Div | BinOp::Rem) || is_duration == [false; 2] {
            return None;
        }

        let (time, number, by) = if is_duration[0] { (lt, b, rt) } else { (rt, a, lt) };
        let is_open = matches!(self.resolve(by), Ty::Var(_));

        let (message, help) = match op {
            BinOp::Mul if is_duration[0] && is_duration[1] => {
                ("two Durations can't be multiplied".into(), "one of the two is a whole number: `time * 2`")
            }
            BinOp::Div if is_duration[0] && is_duration[1] => {
                let help = "how often one fits into the other is `a.as_nanos / b.as_nanos`";
                ("a Duration can't be divided by another one".into(), help)
            }
            BinOp::Div if is_duration[1] => {
                ("a number can't be divided by a Duration".into(), "calculate with its nanoseconds: `time.as_nanos`")
            }
            BinOp::Rem => {
                ("a Duration has no `%`".into(), "calculate with its nanoseconds: `nanos (time.as_nanos % 1_000)`")
            }
            _ if is_int(&self.resolve(by)) || is_open && !self.is_float(by) => {
                // So `time * 5_000_000_000` works, and `time * -2` is an error at once.
                if matches!(number.kind, ExprKind::Int(..)) {
                    _ = self.unify(by, &con("u64"), &number.span);
                } else {
                    self.require_kind(by, Kind::Int, &number.span, &format!("`{}`", op.text()));
                }

                return Some(time.clone());
            }
            _ => {
                let message = format!("a Duration needs a whole number here, found `{}`", self.show(by));
                (message, "write `time * 3 / 2` for one and a half times as long")
            }
        };

        // The number has no other error then.
        if is_open {
            _ = self.unify(by, &Ty::Error, &number.span);
        }

        let e = self.error("type-mismatch", span, message);
        e.help = Some(help.into());
        Some(time.clone())
    }

    fn is_duration(&self, t: &Ty) -> bool {
        matches!(self.resolve(t), Ty::Con(name, _) if is_duration(&name))
    }

    pub(super) fn binary(&mut self, op: BinOp, a: &'a Expr, b: &'a Expr, span: &Span) -> Ty {
        use BinOp::*;

        if op == Pipe {
            // `x |> f a` means `f x a`; `x |> try await f` applies, then
            // awaits, then `try`.
            let errors = self.errors.len();
            let mut lt = self.infer(a);
            self.try_before_pipe(a, b, span);

            if let Some(tried) = self.tries.get_mut(&a.span) {
                tried.steps = Some(span.end);
            }

            if self.operator_before_steps(errors, a, span) {
                lt = Ty::Error;
            }

            if self.operator_behind_step(a, b) {
                return Ty::Error;
            }

            let (awaiting, label) = match &b.kind {
                ExprKind::Try { expr, label } => {
                    self.check_jump("try", &b.span);
                    (&**expr, Some(label.as_ref()))
                }
                _ => (b, None),
            };

            let (step, awaits) = match &awaiting.kind {
                ExprKind::Await(step) => (&**step, true),
                _ => (awaiting, false),
            };

            let mut r = match &step.kind {
                // `x |> .m a` is `x.m a`, so `a` is not inside a closure.
                ExprKind::Closure { params, body, .. } if is_method_step(params) => {
                    self.takes_chain(a);
                    self.takes_chain(body);
                    self.scopes.push(HashMap::new());
                    let mut binds = Vec::new();
                    self.pat(&params[0], &lt, &mut binds);
                    self.bind_all(binds, &step.span);
                    let errors = self.errors.len();
                    let r = self.infer(body);
                    self.scopes.pop();
                    self.lead_to_step(errors, a);
                    self.expr_types.insert(step, fn_ty(vec![lt], r.clone()));

                    if self.word_before_step(errors, a, body, span) {
                        return Ty::Error;
                    }

                    r
                }
                _ => {
                    let (f, ft, mut argv) = match &step.kind {
                        ExprKind::Call(f, args) => {
                            let ft = self.infer(f);
                            self.gives_chains(f, &ft, Some(a), args);
                            let argv = self.arguments(&ft, Some((&lt, &a.span)), args);
                            (&**f, ft, argv)
                        }
                        ExprKind::Closure { .. } => {
                            self.closure_params = vec![lt.clone()];
                            (step, self.infer(step), Vec::new())
                        }
                        ExprKind::Binary(Sub | Mul, f, _) => {
                            let errors = self.errors.len();

                            if matches!(f.kind, ExprKind::Closure { .. }) {
                                self.closure_params = vec![lt.clone()];
                            }

                            let ft = self.infer(step);

                            // `x |> f -1`
                            if self.errors[errors..].iter().any(|e| e.span == f.span || e.span == step.span) {
                                _ = self.unify(&lt, &Ty::Error, &a.span);
                                return Ty::Error;
                            }

                            (step, ft, Vec::new())
                        }
                        _ => {
                            let ft = self.infer(step);
                            self.gives_chains(step, &ft, Some(a), &[]);
                            (step, ft, Vec::new())
                        }
                    };

                    let given = if let ExprKind::Call(_, args) = &step.kind { &args[..] } else { &[] };
                    self.offer_method(f, given, &lt, true);
                    argv.insert(0, (None, lt, a.span.clone()));
                    let last = match &step.kind {
                        ExprKind::Call(_, args) => args.last().map(|a| &a.value),
                        _ => Some(a),
                    };

                    if let Some(work) = last {
                        self.note_within(f, work);
                    }

                    let ft = self.search(f, ft, last, &argv);
                    self.call(&ft, argv, span)
                }
            };

            if awaits {
                // `x |> await f`: the type before the `await`.
                self.expr_types.insert(step, r.clone());
                r = self.awaited(&r, &awaiting.span, step);
            }

            if label.is_some() {
                self.expr_types.insert(b, r.clone());
            }

            return match label {
                Some(l) => self.try_type(&r, l, span),
                None => r,
            };
        }

        if op == Shl && self.writes_like_c((a, b)) {
            return Ty::Error;
        }

        if let Some(first) = self.printed_first(op, a) {
            let message = "this goes on with what `print` gives, and that is nothing";
            let e = self.error("type-mismatch", span, message);
            e.help = Some("put parentheses around all that it prints: `print (x + 1)`".into());
            e.fix = Fix::around(Applies::Machine, first..span.end);
            return unit();
        }

        let errors = self.errors.len();
        // `.Move -x`: which enum it is doesn't matter for that.
        let is_variant = op == Sub && matches!(a.kind, ExprKind::Variant(_));
        let lt = if is_variant { Ty::Fn(vec![], Box::new(Ty::Error)) } else { self.infer(a) };

        if matches!(op, Sub | Mul) {
            if let Some(result) = self.argument_with_sign(op, a, b, &lt, errors, span) {
                return result;
            }
        }

        // A character alone has an error of its own beside a comparison.
        if !matches!(b.kind, ExprKind::Char(_)) {
            self.wants(b, &lt);
        }

        let rt = if matches!(op, And | Or) { self.after_question(op, a, b) } else { self.infer(b) };

        if matches!(self.resolve(&lt), Ty::Var(..)) {
            self.solve(false);
        }

        if op == Div && self.errors.len() > errors {
            self.divides_theirs(a, b, [&lt, &rt], errors);
        }

        let lt = match op {
            Add | Sub | Mul | Div | Rem if self.becomes_byte(&rt, &lt, &a.span) => rt.clone(),
            _ => lt,
        };

        let (lt, rt) = match self.point_beside(op, (a, &lt), (b, &rt)) {
            Some(float) => (float.clone(), float),
            None => (lt, rt),
        };

        if op.is_comparison() {
            if matches!(a.kind, ExprKind::Char(_)) && matches!(self.resolve(&rt), Ty::Var(..)) {
                self.solve(false);
            }

            if self.is_byte(a, &rt) || self.is_byte(b, &lt) {
                return con("bool");
            }
        }

        if matches!(op, And | Or) {
            let sides = [a, b].into_iter().filter(|e| matches!(&e.kind, ExprKind::Binary(Xor, x, y) if x.span.start == e.span.start && y.span.end == e.span.end));
            self.bare_xors.extend(sides.map(|e| (op, e)));
        }

        if !op.is_comparison() && (self.has_rust_operator(op.text(), &lt) || self.is_rust(&rt)) {
            return self.rust_operator(op.text(), &[lt, rt], span);
        }

        if !op.is_comparison() && self.is_operator_of_derive(op.text(), &lt, span) {
            return Ty::Error;
        }

        if let Some(t) = self.lanes_operator(op, &lt, &rt, span) {
            return t;
        }

        let is_instant = |t: Ty| matches!(t, Ty::Con(name, _) if name == crate::link::INSTANT);

        if op == Sub && is_instant(self.resolve(&lt)) && is_instant(self.resolve(&rt)) {
            return con(crate::link::DURATION);
        }

        if self.adds_durations(op, &lt, &rt) {
            self.expect(&lt, &rt, &b.span);
            return lt;
        }

        if let Some(t) = self.scales_duration(op, (a, &lt), (b, &rt), span) {
            return t;
        }

        match op {
            Add | Sub | Mul | Div | Rem => {
                if matches!(self.resolve(&lt), Ty::Con(ref n, _) if n == "String") && op == Add {
                    let mut parts = vec![b];
                    let mut first = a;

                    while let ExprKind::Binary(Add, before, last) = &first.kind {
                        // `a + b + c` has one error.
                        self.errors.retain(|e| e.message != NO_PLUS || e.span != first.span);
                        parts.push(last);
                        first = before;
                    }

                    parts.push(first);
                    parts.reverse();
                    let e = self.error("type-mismatch", span, NO_PLUS);
                    e.help = Some("build the string with holes: \"#{a}#{b}\"".into());
                    e.fix = as_text(span, &parts, "");
                    let is_text = |part: &&&Expr| self.type_seen(part) == con("String");

                    // A number would be another text elsewhere.
                    if parts.iter().filter(is_text).count() == parts.len() {
                        let fix = self.errors.last_mut().and_then(|e| e.fix.as_mut());
                        fix.into_iter().for_each(|fix| fix.applies = Applies::Machine);
                    }

                    return con("String");
                }

                if op == Mul && self.repeats(a, b, &lt, &rt, span) {
                    return lt;
                }

                // What it holds or gives is what the other side belongs to.
                let holds = match self.resolve(&lt) {
                    Ty::Con(of, _) => of == "Option" || of == "Result",
                    other => matches!(other, Ty::Fn(..)),
                };

                if holds && !self.require_kind(&lt, Kind::Num, &a.span, &format!("`{}`", op.text())) {
                    self.give_up(&rt);
                    return Ty::Error;
                }

                let errors = self.errors.len();
                let mixes = self.mixes_numbers(&self.resolve(&lt), &self.resolve(&rt));
                let is_whole = is_int(&self.resolve(&lt));
                self.expect_beside(&lt, &rt, &b.span);

                if self.errors.len() > errors {
                    let (l, r) = (self.resolve(&lt), self.resolve(&rt));

                    if let (Ty::Con(ln, _), Ty::Con(rn, _)) = (&l, &r) {
                        self.convert_a_side(ln, rn, &a.span);
                    } else if mixes {
                        let help = "integers and floats aren't mixed: write `3.0`, or convert one with `f64.from x`";
                        let divided = divides_numbers(a).or_else(|| divides_numbers(b));

                        match &l {
                            // `count * price`, where only its point says what the price is.
                            Ty::Con(whole, _) if is_whole && divided.is_none() => {
                                self.convert_a_side(whole, "f64", &a.span)
                            }
                            _ => self.last_help(divided.as_deref().unwrap_or(help), None),
                        }
                    }

                    // What should be a float isn't one yet, which is the same mistake.
                    if mixes && is_whole {
                        return Ty::Error;
                    }
                }

                let fits = self.require_kind(&lt, Kind::Num, span, &format!("`{}`", op.text()));
                self.int_ops.push((span.clone(), lt.clone()));

                if fits {
                    lt
                } else {
                    Ty::Error
                }
            }
            WrapAdd | WrapSub | WrapMul | Shl | WrapShl | Xor => {
                if matches!(op, Shl | WrapShl) {
                    self.same_sides(a, b, &lt, &rt, span);
                } else {
                    self.expect(&lt, &rt, &b.span);
                }

                self.int_ops.push((span.clone(), lt.clone()));

                if op == Xor && matches!(self.resolve(&lt), Ty::Con(ref n, _) if n == "bool") {
                    return lt;
                }

                let fits = self.require_kind(&lt, Kind::Int, span, &format!("`{}`", op.text()));

                if fits {
                    lt
                } else {
                    Ty::Error
                }
            }
            Shr | Compose => {
                if let (Ty::Fn(..), _) | (_, Ty::Fn(..)) = (self.resolve(&lt), self.resolve(&rt)) {
                    // `f >> g` is `fun x -> g (f x)`.
                    let x = self.fresh(Kind::Any, span);
                    let m = self.fresh(Kind::Any, span);
                    let r = self.fresh(Kind::Any, span);
                    self.expect(&fn_ty(vec![x.clone()], m.clone()), &lt, &a.span);
                    self.expect(&fn_ty(vec![m], r.clone()), &rt, &b.span);
                    return fn_ty(vec![x], r);
                }

                self.same_sides(a, b, &lt, &rt, span);
                let fits = self.require_kind(&lt, Kind::Int, span, "`>>`");
                self.int_ops.push((span.clone(), lt.clone()));

                if fits {
                    lt
                } else {
                    Ty::Error
                }
            }
            And | Or => {
                if self.compares_bits(op, a, b) {
                    return con("bool");
                }

                let is_open = |t: &Ty| matches!(t, Ty::Var(_));
                let (left, right) = (self.resolve(&lt), self.resolve(&rt));

                if is_open(&left) || is_int(&left) {
                    self.expect(&lt, &rt, &b.span);

                    if is_open(&left) && is_open(&right) {
                        self.deferred.push(Deferred::Logic { sides: lt.clone(), span: span.clone() });
                    }

                    return lt;
                }

                self.expect(&con("bool"), &lt, &a.span);
                self.expect(&con("bool"), &rt, &b.span);
                con("bool")
            }
            Eq | Ne => {
                let given = [lt.clone(), rt.clone()];
                let is_mixed = (self.is_rust(&lt) || self.is_rust(&rt)) && !self.could_be(&lt, &rt);

                if is_mixed && !self.rust_impls(EQ, &given, None, span).is_empty() {
                    return self.rust_operator(EQ, &given, span);
                }

                let errors = self.errors.len();

                if matches!(lt, Ty::Error) {
                    self.say_into(&rt, &a.span);
                }

                self.expect(&lt, &rt, &b.span);

                // One mistake, one error.
                if self.errors.len() == errors {
                    self.need(&lt, EQUALS, span);
                } else {
                    self.compares_option(&lt, &rt);
                }

                con("bool")
            }
            Lt | Le | Gt | Ge => {
                let errors = self.errors.len();
                self.expect(&lt, &rt, &b.span);

                // One mistake, one error.
                if self.errors.len() == errors {
                    self.need(&lt, "Compare", span);
                } else {
                    self.compares_option(&lt, &rt);
                }

                con("bool")
            }
            Pipe => unreachable!(),
        }
    }

    /// `input == ""`, where the input is a `String?`. What a `None` should be there, only who writes
    /// it knows.
    fn compares_option(&mut self, left: &Ty, right: &Ty) {
        let is_option = |t: &Ty| matches!(self.resolve(t), Ty::Con(name, _) if name == "Option");

        if is_option(left) != is_option(right) {
            let help = "one side may be `None`: say what counts then with `.unwrap_or`, or take the value out with a \
                        `match`. `Some …` on the other side asks for exactly this value";
            self.last_help(help, None);
        }
    }

    /// `6 ^ 3 && 1` is 1, and with the operators of Rust or C it is 7. For `bool`s too, `^` comes
    /// first, and there nobody knows it from another language.
    pub(super) fn check_bare_xor(&mut self, op: BinOp, xor: &'a Expr) {
        let Some(t) = self.expr_types.get(&std::ptr::from_ref(xor)).map(|t| self.resolve(t)) else { return };
        let is_told = |e: &CheckError| e.span.start <= xor.span.start && e.span.end >= xor.span.end;

        let has_bits = match &t {
            Ty::Var(v) => matches!(self.vars[*v as usize].kind, Kind::Num | Kind::Int),
            t => is_int(t) || self.lanes_of(t).is_some_and(|(_, of)| is_int(&con(of))),
        };

        if !has_bits || self.errors.iter().any(is_told) {
            return;
        }

        let help = match op {
            BinOp::And => "Nozomi calculates the `^` first, and Rust and C the `&`",
            _ => "the `^` is calculated first",
        };

        let e = self.error("type-mismatch", &xor.span, format!("`^` beside `{}` needs parentheses", op.text()));
        e.help = Some(help.into());
        e.fix = Fix::around(Applies::Machine, xor.span.clone());
    }

    /// `a && b != 0` with whole numbers is `a && (b != 0)`, but whoever writes it means the bits
    /// that both have. Says so, and gives a fix.
    fn compares_bits(&mut self, op: BinOp, a: &'a Expr, b: &'a Expr) -> bool {
        // Without parentheses around it, a comparison starts and ends with its sides.
        let compared = |e: &'a Expr| match &e.kind {
            ExprKind::Binary(op, x, y) if op.is_comparison() => Some((*op, &**x, &**y)),
            _ => None,
        };
        let before = compared(b).filter(|(_, x, _)| x.span.start == b.span.start);
        let after = compared(a).filter(|(_, _, y)| y.span.end == a.span.end);

        // `flag && a && b != 0` starts with `flag && a`, which is an error already.
        let last = match &a.kind {
            ExprKind::Binary(first, _, y) if *first == op && y.span.end == a.span.end => Some(&**y),
            _ => None,
        };
        let told = self.errors.last().filter(|e| e.code == "type-mismatch");
        let last = last.filter(|y| told.is_some_and(|e| e.span == y.span));

        let (other, x, y) = match (before, after) {
            (Some((other, x, _)), _) => (other, last.unwrap_or(a), x),
            (_, Some((other, _, y))) => (other, y, b),
            _ => return false,
        };

        let [tx, ty] = [x, y].map(|e| self.expr_types.get(&(e as *const _)).map(|t| self.resolve(t)));
        let is_whole = |t: &Ty| match t {
            Ty::Var(v) => matches!(self.vars[*v as usize].kind, Kind::Num | Kind::Int),
            t => is_int(t),
        };

        let (Some(tx), Some(ty)) = (tx, ty) else { return false };

        if !is_whole(&tx) || !is_whole(&ty) || (is_int(&tx) && is_int(&ty) && tx != ty) {
            return false;
        }

        if last.is_some() {
            self.errors.pop();
        }

        _ = self.unify(&tx, &ty, &y.span);
        let both = x.span.start..y.span.end;
        let (op, other) = (op.text(), other.text());
        let e = self.error("type-mismatch", &both, format!("`{op}` needs parentheses here"));
        e.help = Some(format!("`{other}` is calculated before `{op}`, which gives the bits of two whole numbers"));
        e.fix = Fix::around(Applies::Maybe, both);
        true
    }

    /// `1 << at` gets its type from `at`, so a mistake shows later, at the whole shift.
    fn same_sides(&mut self, value: &Expr, amount: &Expr, lt: &Ty, rt: &Ty, span: &Span) {
        if matches!(value.kind, ExprKind::Int(..)) && matches!(self.resolve(lt), Ty::Var(_)) {
            self.shifts.insert((span.start, span.end), amount.span.clone());
        } else {
            self.shifts.insert((amount.span.start, amount.span.end), amount.span.clone());
        }

        self.expect(lt, rt, &amount.span);
    }

    /// The same if `x` has nothing to `try`: `try builder.size 3 |> .build`.
    fn try_before_pipe(&mut self, value: &Expr, step: &Expr, whole: &Span) {
        let value = first_of_steps(value);
        let ExprKind::Try { expr, label: None } = &value.kind else { return };

        if matches!(step.kind, ExprKind::Try { .. }) || value.span.end != expr.span.end {
            return;
        }

        let is_it = |e: &&mut CheckError| {
            let is_uncalled = e.help.as_ref().is_some_and(|help| help.starts_with("nothing calls"));
            e.span == value.span && e.message.starts_with(TRY_NEEDS) && !is_uncalled
        };

        if let Some(e) = self.errors.last_mut().filter(is_it) {
            e.help = Some("put the parentheses around all of it: `try (… |> …)`".into());
            e.fix = Fix::around(Applies::Maybe, expr.span.start..whole.end);
        }
    }

    /// `xs |> .sum / n`, where the `/` comes first. Says to put parentheses around the steps.
    fn operator_behind_step(&mut self, value: &Expr, step: &Expr) -> bool {
        let mut first = step;

        while let ExprKind::Binary(op, left, right) = &first.kind {
            use BinOp::*;
            let is_step = matches!(&left.kind, ExprKind::Closure { params, .. } if is_method_step(params));
            // `x |> .f -1`, whose `-1` is an argument.
            let is_argument = matches!(op, Sub | Mul) && right.span.start - left.span.end < " - ".len();

            if matches!(op, Pipe | Compose) || is_step && is_argument {
                return false;
            }

            if is_step {
                let message = format!("`{}` comes before `|>`, so it gets this step and not its result", op.text());
                let e = self.error("type-mismatch", &left.span, message);
                e.help = Some(format!("put parentheses around the steps: `(… |> …) {} …`", op.text()));
                // In `x |> .len + y |> .len`, the second step is meant for `y` alone.
                let start = match &value.kind {
                    ExprKind::Binary(Pipe, _, steps) => match &steps.kind {
                        ExprKind::Binary(op, _, last) if !matches!(op, Pipe | Compose) => last.span.start,
                        _ => value.span.start,
                    },
                    _ => value.span.start,
                };
                e.fix = Fix::around(Applies::Maybe, start..left.span.end);
                self.forget_types(&(value.span.start..step.span.end));
                return true;
            }

            first = left;
        }

        false
    }

    /// `1 + xs |> .len` is `(1 + xs) |> .len`. Says so if only the steps give what the operator needs.
    fn operator_before_steps(&mut self, errors: usize, value: &Expr, whole: &Span) -> bool {
        let first = first_of_steps(value);
        let ExprKind::Binary(op, _, right) = &first.kind else { return false };

        if first.span.end != right.span.end {
            return false;
        }

        let mut last = right;

        while let ExprKind::Binary(_, _, right) = &last.kind {
            if last.span.end != right.span.end {
                return false;
            }

            last = right;
        }

        let message = format!("`{}` comes before `|>`, so the next step gets all of this", op.text());
        let fix = Fix::around(Applies::Maybe, last.span.start..whole.end);

        // The step before this one found it, and this one is meant too.
        if let Some(e) = self.errors.iter_mut().rev().find(|e| e.span == first.span && e.message == message) {
            e.fix = fix;
            return true;
        }

        let is_of_it = |e: &CheckError| e.code == "type-mismatch" && (e.span == last.span || e.span == first.span);
        let has_wrong_type = match &self.errors[errors..] {
            [e] => is_of_it(e) && !self.expr_types.get(&(&raw const **last)).is_some_and(|t| self.is_number(t)),
            _ => false,
        };

        if !has_wrong_type || !std::ptr::eq(first, value) {
            return false;
        }

        // Nothing says what the numbers in it are then.
        for var in self.vars.iter_mut().filter(|v| v.link.is_none()) {
            if whole.start <= var.born_at.start && var.born_at.end <= whole.end {
                var.link = Some(Ty::Error);
            }
        }

        self.errors.truncate(errors);
        let e = self.error("type-mismatch", &first.span, message);
        e.help = Some(format!("put parentheses around the steps: `… {} (… |> …)`", op.text()));
        e.fix = fix;
        true
    }

    /// `try x |> .map_err f` is `(try x) |> .map_err f`, and the same goes for `await`. Says so if
    /// only what is behind the word has that method.
    fn word_before_step(&mut self, errors: usize, value: &Expr, step: &Expr, span: &Span) -> bool {
        let Some(words) = self.words_before(value, span) else { return false };
        let mut head = step;

        let (name, at) = loop {
            match &head.kind {
                ExprKind::Call(f, _) => head = f,
                ExprKind::Field(of, name) if matches!(of.kind, ExprKind::Name(_)) => break (name, head.span.start),
                ExprKind::Field(of, _) => head = of,
                _ => return false,
            }
        };

        // `try text.parse` gives a number whose type isn't known yet.
        let adds_it = INTS.iter().chain(FLOATS).any(|t| self.has_method(t, name));
        let left = self.expr_types.get(&(&raw const *value)).map(|t| self.resolve(t));
        let missing = format!("has no field or method `{name}`");

        if !self.errors[errors..].iter().any(|e| e.message.ends_with(&missing)) {
            match left {
                Some(Ty::Var(v)) if self.vars[v as usize].kind == Kind::Any => {
                    self.words_first.insert(at, words);
                    return false;
                }
                Some(Ty::Var(_)) if !adds_it => {}
                _ => return false,
            }
        }

        let Some(meant) = self.behind_words(&words, name) else { return false };
        self.errors.truncate(errors);
        self.deferred.retain(|d| match d {
            Deferred::Convert { span, .. } => *span != value.span,
            Deferred::Member { span, .. } => !(step.span.start..step.span.end).contains(&span.start),
            _ => true,
        });
        self.forget_types(span);
        self.say_words_first(&words, meant, name);
        true
    }

    /// What is behind each `try` and `await` that `value` starts with.
    fn words_before(&self, value: &Expr, whole: &Span) -> Option<WordsBefore> {
        let (mut inside, mut words, mut behind) = (value, Vec::new(), Vec::new());

        while let ExprKind::Try { expr, label: None } | ExprKind::Await(expr) = &inside.kind {
            words.push(if matches!(inside.kind, ExprKind::Await(_)) { "await" } else { "try" });
            inside = expr;

            if let Some(t) = self.expr_types.get(&(&raw const **expr)) {
                behind.push((words.join(" "), t.clone(), expr.span.clone()));
            }
        }

        (!behind.is_empty()).then(|| WordsBefore { behind, value: value.span.clone(), whole: whole.clone() })
    }

    /// Which of them has this method, and what it is called.
    fn behind_words(&mut self, words: &WordsBefore, name: &str) -> Option<(usize, String)> {
        words.behind.iter().enumerate().find_map(|(i, (word, t, span))| {
            let t = self.resolve(t);
            let Ty::Con(of, _) = &t else { return None };
            let gives = members::builtin_method(of, name).and_then(|sig| sig.rsplit(" -> ").next());
            let has_it = match gives {
                Some(t) => word == "try" && (t.starts_with("Result") || t.ends_with('?')),
                // Such as the `optional` that a trait of `rusqlite` gives a Result.
                None => self.has_method(of, name) || self.trait_member(&t, name, span).is_some(),
            };
            has_it.then(|| (i, crate::link::short_name(of).to_string()))
        })
    }

    pub(super) fn say_words_first(&mut self, words: &WordsBefore, (i, of): (usize, String), name: &str) {
        let (word, _, inside) = &words.behind[i];
        let message = format!("`{word}` comes first here, so `.{name}` gets no {of}");
        let e = self.error("type-mismatch", &words.whole, message);
        e.help = Some(format!("put the parentheses around all of it: `{word} (… |> .{name} …)`"));

        // `(try x) |> …` has its own.
        if words.value.end == inside.end {
            let mut fix = Fix::insert(Applies::Machine, inside.start, "(");
            let close = Fix::insert(Applies::Machine, words.whole.end, ")");
            fix.iter_mut().for_each(|f| f.edits.extend(close.iter().flat_map(|c| c.edits.clone())));
            e.fix = fix;
        }
    }

    /// The type of a value whose method isn't known is only behind the `try` in front of it.
    pub(super) fn is_behind_words(&mut self, name: &str, at: &Span) -> bool {
        let Some(words) = self.words_first.remove(&at.start) else { return false };
        let Some(meant) = self.behind_words(&words, name) else { return false };
        self.errors.retain(|e| e.code != "annotation-needed" || !words.value.contains(&e.span.start));
        self.say_words_first(&words, meant, name);
        true
    }

    /// `x.size 3` with a crate's `x` is its method, also when it has a field `size`.
    fn note_called(&mut self, f: &Expr, args: &[Arg]) {
        let is_unit = matches!(args, [Arg { label: None, value: Expr { kind: ExprKind::Unit, .. }, .. }]);

        if self.uses_crates && !is_unit && matches!(f.kind, ExprKind::Field(..)) {
            self.called.insert(f.span.clone());
        }
    }

    /// Is this `print`, `eprint` or `String.from`?
    fn makes_text(&self, f: &Expr) -> bool {
        match &f.kind {
            ExprKind::Name(n) => matches!(n.as_str(), "print" | "eprint") && self.free_fn(n).is_none(),
            ExprKind::Field(of, name) => name == "from" && matches!(&of.kind, ExprKind::Name(n) if n == "String"),
            _ => false,
        }
    }

    /// `f a -b` and `Some *b` read as a calculation with `f a` and with `Some`. Says what they need
    /// if that can't be one, and gives the type of the call that was meant. The errors of `a` start
    /// at `errors`.
    fn argument_with_sign(
        &mut self,
        op: BinOp,
        a: &'a Expr,
        b: &'a Expr,
        lt: &Ty,
        errors: usize,
        span: &Span,
    ) -> Option<Ty> {
        // What the call still needs, and what it gives.
        let (missing, result) = match (self.resolve(lt), &a.kind) {
            // `.take -1` in a pipe.
            (Ty::Fn(_, method), ExprKind::Closure { .. }) => match self.resolve(&method) {
                Ty::Fn(params, result) => (params, *result),
                _ => return None,
            },
            (Ty::Fn(params, result), _) => (params, *result),
            (_, ExprKind::Call(f, args)) if self.errors[errors..].iter().any(|e| e.span == a.span) => {
                let Ty::Fn(params, _) = self.type_seen(f) else { return None };
                let given = args.iter().filter(|a| a.label.is_none()).count();
                let missing: Vec<_> = params.into_iter().filter(|p| p.label.is_none()).skip(given).collect();

                if missing.is_empty() {
                    return None;
                }

                (missing, lt.clone())
            }
            _ => return None,
        };

        let before = self.errors.len();
        let rt = self.infer(b);

        // `f a -b c`, where only `-b` is meant.
        let (signed, ty) = match &b.kind {
            ExprKind::Call(first, _) if !matches!(self.type_seen(first), Ty::Fn(..)) => {
                self.errors.truncate(before);
                (&**first, self.type_seen(first))
            }
            _ => (b, self.resolve(&rt)),
        };

        let wanted = missing.first().map_or(Ty::Error, |p| self.resolve(&p.ty));

        // With a space on both sides, it may be meant as a calculation.
        let is_sign = b.span.start == a.span.end + " -".len();
        let is_safe = is_sign && (op == BinOp::Mul || can_be_negative(&wanted));
        let applies = if is_safe { Applies::Machine } else { Applies::Maybe };

        let is_function = matches!(self.resolve(lt), Ty::Fn(..));
        let help = match (op, &ty) {
            (_, Ty::Fn(..) | Ty::Error | Ty::Tuple(_)) => None,
            _ if matches!(wanted, Ty::Fn(..)) => None,
            (BinOp::Mul, _) if matches!(b.kind, ExprKind::Int(..) | ExprKind::Float(..)) => None,
            (BinOp::Mul, _) => (is_sign || is_function).then_some("`*x` needs parentheses as an argument"),
            (_, Ty::Con(n, _)) if !INTS.contains(&n.as_str()) && !FLOATS.contains(&n.as_str()) => None,
            _ if is_negative(b) => None,
            _ => Some("a negative number needs parentheses as an argument"),
        };

        if is_function {
            let does = if op == BinOp::Mul { "multiplies a function" } else { "subtracts from a function" };
            self.error("type-mismatch", span, format!("this {does}"));
        }

        let found = self.errors[errors..].iter_mut().find(|e| e.span == a.span || e.span == *span);

        if let (Some(e), Some(help)) = (found, help) {
            e.help = Some(help.into());
            let mut fix = Fix::replace(applies, a.span.end..b.span.start, format!(" ({}", op.text()));
            let close = Fix::insert(applies, signed.span.end, ")");
            fix.iter_mut().for_each(|f| f.edits.extend(close.iter().flat_map(|c| c.edits.clone())));
            e.fix = fix;
        }

        if self.unify(&rt, &wanted, span).is_err() {
            _ = self.unify(&rt, &Ty::Error, span);
        }

        Some(result)
    }

    /// The type of an expression that was read before.
    fn type_seen(&self, e: &Expr) -> Ty {
        self.expr_types.get(&(&raw const *e)).map_or(Ty::Error, |t| self.resolve(t))
    }

    /// A call that is written differently here. Says so, and gives its type.
    fn call_of_others(&mut self, name: &str, f: &'a Expr, args: &'a [Arg]) -> Option<Ty> {
        let sign = assert_of_others(name);

        if sign.is_none() && !matches!(name, "new" | "raise" | "throw" | "console.log" | "print" | "eprint" | "str")
            || self.lookup(name).is_some()
        {
            return None;
        }

        if let Some(sign) = sign {
            self.infer(f);
            let compared: Vec<&Expr> = match args {
                [Arg { value: Expr { kind: ExprKind::Tuple(items), .. }, .. }] => items.iter().collect(),
                _ => args.iter().map(|a| &a.value).collect(),
            };
            let types: Vec<Ty> = compared.iter().map(|e| self.infer(e)).collect();

            // One side can say what number the other one is.
            if let ([a, b], false) = (&types[..], sign.is_empty()) {
                let _ = self.unify(a, b, &compared[1].span);
            }

            let is_it = |e: &&mut CheckError| e.code == "unknown-name" && e.span == f.span;

            if let Some(e) = self.errors.iter_mut().rev().find(is_it) {
                e.fix = as_assert(sign, f, args);
            }

            return Some(unit());
        }

        match name {
            "print" | "eprint" => self.prints_several(f, args).then(unit),
            "str" => self.text_of_value(f, args),
            "new" => {
                let made = args.first().map(|a| match &a.value.kind {
                    ExprKind::Call(of, _) => &of.kind,
                    kind => kind,
                });
                let help = match made {
                    Some(ExprKind::Name(of)) => self.how_to_make(of),
                    _ => None,
                };
                self.error("unknown-name", &f.span, "there is no `new` before a type here").help = help;
                Some(Ty::Error)
            }
            // What is given to `raise` has a name of another language too.
            _ => Some(self.infer(f)),
        }
    }

    /// What stands behind `if` or `while`.
    pub(super) fn condition(&mut self, cond: &'a Expr) {
        if !self.has_word_or(cond) {
            let c = self.infer(cond);
            self.expect(&con("bool"), &c, &cond.span);
        }
    }

    /// `a or b`, which reads as a call. Says so if it is one.
    fn has_word_or(&mut self, e: &Expr) -> bool {
        fn find(e: &Expr) -> Option<&Expr> {
            match &e.kind {
                ExprKind::Name(n) if n == "or" => Some(e),
                ExprKind::Unary(_, x) => find(x),
                ExprKind::Binary(_, a, b) => find(a).or_else(|| find(b)),
                ExprKind::Call(_, args) => args.iter().find_map(|a| find(&a.value)),
                _ => None,
            }
        }

        let Some(or) = find(e).filter(|or| self.is_unknown(or, "or")) else { return false };
        let e = self.error("unknown-name", &or.span, "`or` is `||` here");
        e.help = Some("write `||`".into());
        e.fix = Fix::replace(Applies::Machine, or.span.clone(), "||");
        true
    }

    fn is_unknown(&self, e: &Expr, name: &str) -> bool {
        matches!(&e.kind, ExprKind::Name(n) if n == name) && self.lookup(name).is_none()
    }

    /// Where `print x + 1` has its `x`.
    fn printed_first(&self, op: BinOp, a: &Expr) -> Option<usize> {
        let mut first = a;

        while let ExprKind::Binary(_, before, _) = &first.kind {
            first = before;
        }

        let ExprKind::Call(f, args) = &first.kind else { return None };
        let is_print = self.is_unknown(f, "print") || self.is_unknown(f, "eprint");
        let is_step = matches!(op, BinOp::Pipe | BinOp::Compose);
        args.first().filter(|_| is_print && !is_step).map(|a| a.value.span.start)
    }

    /// `print "a" b`, `print("a", b)` and `print xs.map f`. Says so if it is one of them.
    fn prints_several(&mut self, f: &Expr, args: &'a [Arg]) -> bool {
        let (whole, parts): (Span, Vec<&'a Expr>) = match args {
            [Arg { label: None, value }] => match &value.kind {
                ExprKind::Tuple(items) if items.len() > 1 => (value.span.clone(), items.iter().collect()),
                _ => return false,
            },
            [first, .., last] if args.iter().all(|a| a.label.is_none()) => {
                (first.value.span.start..last.value.span.end, args.iter().map(|a| &a.value).collect())
            }
            _ => return false,
        };

        let errors = self.errors.len();
        let types: Vec<Ty> = parts.iter().map(|p| self.infer(p)).collect();

        if self.errors.len() > errors {
            return true;
        }

        let is_call = args.len() > 1 && matches!(self.resolve(&types[0]), Ty::Fn(..));
        let touches = whole.start == f.span.end;

        // Without its call, nothing says what a number in it is.
        for var in self.vars.iter_mut().filter(|v| is_call && v.link.is_none()) {
            if whole.start <= var.born_at.start && var.born_at.end <= whole.end {
                var.link = Some(Ty::Error);
            }
        }

        let wants_fraction = touches && parts.iter().any(|part| self.gives_whole(part));
        let e = self.error("type-mismatch", &whole, "`print` takes one value");

        if is_call {
            e.help = Some("put parentheses around the call that gives it: `print (f x)`".into());
            e.fix = Fix::around(Applies::Maybe, whole);
        } else {
            e.help = Some("put them in one text, with a `#{…}` for each name: `print \"#{a} and #{b}\"`".into());
            e.fix = as_text(&whole, &parts, " ");

            // `print("a", b)`: in the languages that write it, this puts spaces between them.
            // A text can't be a function that takes the others.
            if let Some(fix) = e.fix.as_mut().filter(|_| touches || is_text(parts[0])) {
                fix.applies = if wants_fraction { Applies::Maybe } else { Applies::Machine };

                if touches {
                    fix.edits[0].new.insert(0, ' ');
                }
            }

            if wants_fraction {
                e.help = e.help.take().map(|help| format!("{help}. {WHOLE}"));
            }
        }

        true
    }

    /// `console.log(a, b)`, `fmt.Println(a)` and `printf("%d\n", n)`. Says what they are here.
    fn prints_like_others(&mut self, f: &'a Expr, args: &'a [Arg]) -> Option<Ty> {
        let name = path(f)?;
        let root = name.split('.').next()?;

        let own = match name.as_str() {
            "console.log" | "console.info" | "console.debug" | "fmt.Println" | "fmt.Printf" | "printf" => "print",
            "fmt.Print" | "process.stdout.write" | "sys.stdout.write" => "print",
            "console.error" | "console.warn" => "eprint",
            "fmt.Sprintf" => "",
            _ => return None,
        };

        let last = args.last()?;

        if self.lookup(root).is_some() || args.iter().any(|a| a.label.is_some()) {
            return None;
        }

        let parts = match args {
            [Arg { value, .. }] => match &value.kind {
                ExprKind::Tuple(items) => items.iter().collect(),
                ExprKind::Unit => Vec::new(),
                _ => vec![value],
            },
            // `fmt` has taken the parentheses and commas away.
            _ => args.iter().map(|a| &a.value).collect(),
        };

        parts.iter().for_each(|part| drop(self.infer(part)));
        let has_places = name.ends_with('f');
        let whole = f.span.start..last.value.span.end;

        let mut fix = match parts[..] {
            [text, ref values @ ..] if has_places => in_places(&whole, own, text, values),
            [] => Fix::replace(Applies::Machine, whole, format!("{own} \"\"")),
            [_] => Fix::replace(Applies::Machine, f.span.clone(), own),
            _ => as_text(&whole, &parts, " ").map(|mut fix| {
                fix.applies = Applies::Machine;
                fix.edits[0].new.insert_str(0, &format!("{own} "));
                fix
            }),
        };

        let writes_part = matches!(&*name, "fmt.Print" | "process.stdout.write" | "sys.stdout.write")
            || has_places && own == "print" && parts.first().is_some_and(|text| !ends_line(text));

        if writes_part {
            fix = None;
        }

        // `7 / 2` is 3.5 in JavaScript, and `%d` of a `char` is a number in C.
        let wants_fraction = name.starts_with("console.") && parts.iter().any(|part| self.gives_whole(part));
        let is_char = |part: &&Expr| self.expr_types.get(&(*part as *const Expr)) == Some(&con("char"));
        let has_char = has_places && parts.iter().any(is_char) && has_number_place(parts[0]);

        if wants_fraction || has_char {
            fix.iter_mut().for_each(|fix| fix.applies = Applies::Maybe);
        }

        let help = match own {
            "" => "a text holds the values itself: write `\"#{name} is #{age}\"`".to_string(),
            _ if writes_part => STAYS_ON_LINE.to_string(),
            _ if has_places => format!("write `{own} \"#{{name}} is #{{age}}\"`, which ends the line too"),
            _ => format!("write `{own} x`, or `{own} \"#{{a}} #{{b}}\"` for more than one"),
        };
        let help = if wants_fraction { format!("{help}. {WHOLE}") } else { help };

        let e = self.error("unknown-name", &f.span, format!("`{name}` is not defined"));
        e.help = Some(help);
        e.fix = fix;
        Some(if own.is_empty() { con("String") } else { unit() })
    }

    /// How a value of this struct is written.
    fn how_to_make(&self, name: &str) -> Option<String> {
        let of = self.structs.get(name).filter(|_| !self.has_method(name, "new"))?;
        let fields: Vec<String> = of.fields.iter().map(|f| format!("{}: …", f.0)).collect();
        (!fields.is_empty()).then(|| format!("write `{name} {{ {} }}`", fields.join(", ")))
    }

    /// Is there a `self` here with this field?
    pub(super) fn is_own_field(&self, name: &str) -> bool {
        let Some(Ty::Con(of, _)) = self.self_ty.last() else { return false };
        self.lookup("self").is_some() && self.structs.get(of).is_some_and(|s| s.fields.iter().any(|f| f.0 == name))
    }

    /// Is one a whole number, and the other one not?
    fn mixes_numbers(&self, a: &Ty, b: &Ty) -> bool {
        let kind = |t: &Ty| match t {
            Ty::Var(v) => self.vars[*v as usize].kind,
            Ty::Con(n, _) if INTS.contains(&n.as_str()) => Kind::Int,
            Ty::Con(n, _) if FLOATS.contains(&n.as_str()) => Kind::Float,
            _ => Kind::Any,
        };
        matches!((kind(a), kind(b)), (Kind::Int, Kind::Float) | (Kind::Float, Kind::Int))
    }

    /// `print (continue)` would print nothing, and a built program can't say
    /// which type that is.
    fn check_shown(&mut self, value: &Expr) {
        if crate::lint::leaves(value) {
            let message = "this leaves before there is a value to show";
            let e = self.error("type-mismatch", &value.span, message);
            e.help = Some("write it on a line of its own".into());
        }
    }

    /// Is this the call of `assert` that ends with a message? Says so if it is.
    fn is_message(&mut self, call: &Span) -> bool {
        match self.message_of_assert.take_if(|(at, _)| at == call) {
            Some((at, written)) => {
                self.no_message(&at, Some(written));
                true
            }
            None => false,
        }
    }

    /// Is this `f ()` or `text.trim 1`, where the name alone calls the function? Says so
    /// if it is.
    fn called_already(&mut self, f: &Expr, ft: &Ty, args: &[Arg], span: &Span) -> bool {
        let given = self.resolve(ft);

        let is_open = match given {
            Ty::Var(v) => self.vars[v as usize].kind == Kind::Any,
            Ty::Fn(..) | Ty::Error => true,
            _ => false,
        };

        if is_open {
            return false;
        }

        let [Arg { label: None, value: Expr { kind: ExprKind::Unit, span: unit, .. }, .. }] = args else {
            let (ExprKind::Field(_, name), Some(last)) = (&f.kind, args.last()) else { return false };

            if self.is_message(span) {
                return false;
            }

            let message = format!("`{name}` takes no arguments, and gives a `{}`", self.show(&given));

            // `xs.sorted .join ", "`
            if is_short_method(&args[0].value) {
                let e = self.error("type-mismatch", span, message);
                e.help =
                    Some("a method of what it gives stands without a space before it, as in `xs.sorted.len`".into());
                e.fix = Fix::replace(Applies::Maybe, f.span.end..args[0].value.span.start, "");
                return true;
            }

            let is_function = matches!(last.value.kind, ExprKind::Closure { .. } | ExprKind::Function(_));
            let order = instead("Vector", "sorted_by").filter(|_| name == "sorted" && is_function);
            let e = self.error("type-mismatch", span, message);

            if order.is_some() {
                e.help = order;
                return true;
            }

            e.fix = Fix::replace(Applies::Maybe, f.span.end..last.value.span.end, "");
            return true;
        };

        self.needless_unit(&given, f.span.end..unit.end, span);
        true
    }

    /// A `()` after what is no function, but a `given`.
    pub(super) fn needless_unit(&mut self, given: &Ty, unit: Span, call: &Span) {
        let message = format!("a `{}` can't be called", self.show(given));
        let e = self.error("type-mismatch", call, message);
        e.help = Some("leave out the `()`: a function without parameters is called by its name alone".into());
        e.fix = Fix::replace(Applies::Machine, unit, "");
    }

    /// `assert` has no message.
    fn no_message(&mut self, at: &Span, written: Option<Span>) {
        let e = self.error("type-mismatch", at, "`assert` has no message");
        e.help = Some("a failed one shows both sides of a comparison: say what it checks in a comment".into());
        e.fix = written.and_then(|w| Fix::replace(Applies::Maybe, w, ""));
    }

    /// `f &*g x` gives two arguments to `f`. Maybe it was meant as `f &*(g x)`.
    fn offer_borrow_of_call(&mut self, ft: &Ty, args: &[Arg], span: &Span) {
        let Ty::Fn(params, _) = self.resolve(ft) else { return };
        let wanted = params.iter().filter(|p| p.label.is_none()).count();
        let is_too_many = |e: &&mut CheckError| e.span == *span && e.message.starts_with("this takes");
        let Some(error) = self.errors.last_mut().filter(is_too_many) else { return };

        for (i, arg) in args.iter().enumerate() {
            let ExprKind::Ref { expr, .. } = &arg.value.kind else { continue };
            let ExprKind::Unary(UnOp::Deref, called) = &expr.kind else { continue };
            // All that is too much was for that call.
            let Some(last) = (i + args.len()).checked_sub(wanted).and_then(|last| args.get(last)) else { continue };

            if last.value.span.end > called.span.end {
                error.help = Some("the `&*` is only for what touches it: write `&*(…)` around a call".into());
                error.fix = Fix::around(Applies::Maybe, called.span.start..last.value.span.end);
                return;
            }
        }
    }

    /// `first game .is_none`, where the `.is_none` is for what the call gives.
    pub(super) fn offer_method_of_result(&mut self, f: &Expr, args: &[Arg], span: &Span) -> bool {
        let says = self.errors.last().filter(|e| e.span == *span).and_then(|e| e.message.strip_prefix("this takes "));
        let takes = says.and_then(|says| says.split(' ').next()?.parse::<usize>().ok()).filter(|n| *n > 0);
        let Some([before, step]) = takes.and_then(|n| args.get(n - 1..=n)) else { return false };

        if !is_short_method(&step.value) || args.iter().any(|a| a.label.is_some()) {
            return false;
        }

        let Some(e) = self.errors.last_mut() else { return false };
        let edit = |span, new: &str| Edit { span, new: new.into(), from: None, after: None };
        let gap = before.value.span.end..step.value.span.start;
        e.help = Some("put parentheses around the call to use a method of what it gives: `(f x).method`".into());
        e.fix =
            Some(Fix { applies: Applies::Maybe, edits: vec![edit(f.span.start..f.span.start, "("), edit(gap, ")")] });
        true
    }

    /// `xs.sort_by (fun a b -> …)`, where the function compares two items.
    fn offer_sort_with(&mut self, f: &Expr, args: &[Arg]) {
        let (ExprKind::Field(_, name), [given]) = (&f.kind, args) else { return };
        let ExprKind::Closure { params, .. } = &given.value.kind else { return };
        let of_two = match name.as_str() {
            "sort_by" => "sort_with",
            "par_sort_by" => "par_sort_with",
            "max_by" => "max_with",
            "min_by" => "min_with",
            _ => return,
        };
        let is_it = |e: &&mut CheckError| e.span == given.value.span && e.message.starts_with("expected `");
        let Some(e) = self.errors.last_mut().filter(|_| params.len() == 2).filter(is_it) else { return };
        e.message = format!("`{name}` takes a function of one item, and this one has two");
        e.label = None;
        e.help = Some(format!(
            "`{name}` looks at one value of each item, as in `xs.{name} .age`. To compare two items, write `{of_two}`"
        ));
        e.fix = Fix::replace(Applies::Maybe, f.span.end - name.len()..f.span.end, of_two);
    }

    /// `xs.reduce f 0`, as some languages write it. The name ends at `end`.
    fn offer_fold(&mut self, name: &str, end: usize, given: [&Expr; 2], span: &Span) {
        let is_too_many = |e: &&mut CheckError| e.span == *span && e.message.starts_with("this takes 1 argument");
        let Some(e) = self.errors.last_mut().filter(|_| name == "reduce").filter(is_too_many) else { return };
        let edit = |span: Span, new: &str, from: Option<&Span>| Edit {
            span,
            new: new.into(),
            from: from.cloned(),
            after: None,
        };
        let mut edits = vec![edit(end - name.len()..end, "fold", None)];

        match given.map(|x| matches!(x.kind, ExprKind::Closure { .. } | ExprKind::Function(_))) {
            [true, false] => {
                let [by, start] = given.map(|x| &x.span);
                edits.extend([edit(by.clone(), "", Some(start)), edit(start.clone(), "", Some(by))]);
            }
            [false, true] => {}
            _ => edits.clear(),
        }

        e.help = Some("`reduce` starts with the first item. With a start of your own, it is `xs.fold start f`".into());
        e.fix = (!edits.is_empty()).then_some(Fix { applies: Applies::Machine, edits });
    }

    pub(super) fn call(&mut self, ft: &Ty, args: Vec<(Option<String>, Ty, Span)>, span: &Span) -> Ty {
        match self.resolve(ft) {
            Ty::Error => {
                for (_, t, at) in &args {
                    let _ = self.unify(t, &Ty::Error, at);
                }

                Ty::Error
            }
            Ty::Fn(params, ret) => {
                let mut args = args;

                // `f ()` on a function that takes `()`.
                if params.len() == 1
                    && matches!(self.resolve(&params[0].ty), Ty::Tuple(ref t) if t.is_empty())
                    && args.is_empty()
                {
                    args.push((None, unit(), span.clone()));
                }

                let positional: Vec<&FnParam> = params.iter().filter(|p| p.label.is_none()).collect();
                let given: Vec<&(Option<String>, Ty, Span)> = args.iter().filter(|a| a.0.is_none()).collect();

                if positional.len() + 1 == given.len() && self.is_message(span) {
                    for (_, at, aspan) in &args {
                        let _ = self.unify(at, &Ty::Error, aspan);
                    }

                    return Ty::Error;
                }

                if positional.len() != given.len() {
                    let n = positional.len();
                    // `two(1, 2)`, as other languages write it.
                    let tuple = match given[..] {
                        [(_, t, at)] if n > 1 && matches!(self.resolve(t), Ty::Tuple(all) if all.len() == n) => {
                            Some(at)
                        }
                        _ => None,
                    };
                    let is_one_tuple = matches!(positional[..], [p] if matches!(self.resolve(&p.ty), Ty::Tuple(all) if all.len() == given.len()));
                    let takes: Vec<Ty> = positional.iter().map(|p| p.ty.clone()).collect();
                    let have: Vec<(Ty, Span)> = given.iter().map(|g| (g.1.clone(), g.2.clone())).collect();
                    let (help, fix) = self.miscounted(&takes, &have, span);
                    let e = self.error(
                        "type-mismatch",
                        span,
                        format!(
                            "this takes {n} argument{}, but {} {} given",
                            if n == 1 { "" } else { "s" },
                            given.len(),
                            if given.len() == 1 { "was" } else { "were" }
                        ),
                    );

                    if let Some(at) = tuple {
                        e.help = Some("the arguments stand one after another, without commas: `f a b`".into());
                        e.fix = Fix::replace(Applies::Machine, at.clone(), APART);
                    } else if is_one_tuple {
                        e.help =
                            Some("its parameter is one tuple: write `let f a b` and not `let f (a, b)` for two".into());
                    } else {
                        (e.help, e.fix) = (help, fix);
                    }

                    for (_, at, aspan) in &args {
                        let _ = self.unify(at, &Ty::Error, aspan);
                    }

                    return *ret;
                }

                let mut swapped = None;

                for (i, (p, (_, at, aspan))) in positional.iter().zip(given.iter()).enumerate() {
                    if swapped == Some(i) {
                        continue;
                    }

                    let pt = p.ty.clone();
                    let was = self.resolve(at);
                    let kind = if let Ty::Var(v) = &was { Some(self.vars[*v as usize].kind) } else { None };
                    let before = self.errors.len();
                    let at = self.led_to(&pt, at, aspan);
                    self.give(&pt, &at, aspan);

                    if self.errors.len() > before && swapped.is_none() {
                        // The number itself is unknown once it was refused.
                        let was = kind.map_or(was, |kind| self.fresh(kind, aspan));
                        swapped = self.swapped_with(i, &was, &positional, &given);

                        if let Some(other) = swapped {
                            self.swap_arguments(aspan, &given[other].2, span);
                            // The rest of the program needs their types.
                            let _ = self.unify(&p.ty, &given[other].1, &given[other].2);
                            let _ = self.unify(&positional[other].ty, &was, aspan);
                        }
                    }
                }

                for (label, at, aspan) in args.iter().filter(|a| a.0.is_some()) {
                    let l = label.as_ref().unwrap();

                    match params.iter().find(|p| p.label.as_ref() == Some(l)) {
                        Some(p) => {
                            let pt = p.ty.clone();
                            let at = self.led_to(&pt, at, aspan);
                            self.give(&pt, &at, aspan);
                        }
                        None => {
                            self.error("type-mismatch", aspan, format!("there is no parameter `~{l}`"));
                        }
                    }
                }

                for p in params.iter().filter(|p| p.label.is_some() && !p.optional) {
                    if !args.iter().any(|a| a.0 == p.label) {
                        self.error(
                            "type-mismatch",
                            span,
                            format!("the labelled argument `~{}` is missing", p.label.as_ref().unwrap()),
                        );
                    }
                }

                let spans = given.iter().map(|a| a.2.clone());
                let given: Vec<_> = positional.iter().map(|p| p.ty.clone()).zip(spans).collect();
                self.walks_given(&given);
                self.states_given(&given);
                self.label_order(&params, &args);
                *ret
            }
            // What a number literal is can't be called either.
            Ty::Var(v) if self.vars[v as usize].kind != Kind::Any && self.is_message(span) => {
                let _ = self.unify(ft, &Ty::Error, span);
                Ty::Error
            }
            Ty::Var(_) => {
                self.late_calls.push((ft.clone(), args.clone()));

                let ret = self.fresh(Kind::Any, span);
                let f = Ty::Fn(
                    args.iter().map(|(l, t, _)| FnParam { label: l.clone(), ty: t.clone(), optional: false }).collect(),
                    Box::new(ret.clone()),
                );
                self.expect(ft, &f, span);
                ret
            }
            other => {
                if self.is_message(span) {
                    return Ty::Error;
                }

                let s = self.show(&other);
                let is_number = self.is_number(&other);
                let e = self.error("type-mismatch", span, format!("a `{s}` can't be called"));

                if is_number {
                    e.help = Some("for the bits that both have, write `a && b`".into());
                    args.iter().for_each(|(_, t, _)| self.give_up(t));
                }

                Ty::Error
            }
        }
    }

    /// The argument after this one that would be right in its place, if this one is right in the
    /// place of that. If there are two, nobody knows.
    fn swapped_with(
        &self,
        i: usize,
        was: &Ty,
        params: &[&FnParam],
        given: &[&(Option<String>, Ty, Span)],
    ) -> Option<usize> {
        let fits = |j: &usize| self.could_be(&params[i].ty, &given[*j].1) && self.could_be(&params[*j].ty, was);
        let mut all = (i + 1..params.len()).filter(fits);
        all.next().filter(|_| all.next().is_none())
    }

    /// The last error is about the argument `one`, which is in the place of the `other`.
    fn swap_arguments(&mut self, one: &Span, other: &Span, call: &Span) {
        let Some(e) = self.errors.last_mut() else { return };
        let is_in_call = call.start <= one.start && one.end <= other.start && other.end <= call.end;
        let edit = |to: &Span, from: &Span| Edit {
            span: to.clone(),
            new: String::new(),
            from: Some(from.clone()),
            after: None,
        };
        e.help = Some("this argument and a later one are the other way round".into());
        e.fix = is_in_call.then(|| Fix { applies: Applies::Maybe, edits: vec![edit(one, other), edit(other, one)] });
    }

    pub(super) fn struct_lit(&mut self, name: &'a [String], fields: &'a [(String, Expr)], span: &Span) -> Ty {
        self.given_once(fields, |x| &x.span);

        if let Some(vname) = name[0].strip_prefix('.') {
            let t = match name.get(1).map(String::as_str) {
                None => self.fresh(Kind::Any, span),
                Some("Self") => self.self_ty.last().cloned().unwrap_or(Ty::Error),
                Some(of) => {
                    let of_enum = self.enums.get(of).filter(|e| e.variants.iter().any(|v| v.name == vname));
                    let Some(count) = of_enum.map(|e| e.params.len()) else {
                        let near = self.near_variant(vname, &Ty::Con(of.to_string(), vec![]));
                        let near = near.filter(|_| self.enums.contains_key(of));
                        let e = self.error("unknown-name", span, format!("`{of}` has no variant `{vname}`"));
                        e.fix = near.as_ref().and_then(|near| Fix::rename_first(span, vname, near));
                        e.help = near.map(|near| format!("did you mean `{of}.{near}`?"));
                        return Ty::Error;
                    };
                    Ty::Con(of.to_string(), (0..count).map(|_| self.fresh(Kind::Any, span)).collect())
                }
            };
            let given: Vec<GivenField> =
                fields.iter().map(|(f, fe)| (f.clone(), self.field_value(f, fe), fe.span.clone())).collect();
            let is_unclear = name.len() == 1 && self.needs_its_type(vname);

            if is_unclear {
                let (name, ty, span) = (vname.to_string(), t.clone(), span.clone());
                self.deferred.push(Deferred::RecordVariant { name, ty, fields: given, span });
                return t;
            }

            return if self.record_variant(vname, &t, &given, span) { t } else { Ty::Error };
        }

        let tname = name.last().unwrap();

        let st = if tname == "Self" {
            self.self_ty.last().cloned().unwrap_or(Ty::Error)
        } else if self.structs.contains_key(tname) {
            self.struct_type(tname, span)
        } else {
            let near = self.unknown_types.and_then(|types| types.get(tname)).and_then(|t| t.near.as_ref());
            let is_variant = self.enums_with.get(tname).is_some_and(|enums| enums.len() == 1);
            let e = self.error("unknown-name", span, format!("no struct named `{tname}`"));
            e.of_type = Some(tname.clone()).filter(|_| !is_variant);

            if is_variant {
                e.help = Some(format!("a variant has a dot before it: `.{tname}`"));
                e.fix = Fix::insert(Applies::Machine, span.start, ".");
            } else if let Some(near) = near {
                e.help = Some(format!("did you mean `{near}`?"));
                e.fix = Fix::replace(Applies::Maybe, span.clone(), near);
            }

            return Ty::Error;
        };

        let Ty::Con(sn, _) = self.resolve(&st) else { return Ty::Error };

        if let Some((i, listed)) = self.interface(&sn, span) {
            if !listed.fields {
                let e = self.error(
                    "private",
                    span,
                    format!("`{sn}` can't be built here: `{}` lists it without its fields", i.file),
                );
                e.help = Some("call a function of its module that makes one".into());
                return st;
            }
        }

        let declared: Vec<String> =
            self.structs.get(&sn).map(|s| s.fields.iter().map(|f| f.0.clone()).collect()).unwrap_or_default();
        let mut given = Vec::new();

        for (f, fe) in fields {
            let ft = self.field_type(&st, f, &fe.span);
            self.wants(fe, &ft);
            let vt = self.field_value(f, fe);
            self.give(&ft, &vt, &fe.span);
            self.misspelt_both(f, fe);
            given.push(vt);
        }

        // A misspelt field has been told already. One that has its value isn't meant.
        let known = || declared.iter().map(String::as_str);
        let free = || known().filter(|d| !fields.iter().any(|(f, _)| f == d));
        let misspelt = fields.iter().filter(|(f, _)| !declared.contains(f)).filter_map(|(f, _)| nearest(f, free()));
        let misspelt: Vec<&str> = misspelt.collect();

        for (f, fe) in fields.iter().filter(|(f, _)| !declared.contains(f)) {
            let (near, no_field) = (nearest(f, free()), format!("has no field `{f}`"));
            let is_it = |e: &&mut CheckError| e.span == fe.span && e.message.ends_with(&no_field);

            if nearest(f, known()) != near {
                if let Some(e) = self.errors.iter_mut().rev().find(is_it) {
                    let quoted: Vec<String> = known().map(|d| format!("`{d}`")).collect();
                    e.fix = near.and_then(|near| Fix::rename_field(&fe.span, f, near));
                    e.help = Some(match near {
                        Some(near) => format!("did you mean `{near}`?"),
                        None => format!("its fields are {}", super::module::few(&quoted)),
                    });
                }
            }
        }

        let is_given = |d: &&str| misspelt.contains(d) || fields.iter().any(|(f, _)| f == d);
        let missing: Vec<&str> = known().filter(|d| !is_given(d)).collect();

        // `Post { id, t }`, where only the `title` is missing.
        let mut others =
            fields.iter().zip(&given).filter(|((f, _), _)| !declared.contains(f) && nearest(f, free()).is_none());

        if let ([only], Some(((f, fe), t)), None) = (&missing[..], others.next(), others.next()) {
            let wanted = self.field_type(&st, only, &fe.span);

            if self.could_be(&wanted, t) {
                let no_field = format!("has no field `{f}`");
                let is_it = |e: &&mut CheckError| e.span == fe.span && e.message.ends_with(&no_field);

                if let Some(e) = self.errors.iter_mut().rev().find(is_it) {
                    e.help = Some(format!("only its field `{only}` is missing: is this the value for it?"));
                    e.fix = Fix::rename_field(&fe.span, f, only);
                    return st;
                }
            }
        }

        if !missing.is_empty() {
            let e = self.error("type-mismatch", span, missing_fields(&missing, Some(&sn)));

            e.help = Some(match &missing[..] {
                [d] => format!("add `{d}: ???`, with a typed hole for its value"),
                _ => "add them, with a typed hole for each value".into(),
            });
            e.fix = crate::fix::add_fields(&missing, fields.last().map(|(_, e)| e.span.clone()), span);
        }

        st
    }

    /// Checks the fields that a variant of the enum `t` was given. Is there such a variant?
    pub(super) fn record_variant(&mut self, variant: &str, t: &Ty, given: &[GivenField], span: &Span) -> bool {
        let Some((payload, names)) = self.variant_payload(variant, t, span) else { return false };
        let names = names.unwrap_or_default();

        for (field, ty, place) in given {
            match names.iter().position(|n| n == field) {
                Some(i) => self.give(&payload[i], ty, place),
                None => self.no_field(&format!(".{variant}"), field, &names, place),
            }
        }

        true
    }

    pub(super) fn free_fn(&self, name: &str) -> Option<&'a FnDef> {
        self.free_by_name.get(name).map(|&i| self.free_fns[i])
    }

    /// Is this where the program starts? A method can have that name too.
    pub(super) fn is_main(&self, def: &FnDef) -> bool {
        def.name == "main" && self.free_fn("main").is_some_and(|main| std::ptr::eq(main, def))
    }

    pub(super) fn is_type_name(&self, n: &str) -> bool {
        self.structs.contains_key(n) || self.enums.contains_key(n) || crate::prelude::is_builtin_type(n) || n == "Self"
    }

    pub(super) fn name(&mut self, n: &str, span: &Span) -> Ty {
        if let Some(b) = self.lookup(n) {
            // A top-level function: its node's type (generalised once checked).
            if self.scopes[0].get(n).is_some_and(|g| matches!(g.scheme.ty, Ty::Error)) && self.lookup_is_global(n) {
                if let Some(&i) = self.free_by_name.get(n) {
                    if self.free_fns[i].is_unsafe {
                        self.need_unsafe(span, &format!("calling `{n}`"));
                    }

                    let t = self.node_scheme_ty(NodeId::Free(i), span);
                    return if b.auto_call { self.call(&t, vec![], span) } else { t };
                }
            }

            self.not_constant(n, span);
            self.note_named_fun(n, &b, span);
            b.of_let.into_iter().for_each(|of| self.note_used(of, span));
            let t = self.instantiate(&b.scheme, span);
            return if b.auto_call { self.call(&t, vec![], span) } else { t };
        }

        match n {
            "Some" | "Ok" | "Err" | "None" => {
                let t = self.fresh(Kind::Any, span);

                if n == "None" {
                    self.wrapped.insert(span.clone(), span.clone());
                }

                return match self.variant_payload(n, &t, span) {
                    Some((p, _)) if p.is_empty() => t,
                    Some((p, _)) => fn_ty(p, t),
                    None => Ty::Error,
                };
            }
            "print" | "eprint" => {
                let shown = self.fresh(Kind::Any, span);
                self.need(&shown, "Display", span);
                let what = if n == "print" { "print" } else { "eprint" };
                self.uses.push((span.clone(), outside::Use::Outside(what)));
                return fn_ty(vec![shown], unit());
            }
            _ => {}
        }

        if let Some((_, sig)) = crate::prelude::PRELUDE.iter().find(|p| p.0 == n) {
            if n == "within" && self.uses_crates {
                return self.within(span);
            }

            return self.sig(sig, span);
        }

        if let Some(&i) = self.free_by_name.get(n).filter(|_| self.in_constant.is_some()) {
            self.call_in_constant(NodeId::Free(i), span);
            return Ty::Error;
        }

        if self.is_type_name(n) {
            let help = if INTS.contains(&n) || FLOATS.contains(&n) {
                format!("to convert a number, write `{n}.from x` or `{n}.truncate_from x`")
            } else {
                self.how_to_make(n).unwrap_or_else(|| format!("call one of its functions, as in `{n}.new`"))
            };
            self.error("type-mismatch", span, format!("`{n}` is a type, not a value")).help = Some(help);
            return Ty::Error;
        }

        if self.needs_itself(n, span) {
            return Ty::Error;
        }

        let (message, method) = match n.strip_prefix("Math.") {
            Some(name) => (format!("the module `Math` has no `{name}`"), name),
            None => (format!("`{n}` is not defined"), n),
        };

        if let Some(is_mutable) = self.of_script(n) {
            let constant = if is_mutable { "" } else { ", or make it a `const` if it never changes" };
            let help =
                format!("a function doesn't see the variables of the script: take `{n}` as a parameter{constant}");
            self.error("unknown-name", span, message).help = Some(help);
            return Ty::Error;
        }

        if let Some(help) = assert_of_others(n).map(|sign| match sign {
            "" => "it is called `assert`".to_string(),
            _ => format!("write `assert a {sign} b`: it shows both sides if it isn't true"),
        }) {
            self.error("unknown-name", span, format!("`{n}` is not defined")).help = Some(help);
            return Ty::Error;
        }

        // `HashMap.new`
        if let Some(own) = super::module::elsewhere(n).filter(|own| is_upper(own) && is_upper(n)) {
            let e = self.error("unknown-name", span, message);
            e.help = Some(format!("here it is `{own}`"));
            e.fix = Fix::replace(Applies::Machine, span.clone(), own);
            return Ty::Error;
        }

        if let Some(own) = own_word(n) {
            let e = self.error("unknown-name", span, format!("`{n}` is not defined"));
            e.help = Some(format!("it is called `{own}`"));
            e.fix = Fix::replace(Applies::Machine, span.clone(), own);
            return Ty::Error;
        }

        if let Some(help) = how_to_stop(n) {
            self.error("unknown-name", span, message).help = Some(help.into());
            return Ty::Error;
        }

        if n == "exit" {
            let e = self.error("unknown-name", span, message);
            e.help = Some("it is called `Process.exit`".into());
            e.fix = Fix::replace(Applies::Machine, span.clone(), "Process.exit");
            return Ty::Error;
        }

        if let Some((help, own)) = word_of_others(n) {
            let e = self.error("unknown-name", span, message);
            e.help = Some(help.into());
            e.fix = own.and_then(|own| Fix::replace(Applies::Machine, span.clone(), own));
            return Ty::Error;
        }

        if self.is_own_field(n) {
            let e = self.error("unknown-name", span, message);
            e.help = Some(format!("a method reads its own fields through `self`: `self.{n}`"));
            e.fix = Fix::replace(Applies::Machine, span.clone(), format!("self.{n}"));
            return Ty::Error;
        }

        if n == "log" {
            let e = self.error("unknown-name", span, message);
            e.help = Some("write `eprint`, which writes a line to the errors".into());
            e.fix = Fix::replace(Applies::Maybe, span.clone(), "eprint");
            return Ty::Error;
        }

        let near = self.nearest_name(n);
        let enums = self.enums_with.get(n).map_or(&[][..], |enums| enums);
        // The library can have a variant of this name too.
        let is_own = |of: &&String| self.enums.get(*of).is_some_and(|e| !self.is_library(&(e.at..e.at)));
        let own = enums.iter().filter(is_own).count();
        let (is_variant, is_sure) = (own > 0 || enums.len() == 1, own == 1 || enums.len() == 1);
        let e = self.error("unknown-name", span, message);

        if n == "Error" && own == 0 {
            e.help = Some(HOW_TO_FAIL.into());
            return Ty::Error;
        }

        if is_variant {
            let applies = if is_sure { Applies::Machine } else { Applies::Maybe };
            e.help = Some(format!("a variant has a dot before it: `.{n}`"));
            e.fix = Fix::replace(applies, span.clone(), format!(".{n}"));
            return Ty::Error;
        }

        if let Some(m) = near {
            e.help = Some(format!("did you mean `{m}`?"));
            e.fix = Fix::replace(Applies::Maybe, span.clone(), m.clone());
            return self.as_if(Some(m), |c, near| c.name(near, span));
        } else if is_method_of_numbers(method) {
            e.help = Some(format!("it is a method of numbers, which has a dot before it: `.{method}`"));
            e.fix = Fix::replace(Applies::Maybe, span.clone(), format!(".{method}"));
        }

        Ty::Error
    }

    /// Is `n` a variable of the script, where a function uses it? And can it change?
    fn of_script(&self, n: &str) -> Option<bool> {
        let script = self.free_fns.iter().find(|f| crate::lower::is_script(f))?;
        let ExprKind::Block(stmts) = &script.body.kind else { return None };

        if self.ret.first().is_none_or(|r| r.is_main) {
            return None;
        }

        stmts.iter().find_map(|s| match s {
            Stmt::Let { pat: Pat { kind: PatKind::Bind { name, mutable }, .. }, .. } if name == n => Some(*mutable),
            _ => None,
        })
    }

    /// `Error.from "no"`, or `Late.new`, where `Late` is only a variant.
    fn not_a_type(&mut self, n: &str, function: &str, span: &Span) -> Ty {
        let of = self.enums_with.get(n).and_then(|enums| enums.first()).map(|of| self.show(&con(of)));

        let (message, help) = match of {
            Some(of) if n != "Error" => {
                (format!("there is no type `{n}`"), format!("`{of}` has a variant with this name: `{of}.{n}`"))
            }
            _ => (format!("an `Error` has no function `{function}`"), HOW_TO_FAIL.to_string()),
        };

        self.error("unknown-name", span, message).help = Some(help);
        Ty::Error
    }

    /// The name in scope closest to `n`, if one is a typo away.
    pub(super) fn nearest_name(&self, n: &str) -> Option<String> {
        let names = self.scopes.iter().flat_map(|s| s.keys().map(String::as_str));
        let outside = self.near_names.and_then(|names| names.get(n)).map(String::as_str);
        nearest(n, names.filter(|name| !is_made_up(name)).chain(outside)).map(String::from)
    }

    pub(super) fn lookup_is_global(&self, n: &str) -> bool {
        !self.scopes[1..].iter().any(|s| s.contains_key(n))
    }
}

/// Is there a `-` before it already?
fn is_negative(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(n, _) => n.is_negative(),
        ExprKind::Float(n, ..) => *n < 0.0,
        ExprKind::Unary(op, _) => *op == UnOp::Neg,
        _ => false,
    }
}

fn is_of_option(method: &str) -> bool {
    matches!(method, "unwrap_or" | "unwrap" | "expect" | "is_none" | "is_some" | "ok_or")
}

/// `xs[i].unwrap_or 0`, where `xs[i]` is no Option.
fn offer_get(e: &mut CheckError, of: &Expr) {
    let ExprKind::Index(list, at) = &of.kind else { return };
    let edit = |span: Span, new: &str| Edit { span, new: new.into(), from: None, after: None };

    if !e.message.contains("has no field or method") {
        return;
    }

    let is_simple = matches!(at.kind, ExprKind::Name(_) | ExprKind::Int(..) | ExprKind::Str(_) | ExprKind::Field(..));
    let edits = vec![
        edit(of.span.start..of.span.start, "("),
        edit(list.span.end..at.span.start, ".get "),
        edit(at.span.end..of.span.end, ")"),
    ];
    e.help = Some("`xs[i]` is the item itself, or stops the program: `xs.get i` gives an Option".into());
    e.fix = is_simple.then_some(Fix { applies: Applies::Maybe, edits });
}

/// `.name`, for a function that gives the `name` of its argument.
fn is_short_method(e: &Expr) -> bool {
    let ExprKind::Closure { params, body, .. } = &e.kind else { return false };
    let is_written_so = |p: &Pat| matches!(&p.kind, PatKind::Bind { name, .. } if is_made_up(name));
    matches!(params.as_slice(), [p] if is_written_so(p)) && matches!(body.kind, ExprKind::Field(..))
}

/// The sign that `assert` has for this function of another language, or none for its own name.
fn assert_of_others(name: &str) -> Option<&'static str> {
    match name {
        "assert_eq" | "assert_equal" | "assertEqual" | "assertEquals" | "debug_assert_eq" => Some("=="),
        "assert_ne" | "assert_not_equal" | "assertNotEqual" | "debug_assert_ne" => Some("!="),
        "debug_assert" => Some(""),
        _ => None,
    }
}

/// `assert a == b` for `assert_eq a b` or `assert_eq(a, b)`.
fn as_assert(sign: &str, f: &Expr, args: &[Arg]) -> Option<Fix> {
    let edit = |span: Span, new: &str| Edit { span, new: new.into(), from: None, after: None };
    let name = edit(f.span.clone(), "assert");

    if args.iter().any(|a| a.label.is_some()) {
        return None;
    }

    let edits = match args {
        [_] if sign.is_empty() => vec![name],
        [a, b] if !sign.is_empty() => vec![name, edit(a.value.span.end..b.value.span.start, &format!(" {sign} "))],
        [Arg { value: Expr { kind: ExprKind::Tuple(items), .. }, .. }] if !sign.is_empty() => {
            // What binds less than the sign would need parentheses.
            let is_simple = |e: &Expr| {
                use ExprKind::*;
                matches!(e.kind, Name(_) | Variant(_) | Field(..) | Call(..) | Int(..) | Float(..) | Str(_) | Bool(_))
            };
            let [a, b] = items.as_slice() else { return None };

            if !is_simple(a) || !is_simple(b) {
                return None;
            }

            vec![name, edit(a.span.end..b.span.start, &format!(" {sign} "))]
        }
        _ => return None,
    };

    Some(Fix { applies: Applies::Machine, edits })
}

const NO_PLUS: &str = "String has no `+`";

/// `x` of `x |> f |> g`.
fn first_of_steps(value: &Expr) -> &Expr {
    match &value.kind {
        ExprKind::Binary(BinOp::Pipe, first, _) => first_of_steps(first),
        _ => value,
    }
}

/// One text with these parts in it, `sep` apart, in the place of `whole`.
pub(super) fn as_text(whole: &Span, parts: &[&Expr], sep: &str) -> Option<Fix> {
    let parts = parts.iter().map(|part| match &part.kind {
        // `str x` is only `x` in a text.
        ExprKind::Call(f, args) if matches!(&f.kind, ExprKind::Name(n) if n == "str") && args.len() == 1 => {
            args[0].value.span.clone()
        }
        _ => part.span.clone(),
    });
    Some(Fix::joined(whole, parts, sep))
}

/// Is it a text with a `\n` at its end, or a name that may have one?
pub(super) fn ends_line(text: &Expr) -> bool {
    match &text.kind {
        ExprKind::Str(parts) => matches!(parts.last(), Some(StrPart::Text(text)) if text.ends_with('\n')),
        _ => true,
    }
}

fn has_number_place(text: &Expr) -> bool {
    matches!(&text.kind, ExprKind::Str(parts) if matches!(&parts[..], [StrPart::Text(text)] if text.contains("%d")))
}

/// `print "#{a} is #{b}"` for `printf("%s is %d\n", a, b)`, if nobody has to decide anything.
fn in_places(whole: &Span, own: &str, text: &Expr, values: &[&Expr]) -> Option<Fix> {
    let ExprKind::Str(written) = &text.kind else { return None };
    let [StrPart::Text(written)] = &written[..] else { return None };
    let written = if own.is_empty() { written } else { written.strip_suffix('\n')? };
    let mut values = values.iter();
    let mut edits = Vec::new();
    let mut at = whole.start;
    let mut before = if own.is_empty() { "\"".to_string() } else { format!("{own} \"") };

    for part in with_percents(written)? {
        match part {
            Part::Text(text) => before += &text,
            Part::Value { spec, .. } => {
                let Span { start, end } = values.next()?.span;
                edits.push(Edit { span: at..start, new: before + "#{", from: None, after: None });
                before = if spec.is_empty() { "}".to_string() } else { format!(":{spec}}}") };
                at = end;
            }
        }
    }

    edits.push(Edit { span: at..whole.end, new: before + "\"", from: None, after: None });
    values.next().is_none().then_some(Fix { applies: Applies::Machine, edits })
}

fn can_be_negative(ty: &Ty) -> bool {
    !matches!(ty, Ty::Con(n, _) if INTS.contains(&n.as_str()) && n.starts_with('u'))
}

fn is_upper(name: &str) -> bool {
    name.starts_with(char::is_uppercase)
}

fn is_text(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Str(_))
}

/// The call that takes a text written last in `e`, and what to take away to
/// leave that text out: `n == 2 "n is two"`.
fn message_in(e: &Expr) -> Option<(Span, Span)> {
    match &e.kind {
        ExprKind::Binary(_, _, b) | ExprKind::Unary(_, b) => message_in(b),
        ExprKind::Call(f, args) => {
            let (message, before) = args.split_last()?;
            let from = before.last().map_or(f.span.end, |a| a.value.span.end);
            is_text(&message.value).then(|| (e.span.clone(), from..message.value.span.end))
        }
        _ => None,
    }
}

/// `(Tasks<E> -> T) -> async T`
fn is_scope(f: &Ty) -> bool {
    let Ty::Fn(params, _) = f else { return false };
    let [FnParam { ty: Ty::Fn(given, _), .. }] = params.as_slice() else { return false };
    matches!(given.as_slice(), [FnParam { ty: Ty::Con(n, _), .. }] if n == "Tasks")
}

/// Code after such a statement never runs, so its block fits any type.
fn always_jumps(s: &Stmt) -> bool {
    matches!(
        s,
        Stmt::Return { guard: None, .. }
            | Stmt::Fail { guard: None, .. }
            | Stmt::Continue { guard: None, .. }
            | Stmt::Break { guard: None, .. }
    )
}

/// The `return`s that a function ends with: the last expression is the result
/// anyway.
pub(super) fn last_returns<'a>(e: &'a Expr, out: &mut Vec<(&'a Span, Option<&'a Span>)>) {
    match &e.kind {
        ExprKind::Block(stmts) => match stmts.last() {
            Some(Stmt::Return { value, guard: None, span }) => out.push((span, value.as_ref().map(|v| &v.span))),
            Some(Stmt::Expr(e)) => last_returns(e, out),
            _ => {}
        },
        ExprKind::If { then, else_, .. } | ExprKind::IfLet { then, else_, .. } => {
            last_returns(then, out);

            if let Some(e) = else_ {
                last_returns(e, out);
            }
        }
        ExprKind::Match { arms, .. } => arms.iter().for_each(|a| last_returns(&a.body, out)),
        _ => {}
    }
}

pub(super) fn last_expr(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Block(stmts) => match stmts.last() {
            Some(Stmt::Expr(last)) => last_expr(last),
            _ => e,
        },
        _ => e,
    }
}

pub(super) fn last_expr_span(e: &Expr) -> Span {
    last_expr(e).span.clone()
}

/// What a call names, for each way in which `e` can end, or the end itself if it is no call.
pub(super) fn last_calls(e: &Expr, out: &mut Vec<Span>) {
    match &e.kind {
        ExprKind::Call(f, _) => out.push(f.span.clone()),
        ExprKind::Unsafe(of) => last_calls(of, out),
        ExprKind::If { then, else_: Some(other), .. } | ExprKind::IfLet { then, else_: Some(other), .. } => {
            last_calls(then, out);
            last_calls(other, out);
        }
        ExprKind::Match { arms, .. } => arms.iter().for_each(|a| last_calls(&a.body, out)),
        ExprKind::Block(stmts) => match stmts.last() {
            Some(Stmt::Expr(last)) => last_calls(last, out),
            _ => out.push(e.span.clone()),
        },
        _ => out.push(e.span.clone()),
    }
}

pub(super) fn is_int(t: &Ty) -> bool {
    matches!(t, Ty::Con(n, _) if INTS.contains(&n.as_str()))
}

/// Is this the result of an event of a `select`? The parser names those.
fn is_event_result(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Move(of) | ExprKind::Field(of, _) => is_event_result(of),
        ExprKind::Name(name) => name.starts_with(EVENT),
        _ => false,
    }
}
