//! Type variables: what they stand for so far, and making two types equal.

use super::expressions::HOW_TO_FAIL;
use super::*;
use crate::rust_crates::{trait_of_box, trait_of_dyn, trait_of_object};

impl<'a> Checker<'a> {
    pub(super) fn fresh(&mut self, kind: Kind, span: &Span) -> Ty {
        self.vars.push(VarInfo { link: None, rank: 0, kind, fixed_at: None, born_at: span.clone() });
        Ty::Var(self.vars.len() as u32 - 1)
    }

    pub(super) fn resolve(&self, t: &Ty) -> Ty {
        let mut cur = t;

        while let Ty::Var(v) = cur {
            match &self.vars[*v as usize].link {
                Some(l) => {
                    #[cfg(test)]
                    RESOLVE_HOPS.set(RESOLVE_HOPS.get() + 1);
                    cur = l;
                }
                None => return cur.clone(),
            }
        }

        cur.clone()
    }

    pub(super) fn zonk(&self, t: &Ty) -> Ty {
        match self.resolve(t) {
            Ty::Con(n, args) => Ty::Con(n, args.iter().map(|a| self.zonk(a)).collect()),
            Ty::Fn(ps, r) => Ty::Fn(
                ps.iter().map(|p| FnParam { ty: self.zonk(&p.ty), ..p.clone() }).collect(),
                Box::new(self.zonk(&r)),
            ),
            Ty::Tuple(items) => Ty::Tuple(items.iter().map(|a| self.zonk(a)).collect()),
            other => other,
        }
    }

    pub(super) fn occurs(&self, v: u32, t: &Ty) -> bool {
        match self.resolve(t) {
            Ty::Var(w) => v == w,
            Ty::Con(_, args) => args.iter().any(|a| self.occurs(v, a)),
            Ty::Fn(ps, r) => ps.iter().any(|p| self.occurs(v, &p.ty)) || self.occurs(v, &r),
            Ty::Tuple(items) => items.iter().any(|a| self.occurs(v, a)),
            Ty::Param(_) | Ty::Error => false,
        }
    }

    pub(super) fn kind_accepts(&self, kind: Kind, t: &Ty) -> bool {
        match (kind, t) {
            (Kind::Any, _) | (_, Ty::Error) => true,
            (Kind::Int, Ty::Con(n, _)) => INTS.contains(&n.as_str()),
            (Kind::Float, Ty::Con(n, _)) => FLOATS.contains(&n.as_str()),
            (Kind::Num, Ty::Con(n, _)) => INTS.contains(&n.as_str()) || FLOATS.contains(&n.as_str()),
            (Kind::Parsed, Ty::Con(n, _)) => {
                let is_derived = || self.rust_traits.is_some_and(|all| all.contains_key(&format!("{n} FromStr")));
                n.starts_with("Rust.") || self.kind_accepts(Kind::Num, t) || is_derived()
            }
            _ => false,
        }
    }

    pub(super) fn join_kinds(a: Kind, b: Kind) -> Option<Kind> {
        use Kind::*;
        Some(match (a, b) {
            (Any, k) | (k, Any) => k,
            (Parsed, k) | (k, Parsed) => k,
            (Num, k) | (k, Num) => k,
            (Int, Int) => Int,
            (Float, Float) => Float,
            _ => return None,
        })
    }

    /// What is open in a type that meets an error stays unknown.
    pub(super) fn give_up(&mut self, t: &Ty) {
        match self.resolve(t) {
            Ty::Var(x) => self.vars[x as usize].link = Some(Ty::Error),
            Ty::Con(_, items) | Ty::Tuple(items) => items.iter().for_each(|t| self.give_up(t)),
            Ty::Fn(params, ret) => {
                params.iter().for_each(|p| self.give_up(&p.ty));
                self.give_up(&ret);
            }
            _ => {}
        }
    }

    /// Unify; on failure return the two clashing types, fully resolved.
    pub(super) fn unify(&mut self, a: &Ty, b: &Ty, at: &Span) -> Result<(), (Ty, Ty)> {
        let a = self.resolve(a);
        let b = self.resolve(b);

        match (&a, &b) {
            (Ty::Var(x), Ty::Error) | (Ty::Error, Ty::Var(x)) => {
                // A value that meets an error is an error: one mistake,
                // one message.
                self.vars[*x as usize].link = Some(Ty::Error);
                Ok(())
            }
            (Ty::Error, t) | (t, Ty::Error) => {
                self.give_up(t);
                Ok(())
            }
            (Ty::Var(x), Ty::Var(y)) if x == y => Ok(()),
            (Ty::Param(a2), Ty::Param(b2)) if a2 == b2 => Ok(()),
            (Ty::Var(x), Ty::Var(y)) => {
                let (kx, ky) = (self.vars[*x as usize].kind, self.vars[*y as usize].kind);
                let Some(k) = Self::join_kinds(kx, ky) else { return Err((self.zonk(&a), self.zonk(&b))) };
                let (rx, ry) = (self.vars[*x as usize].rank, self.vars[*y as usize].rank);
                let (child, parent) = if rx > ry { (*y, *x) } else { (*x, *y) };

                if rx == ry {
                    self.vars[parent as usize].rank = self.vars[parent as usize].rank.saturating_add(1);
                }

                self.vars[parent as usize].kind = k;
                // An error shows where the second one comes from, whichever is on top.
                self.vars[parent as usize].born_at = self.vars[*y as usize].born_at.clone();

                if self.vars[parent as usize].fixed_at.is_none() {
                    self.vars[parent as usize].fixed_at = self.vars[child as usize].fixed_at.clone();
                }

                self.vars[child as usize].link = Some(Ty::Var(parent));
                Ok(())
            }
            (Ty::Var(x), t) | (t, Ty::Var(x)) => {
                let x = *x;

                if self.occurs(x, t) {
                    return Err((self.zonk(&a), self.zonk(&b)));
                }

                if !self.kind_accepts(self.vars[x as usize].kind, t) {
                    return Err((self.zonk(&a), self.zonk(&b)));
                }

                self.vars[x as usize].link = Some(t.clone());
                self.vars[x as usize].fixed_at = Some(at.clone());
                Ok(())
            }
            (Ty::Con(n, xs), Ty::Con(m, ys)) => {
                if n != m || xs.len() != ys.len() {
                    return Err((self.zonk(&a), self.zonk(&b)));
                }

                for (x, y) in xs.clone().iter().zip(ys.clone().iter()) {
                    if self.unify(x, y, at).is_err() {
                        return Err((self.zonk(&a), self.zonk(&b)));
                    }
                }

                Ok(())
            }
            (Ty::Tuple(xs), Ty::Tuple(ys)) => {
                if xs.len() != ys.len() {
                    return Err((self.zonk(&a), self.zonk(&b)));
                }

                for (x, y) in xs.clone().iter().zip(ys.clone().iter()) {
                    if self.unify(x, y, at).is_err() {
                        return Err((self.zonk(&a), self.zonk(&b)));
                    }
                }

                Ok(())
            }
            (Ty::Fn(px, rx), Ty::Fn(py, ry)) => {
                if px.len() != py.len() {
                    return Err((self.zonk(&a), self.zonk(&b)));
                }

                // Only a function that is called by its name has labels, so a
                // value can't stand where a call names one.
                for (x, y) in px.clone().iter().zip(py.clone().iter()) {
                    if x.label != y.label || self.unify(&x.ty, &y.ty, at).is_err() {
                        return Err((self.zonk(&a), self.zonk(&b)));
                    }
                }

                let (rx, ry) = (rx.clone(), ry.clone());
                self.unify(&rx, &ry, at).map_err(|_| (self.zonk(&a), self.zonk(&b)))
            }
            _ => Err((self.zonk(&a), self.zonk(&b))),
        }
    }

