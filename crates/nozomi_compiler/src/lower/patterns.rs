//! Patterns and the arms of a `match`.

use super::*;

impl<'a> Lowerer<'a> {
    /// Lower a pattern against a value of type `ty` and declare its names.
    pub(super) fn pat(&mut self, p: &APat, ty: &Ty) -> Pat {
        if matches!(ty, Ty::Ref(t) | Ty::RefMut(t) if matches!(**t, Ty::Ref(_))) {
            self.stored_borrows.insert(p.span.start);
        }

        // What a part of the value looks like through the same reference.
        let (base, through): (&Ty, fn(Ty) -> Ty) = match ty {
            Ty::Ref(t) if matches!(**t, Ty::Ref(_)) => return Pat::Deref(false, bx(self.pat(p, t))),
            Ty::Ref(t) => (t, |t| t.by_ref()),
            // A name is one for the place, which can get another borrow.
            Ty::RefMut(t) if matches!(**t, Ty::Ref(_)) && !matches!(p.kind, PatKind::Bind { .. }) => {
                return Pat::Deref(false, bx(self.pat(p, t)));
            }
            Ty::RefMut(t) => (t, |t| Ty::RefMut(Box::new(t))),
            t => (t, |t| t),
        };

        self.note_borrows(p, ty);

        match &p.kind {
            PatKind::Wild | PatKind::Unit => Pat::Wild,
            PatKind::Bind { name, mutable } => {
                let bound = self.bind(name, *mutable, ty);

                if *mutable && matches!(ty, Ty::Ref(_)) {
                    self.notes.own_names.insert(p.span.clone());
                }

                if let Pat::Bind(core, ..) = &bound {
                    self.bound.insert(core.clone(), p.span.start);
                    self.empty.forget(core);

                    if let Some(from) = &self.from {
                        self.lent_from.insert(p.span.start, from.clone());
                    }

                    if let Some(whole) = self.from_text.clone().filter(|_| self.holds(ty)) {
                        self.texts.insert(p.span.start, whole);
                    }

                    if self.sees_lent && !matches!(ty, Ty::Ref(_) | Ty::RefMut(_)) && !self.is_copy(ty) {
                        self.cx.lent_copies.insert(core.clone());
                    }

                    if self.sees_copies {
                        self.copied_parts.insert(p.span.start);
                    }

                    if let Some((items, in_place)) = &self.chain_of {
                        if (*in_place || !*mutable) && !matches!(ty, Ty::RefMut(_)) {
                            self.cx.lost.insert(core.clone(), items.clone());
                        }
                    }

                    // A loop over a Map gives a key and a `&mut` to its value.
                    let is_entry = matches!(ty, Ty::Tuple(ts) if ts.iter().any(|t| matches!(t, Ty::RefMut(_))));

                    if *mutable && !matches!(ty, Ty::RefMut(_)) && !is_entry {
                        self.note_mutable(p, name);
                    }
                }

                bound
            }
            PatKind::Lit(e) => self.literal_pat(e, base),
            PatKind::Range { start, end, inclusive } => {
                Pat::Range(bx(self.literal_pat(start, base)), bx(self.literal_pat(end, base)), *inclusive)
            }
            PatKind::Tuple(items) => {
                let Ty::Tuple(ts) = base.clone() else { return Pat::Wild };
                let parts = items.iter().zip(ts.clone()).map(|(i, t)| self.part(i, t, through)).collect();
                Pat::Tuple(ts, parts)
            }
            PatKind::Struct { fields, rest, .. } => {
                self.needs_rest(base, "", *rest, &p.span);
                self.struct_pat(fields, base, through, &p.span)
            }
            PatKind::Variant { name, args, record, .. } => {
                let vs = self.variants(base);
                let is_struct = matches!(base, Ty::Named(n, _) if self.structs.contains_key(n));

                if let Some((_, rest)) = record {
                    self.needs_rest(base, if is_struct { "" } else { name }, *rest, &p.span);
                }

                if let (true, Some((fields, _))) = (is_struct, record) {
                    return self.struct_pat(fields, base, through, &p.span);
                }

                // `Reverse x`, a struct of a crate.
                if is_struct {
                    let numbered = args.iter().enumerate().map(|(i, p)| (i.to_string(), p.clone()));
                    return self.struct_pat(&numbered.collect::<Vec<_>>(), base, through, &p.span);
                }

                let Some(v) = vs.into_iter().find(|v| &v.name == name) else { return Pat::Wild };

                if is_rust(base) {
                    let mut subs = Vec::new();

                    for (i, f) in v.fields.iter().enumerate() {
                        let part = match record {
                            Some((fields, _)) => fields.iter().find(|(n, _)| *n == f.name).map(|(_, p)| p),
                            None => args.get(i),
                        };

                        let key = format!("{name}.{}", f.name);
                        subs.push(part.map_or(Pat::Wild, |p| self.rust_part(p, base, &key, f, ty, through)));
                    }

                    return Pat::Variant(base.clone(), v, subs);
                }

                let subs: Vec<Pat> = match record {
                    Some((fields, _)) => v
                        .fields
                        .iter()
                        .map(|f| match fields.iter().find(|(n, _)| *n == f.name) {
                            Some((_, fp)) => self.part(fp, f.ty.clone(), through),
                            None => Pat::Wild,
                        })
                        .collect(),
                    None => args.iter().zip(&v.fields).map(|(a, f)| self.part(a, f.ty.clone(), through)).collect(),
                };

                self.need_no_taken(base, &subs, &p.span);
                Pat::Variant(base.clone(), v, subs)
            }
            PatKind::Slice { before, rest, after } => {
                let Ty::Vector(t) = base.clone() else { return Pat::Wild };

                let before = before.iter().map(|i| self.part(i, (*t).clone(), through)).collect();

                let named = match rest {
                    Some(Rest { name: Some(n), span }) => {
                        let (message, help) = match ty {
                            Ty::Ref(_) => (None, ""),
                            Ty::RefMut(_) => (
                                Some(format!("`{n}` is a borrowed part, and here the Vector can change")),
                                "leave out the `&mut`, and change a part with `xs[1..].sort` or an item with `xs[i] = …`",
                            ),
                            _ => (
                                Some(format!("`{n}` is a borrowed part of the Vector, and this takes the Vector apart")),
                                "leave out the `move`, or take the rest first: `let rest = xs.split_off 1`",
                            ),
                        };

                        if let Some(message) = message {
                            self.error("move-out-of-borrow", span, message).help = Some(help.into());
                        }

                        Some(bx(self.bind(n, false, &base.clone().by_ref())))
                    }
                    _ => None,
                };

                let after = after.iter().map(|i| self.part(i, (*t).clone(), through)).collect();
                Pat::Slice { before, rest: named, open: rest.is_some(), after }
            }
            PatKind::As(inner, name) => {
                let i = self.pat(inner, ty);

                // A copy or a `&` can have both, but only one name can own a value or change it.
                if !matches!(ty, Ty::Ref(_)) && !self.is_copy(ty) && !i.names().is_empty() {
                    let (code, what) = match ty {
                        Ty::RefMut(_) => ("borrow-conflict", "change"),
                        _ => ("use-after-move", "own"),
                    };
                    let message = format!("`{name}` would {what} the same value as the names before the `as`");
                    self.error(code, &p.span, message).help =
                        Some("leave out the `as`, or name nothing in the pattern before it".into());
                }

                let b = self.bind(name, false, ty);
                Pat::As(bx(i), bx(b))
            }
            PatKind::Or(alts) => self.any_of(alts, ty),
        }
    }

