//! What a variable that starts empty holds. `let mut errors = []` doesn't say whether
//! these are values or borrows of them: what the program puts there does.

use super::*;

/// The place of its `let`, and its type without the borrows that it gets.
type Started = (usize, Ty);

#[derive(Default)]
pub(super) struct Empty {
    /// Where the variables are that start empty, with their type arguments that are
    /// written: `Map<_, u32>` leaves one open.
    lets: HashMap<usize, Vec<usize>>,
    /// Their types in the function that is being lowered. For `Held<&String>`, the items of
    /// its `Vector<V>` are borrows from the start.
    types: HashMap<usize, Ty>,
    /// The types that have borrows in them.
    lends: HashMap<Started, Ty>,
    /// The ones that need values, and where that shows.
    owns: HashMap<Started, Span>,
    /// Names for a value that started in another variable, with the place of that one.
    same: HashMap<String, usize>,
    /// The `[]` of a `let (mut all, n) = ([], 1u8)` that gets borrows later, with its type.
    parts: HashMap<usize, Ty>,
}

impl Empty {
    pub(super) fn start_function(&mut self) {
        self.types.clear();
        self.same.clear();
        self.parts.clear();
    }
    /// A function that is lowered again gives its names again.
    pub(super) fn forget(&mut self, name: &str) {
        self.same.remove(name);
    }
}

impl<'a> Lowerer<'a> {
    /// The type of a variable with nothing in it yet, if it gets borrows later.
    pub(super) fn starts_with(&mut self, pat: &APat, written: Option<&Type>, value: E<'a>) -> Option<Ty> {
        let PatKind::Bind { .. } = &pat.kind else { return None };
        let is_open = |t: &Type| matches!(t, Type::Infer);

        let known: Vec<usize> = match written {
            None => Vec::new(),
            Some(Type::Path { args, .. }) => (0..args.len()).filter(|&i| !is_open(&args[i])).collect(),
            Some(Type::Option(t) | Type::Array { elem: t, .. }) if is_open(t) => Vec::new(),
            Some(_) => return None,
        };

        if !is_empty(value) {
            return None;
        }

        self.empty.lets.insert(pat.span.start, known);
        let ty = self.type_of(value);
        self.empty.types.insert(pat.span.start, ty.clone());
        self.empty.lends.get(&(pat.span.start, ty)).cloned()
    }

    /// The same for each part of `let (mut all, mut rest) = ([], [])`.
    pub(super) fn parts_start_with(&mut self, pat: &APat, value: E<'a>) {
        let (PatKind::Tuple(pats), ExprKind::Tuple(values)) = (&pat.kind, &value.kind) else { return };

        for (pat, value) in pats.iter().zip(values) {
            match self.starts_with(pat, None, value) {
                Some(ty) => _ = self.empty.parts.insert(value.span.start, ty),
                None => self.parts_start_with(pat, value),
            }
        }
    }
    pub(super) fn part_starts_with(&self, value: E<'a>) -> Option<Ty> {
        self.empty.parts.get(&value.span.start).filter(|_| is_empty(value)).cloned()
    }

    /// The same for `words.fold Map.new fun counts word -> …`, where `counts` starts empty.
    pub(super) fn fold_starts_with(&mut self, start: E<'a>, f: &Arg<'a>, wanted: Ty) -> Ty {
        if let Arg::Ast(ast::Expr { kind: ExprKind::Closure { params, .. }, .. }) = f {
            if let Some(ty) = params.first().and_then(|name| self.starts_with(name, None, start)) {
                return ty;
            }
        }

        let ty = self.type_of(start);
        if borrows::adds_borrows(&wanted, &ty) {
            wanted
        } else {
            ty
        }
    }

    /// `Set.new` in `Set.new.inserted &word`, which can hold borrows from the start too.
    pub(super) fn starts_chain(&mut self, start: E<'a>, name: &str) -> Option<Expr> {
        if !is_empty(start) {
            return None;
        }

        let ty = self.type_of(start);
        self.adds_to_itself(&ty, name).filter(|d| d.receiver == Some(Receiver::Value))?;
        let at = start.span.start;
        self.empty.lets.insert(at, Vec::new());
        self.empty.types.insert(at, ty.clone());

        Some(match self.empty.lends.get(&(at, ty)).cloned() {
            Some(ty) => self.tail(start, &ty),
            None => self.expr(start, None),
        })
    }

    /// `let mut found = found`: what goes into the new one goes into the old one.
    pub(super) fn same_start(&mut self, pat: &Pat, value: &Expr) {
        let of = if let Kind::Move(of) = &value.kind { of } else { value };

        if let (Pat::Bind(name, ..), Kind::Local(_), Some((at, _))) = (pat, &of.kind, self.started(of)) {
            self.empty.same.insert(name.clone(), at);
        }
    }