    /// Give a pending closure's return variable the type its body gives.
    pub(super) fn settle_closure(&mut self, v: u32) {
        if let Some((body, span, _)) = self.pending_closures.remove(&v) {
            let _ = self.unify(&Ty::Var(v), &body, &span);
        }
    }

    /// The same for two values of which neither says what the other has to be, as the sides of an
    /// `if` or a `==`. Beside a `None`, the other one surely needs a `Some`, and else either can be
    /// the wrong one.
    pub(super) fn expect_beside(&mut self, one: &Ty, other: &Ty, span: &Span) {
        let is_open = |t: &Ty| matches!(self.resolve(t), Ty::Var(v) if self.vars[v as usize].kind == Kind::Any);
        let is_none = matches!(self.resolve(one), Ty::Con(name, args) if name == "Option" && is_open(&args[0]));

        if is_none {
            self.give(one, other, span);
        } else {
            self.expect(one, other, span);
        }
    }

    /// The same as `expect` for a value that is assigned, returned or given to something that is
    /// known already. Only there nothing else than a `Some` makes an Option of it.
    pub(super) fn give(&mut self, wanted: &Ty, given: &Ty, span: &Span) {
        let is_open = matches!(self.resolve(given), Ty::Var(v) if self.vars[v as usize].kind == Kind::Any);

        if is_open && matches!(self.resolve(wanted), Ty::Con(name, _) if name == "Option") {
            self.became_options.insert(span.clone());
        }

        let errors = self.errors.len();
        self.expect(wanted, given, span);

        for fix in self.errors[errors..].iter_mut().filter_map(|e| e.fix.as_mut()) {
            if fix.edits.iter().any(|e| e.new.ends_with("Some")) {
                fix.applies = Applies::Machine;
            }
        }
    }

    /// Each item of what a loop goes over is a `found`. Where the loop gives one to an Option, that
    /// place needs the `Some`, and not what the loop goes over.
    pub(super) fn item_is(&mut self, item: &Ty, found: &Ty, span: &Span) {
        let origin = if let Ty::Var(v) = item { self.var_origin(*v) } else { None };

        if let (Some(at), Some("Some")) = (&origin, self.wrapper(item, found)) {
            if self.became_options.contains(at) {
                return self.give(item, found, at);
            }
        }

        let errors = self.errors.len();
        self.expect(item, found, span);
        let shown = self.show(found);

        for e in &mut self.errors[errors..] {
            if e.fix.as_ref().is_some_and(|fix| fix.edits.iter().any(|e| e.new.ends_with("Some"))) {
                e.label = Some(format!("each item of this is a `{shown}`"));
                e.help = Some("the loop uses the item as an Option: `Some item` makes one of it there".into());
                e.fix = None;
            }
        }
    }