    /// Each alternative binds the same names, so they stand for the same variables.
    fn any_of(&mut self, alts: &[APat], ty: &Ty) -> Pat {
        let mut names = Vec::new();
        check::bound_by(&alts[0], &mut names);
        let mut all = vec![self.pat(&alts[0], ty)];
        let first = self.vars_of(&names);

        for alt in &alts[1..] {
            let (mut pat, others) = self.scoped(|l| (l.pat(alt, ty), l.vars_of(&names)));

            for (name, other) in first.iter().zip(others) {
                let is_mutable = self.cx.vars[&other].mutable;

                if self.cx.vars[name].ty != self.cx.vars[&other].ty {
                    self.unsupported(&alt.span, "alternatives where a name is a borrow in only one of them");
                }

                if let (Some(&at), Some(&same)) = (self.bound.get(name), self.bound.get(&other)) {
                    self.notes.same_names.push((at, same));
                }

                self.cx.vars.get_mut(name).unwrap().mutable &= is_mutable;
                rename(&mut pat, &other, name);
            }

            all.push(pat);
        }

        Pat::Or(all)
    }
    fn vars_of(&self, names: &[String]) -> Vec<String> {
        let var = |n: &String| match self.lookup(n) {
            Some(Entry::Var(core)) => Some(core),
            _ => None,
        };
        names.iter().filter_map(var).collect()
    }