    fn started(&self, e: &Expr) -> Option<Started> {
        let mut e = e;

        while let Kind::Deref(b) | Kind::Ref(b) | Kind::RefMut(b) | Kind::Move(b) = &e.kind {
            e = b;
        }

        let at = match &e.kind {
            Kind::Local(name) => *self.empty.same.get(name).or_else(|| self.bound.get(name))?,
            // The start of a chain is where its first value is.
            _ => e.span.start,
        };
        Some((at, self.empty.types.get(&at)?.clone()))
    }

    /// `errors.push line`: now `errors` holds borrows of texts, if `line` is one.
    pub(super) fn fill(&mut self, into: &Expr, name: &str, args: &Args<'a>) {
        let Some(at) = self.started(into) else { return };
        let of = into.ty.strip().clone();

        let puts: Vec<(usize, &Arg<'a>)> = match (&of, name, args.as_slice()) {
            (Ty::Vector(_), "push" | "fill_next", [x]) | (Ty::Vector(_), "insert", [_, x]) => vec![(0, &x.1)],
            (Ty::Vector(_), "extend", [more]) => {
                if let Ty::Vector(t) = self.arg_held(&more.1).strip() {
                    self.fill_one(&at, &of, 0, (**t).clone(), &more.1);
                }

                return;
            }
            (Ty::Map(..), "insert", [k, v]) => vec![(0, &k.1), (1, &v.1)],
            _ => {
                let Some(def) = self.adds_to_itself(&of, name) else { return };
                return self.fill_named(&at, &of, def, args);
            }
        };

        for (i, arg) in puts {
            let held = self.arg_held(arg);
            self.fill_one(&at, &of, i, held, arg);
        }
    }
    /// `best = Some line` and `counts[word] = 1`.
    pub(super) fn fill_with(&mut self, into: &Expr, parts: &[(usize, E<'a>)]) {
        let Some(at) = self.started(into) else { return };
        let of = into.ty.strip().clone();

        for (i, x) in parts {
            let arg = Arg::Ast(x);
            let held = self.arg_held(&arg);
            self.fill_one(&at, &of, *i, held, &arg);
        }
    }
    pub(super) fn fill_whole(&mut self, into: &Expr, value: E<'a>) {
        let Some(at) = self.started(into) else { return };
        let of = into.ty.strip().clone();
        let arg = Arg::Ast(value);
        let held = self.arg_held(&arg);

        if let (Ty::Option(_), Ty::Option(t)) = (&of, &held) {
            self.fill_one(&at, &of, 0, (**t).clone(), &arg);
        }
    }

    /// The method, if it changes its value in place, or takes it and gives it back, as `updated`
    /// does.
    fn adds_to_itself(&self, of: &Ty, name: &str) -> Option<&'a FnDef> {
        let owner = match of {
            Ty::Named(n, _) => n.as_str(),
            Ty::Vector(_) => "Vector",
            Ty::Map(..) => "Map",
            _ => return None,
        };
        let gives_itself = |t: &check::Ty| matches!(t, check::Ty::Fn(ps, r) if ps.first().is_some_and(|p| p.ty == **r));

        self.method_of(owner, name).filter(|d| match d.receiver {
            Some(Receiver::RefMut) => true,
            Some(Receiver::Value) => self.t.fns.get(&(*d as *const _)).is_some_and(gives_itself),
            _ => false,
        })
    }

    /// The parameters say which type argument each value belongs to.
    fn fill_named(&mut self, at: &Started, of: &Ty, def: &'a FnDef, args: &Args<'a>) {
        let check::Ty::Fn(params, _) = self.signature(def) else { return };
        let check::Ty::Con(_, own) = &params[0].ty else { return };

        for ((_, arg), p) in args.iter().zip(&params[1..]) {
            let held = self.arg_held(arg);
            let mut found = Subst::default();
            self.learn_inside(&p.ty, &held, &mut found);

            for (i, t) in own.iter().enumerate() {
                let check::Ty::Param(id) = t else { continue };

                if let Some(t) = found.params.get(id) {
                    self.fill_one(at, of, i, t.clone(), arg);
                }
            }
        }
    }

    fn arg_held(&mut self, arg: &Arg<'a>) -> Ty {
        match arg {
            Arg::Core(x) => x.ty.clone(),
            Arg::Ast(e) => self.held_or_text(e),
        }
    }

    /// `of` gets a `held` as its type argument `i`.
    fn fill_one(&mut self, at: &Started, of: &Ty, i: usize, held: Ty, arg: &Arg<'a>) {
        let span = match arg {
            Arg::Ast(e) => &e.span,
            Arg::Core(x) => &x.span,
        };

        if self.empty.lets[&at.0].contains(&i) {
            return;
        }

        let has_mut = borrows::has_mut(&held);

        if held == Ty::Error {
            return;
        }

        if self.is_copy(&borrows::without_borrows(&held)) && !has_mut {
            // It gets numbers of its own too, so the others are read.
            let mut lent = self.empty.lends.get(at).cloned();

            if lent.as_mut().and_then(|t| argument(t, i)).is_some_and(|t| borrows::has_mut(t)) {
                self.keep_values(at.clone(), span);
            }

            return;
        }

        if let Some(owns) = self.empty.owns.get(at) {
            let why = (owns.clone(), format!("{} needs values of its own because of this", self.empty_name(at)));
            self.reasons.push((span.clone(), why));
            return;
        }

        let holds = self.holds(&held);
        let mut ty = of.clone();

        let mut first = at.1.clone();
        let (Some(slot), Some(first)) = (argument(&mut ty, i), argument(&mut first, i)) else { return };

        // A copy of a borrow, as of a number.
        if self.is_copy(first) && !has_mut && matches!(arg, Arg::Ast(_)) {
            return;
        }

        if *slot == held || borrows::without_borrows(slot) != borrows::without_borrows(&held) {
            return;
        }

        if holds && *slot == *first {
            *slot = held;
            self.empty.lends.insert(at.clone(), ty);
            self.changed = true;
        } else {
            // It gets values too, so the borrows need a copy.
            self.keep_values(at.clone(), span);
        }
    }

    fn keep_values(&mut self, at: Started, span: &Span) {
        self.empty.lends.remove(&at);
        self.empty.owns.insert(at, span.clone());
        self.changed = true;
    }

    /// A `want` is needed here. A variable that got borrows can need values, so there they
    /// need a copy. One that got nothing can take borrows, as in `add_words text &mut all`.
    pub(super) fn is_settled(&mut self, e: &Expr, want: &Ty) -> bool {
        if self.can_have_borrows(e, want) {
            return true;
        }

        let (is, want) = (e.ty.strip(), want.strip());
        let Some(at) = self.started(e).filter(|at| borrows::adds_borrows(want, &at.1)) else { return false };

        if *want == at.1 && self.empty.lends.get(&at) == Some(is) {
            self.keep_values(at, &e.span);
        } else if *is == at.1 && !self.empty.owns.contains_key(&at) && self.empty.lets[&at.0].is_empty() {
            self.empty.lends.entry(at).or_insert_with(|| want.clone());
            self.changed = true;
        } else {
            return false;
        }

        true
    }

    /// Is this a parameter without a type, in a function that no call gives its types yet? A call
    /// can give it borrows, as `want` has them.
    fn can_have_borrows(&mut self, e: &Expr, want: &Ty) -> bool {
        let (mut from, mut is_part) = (e, false);

        while let Kind::Ref(of) | Kind::RefMut(of) | Kind::Deref(of) | Kind::Field(of, _) = &from.kind {
            is_part |= matches!(from.kind, Kind::Field(..));
            from = of;
        }

        let Kind::Local(name) = &from.kind else { return false };
        let has_no_type = self.cx.vars[name].param.is_some() || self.cx.parts.contains_key(name);
        let is_guessed = self.cx.key.as_ref().is_some_and(|key| self.guessed.contains(key));
        let can = has_no_type && is_guessed && borrows::adds_borrows(want.strip(), e.ty.strip());

        // A draft of the `.nzi` says them too.
        if let Some(at) = self.bound.get(name).filter(|_| can && !is_part) {
            let want = want.strip().clone();
            let want = if matches!(from.ty, Ty::Ref(_)) { want.by_ref() } else { want };
            self.notes.borrows.push((*at, borrows::borrows_in(&want), false));
        }

        can
    }

    fn empty_name(&self, at: &Started) -> String {
        let name = self.bound.iter().find(|(_, place)| **place == at.0).map(|(n, _)| n.as_str());
        name.map_or("this".into(), shown)
    }
}

/// The type argument `i`.
fn argument(t: &mut Ty, i: usize) -> Option<&mut Ty> {
    match t {
        Ty::Vector(t) | Ty::Option(t) => Some(&mut **t),
        Ty::Map(k, _) if i == 0 => Some(&mut **k),
        Ty::Map(_, v) => Some(&mut **v),
        Ty::Named(_, ts) => ts.get_mut(i),
        _ => None,
    }
}

/// `[]`, `None`, `Map.new` or `Vector.with_capacity 8`.
pub(super) fn is_empty(e: &ast::Expr) -> bool {
    let is_new = |f: &ast::Expr| matches!(&f.kind, ExprKind::Field(of, n) if matches!(&of.kind, ExprKind::Name(t) if t.starts_with(char::is_uppercase)) && matches!(n.as_str(), "new" | "with_capacity"));

    match &e.kind {
        ExprKind::Array(items) => items.is_empty(),
        ExprKind::Name(n) => n == "None",
        ExprKind::Call(f, _) => is_new(f),
        _ => is_new(e),
    }
}