    /// Unify `found` (the type of the code at `span`) with `expected`,
    /// reporting a `type-mismatch` that names the line that fixed the
    /// expected type.
    pub(super) fn expect(&mut self, expected: &Ty, found: &Ty, span: &Span) {
        let origin = match expected {
            Ty::Var(v) => self.var_origin(*v),
            _ => None,
        };

        if matches!(found, Ty::Error) {
            self.say_into(expected, span);
        }

        // A written `fun` that ends in an `ignorable val` may be used where `... -> ()` is wanted:
        // its value is dropped, as on a line of its own. Anywhere else it gives that value.
        if let Some((closure, v)) = self.droppable.get(span).cloned() {
            let gives_nothing = matches!(self.resolve(expected), Ty::Fn(_, wanted) if self.resolve(&wanted) == unit());

            if !gives_nothing {
                self.settle_closure(v);
            } else if self.pending_closures.remove(&v).is_some() {
                self.vars[v as usize].link = Some(unit());
                self.dropped_closures.insert(closure);
            }
        }

        if self.becomes_byte(expected, found, span) {
            return;
        }

        if let Err((e, f)) = self.unify(expected, found, span) {
            // `"#".repeat (part.share whole)`, where only what the method gives is wrong.
            if let (Some(call), Ty::Fn(ps, wanted), Ty::Fn(qs, given)) = (self.called_late.get(span).cloned(), &e, &f) {
                if ps.len() == qs.len() && ps.iter().zip(qs).all(|(p, q)| self.could_be(&p.ty, &q.ty)) {
                    return self.expect(wanted, given, &call.span);
                }

                // `text.replace "." "" .trim`, where the `text` turns out to be a String.
                if ps.len() == call.args.len() && ps.len() > qs.len() {
                    let argv = ps.iter().zip(call.args);
                    let argv = argv.map(|(p, a)| (a.label.clone(), p.ty.clone(), a.value.span.clone())).collect();
                    self.call(&f, argv, &call.span);
                    self.offer_method_of_result(call.f, call.args, &call.span);
                    return self.give_up(wanted);
                }
            }

            let (es, fs) = (self.show(&e), self.show(&f));

            if let Some((at, made)) = self.valueless.get(span).cloned() {
                return self.lacks_value(&e, &at, made);
            }

            if self.lacks_points(&e, &f, span) {
                return self.give_up(&e);
            }

            if let Some(to) = self.not_parsed(&e, &f) {
                self.give_up(&f);
                return self.cant_parse(&to, span);
            }

            if let Some(amount) = self.shifts.get(&(span.start, span.end)).cloned() {
                if is_int(&e) && is_int(&f) {
                    return self.wrong_amount(&es, &fs, &amount);
                }
            }

            // `tasks.spawn (serve listener app)`
            if matches!(&e, Ty::Con(n, _) if n == ASYNC) && self.becomes_future(&f) {
                let name = fs.split('<').next().unwrap_or(&fs).rsplit('.').next().unwrap_or(&fs);
                let message = format!("a `{name}` only starts with `await`, and an `async` value is needed here");
                let help = "write a function that awaits it, and call that here: `let async work … = await …`";
                self.error("type-mismatch", span, message).help = Some(help.into());
                return;
            }

            let (inside_e, inside_f) = (self.wraps(&e), self.wraps(&f));
            let has_items = self.has_items(&f);
            let wrapper = self.wrapper(&e, &f);
            // `Some (try x)` for an Option is only `x`.
            let tried = self.tries.get(span).filter(|t| wrapper.is_some() && self.could_be(&e, &t.ty));
            let tried = tried.map(|t| (t.start, t.steps));
            // `Err "why"`, where a `fail "why"` makes an `Error` of the text.
            let as_fail = self.is_err_of_text(&e, &f).then(|| self.errs.get(span).cloned());
            let missing = match &f {
                Ty::Fn(params, ret) if self.could_be(ret, &e) => params.iter().map(|p| self.show(&p.ty)).collect(),
                _ => Vec::new(),
            };
            // `make KeyspaceOptions.default`, where `make` calls what it gets.
            let is_made = matches!(&e, Ty::Fn(_, made) if self.could_be(made, &f));
            let needs_fun = match &e {
                Ty::Fn(params, _) if !matches!(&f, Ty::Fn(..)) => Some(match params.len() {
                    1 if self.resolve(&params[0].ty) == unit() => "()".to_string(),
                    n => ["a", "b", "c", "d"].iter().take(n).copied().collect::<Vec<_>>().join(" "),
                }),
                _ => None,
            };
            let variant = self.variant_with(&e, &f, span).filter(|_| wrapper.is_none());
            let as_error = self.as_error(&e, &f, span);
            let held = match &f {
                Ty::Con(n, args) if (n == "Option" || n == "Result") && self.could_be(&args[0], &e) => {
                    self.taken_out(&f).map(|(help, can_try)| (help, can_try, args[0].clone()))
                }
                // `Some &headers`, where the headers can be an `Err`.
                Ty::Con(n, args) if n == "Option" || n == "Result" => {
                    let (value, help) = match self.resolve(&args[0]) {
                        Ty::Con(of, held) if of == "Result" => {
                            let help = "what is in it may be an `Err`: take the value out of that first, with `try`";
                            (Some(held[0].clone()), help.to_string())
                        }
                        // `Some Duration.from_secs`
                        Ty::Fn(params, ret) if params.len() == 1 => {
                            let help = format!("what is in it needs an argument, a `{}`", self.show(&params[0].ty));
                            (Some(*ret), help)
                        }
                        _ => (None, String::new()),
                    };
                    let whole = value.map(|value| {
                        Ty::Con(n.clone(), [value].into_iter().chain(args[1..].iter().cloned()).collect())
                    });
                    whole.filter(|whole| self.could_be(whole, &e)).map(|whole| (help, false, whole))
                }
                _ => None,
            };
            let holds_wanted = matches!((&f, &held), (Ty::Con(_, args), Some(_)) if self.could_be(&args[0], &e));
            let wrapped = self.wrapped.get(span).filter(|_| holds_wanted).cloned();
            let wrapped = wrapped.map(|at| (at, if fs.starts_with("Result<") { "Ok" } else { "Some" }));
            let is_behind = self.leads_to(&f, &e, span);
            // `Ok body`, where the `body` leads to what is wanted.
            let leads_inside = match (&e, &f) {
                (Ty::Con(n, es), Ty::Con(m, fs)) if n == m && matches!(n.as_str(), "Option" | "Result") => {
                    let pairs: Vec<_> = es.iter().zip(fs).map(|(e, f)| (self.resolve(e), self.resolve(f))).collect();
                    let found = pairs.into_iter().find(|(e, f)| self.leads_to(f, e, span));
                    found.map(|(e, _)| self.show(&e))
                }
                _ => None,
            };
            let from = self.from_hint(&e, &f, span);
            let holds_it = self.variant_that_holds(&f, &e);
            let is_awaited_late = matches!(&f, Ty::Con(n, args) if n == ASYNC && self.could_be(&args[0], &e));
            let is_dyn = |t: &Ty| matches!(t, Ty::Con(n, _) if is_dyn(n) || trait_of_dyn(n).is_some());
            let has_dyn = |t: &Ty| matches!(t, Ty::Con(n, args) if n == "Vector" && is_dyn(&self.resolve(&args[0])));
            let is_number = |t: &Ty| self.is_number(t);
            // An `impl Display` of a crate.
            let is_shown = |n: &str| trait_of_object(n).is_some_and(|of| of == "Rust.std.fmt.Display");
            let has_text =
                |t: &Ty| is_number(t) || matches!(t, Ty::Con(n, _) if n == "bool" || n == "char" || is_shown(n));
            let (wants_text, wants_number) = (es == "String" && has_text(&f), fs == "String" && is_number(&e));
            let as_number = (is_number(&e) && is_number(&f)).then(|| self.as_number(&es, &fs, span)).flatten();
            let needs_dyn = (is_dyn(&e) && !is_dyn(&f), has_dyn(&e) && !has_dyn(&f));

            // What a number is follows from the mistake, or nothing says it. It gets no error of its
            // own.
            match &e {
                Ty::Con(_, args) if wrapper.is_some() => drop(self.unify(&args[0], &f, span)),
                _ if held.is_some() => drop(held.as_ref().map(|h| self.unify(&e, &h.2, span))),
                _ if fs == "{integer}" => self.give_up(&f),
                _ => {}
            }

            self.mistaken.extend([e.clone(), f.clone()]);

            // Both are a `dyn Count`, but what a crate gives is the value itself.
            let of_dyn = |t: &Ty| if let Ty::Con(n, _) = t { trait_of_object(n) } else { None };
            let is_owned_dyn = needs_dyn.0 && of_dyn(&e).is_some() && of_dyn(&e) == of_dyn(&f);
            let boxed = |t: &Ty| if let Ty::Con(n, _) = t { trait_of_box(n) } else { None };
            let needs_box = boxed(&e).filter(|_| boxed(&f).is_none());
            let message = match &needs_box {
                _ if is_owned_dyn => format!("expected a borrowed `{es}`, found the value itself"),
                Some(tr) if of_dyn(&f).as_ref() == Some(tr) => {
                    format!("expected a `Box` with a `{es}`, found a borrow")
                }
                _ => format!("expected `{es}`, found `{fs}`"),
            };
            let err = self.error("type-mismatch", span, message);
            err.label = Some(format!("this is a `{fs}`")).filter(|_| !is_owned_dyn);

            if has_labels(&e) && !has_labels(&f) {
                err.help = Some("a function value has no labels: call it without `~`".into());
            } else if has_labels(&f) && !has_labels(&e) {
                err.help = Some("only a call by its name has labels: pass a closure that calls it".into());
            } else if let [argument] = missing.as_slice() {
                err.help = Some(format!("it needs an argument, a `{argument}`"));
            } else if let Some(tr) = needs_box {
                err.help = Some(only_rust_boxes(&tr));
            } else if needs_dyn.0 {
                err.help = Some("make one with `dyn &…`".into());
                err.fix = Fix::inside(span, "dyn").map(|fix| match is_owned_dyn {
                    true => Fix { applies: Applies::Machine, ..fix },
                    false => fix,
                });
            } else if needs_dyn.1 && fs.starts_with("Vector<") {
                err.help = Some("make each item one with `dyn &…`, as in `[dyn &a, dyn &b]`".into());
            } else if inside_e.is_some_and(|t| t == f || fs.starts_with('{')) {
                err.help = Some(format!("make one with `{es}.from`"));
                err.fix = Fix::inside(span, &format!("{es}.from"));
            } else if inside_f.is_some_and(|t| t == e) {
                err.help = Some(format!("the `{es}` in it is `.value`"));
            } else if is_behind {
                err.help = Some(format!("it leads to a `{es}`: put `&*` before it, or write `(*x).clone` for a copy"));
            } else if let Some(wanted) = leads_inside {
                err.help = Some(format!("what is in it leads to a `{wanted}`: write `(*x).clone` for a copy of that"));
            } else if from.is_some() {
                err.help = from;
            } else if es.starts_with("Vector<") && has_items {
                err.help = Some("`.collect` makes a Vector of its items".into());
            } else if is_awaited_late {
                err.help = Some("`await` it first".into());
            } else if let Some(params) = needs_fun {
                err.help = Some(format!("a function is needed here: write `(fun {params} -> …)`"));
                err.fix = Fix::as_fun(span).filter(|_| is_made && params == "()");
            } else if let Some((start, Some(end))) = tried {
                err.help = Some("the `try` comes before the `|>`: put parentheses around all of it".into());
                err.fix = Fix::around(Applies::Maybe, start..end);
            } else if let Some((start, None)) = tried {
                err.help = Some("it is one before the `try` takes the value out: leave out the `try`".into());
                // The parentheses of `(try x)` stay.
                let word = start - "try ".len();
                let is_all = word == span.start || word == span.start + 1;
                err.fix = Fix::replace(Applies::Maybe, word..start, "").filter(|_| is_all);
            } else if let Some(at) = as_fail {
                err.help = Some(HOW_TO_FAIL.into());
                err.fix = at.and_then(|at| Fix::replace(Applies::Machine, at, "fail"));
            } else if let Some(wrapper) = wrapper {
                err.help = Some(format!("make one with `{wrapper} (…)`"));
                err.fix = Fix::inside(span, wrapper);
            } else if let Some(variant) = variant {
                err.help = Some(format!("make one with `{variant} (…)`"));
                err.fix = Fix::inside(span, &variant);
            } else if let Some((help, can_try)) = as_error {
                err.help = Some(help);
                err.fix = Fix::as_tried(span).filter(|_| can_try);
            } else if es == fs {
                let help = "each function has type parameters of its own, also with the same name: write the types \
                            of the parameters that lead here";
                err.help = Some(help.into());
            } else if wrapped.as_ref().is_some_and(|word| word.0 == *span) {
                err.help = Some(format!("a `{es}` always has a value: one that can be missing is a `{es}?`"));
            } else if let Some(word) = wrapped {
                err.help = Some(format!("the `{es}` itself is wanted here: leave out the `{}`", word.1));
                err.fix = Fix::replace(Applies::Maybe, word.0, "");
            } else if let Some((help, can_try, _)) = held {
                err.help = Some(help);
                err.fix = Fix::inside(span, "try").filter(|_| can_try);
            } else if let Some((help, fix)) = as_number {
                (err.help, err.fix) = (Some(help), fix);
            } else if wants_text {
                err.help = Some("`\"#{x}\"` makes a text of it".into());
                err.fix = Fix::as_text(span);
            } else if (es.as_str(), fs.as_str()) == ("String", "Vector<char>") {
                err.help = Some("`.join \"\"` makes a text of its characters".into());
            } else if wants_number {
                err.help = Some("`.parse` reads a number from a text, and gives a Result".into());
                err.fix = Fix::without_quotes(span);
            } else if (es.as_str(), fs.as_str()) == ("u8", "char") {
                let help = "`char.from b` makes a character of a byte `b`, and `u8.try_from c` a byte of a \
                            character `c`, as a Result";
                err.help = Some(help.into());
            } else if (es.as_str(), fs.as_str()) == ("char", "u8") {
                err.help = Some("`char.from b` makes a character of a byte `b`".into());
            } else if (es.as_str(), fs.as_str()) == ("Vector<u8>", "String") {
                err.help = Some("`.bytes` gives the bytes of a text".into());
            } else if let Some(variant) = holds_it {
                err.help = Some(format!("it can be a `.{variant}` with a `{es}` in it: take that out with a `match`"));
            }

            if let Some(o) = origin {
                if o != *span {
                    err.notes.push((o, format!("this makes it a `{es}`")));
                }
            }
        }
    }