    /// A number, a character, a `bool` or a text in a pattern for a `ty`.
    fn literal_pat(&mut self, e: &ast::Expr, ty: &Ty) -> Pat {
        match &e.kind {
            ExprKind::Int(n, _) => Pat::Int(*n),
            ExprKind::Unary(UnOp::Neg, x) if matches!(x.kind, ExprKind::Int(..)) => {
                let ExprKind::Int(n, _) = x.kind else { unreachable!() };
                Pat::Int(-n)
            }
            ExprKind::Bool(b) => Pat::Bool(*b),
            ExprKind::Char(c) if matches!(ty, Ty::Int(_)) => Pat::Int(u32::from(*c).into()),
            ExprKind::Char(c) => Pat::Char(*c),
            ExprKind::Str(parts) => match parts.as_slice() {
                [] => Pat::Str(String::new()),
                [StrPart::Text(s)] => Pat::Str(s.clone()),
                _ => {
                    let help = "compare in a condition: `| t when t == \"Hi #{name}\" -> …`";
                    self.unsupported_so(&e.span, "a pattern with holes", help);
                    Pat::Wild
                }
            },
            _ => {
                self.unsupported(&e.span, "this pattern");
                Pat::Wild
            }
        }
    }
    pub(super) fn part(&mut self, p: &APat, field: Ty, through: fn(Ty) -> Ty) -> Pat {
        match &field {
            Ty::Ref(_) if matches!((through(Ty::Unit), &p.kind), (Ty::RefMut(_), PatKind::Bind { .. })) => {
                self.pat(p, &through(field))
            }
            Ty::Ref(_) => {
                self.stored_borrows.insert(p.span.start);
                Pat::Deref(false, bx(self.pat(p, &field)))
            }
            Ty::RefMut(to) if matches!(through(Ty::Unit), Ty::Ref(_)) => {
                let pat = self.pat(p, &to.clone().by_ref());

                if let Pat::Bind(core, ..) = &pat {
                    self.cx.behind_mut.insert(core.clone());
                }

                Pat::Deref(false, bx(pat))
            }
            Ty::RefMut(_) => Pat::Deref(true, bx(self.pat(p, &field))),
            _ => self.pat(p, &through(field)),
        }
    }
    /// A crate can have fields that a program doesn't see, and add more of them.
    #[inline(never)]
    fn needs_rest(&mut self, of: &Ty, variant: &str, rest: bool, span: &Span) {
        let Ty::Named(n, _) = of else { return };

        if !rest && self.crates.types.get(n).is_some_and(|t| t.partial.contains(variant)) {
            let shown = if variant.is_empty() { n.clone() } else { format!(".{variant}") };
            let e = self.error("type-mismatch", span, format!("`{shown}` has fields that this program can't use"));
            e.help = Some("write `..` at the end of the pattern, for the rest".into());
            e.fix = crate::fix::add_rest(span);
        }
    }

