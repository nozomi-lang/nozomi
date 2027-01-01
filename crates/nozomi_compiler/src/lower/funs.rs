//! `f &mut n` for a `fun` whose parameter has no type. The calls are lowered after the `fun`, so
//! the next round makes it a `&mut`. In the same way, `orders.filter is_big` makes it a `&`.

use super::*;

/// A parameter of the `fun` at this place in the program.
type FunParam = (*const ast::Expr, usize);

#[derive(Default)]
pub(super) struct Funs {
    /// What each `let f = …` stands for, by the place of the name.
    named: HashMap<usize, *const ast::Expr>,
    params: HashMap<usize, FunParam>,
    changed: HashSet<FunParam>,
    given_mut: HashSet<FunParam>,
    given_value: HashSet<FunParam>,
    lent: HashSet<FunParam>,
    written: HashSet<FunParam>,
}

impl Funs {
    fn is_mut(&self, p: &FunParam) -> bool {
        self.changed.contains(p) && self.given_mut.contains(p) && !self.given_value.contains(p)
    }

    fn is_lent(&self, p: &FunParam) -> bool {
        self.lent.contains(p) && !self.written.contains(p)
    }
}

/// Is it the `mut x` of a parameter?
pub(super) fn is_mut_name(p: &ast::Pat) -> bool {
    matches!(p.kind, PatKind::Bind { mutable: true, .. })
}

impl<'a> Lowerer<'a> {
    fn note_fun(&mut self, p: FunParam, to: impl FnOnce(&mut Funs) -> &mut HashSet<FunParam>) {
        let before = (self.funs.is_mut(&p), self.funs.is_lent(&p));
        to(&mut self.funs).insert(p);
        self.changed |= before != (self.funs.is_mut(&p), self.funs.is_lent(&p));
    }

    /// `let f = fun x -> …`, `let f = add`, `let f = String.len` or `let g = f`.
    pub(super) fn name_fun(&mut self, pat: &ast::Pat, value: E<'a>, has_type: bool) {
        let value = if let ExprKind::Move(value) = &value.kind { value } else { value };

        let fun = match &value.kind {
            ExprKind::Closure { .. } => Some(value as *const _),
            ExprKind::Name(n) => match self.lookup(n) {
                Some(Entry::Var(core)) => self.fun_of(&core),
                Some(Entry::Fn(local)) => Some(self.named_function(value, local.def)),
                Some(Entry::Const(_)) => Some(value as *const _),
                None => Some(match self.t.free_fns.get(n).copied() {
                    Some(def) => self.named_function(value, def),
                    None => value,
                }),
            },
            // `let len = String.len`: the library doesn't say that it only borrows.
            ExprKind::Field(..) if !has_type && self.written_params(value).is_empty() => Some(value as *const _),
            _ => None,
        };

        if let Some(fun) = fun {
            self.funs.named.insert(pat.span.start, fun);
        }

        // A written type stays what it is.
        if let (ExprKind::Closure { params, types, .. }, Some(fun)) = (&value.kind, fun) {
            let written = (0..params.len()).filter(|&i| has_type || types[i].is_some()).map(|i| (fun, i));
            self.funs.written.extend(written.clone());
            self.funs.given_value.extend(written);
        }
    }

    /// One that changes its argument can't be a value, so a `&mut` doesn't make it one.
    fn named_function(&mut self, value: E<'a>, def: &FnDef) -> *const ast::Expr {
        for (i, _) in def.params.iter().enumerate().filter(|(_, p)| is_mut_name(&p.pat)) {
            self.funs.changed.insert((value, i));
            self.funs.given_value.insert((value, i));
        }

        value
    }

    fn fun_of(&self, core: &str) -> Option<*const ast::Expr> {
        self.funs.named.get(self.bound.get(core)?).copied()
    }

    /// The parameters of the `fun` that is lowered next.
    pub(super) fn note_fun_params(&mut self, fun: E<'a>) {
        let ExprKind::Closure { params, .. } = &fun.kind else { return };

        for (i, p) in params.iter().enumerate() {
            self.funs.params.insert(p.span.start, (fun, i));

            if is_mut_name(p) {
                self.note_fun((fun, i), |funs| &mut funs.changed);
            }
        }
    }