    /// In `(a + b) / 2`, where the `a` turns out to be an `f64`, the `2` has the mistake. Says so,
    /// if written numbers alone make `wanted` a whole number.
    fn lacks_points(&mut self, wanted: &Ty, found: &Ty, span: &Span) -> bool {
        if !matches!(wanted, Ty::Var(_)) || !self.is_float(found) {
            return false;
        }

        if self.counted.iter().any(|t| self.resolve(t) == *wanted) {
            return false;
        }

        let written = self.int_lits.iter().filter(|(_, _, t)| self.resolve(t) == *wanted);
        let mut written: Vec<Span> = written.map(|l| l.0.clone()).filter(|at| at != span).collect();
        written.sort_by_key(|at| at.start);
        let Some(first) = written.first().cloned() else { return false };

        let (float, whole) = (self.show(found), self.show(wanted));
        let help = self.as_number(&float, &whole, &first).map(|(help, _)| help);
        let edits = written.iter().filter_map(Fix::with_point).flat_map(|fix| fix.edits).collect();
        let e = self.error("type-mismatch", &first, format!("expected `{float}`, found `{whole}`"));
        e.label = Some(format!("this is a `{whole}`"));
        e.help = help;
        e.fix = Some(Fix { applies: Applies::Maybe, edits });
        e.notes.push((span.clone(), format!("this makes it a `{float}`")));
        true
    }

    /// Is there a `wanted` behind this value of a crate, as a `Vec<u8>` behind a `Bytes`?
    fn leads_to(&mut self, found: &Ty, wanted: &Ty, span: &Span) -> bool {
        let target = self.rust_target(found, span);
        target.is_some_and(|t| !matches!(self.resolve(&t), Ty::Var(_)) && self.could_be(wanted, &t))
    }

    /// A block that should give an `expected` ends in a line such as a `let` or a loop.
    fn lacks_value(&mut self, expected: &Ty, at: &Span, made: Option<(String, Ty)>) {
        let wanted = match expected {
            Ty::Con(n, args) if n == "Result" => self.resolve(&args[0]),
            _ => expected.clone(),
        };
        let shown = self.show(expected);
        let made = made.filter(|(_, ty)| self.could_be(&wanted, ty));

        // This says what a number is.
        if let Some((_, ty)) = made.as_ref().filter(|_| !matches!(wanted, Ty::Var(_))) {
            let _ = self.unify(&wanted, ty, at);
        }

        // What the `if` gives is of use as soon as it has an `else`.
        self.ignored.retain(|(of, ..)| of.start < at.start || of.end > at.end);

        let is_loop = self.loop_ends.contains(&at.start);
        let e = self.error("type-mismatch", at, format!("expected `{shown}`, found `()`"));
        let is_end = at.is_empty();
        let label =
            if is_end { "the block ends here, without a value" } else { "without an `else`, this `if` has no value" };
        e.label = Some(label.into());
        let name = made.as_ref().map(|(name, _)| name.as_str()).or((wanted == unit()).then_some("Ok ()"));
        e.help = Some(match name {
            Some(name) if !name.is_empty() => {
                format!("the last line of a block is its value: write `{name}` below this one")
            }
            None if is_end && is_loop => {
                "the loop can end, and then there is no value: write the one for that below it".into()
            }
            None if is_end => "the last line of a block is its value".into(),
            _ => "write an `else` with the other value".into(),
        });
    }

    /// The type of an argument for a parameter that takes a `wanted`. A call looks inside a
    /// pointer of Rust by itself: a `State<Arc<Board>>` leads to a `Board`.
    pub(super) fn led_to(&mut self, wanted: &Ty, given: &Ty, span: &Span) -> Ty {
        if let Some((pointer, stars)) = self.behind.get(span).cloned() {
            if self.steps_to(wanted, &pointer, span).is_some_and(|(steps, _)| steps == stars) {
                self.led_anyway.insert(span.clone());
            }
        }

        let Some((steps, t)) = self.steps_to(wanted, given, span) else { return given.clone() };
        self.led.insert(span.clone(), steps);
        self.note_open(Place::Behind(steps), span, &t);
        t
    }

    /// How often `Deref` has to be followed from a type that isn't `wanted` itself.
    fn steps_to(&mut self, wanted: &Ty, from: &Ty, span: &Span) -> Option<(usize, Ty)> {
        let is_open = |t: &Ty| matches!(t, Ty::Var(_) | Ty::Error);
        let mut t = self.resolve(from);

        if !self.is_rust(&t) || is_open(&self.resolve(wanted)) || self.could_be(wanted, &t) {
            return None;
        }

        // A type can lead to itself.
        for steps in 1..=8 {
            let target = self.rust_target(&t, span)?;
            t = self.resolve(&target);

            if is_open(&t) {
                return None;
            }

            if self.could_be(wanted, &t) {
                return Some((steps, t));
            }
        }

        None
    }