    pub(super) fn struct_pat(
        &mut self,
        fields: &[(String, APat)],
        base: &Ty,
        through: fn(Ty) -> Ty,
        span: &Span,
    ) -> Pat {
        let Some(def) = self.variants(base).into_iter().next() else { return Pat::Wild };
        let mut out = Vec::new();

        for (n, fp) in fields {
            if let Some(f) = def.fields.iter().find(|f| f.name == *n) {
                let sub = if is_rust(base) {
                    let seen = through(base.clone());
                    self.rust_part(fp, base, n, f, &seen, through)
                } else {
                    self.part(fp, f.ty.clone(), through)
                };

                out.push((f.clone(), sub));
            }
        }

        for (_, sub) in &out {
            self.need_no_taken(base, std::slice::from_ref(sub), span);
        }

        Pat::Struct(base.clone(), out)
    }
    /// The names in the pattern of an owned value own its parts, which a `drop` needs.
    fn need_no_taken(&mut self, of: &Ty, parts: &[Pat], span: &Span) {
        let names: Vec<Ty> = parts.iter().flat_map(Pat::names).map(|(_, ty)| ty.clone()).collect();
        let is_taken = |ty: &&Ty| !matches!(ty, Ty::Ref(_) | Ty::RefMut(_)) && !self.is_copy(ty);

        if let Some(ty) = names.iter().find(is_taken).filter(|_| self.has_drop(of)) {
            self.taken_from_drop(of, ty, span);
        }
    }
    pub(super) fn bind(&mut self, name: &str, mutable: bool, ty: &Ty) -> Pat {
        // A `Copy` value seen through a shared borrow is copied.
        let (ty, copy) = match ty {
            Ty::Ref(t) if self.is_copy(t) => ((**t).clone(), true),
            t => (t.clone(), false),
        };

        let core = self.declare(name, ty.clone(), mutable, None);
        Pat::Bind(core, ty, copy)
    }

    /// The pattern of an arm. `is_copy` says that its names are copies of what
    /// is in the value, so that changing them doesn't change the value.
    pub(super) fn arm_pat(&mut self, p: &APat, ty: &Ty, is_copy: bool) -> Pat {
        self.sees_copies = is_copy;
        let pat = self.pat(p, ty);
        self.sees_copies = false;
        pat
    }

    /// See `named_in_some`.
    pub(super) fn with_place<T>(&mut self, there: &Option<RustTy>, bind: impl FnOnce(&mut Self) -> T) -> T {
        if there.is_none() {
            return bind(self);
        }

        let around = std::mem::replace(&mut self.cx.in_place, there.clone());
        let bound = bind(self);
        self.cx.in_place = around;
        bound
    }

    pub(super) fn arms(&mut self, subject: Expr, is_copy: bool, arms: &'a [Arm], want: &Ty, span: &Span) -> Expr {
        self.arms_with(subject, is_copy, arms, &None, want, span)
    }

    pub(super) fn arms_with(
        &mut self,
        subject: Expr,
        is_copy: bool,
        arms: &'a [Arm],
        there: &Option<RustTy>,
        want: &Ty,
        span: &Span,
    ) -> Expr {
        let mut out = Vec::new();

        for arm in arms {
            for p in alternatives(&arm.pat) {
                let sty = subject.ty.clone();
                let guard = arm.guard.as_ref().map(|g| {
                    self.scoped(|l| {
                        let by_ref = match &sty {
                            Ty::Ref(_) => sty.clone(),
                            t => t.strip().clone().by_ref(),
                        };

                        let pat = l.pat(&p, &by_ref);
                        (pat, l.scalar(g))
                    })
                });
                let arm = self.scoped(|l| {
                    l.from = l.lent_by(&subject, "`match` or `for`");
                    l.from_text = l.whole_of(&subject);
                    l.sees_lent = has_lent_copy(&subject, matches!(p.kind, PatKind::Slice { .. }));

                    let pat = match borrow_there(&sty) {
                        // A name for a whole borrow is a copy of it, as in a `let`.
                        Some(borrow) if matches!(p.kind, PatKind::Bind { .. }) => {
                            l.stored_borrows.insert(p.span.start);
                            Pat::Deref(false, bx(l.arm_pat(&p, borrow, is_copy)))
                        }
                        _ => l.with_place(there, |l| l.arm_pat(&p, &sty, is_copy)),
                    };

                    (l.from, l.from_text, l.sees_lent) = (None, None, false);
                    crate::core::Arm { pat, guard, body: l.tail(&arm.body, want) }
                });
                out.push(arm);
            }
        }

        ex(Kind::Match(bx(subject), out), want.clone(), span)
    }
}

/// Does a `match` on this only look at a value that is somewhere else?
pub(super) fn is_looked_at(written: &ast::Expr, subject: &Expr) -> bool {
    let is_there = match &subject.ty {
        Ty::Ref(_) => true,
        Ty::RefMut(_) => false,
        _ => is_place(subject) || matches!(subject.kind, Kind::Copy(_)),
    };

    is_there && !matches!(written.kind, ExprKind::Move(_))
}