    /// Something changes the variable `core`.
    pub(super) fn note_changed_param(&mut self, core: &str) {
        if let Some(p) = self.bound.get(core).and_then(|at| self.funs.params.get(at)).copied() {
            self.note_fun(p, |funs| &mut funs.changed);
        }
    }

    /// The types of its parameters, with what its calls give.
    pub(super) fn given_to_fun(&mut self, fun: E<'a>, types: &mut [Ty]) {
        let params = match &fun.kind {
            ExprKind::Closure { params, .. } => params.as_slice(),
            ExprKind::Field(..) => &[],
            _ => return,
        };

        for (i, t) in types.iter_mut().enumerate() {
            if self.funs.is_mut(&(fun, i)) {
                *t = Ty::RefMut(bx(t.strip().clone()));
            } else if self.funs.is_lent(&(fun, i)) && !matches!(t, Ty::Ref(_) | Ty::RefMut(_)) && !self.is_copy(t) {
                *t = t.clone().by_ref();
            } else {
                continue;
            }

            params.get(i).into_iter().for_each(|p| self.note_borrows(p, t));
        }
    }

    /// `orders.filter is_big` lends each order to it.
    pub(super) fn note_lent(&mut self, f: &Expr, params: &[Ty]) {
        let Kind::Local(core) = &f.kind else { return };
        let Some(fun) = self.fun_of(core) else { return };

        for (i, _) in params.iter().enumerate().filter(|(_, t)| matches!(t, Ty::Ref(_))) {
            self.note_fun((fun, i), |funs| &mut funs.lent);
        }
    }

    fn is_lent_name(&self, name: &str) -> bool {
        matches!(self.lookup(name), Some(Entry::Var(core)) if matches!(self.cx.vars[&core].ty, Ty::RefMut(_)))
    }

    /// `&order`, or a name for one.
    fn is_borrow(&self, a: &Arg<'a>) -> bool {
        match a {
            Arg::Ast(e) => match &e.kind {
                ExprKind::Ref { mutable, .. } => !mutable,
                ExprKind::Name(name) => {
                    matches!(self.lookup(name), Some(Entry::Var(core)) if matches!(self.cx.vars[&core].ty, Ty::Ref(_)))
                }
                _ => false,
            },
            Arg::Core(x) => matches!(x.ty, Ty::Ref(_)),
        }
    }

    /// A `&mut` for a function value that takes a copy is an error, if that copy can change.
    pub(super) fn check_given_mut(&mut self, f: &Expr, args: &Args<'a>, params: &[Ty]) {
        let fun = match &deref_all(f.clone()).kind {
            Kind::Local(core) => self.fun_of(core),
            _ => None,
        };

        for (i, ((_, a), t)) in args.iter().zip(params).enumerate() {
            if matches!(t, Ty::RefMut(_)) {
                continue;
            }

            let is_mut = match a {
                Arg::Ast(e) => matches!(e.kind, ExprKind::Ref { mutable: true, .. }),
                Arg::Core(x) => matches!(x.ty, Ty::RefMut(_)),
            };

            // `f r`, where `r` is a `&mut` already.
            let is_lent = matches!(a, Arg::Ast(e) if matches!(&e.kind, ExprKind::Name(n) if self.is_lent_name(n)));

            if let Some(fun) = fun.filter(|_| self.is_borrow(a)) {
                self.note_fun((fun, i), |funs| &mut funs.lent);
            }

            if let (Some(fun), false) = (fun, is_lent) {
                self.note_fun((fun, i), |funs| if is_mut { &mut funs.given_mut } else { &mut funs.given_value });
            }

            let only_reads = fun.is_some_and(|fun| !self.funs.changed.contains(&(fun, i)));

            if !is_mut || only_reads || !self.is_copy(t) {
                continue;
            }

            let span = match a {
                Arg::Ast(e) => &e.span,
                Arg::Core(x) => &x.span,
            };
            let e = self.error("changed-copy", span, "this function gets a copy, so what is there wouldn't change");
            e.help = Some(format!("write the type where the function is made, as in `fun (x: &mut {t}) -> …`"));
        }
    }
}