    /// The amount of a shift has the type of its value.
    fn wrong_amount(&mut self, expected: &str, found: &str, amount: &Span) {
        let e = self.error("type-mismatch", amount, format!("expected `{expected}`, found `{found}`"));
        e.label = Some(format!("this is a `{found}`"));
        let rule = "both sides of a shift have the same type";

        if always_fits(found, expected) {
            e.help = Some(format!("{rule}: write `{expected}.from` before the amount"));
            e.fix = Fix::replace(Applies::Machine, amount.clone(), format!("{expected}.from "));
        } else {
            e.help = Some(format!(
                "{rule}: `{expected}.truncate_from …` cuts off a larger number, and `{expected}.try_from …` gives a Result"
            ));
        }
    }

    /// What makes an `expected` of a `found`: `Ok` or `Some`.
    pub(super) fn wrapper(&self, expected: &Ty, found: &Ty) -> Option<&'static str> {
        let Ty::Con(name, args) = self.resolve(expected) else { return None };

        let wrapper = match name.as_str() {
            "Result" => "Ok",
            "Option" => "Some",
            _ => return None,
        };

        self.could_be(&args[0], found).then_some(wrapper)
    }

    /// `.Text`, if this is the only variant of the expected enum that holds such a value.
    fn variant_with(&mut self, expected: &Ty, found: &Ty, span: &Span) -> Option<String> {
        let Ty::Con(name, args) = self.resolve(expected) else { return None };
        let info = self.enums.get(&name)?;
        let params: HashMap<String, Ty> = info.params.iter().cloned().zip(args).collect();
        let single = info.variants.iter().filter(|v| v.payload.len() == 1 && v.record.is_none());
        let single: Vec<(String, Type)> = single.map(|v| (v.name.clone(), v.payload[0].clone())).collect();
        let mut fitting = Vec::new();

        for (variant, held) in single {
            let held = self.conv_type(&held, &params, span);

            if matches!(held, Ty::Con(..) | Ty::Tuple(_)) && self.could_be(&held, found) {
                fitting.push(variant);
            }
        }

        match &fitting[..] {
            [one] => Some(format!(".{one}")),
            _ => None,
        }
    }

    /// What to write if there is another error than the one that is expected, and whether that is a
    /// `try` around all of it.
    fn as_error(&mut self, expected: &Ty, found: &Ty, span: &Span) -> Option<(String, bool)> {
        let is_error = |t: &Ty| matches!(t, Ty::Con(n, _) if n == "Error");
        let (expected, found) = (self.resolve(expected), self.resolve(found));

        if is_error(&expected) && matches!(&found, Ty::Con(n, _) if n != "Error" && n.ends_with("Error")) {
            let help = "`try` makes an `Error` of it, in a function that returns a `Result<…, Error>`. \
                        Or keep its message, with `\"#{…}\"`";
            return Some((help.into(), false));
        }

        let (Ty::Con(e, es), Ty::Con(f, fs)) = (&expected, &found) else { return None };

        if e != "Result" || f != "Result" || !self.could_be(&es[0], &fs[0]) {
            return None;
        }

        let (wanted, error) = (self.resolve(&es[1]), self.resolve(&fs[1]));
        let Ty::Con(name, _) = &error else { return None };

        if self.could_be(&wanted, &error) || name == "String" {
            return None;
        }

        let turns = is_error(&wanted) || self.takes_any_error(&wanted) || self.has_from(&wanted, &error, span);
        let ret = self.ret.last().map(|r| r.ret.clone())?;
        let is_result =
            matches!(self.resolve(&ret), Ty::Con(n, ret) if n == "Result" && self.resolve(&ret[1]) == wanted);
        let help = match is_error(&wanted) {
            true => "`try` makes an `Error` of it: `Ok (try …)`",
            false => "`try` turns its error into the right one: write `Ok (try …)`",
        };
        turns.then(|| (help.into(), is_result))
    }

    /// Does this enum have a variant `| Db DbError from` for the error?
    fn has_from(&mut self, to: &Ty, error: &Ty, span: &Span) -> bool {
        let Ty::Con(name, args) = to else { return false };
        let Some(info) = self.enums.get(name) else { return false };
        let params: HashMap<String, Ty> = info.params.iter().cloned().zip(args.iter().cloned()).collect();
        let froms: Vec<Type> =
            info.variants.iter().filter(|v| v.from).filter_map(|v| v.payload.first().cloned()).collect();
        froms.iter().any(|held| {
            let held = self.conv_type(held, &params, span);
            self.could_be(&held, error)
        })
    }

    fn is_err_of_text(&self, expected: &Ty, found: &Ty) -> bool {
        let error = |t: &Ty| match self.resolve(t) {
            Ty::Con(n, args) if n == "Result" => match self.resolve(&args[1]) {
                Ty::Con(n, _) => Some(n),
                _ => None,
            },
            _ => None,
        };
        error(expected).as_deref() == Some("Error") && error(found).as_deref() == Some("String")
    }

    /// The type in a `distinct` type.
    pub(super) fn wraps(&self, t: &Ty) -> Option<Ty> {
        let Ty::Con(name, _) = self.resolve(t) else { return None };
        let info = self.structs.get(&name).filter(|s| s.is_distinct)?;

        match info.fields[0].1 {
            Type::Path { segments, args } if args.is_empty() => Some(Ty::Con(segments.join("."), vec![])),
            _ => None,
        }
    }

    pub(super) fn var_origin(&self, v: u32) -> Option<Span> {
        let mut v = v;

        loop {
            let info = &self.vars[v as usize];

            if let Some(s) = &info.fixed_at {
                return Some(s.clone());
            }

            match &info.link {
                Some(Ty::Var(w)) => v = *w,
                _ => return None,
            }
        }
    }

    /// What makes one type of number of another.
    fn as_number(&self, to: &str, from: &str, span: &Span) -> Option<(String, Option<Fix>)> {
        let is_int = |t: &str| INTS.contains(&t);
        let converted = || {
            let word = format!("{to}.from");
            Some((format!("write `{word} x`"), Fix::inside(span, &word)))
        };

        match from {
            "{integer}" if FLOATS.contains(&to) || to == "{float}" => {
                Some(("a float has a point, as in `2.0`".into(), Fix::with_point(span)))
            }
            _ if is_int(from) && is_int(to) && !always_fits(from, to) => {
                let what = format!("`{to}.try_from x` gives a Result, as not every `{from}` fits");
                Some((format!("{what}, and `{to}.truncate_from x` keeps what fits"), None))
            }
            _ if is_int(from) && (is_int(to) || FLOATS.contains(&to)) => converted(),
            "f32" if to == "f64" => converted(),
            "f64" if to == "f32" => Some(("`f32.from x` rounds it".into(), Fix::inside(span, "f32.from"))),
            "f32" | "f64" | "{float}" if is_int(to) => {
                Some((format!("`{to}.truncate_from x` drops what is after the point"), None))
            }
            _ => None,
        }
    }

    pub(super) fn is_number(&self, t: &Ty) -> bool {
        self.is_float(t)
            || match self.resolve(t) {
                Ty::Var(v) => self.vars[v as usize].kind != Kind::Any,
                Ty::Con(n, _) => INTS.contains(&n.as_str()),
                _ => false,
            }
    }

    pub(super) fn is_float(&self, t: &Ty) -> bool {
        match self.resolve(t) {
            Ty::Var(v) => self.vars[v as usize].kind == Kind::Float,
            Ty::Con(n, _) => FLOATS.contains(&n.as_str()),
            _ => false,
        }
    }

    /// What a `parse` would have to make here and can't.
    fn not_parsed(&self, wanted: &Ty, found: &Ty) -> Option<Ty> {
        match (self.resolve(wanted), self.resolve(found)) {
            (t @ Ty::Con(..), Ty::Var(v)) => {
                let kind = self.vars[v as usize].kind;
                (kind == Kind::Parsed && !self.kind_accepts(kind, &t)).then_some(t)
            }
            (Ty::Con(_, a), Ty::Con(_, b)) if a.len() == b.len() => {
                a.iter().zip(&b).find_map(|(a, b)| self.not_parsed(a, b))
            }
            _ => None,
        }
    }
    fn cant_parse(&mut self, to: &Ty, span: &Span) {
        let has_own = matches!(self.resolve(to), Ty::Con(n, _) if self.has_method(&n, "from_str"));
        let to = self.show(to);
        let e = self.error("missing-impl", span, format!("a text can't be parsed into a `{to}`"));
        e.help = Some(match has_own {
            true => format!("`parse` makes numbers and types of Rust: call `{to}.from_str` with the text"),
            false => format!(
                "`parse` makes numbers: write a function for this, as in `let read (text: &String) : {to}? = …`"
            ),
        });
    }

    /// Whether `t` is of that kind; if not, it has told so.
    pub(super) fn require_kind(&mut self, t: &Ty, kind: Kind, span: &Span, what: &str) -> bool {
        let fits = match self.resolve(t) {
            Ty::Var(v) => match Self::join_kinds(self.vars[v as usize].kind, kind) {
                Some(k) => {
                    self.vars[v as usize].kind = k;
                    true
                }
                None => false,
            },
            r => self.kind_accepts(kind, &r),
        };

        if !fits {
            let s = self.show(t);
            let help = self.uncalled(t).or_else(|| match self.resolve(t) {
                Ty::Con(n, args) => match self.taken_out(t) {
                    Some((help, _)) => self.is_number(&args[0]).then_some(help),
                    None => self.method_for(what, &n),
                },
                _ => None,
            });
            self.error("type-mismatch", span, format!("{what} needs {}, found `{s}`", kind_name(kind))).help = help;
        }

        fits
    }

    /// What to write for `-a` with a value of a struct or an enum of the program.
    pub(super) fn negated(&self, of: &Ty) -> Option<String> {
        let Ty::Con(name, _) = self.resolve(of) else { return None };
        let usual = self.method_for("-", &name)?;
        let known = self.methods.get(&name).into_iter().flatten().map(|(name, _)| name.as_str());
        let known = known.into_iter().find(|name| matches!(*name, "neg" | "negate" | "negated" | "negative"));

        Some(match known {
            Some(name) => format!("call its method: `a.{name}`"),
            None if usual.starts_with("call") => format!("only numbers have a `-` before them: {usual}"),
            None => "only numbers have a `-` before them: write a method, and call it with `a.negated`".into(),
        })
    }

    /// What to write for `a + b` with two values of a struct or an enum of the program.
    fn method_for(&self, what: &str, of: &str) -> Option<String> {
        let names: &[&str] = match what.trim_matches('`').trim_end_matches('=') {
            "+" => &["add", "plus"],
            "-" => &["sub", "minus", "subtract"],
            "*" => &["mul", "times", "multiply"],
            "/" => &["div", "divide", "divided_by"],
            "%" => &["rem", "modulo"],
            _ => return None,
        };
        let at = self.structs.get(of).map(|s| s.at).or_else(|| self.enums.get(of).map(|e| e.at))?;

        if of.starts_with("Rust.") || self.is_library(&(at..at)) {
            return None;
        }

        let known = self.methods.get(of).into_iter().flatten().map(|(name, _)| name.as_str());
        let known = known.into_iter().find(|name| names.contains(name));

        Some(match known {
            Some(name) => format!("call its method: `a.{name} b`"),
            None => format!("only numbers have operators: write a method, and call it with `a.{} b`", names[0]),
        })
    }

    pub fn show(&self, t: &Ty) -> String {
        match self.resolve(t) {
            Ty::Var(v) => match self.vars[v as usize].kind {
                Kind::Int => "{integer}".into(),
                Kind::Float => "{float}".into(),
                Kind::Num | Kind::Parsed => "{number}".into(),
                Kind::Any => "_".into(),
            },
            Ty::Con(n, args) if n == "Option" && args.len() == 1 => match self.resolve(&args[0]) {
                Ty::Fn(..) => format!("({})?", self.show(&args[0])),
                Ty::Con(name, _) if name == ASYNC => format!("({})?", self.show(&args[0])),
                _ => format!("{}?", self.show(&args[0])),
            },
            Ty::Con(n, args) if n == ASYNC => format!("async {}", self.show(&args[0])),
            Ty::Con(n, args) if n == LAZY && args.len() == 1 => format!("Lazy<{}>", self.show(&args[0])),
            Ty::Con(n, args) if n == "MutPtr" || n == "ConstPtr" => {
                let kind = if n == "MutPtr" { "mut" } else { "const" };
                format!("*{kind} {}", crate::print::behind_borrow(self.show(&args[0])))
            }
            Ty::Con(n, args) if args.is_empty() => written_name(&n).to_string(),
            Ty::Con(n, args) => {
                format!("{}<{}>", written_name(&n), args.iter().map(|a| self.show(a)).collect::<Vec<_>>().join(", "))
            }
            Ty::Tuple(items) if items.is_empty() => "()".into(),
            Ty::Tuple(items) => format!("({})", items.iter().map(|a| self.show(a)).collect::<Vec<_>>().join(", ")),
            Ty::Fn(ps, r) => {
                let mut parts: Vec<String> = ps
                    .iter()
                    .map(|p| {
                        let s = match self.resolve(&p.ty) {
                            Ty::Fn(..) => format!("({})", self.show(&p.ty)),
                            _ => self.show(&p.ty),
                        };

                        match &p.label {
                            Some(l) => format!("~{l}:{s}"),
                            None => s,
                        }
                    })
                    .collect();
                if parts.is_empty() {
                    parts.push("()".into());
                }

                parts.push(match self.resolve(&r) {
                    Ty::Fn(..) => format!("({})", self.show(&r)),
                    _ => self.show(&r),
                });
                parts.join(" -> ")
            }
            Ty::Param(p) => self.params[p as usize].name.clone(),
            Ty::Error => "_".into(),
        }
    }

    pub(super) fn instantiate(&mut self, s: &Scheme, span: &Span) -> Ty {
        if s.vars.is_empty() && s.params.is_empty() {
            return self.with_families(s.ty.clone(), span);
        }

        let mut map = HashMap::new();

        for v in &s.vars {
            let kind = self.vars[*v as usize].kind;
            map.insert(*v, self.fresh(kind, span));
        }

        for (ty, tr) in &s.asks {
            let ty = self.subst_vars(ty, &map);
            self.deferred.push(Deferred::Impl { ty, tr: tr.clone(), span: span.clone(), param: None });
        }

        for c in &s.converts {
            let from = self.subst_vars(&c.from, &map);
            self.conversions.push(Conversion { span: span.clone(), from, is_inside: true, ..c.clone() });
        }

        let mut pmap = HashMap::new();

        for p in &s.params {
            let t = self.fresh(Kind::Any, span);

            for b in self.params[*p as usize].bounds.clone() {
                self.deferred.push(Deferred::Impl { ty: t.clone(), tr: b, span: span.clone(), param: Some(*p) });
            }

            pmap.insert(*p, t);
        }

        for p in &s.params {
            for (name, item) in self.params[*p as usize].items.clone() {
                if name == SAME || name.starts_with(LIKE) {
                    // The `Item` of an `F: Future<Output = Option<(Item, T)>>` can be only there.
                    let mut only_here = Vec::new();
                    self.free_params(&item, &mut only_here);
                    only_here.retain(|q| !pmap.contains_key(q));
                    only_here.into_iter().for_each(|q| drop(pmap.insert(q, self.fresh(Kind::Any, span))));
                }

                let result = match item {
                    // `T.Item`, which the function's type doesn't mention.
                    Ty::Param(q) if self.params[q as usize].of.is_some() && !pmap.contains_key(&q) => continue,
                    item => self.subst_params(&item, &pmap),
                };
                let result = self.with_families(result, span);

                if let (SAME, Ty::Tuple(both)) = (name.as_str(), &result) {
                    self.expect(&both[0], &both[1], span);
                    continue;
                }

                if name == STATE {
                    self.states.push((pmap[p].clone(), result));
                    continue;
                }

                self.deferred.push(Deferred::Item { of: pmap[p].clone(), name, result, span: span.clone() });
            }
        }

        let t = self.subst_vars(&s.ty, &map);
        let t = self.subst_params(&t, &pmap);

        if self.uses_crates {
            let params = s.params.iter().map(|p| (Some(*p), pmap[p].clone()));
            let all: Vec<_> = s.vars.iter().map(|v| (None, map[v].clone())).chain(params).collect();
            self.note_params(all, &t, span);
        }

        self.with_families(t, span)
    }

    /// See `Typed::open_params`.
    fn note_params(&mut self, all: Vec<(Option<u32>, Ty)>, called: &Ty, at: &Span) {
        let mut given = Vec::new();

        if let Ty::Fn(ps, _) = called {
            ps.iter().for_each(|p| self.free_vars(&p.ty, &mut given));
        }

        for (param, ty) in all {
            let is_made = !matches!(ty, Ty::Var(v) if given.contains(&v));
            self.params_of_calls.push(OpenParam { at: at.clone(), param, is_made, ty });
        }
    }

    pub(super) fn subst_params(&self, t: &Ty, map: &HashMap<u32, Ty>) -> Ty {
        match self.resolve(t) {
            Ty::Param(p) => map.get(&p).cloned().unwrap_or(Ty::Param(p)),
            Ty::Con(n, args) => Ty::Con(n, args.iter().map(|a| self.subst_params(a, map)).collect()),
            Ty::Fn(ps, r) => Ty::Fn(
                ps.iter().map(|p| FnParam { ty: self.subst_params(&p.ty, map), ..p.clone() }).collect(),
                Box::new(self.subst_params(&r, map)),
            ),
            Ty::Tuple(items) => Ty::Tuple(items.iter().map(|a| self.subst_params(a, map)).collect()),
            other => other,
        }
    }

    pub(super) fn free_params(&self, t: &Ty, out: &mut Vec<u32>) {
        match self.resolve(t) {
            Ty::Param(p) => {
                if !out.contains(&p) {
                    out.push(p)
                }
            }
            Ty::Con(_, args) => args.iter().for_each(|a| self.free_params(a, out)),
            Ty::Fn(ps, r) => {
                ps.iter().for_each(|p| self.free_params(&p.ty, out));
                self.free_params(&r, out);
            }
            Ty::Tuple(items) => items.iter().for_each(|a| self.free_params(a, out)),
            _ => {}
        }
    }

    pub(super) fn new_param(&mut self, name: &str, bounds: Vec<String>) -> Ty {
        self.params.push(ParamInfo { name: name.to_string(), bounds, items: Vec::new(), of: None });
        Ty::Param(self.params.len() as u32 - 1)
    }

    /// `<T: Container<Item = u32>, U>`: a parameter for each name.
    pub(super) fn new_params(&mut self, bounds: &[Bound], names: &mut HashMap<String, Ty>, span: &Span) {
        for b in bounds {
            for (name, place) in b.traits.iter().zip(&b.places) {
                // `link` has looked for the trait of a Rust crate.
                if !name.starts_with("Rust.") {
                    self.is_known_trait(name, place, true);
                }
            }

            let p = self.new_param(&b.param, b.traits.clone());
            names.insert(b.param.clone(), p);
        }

        for b in bounds {
            let Ty::Param(p) = names[&b.param] else { continue };

            for (name, ty) in &b.items {
                let ty = self.conv_type(ty, names, span);
                let is_there = name.starts_with(ASKED) || self.trait_item(&b.traits, name).is_some();

                if !is_there {
                    self.no_item(&Ty::Param(p), name, span);
                }

                self.params[p as usize].items.push((name.clone(), ty));
            }
        }
    }

    /// The `type Item` line of one of these traits.
    fn trait_item(&self, traits: &[String], name: &str) -> Option<&'a TypeItem> {
        let traits = self.with_supers(traits);
        let mut items = traits.iter().filter_map(|t| self.traits.get(t)).flat_map(|t| &t.types);
        items.find(|i| i.name == name).copied()
    }

    /// `T.Item`, with `t` as `T`.
    pub(super) fn item_of(&mut self, t: &Ty, name: &str, span: &Span) -> Ty {
        let t = self.resolve(t);

        match &t {
            Ty::Error => return Ty::Error,
            Ty::Var(_) => {
                let result = self.fresh(Kind::Any, span);
                self.deferred.push(Deferred::Item {
                    of: t,
                    name: name.into(),
                    result: result.clone(),
                    span: span.clone(),
                });
                return result;
            }
            Ty::Param(p) => {
                let info = &self.params[*p as usize];

                if let Some((_, item)) = info.items.iter().find(|i| i.0 == name) {
                    return item.clone();
                }

                let full = format!("{}.{name}", info.name);

                if let Some(item) = self.trait_item(&info.bounds, name) {
                    let made = self.new_param(&full, item.bounds.clone());
                    self.params.last_mut().expect("made just now").of = Some((*p, name.into()));
                    self.params[*p as usize].items.push((name.into(), made.clone()));
                    return made;
                }
            }
            Ty::Con(n, args) => {
                let of = self.impls.get(n).cloned().unwrap_or_default();

                if let Some((imp, ty)) = self.items.get(&(n.clone(), name.to_string())).copied() {
                    let names = impl_args(imp).zip(args.iter().cloned()).collect();
                    self.self_ty.push(t.clone());
                    let item = self.conv_type(ty, &names, span);
                    self.self_ty.pop();
                    return item;
                }

                // `check_items` says that it is missing.
                if self.trait_item(&of, name).is_some() {
                    return Ty::Error;
                }
            }
            _ => {}
        }

        self.no_item(&t, name, span);
        Ty::Error
    }

    fn no_item(&mut self, t: &Ty, name: &str, span: &Span) {
        let message = format!("`{}` has no type `{name}`", self.show(t));

        // It may be missing because the trait is.
        if self.errors.iter().any(|e| e.message == message || e.span == *span && e.code == "missing-impl") {
            return;
        }

        let owners = self.traits.iter().filter(|t| t.1.types.iter().any(|i| i.name == name));
        let owner = owners.map(|t| t.0.clone()).min_by_key(|t| (STD_TRAITS.contains(&t.as_str()), t.clone()));
        let help = owner.map(|tr| match t {
            Ty::Param(_) => format!("the trait `{tr}` has one: `{}: {tr}`", self.show(t)),
            _ => format!("write `type {name} = …` in `impl {tr} for {}`", self.show(t)),
        });
        self.error("unknown-type", span, message).help = help;
    }

    pub(super) fn subst_vars(&self, t: &Ty, map: &HashMap<u32, Ty>) -> Ty {
        match self.resolve(t) {
            Ty::Var(v) => map.get(&v).cloned().unwrap_or(Ty::Var(v)),
            Ty::Con(n, args) => Ty::Con(n, args.iter().map(|a| self.subst_vars(a, map)).collect()),
            Ty::Fn(ps, r) => Ty::Fn(
                ps.iter().map(|p| FnParam { ty: self.subst_vars(&p.ty, map), ..p.clone() }).collect(),
                Box::new(self.subst_vars(&r, map)),
            ),
            Ty::Tuple(items) => Ty::Tuple(items.iter().map(|a| self.subst_vars(a, map)).collect()),
            other => other,
        }
    }

    pub(super) fn free_vars(&self, t: &Ty, out: &mut Vec<u32>) {
        match self.resolve(t) {
            Ty::Var(v) => {
                if !out.contains(&v) {
                    out.push(v)
                }
            }
            Ty::Con(_, args) => args.iter().for_each(|a| self.free_vars(a, out)),
            Ty::Fn(ps, r) => {
                ps.iter().for_each(|p| self.free_vars(&p.ty, out));
                self.free_vars(&r, out);
            }
            Ty::Tuple(items) => items.iter().for_each(|a| self.free_vars(a, out)),
            Ty::Param(_) | Ty::Error => {}
        }
    }

    /// Generalise what the body left open: plain type variables
    /// become type parameters. Number types and values still waiting on a
    /// method call stay open, for the module's call sites to fix.
    pub(super) fn generalize(&mut self, t: &Ty) -> Scheme {
        let mut open = Vec::new();
        self.free_vars(t, &mut open);
        for v in open {
            if self.pending_closures.contains_key(&v) {
                self.settle_closure(v);
            }
        }

        let mut fv = Vec::new();
        self.free_vars(t, &mut fv);
        let mut params = Vec::new();
        self.free_params(t, &mut params);

        // `deferred` can have questions of the whole program.
        if fv.is_empty() {
            return Scheme { params, ..Scheme::mono(t.clone()) };
        }

        let mut locked = Vec::new();

        for d in &self.deferred {
            match d {
                Deferred::Member { recv, result, .. } => {
                    self.free_vars(recv, &mut locked);
                    self.free_vars(result, &mut locked);
                }
                Deferred::Index { base, idx, result, .. } => {
                    self.free_vars(base, &mut locked);
                    self.free_vars(idx, &mut locked);
                    self.free_vars(result, &mut locked);
                }
                Deferred::Iter { coll, elem, .. } | Deferred::Items { given: coll, elem, .. } => {
                    self.free_vars(coll, &mut locked);
                    self.free_vars(elem, &mut locked);
                }
                Deferred::Dyn { value, result, .. } => {
                    self.free_vars(value, &mut locked);
                    self.free_vars(result, &mut locked);
                }
                Deferred::Family { args, is, .. } => {
                    args.iter().for_each(|t| self.free_vars(t, &mut locked));
                    self.free_vars(is, &mut locked);
                }
                // A function without annotations stays open to every type.
                Deferred::Impl { tr: name, .. } | Deferred::Item { name, .. } if name.starts_with(ASKED) => {}
                Deferred::Item { of, result, .. } => {
                    self.free_vars(of, &mut locked);
                    self.free_vars(result, &mut locked);
                }
                Deferred::Convert { from, to, .. } | Deferred::Within { of: from, result: to, .. } => {
                    self.free_vars(from, &mut locked);
                    self.free_vars(to, &mut locked);
                }
                Deferred::Spawn { child: a, error: b, .. } | Deferred::Scope { result: a, error: b, .. } => {
                    self.free_vars(a, &mut locked);
                    self.free_vars(b, &mut locked);
                }
                Deferred::Impl { ty, .. } | Deferred::Logic { sides: ty, .. } => self.free_vars(ty, &mut locked),
                Deferred::Variant { ty, payload, .. } => {
                    self.free_vars(ty, &mut locked);
                    payload.iter().for_each(|t| self.free_vars(t, &mut locked));
                }
                Deferred::RecordVariant { ty, fields, .. } => {
                    self.free_vars(ty, &mut locked);
                    fields.iter().for_each(|(_, t, _)| self.free_vars(t, &mut locked));
                }
            }
        }

        let vars: Vec<u32> =
            fv.into_iter().filter(|v| self.vars[*v as usize].kind == Kind::Any && !locked.contains(v)).collect();
        let asks = self.deferred.iter().filter_map(|d| match d {
            Deferred::Impl { ty, tr, .. } if tr.starts_with(ASKED) => {
                let mut open = Vec::new();
                self.free_vars(ty, &mut open);
                (!open.is_empty() && open.iter().all(|v| vars.contains(v))).then(|| (ty.clone(), tr.clone()))
            }
            _ => None,
        });
        let asks = asks.collect();
        let is_left = |c: &&Conversion| matches!(self.resolve(&c.from), Ty::Var(v) if vars.contains(&v));
        let converts = self.conversions.iter().filter(is_left).cloned().collect();
        self.left_to_calls.extend(&vars);
        Scheme { vars, params, asks, converts, ty: t.clone() }
    }
}