fn rename(pat: &mut Pat, from: &str, to: &str) {
    let each = |ps: &mut [Pat]| ps.iter_mut().for_each(|p| rename(p, from, to));

    match pat {
        Pat::Bind(name, ..) if name == from => *name = to.to_string(),
        Pat::Tuple(_, ps) | Pat::Variant(_, _, ps) | Pat::Or(ps) => each(ps),
        Pat::Struct(_, fields) => fields.iter_mut().for_each(|f| rename(&mut f.1, from, to)),
        Pat::Slice { before, rest, after, .. } => {
            each(before);
            each(after);
            rest.iter_mut().for_each(|p| rename(p, from, to));
        }
        Pat::Deref(_, p) | Pat::Rust(_, p) => rename(p, from, to),
        Pat::As(a, b) => [a, b].into_iter().for_each(|p| rename(p, from, to)),
        _ => {}
    }
}

/// Has it a name for the rest of a Vector, which is a part of that Vector?
pub(super) fn names_a_rest(p: &APat) -> bool {
    match &p.kind {
        PatKind::As(p, _) => names_a_rest(p),
        PatKind::Tuple(ps) | PatKind::Or(ps) => ps.iter().any(names_a_rest),
        PatKind::Variant { args, record, .. } => {
            args.iter().any(names_a_rest) || record.iter().any(|(fs, _)| fs.iter().any(|f| names_a_rest(&f.1)))
        }
        PatKind::Struct { fields, .. } => fields.iter().any(|f| names_a_rest(&f.1)),
        PatKind::Slice { before, rest, after } => {
            rest.as_ref().is_some_and(|r| r.name.is_some()) || before.iter().chain(after).any(names_a_rest)
        }
        PatKind::Wild | PatKind::Bind { .. } | PatKind::Lit(_) | PatKind::Range { .. } | PatKind::Unit => false,
    }
}

/// Split a pattern with `|` in it into one pattern per alternative, in the
/// order they are tried.
pub(super) fn alternatives(p: &APat) -> Vec<APat> {
    let with = |kind| APat { kind, span: p.span.clone() };
    fn product(ps: &[APat]) -> Vec<Vec<APat>> {
        ps.iter().fold(vec![vec![]], |acc, p| {
            let alts = alternatives(p);
            acc.iter()
                .flat_map(|row| alts.iter().map(move |a| row.iter().cloned().chain([a.clone()]).collect()))
                .collect()
        })
    }
    fn fields(fs: &[(String, APat)]) -> Vec<Vec<(String, APat)>> {
        let pats: Vec<APat> = fs.iter().map(|f| f.1.clone()).collect();
        product(&pats).into_iter().map(|row| fs.iter().map(|f| f.0.clone()).zip(row).collect()).collect()
    }

    match &p.kind {
        PatKind::Or(ps) => ps.iter().flat_map(alternatives).collect(),
        PatKind::Tuple(ps) => product(ps).into_iter().map(|r| with(PatKind::Tuple(r))).collect(),
        PatKind::Variant { path, name, args, record: None } => product(args)
            .into_iter()
            .map(|r| with(PatKind::Variant { path: path.clone(), name: name.clone(), args: r, record: None }))
            .collect(),
        PatKind::Variant { path, name, record: Some((fs, open)), .. } => fields(fs)
            .into_iter()
            .map(|r| {
                with(PatKind::Variant {
                    path: path.clone(),
                    name: name.clone(),
                    args: vec![],
                    record: Some((r, *open)),
                })
            })
            .collect(),
        PatKind::Struct { name, fields: fs, rest } => fields(fs)
            .into_iter()
            .map(|r| with(PatKind::Struct { name: name.clone(), fields: r, rest: *rest }))
            .collect(),
        PatKind::Slice { before, rest, after } => {
            let all: Vec<APat> = before.iter().chain(after).cloned().collect();
            product(&all)
                .into_iter()
                .map(|mut r| {
                    let after = r.split_off(before.len());
                    with(PatKind::Slice { before: r, rest: rest.clone(), after })
                })
                .collect()
        }
        PatKind::As(inner, n) => {
            alternatives(inner).into_iter().map(|i| with(PatKind::As(Box::new(i), n.clone()))).collect()
        }
        _ => vec![p.clone()],
    }
}