/// The names an `impl` gives the arguments of its type: `T` in
/// `impl Container for Stack<T>`.
pub(crate) fn impl_args(imp: &ImplDef) -> impl Iterator<Item = String> + '_ {
    let args: &[Type] = if let Type::Path { args, .. } = &imp.ty { args } else { &[] };
    args.iter().map(|a| crate::ast::type_last_name(a).unwrap_or_default())
}

/// Is this a function type that names a label?
fn has_labels(t: &Ty) -> bool {
    matches!(t, Ty::Fn(params, _) if params.iter().any(|p| p.label.is_some()))
}

/// What to do where a `Box` with this trait of a crate is needed.
pub(super) fn only_rust_boxes(tr: &str) -> String {
    let tr = crate::link::short_name(tr);
    format!(
        "only Rust puts a value in a `Box<dyn {tr}>`: give it to a function of a crate, such as \
         `pub fn boxed(x: impl {tr} + 'static) -> Box<dyn {tr}>`"
    )
}

// For each thread, because other tests run at the same time.
#[cfg(test)]
thread_local! {
    static RESOLVE_HOPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::RESOLVE_HOPS;

    fn long_list_program(n: usize) -> String {
        let items: Vec<String> = (0..n).map(|i| i.to_string()).collect();
        format!("let main () =\n  let xs: Vector<i64> = [{}]\n  print xs.len\n", items.join(", "))
    }

    fn hops_for(n: usize) -> usize {
        let source = long_list_program(n);
        RESOLVE_HOPS.set(0);
        crate::build::to_rust("main.nz", &source).unwrap_or_else(|_| panic!("long list should check"));
        RESOLVE_HOPS.get()
    }

    #[test]
    fn unification_chains_stay_shallow() {
        let small = hops_for(200);
        let large = hops_for(400);
        assert!(small > 0, "the work isn't counted on this thread");
        assert!(
            large <= small * 3,
            "type variable resolution grew faster than linear: N=200 took {small} hops, N=400 took {large} hops"
        );
    }
}
