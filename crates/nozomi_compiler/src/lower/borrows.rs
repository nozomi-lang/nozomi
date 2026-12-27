//! Borrows inside other values: `(&K, &V)?` and a struct with a `&T` field.
//!
//! The checker's types say nothing about borrows, so what is written puts
//! them back.

use super::*;
use crate::rust_crates::near;

impl<'a> Lowerer<'a> {
    /// The type `ty`, with a borrow wherever `written` has one. A borrow of a
    /// `Copy` value is the value.
    pub(super) fn with_borrows(&mut self, written: &Type, ty: Ty) -> Ty {
        match (written, ty) {
            (Type::Ref { mutable: true, inner }, t) => {
                let t = if let Ty::RefMut(t) = t { *t } else { t };
                Ty::RefMut(bx(self.with_borrows(inner, t)))
            }
            (Type::Ref { inner, .. }, t) => {
                let t = self.with_borrows(inner, t);
                self.lent(t)
            }
            (Type::Fn { .. }, Ty::Stored(f)) => self.with_borrows(written, *f).stored(),
            (Type::Fn { params, ret }, Ty::Fn(ps, r)) => {
                let ps = params.iter().zip(ps).map(|(p, t)| self.with_borrows(p, t)).collect();
                Ty::Fn(ps, bx(self.with_borrows(ret, *r)))
            }
            (Type::Option(t), Ty::Option(ty)) => Ty::Option(bx(self.with_borrows(t, *ty))),
            (Type::Array { elem, .. } | Type::Slice(elem), Ty::Vector(ty)) => {
                Ty::Vector(bx(self.with_borrows(elem, *ty)))
            }
            (Type::Tuple(ts), Ty::Tuple(tys)) => {
                Ty::Tuple(ts.iter().zip(tys).map(|(t, ty)| self.with_borrows(t, ty)).collect())
            }
            (Type::Path { args, .. }, ty) if args.iter().any(has_borrow) => match (args.as_slice(), ty) {
                ([t], Ty::Vector(ty)) => Ty::Vector(bx(self.with_borrows(t, *ty))),
                ([t], Ty::Option(ty)) => Ty::Option(bx(self.with_borrows(t, *ty))),
                ([a, b], Ty::Result(x, y)) => Ty::Result(bx(self.with_borrows(a, *x)), bx(self.with_borrows(b, *y))),
                (args, Ty::Map(k, v)) => {
                    let tys = args.iter().zip([*k, *v]).map(|(t, ty)| self.with_borrows(t, ty)).collect();
                    self.named("Map", tys)
                }
                (args, Ty::Named(n, tys)) => {
                    let tys =
                        self.in_brackets(&n, |l| args.iter().zip(tys).map(|(t, ty)| l.with_borrows(t, ty)).collect());
                    self.named(&n, tys)
                }
                (_, ty) => ty,
            },
            (_, ty) => ty,
        }
    }
    /// The types in the brackets of the type `of`. A Rust one has a `Found<&u32>` that
    /// is no `Found<u32>`.
    pub(super) fn in_brackets<T>(&mut self, of: &str, types: impl FnOnce(&mut Self) -> T) -> T {
        let outside = std::mem::replace(&mut self.is_exact, of.starts_with("Rust."));
        let types = types(self);
        self.is_exact = outside;
        types
    }
    pub(super) fn lent(&self, t: Ty) -> Ty {
        if self.is_copy(&t) && !self.is_exact {
            t
        } else {
            t.by_ref()
        }
    }

    /// The type wanted here, if it only adds borrows to the checker's.
    pub(super) fn wanted(&mut self, e: E<'a>, want: Option<&Ty>) -> Option<Ty> {
        let want = want?.strip();

        if matches!(want, Ty::Fn(..)) || without_borrows(want) == *want {
            return None;
        }

        adds_borrows(want, &self.type_of(e)).then(|| want.clone())
    }

    /// Does a value of this type have a borrow in it?
    pub(super) fn holds(&mut self, t: &Ty) -> bool {
        self.holds_in(t, &mut Vec::new())
    }
    fn holds_in(&mut self, t: &Ty, seen: &mut Vec<Ty>) -> bool {
        match t {
            Ty::Ref(_) | Ty::RefMut(_) | Ty::Stored(_) | Ty::Future(_) => true,
            Ty::Vector(t) | Ty::Option(t) => self.holds_in(t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.holds_in(a, seen) || self.holds_in(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.holds_in(t, seen)),
            Ty::Named(_, args) if is_rust(t) => args.iter().any(|t| self.holds_in(t, seen)),
            Ty::Named(n, _) if !is_dyn(n) && !seen.contains(t) => {
                seen.push(t.clone());
                let fields = self.variants(t).into_iter().flat_map(|v| v.fields);
                fields.collect::<Vec<_>>().iter().any(|f| self.holds_in(&f.ty, seen))
            }
            _ => false,
        }
    }

    /// The type in `t` that only the thread that made it can use, such as a
    /// socket: it has a pointer to what belongs to that thread.
    pub(super) fn stays_on_its_thread(&mut self, t: &Ty) -> Option<Ty> {
        self.stays_in(t, &mut Vec::new())
    }
    fn stays_in(&mut self, t: &Ty, seen: &mut Vec<Ty>) -> Option<Ty> {
        match t {
            Ty::Ref(t) | Ty::RefMut(t) | Ty::Vector(t) | Ty::Option(t) => self.stays_in(t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.stays_in(a, seen).or_else(|| self.stays_in(b, seen)),
            Ty::Tuple(ts) => ts.iter().find_map(|t| self.stays_in(t, seen)),
            Ty::Future(_) | Ty::Tasks(_) | Ty::Ptr(..) => Some(t.clone()),
            Ty::Named(n, _) if is_rust(t) || is_dyn(n) => None,
            Ty::Named(n, items) if crate::link::owns_items(n) => items.iter().find_map(|t| self.stays_in(t, seen)),
            Ty::Named(..) if !seen.contains(t) => {
                seen.push(t.clone());
                let fields: Vec<Field> = self.variants(t).into_iter().flat_map(|v| v.fields).collect();

                if fields.iter().any(|f| matches!(f.ty, Ty::Ptr(..))) {
                    return Some(t.clone());
                }

                fields.iter().find_map(|f| self.stays_in(&f.ty, seen))
            }
            _ => None,
        }
    }
    pub(super) fn no_threads(&mut self, name: &str, t: &Ty, span: &Span) {
        if let Some(t) = self.stays_on_its_thread(t) {
            let message = format!("{name} can't be used in a `par for`: a `{t}` stays on the thread that made it");
            self.error("data-race", span, message).help = Some("use an ordinary `for`, or tasks".into());
        }
    }
}

pub(super) fn without_borrows(t: &Ty) -> Ty {
    if let Some(near) = near(t) {
        return without_borrows(&near);
    }

    let one = |t: &Ty| bx(without_borrows(t));
    let all = |ts: &[Ty]| ts.iter().map(without_borrows).collect();

    match t {
        Ty::Ref(t) | Ty::RefMut(t) => without_borrows(t),
        Ty::Vector(t) => Ty::Vector(one(t)),
        Ty::Option(t) => Ty::Option(one(t)),
        Ty::Future(t) => Ty::Future(one(t)),
        Ty::Stored(f) => {
            let Ty::Fn(ps, r) = &**f else { unreachable!() };
            Ty::Fn(all(ps), one(r)).stored()
        }
        Ty::Map(k, v) => Ty::Map(one(k), one(v)),
        Ty::Result(a, b) => Ty::Result(one(a), one(b)),
        Ty::Tuple(ts) => Ty::Tuple(all(ts)),
        Ty::Named(n, ts) => Ty::Named(n.clone(), all(ts)),
        t => t.clone(),
    }
}

/// Is `want` the type `t`, or `t` with more borrows in it?
pub(super) fn adds_borrows(want: &Ty, t: &Ty) -> bool {
    let all = |xs: &[Ty], ys: &[Ty]| xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| adds_borrows(x, y));

    match (want, t) {
        _ if want == t || without_borrows(want) == *t => true,
        (Ty::Ref(a), Ty::Ref(b)) | (Ty::RefMut(a), Ty::RefMut(b)) if adds_borrows(a, b) => true,
        (Ty::Ref(a) | Ty::RefMut(a), _) => adds_borrows(a, t),
        (Ty::Vector(a), Ty::Vector(b)) | (Ty::Option(a), Ty::Option(b)) => adds_borrows(a, b),
        (Ty::Map(a, b), Ty::Map(c, d)) | (Ty::Result(a, b), Ty::Result(c, d)) => {
            adds_borrows(a, c) && adds_borrows(b, d)
        }
        (Ty::Tuple(xs), Ty::Tuple(ys)) => all(xs, ys),
        (Ty::Named(n, xs), Ty::Named(m, ys)) => n == m && all(xs, ys),
        _ => false,
    }
}

/// Where the borrows in a type are, without the names in it.
pub(super) fn borrows_in(t: &Ty) -> Type {
    if let Some(near) = near(t) {
        return borrows_in(&near);
    }

    let one = |t: &Ty| bx(borrows_in(t));
    let path = |ts: &[&Ty]| Type::Path { segments: vec![], args: ts.iter().map(|t| borrows_in(t)).collect() };

    match t {
        Ty::Ref(t) => Type::Ref { mutable: false, inner: one(t) },
        Ty::RefMut(t) => Type::Ref { mutable: true, inner: one(t) },
        Ty::Option(t) => Type::Option(one(t)),
        Ty::Vector(t) | Ty::Future(t) => path(&[t]),
        Ty::Map(a, b) | Ty::Result(a, b) => path(&[a, b]),
        Ty::Tuple(ts) => Type::Tuple(ts.iter().map(borrows_in).collect()),
        Ty::Stored(f) => borrows_in(f),
        Ty::Fn(ps, r) => Type::Fn { params: ps.iter().map(borrows_in).collect(), ret: one(r) },
        Ty::Named(_, ts) => path(&ts.iter().collect::<Vec<_>>()),
        _ => Type::Infer,
    }
}

pub(crate) fn has_borrow(t: &Type) -> bool {
    borrow_count(t) > 0
}
pub(super) fn borrow_count(t: &Type) -> usize {
    let all = |ts: &[Type]| ts.iter().map(borrow_count).sum();

    match t {
        Type::Ref { inner, .. } => 1 + borrow_count(inner),
        Type::Fn { params, ret } => all(params) + borrow_count(ret),
        Type::Option(t) | Type::Slice(t) => borrow_count(t),
        Type::Array { elem, .. } => borrow_count(elem),
        Type::Tuple(ts) => all(ts),
        Type::Path { args, .. } => all(args),
        _ => 0,
    }
}

// ------------------------------------------------- without a written type

/// Is there a `&mut` in the value that `e` gives? It counts for a number too,
/// where a `&` is only a copy.
pub(super) fn lends_mut(e: E) -> bool {
    match &e.kind {
        ExprKind::Ref { mutable, .. } => *mutable,
        ExprKind::Array(items) | ExprKind::Tuple(items) => items.iter().any(lends_mut),
        ExprKind::Struct { fields, .. } => fields.iter().any(|f| lends_mut(&f.1)),
        ExprKind::Call(f, args) => {
            let makes_variant = match &f.kind {
                ExprKind::Name(n) => matches!(n.as_str(), "Some" | "Ok" | "Err"),
                ExprKind::Variant(_) | ExprKind::Field(..) => true,
                _ => false,
            };

            makes_variant && args.iter().any(|a| lends_mut(&a.value))
        }
        ExprKind::If { then, else_, .. } | ExprKind::IfLet { then, else_, .. } => {
            lends_mut(then) || else_.as_ref().is_some_and(|e| lends_mut(e))
        }
        ExprKind::Match { arms, .. } => arms.iter().any(|a| lends_mut(&a.body)),
        ExprKind::Block(stmts) => matches!(stmts.last(), Some(ast::Stmt::Expr(e)) if lends_mut(e)),
        _ => false,
    }
}

impl<'a> Lowerer<'a> {
    /// The type of `e` with the borrows that it holds: `[&a, &b]` is a
    /// `Vector<&String>`.
    pub(super) fn held_type(&mut self, e: E<'a>) -> Ty {
        let plain = self.type_of(e);
        let choice = matches!(e.kind, ExprKind::If { .. } | ExprKind::IfLet { .. } | ExprKind::Match { .. });

        if self.is_copy(&plain) && !lends_mut(e) || matches!(plain, Ty::Fn(..)) && !choice {
            return plain;
        }

        let mut disagree = false;
        let held = self.tried(|l| {
            let errors = l.errors.len();
            let held = l.held(e);
            disagree = held.is_none() && l.errors.len() == errors;
            held
        });

        if disagree && lends_mut(e) {
            self.error("type-mismatch", &e.span, "one branch gives a `&mut`, and another one a value").help =
                Some("give a `&mut` in both".into());
        }

        filled(&held.unwrap_or(plain.clone()), &plain)
    }

    /// The same, or `Ty::Error` if any text in it is written there.
    pub(super) fn held_or_text(&mut self, e: E<'a>) -> Ty {
        if is_written_text(e) {
            return Ty::Error;
        }

        self.held_type(e)
    }

    /// The same for what a closure gives, if it takes `params`.
    pub(super) fn held_result(&mut self, f: &Arg<'a>, params: &[Ty], plain: &Ty) -> Ty {
        let Arg::Ast(f) = f else { return plain.clone() };

        if self.is_copy(plain) {
            return plain.clone();
        }

        let held = self.tried(|l| {
            l.cx.ret.push(plain.clone());
            let held = l.scoped(|l| match &f.kind {
                ExprKind::Closure { params: names, body, .. } => {
                    names.iter().zip(params).for_each(|(p, t)| drop(l.pat(p, t)));
                    l.held(body)
                }
                ExprKind::Function(arms) => l.held_arms(arms.iter().map(|a| (&a.pat, &a.body)), &params[0]),
                ExprKind::Name(n) if l.lookup(n).is_none() => l.given_by(f, params, plain),
                _ => None,
            });
            l.cx.ret.pop();
            held
        });
        filled(&held.unwrap_or(plain.clone()), plain)
    }

    /// What the function `f` gives for these arguments.
    fn given_by(&mut self, f: E<'a>, params: &[Ty], plain: &Ty) -> Option<Ty> {
        let mut args = Vec::new();

        for t in params {
            let name = self.fresh("arg");
            self.cx.vars.insert(name.clone(), Var { ty: t.clone(), mutable: false, param: None });
            args.push((None, Arg::Core(self.local(&name, &f.span))));
        }

        Some(self.apply(f, args, Some(plain.clone()), f, None).ty)
    }

    /// Lowers something only to see its type.
    pub(super) fn tried(&mut self, f: impl FnOnce(&mut Self) -> Option<Ty>) -> Option<Ty> {
        let (errors, warnings, jobs) = (self.errors.len(), self.warnings.len(), self.jobs.len());
        let found = f(self).filter(|_| self.errors.len() == errors);
        self.errors.truncate(errors);
        self.warnings.truncate(warnings);

        for job in self.jobs.split_off(jobs) {
            self.names.remove(&job.key);
            self.filled.retain(|_, insert| *insert != job.name);
        }

        found
    }

    /// `Ty::Error` stands for a part that can be anything, like what is in a
    /// `None`. There is no answer if one branch gives a borrow and another a
    /// value.
    fn held(&mut self, e: E<'a>) -> Option<Ty> {
        let plain = self.type_of(e);
        Some(match &e.kind {
            ExprKind::Todo => Ty::Error,
            ExprKind::Block(stmts) => {
                let (last, before) = stmts.split_last()?;

                let last = match last {
                    ast::Stmt::Expr(e) => e,
                    ast::Stmt::Return { guard: None, .. }
                    | ast::Stmt::Fail { guard: None, .. }
                    | ast::Stmt::Continue { guard: None, .. }
                    | ast::Stmt::Break { guard: None, .. } => return Some(Ty::Error),
                    _ => return Some(plain),
                };

                return self.scoped(|l| {
                    before.iter().for_each(|s| l.stmt(s, &mut Vec::new()));
                    l.held(last)
                });
            }
            ExprKind::Name(n) if n == "None" && self.lookup(n).is_none() => Ty::Option(bx(Ty::Error)),
            _ if self.is_copy(&plain) && !lends_mut(e) => plain,
            ExprKind::If { then, else_: Some(other), .. } => {
                let (then, other) = (self.held(then)?, self.held(other)?);
                same(&then, &other)?
            }
            ExprKind::IfLet { pat, value, then, else_: Some(other) } => {
                let of = self.subject(value).ty;
                let (then, other) = (self.held_arms([(pat, &**then)].into_iter(), &of)?, self.held(other)?);
                same(&then, &other)?
            }
            ExprKind::Match { scrutinee, arms } => {
                let of = self.subject(scrutinee).ty;
                self.held_arms(arms.iter().map(|a| (&a.pat, &a.body)), &of)?
            }
            ExprKind::Array(items) => vector(self.held_all(items.iter())?),
            ExprKind::Tuple(items) => Ty::Tuple(items.iter().map(|x| self.held(x)).collect::<Option<_>>()?),
            ExprKind::Name(n) => match self.lookup(n) {
                Some(Entry::Var(core)) => {
                    let Var { ty, param, .. } = &self.cx.vars[&core];

                    if let Some(borrow) = borrow_there(ty) {
                        return Some(borrow.clone());
                    }

                    // The function decides whether it takes such a parameter.
                    let is_plain = param.is_some() && !self.keeps_borrow(&core) || matches!(ty, Ty::RefMut(_));

                    if is_plain {
                        plain
                    } else {
                        ty.clone()
                    }
                }
                _ => self.expr(e, None).ty,
            },
            ExprKind::Call(f, args) => match (&f.kind, args.as_slice(), &plain) {
                (ExprKind::Name(n) | ExprKind::Variant(n), [x], Ty::Option(_)) if n == "Some" => {
                    Ty::Option(bx(self.held(&x.value)?))
                }
                (ExprKind::Name(n) | ExprKind::Variant(n), [x], Ty::Result(..)) if n == "Ok" => {
                    Ty::Result(bx(self.held(&x.value)?), bx(Ty::Error))
                }
                (ExprKind::Name(n) | ExprKind::Variant(n), [x], Ty::Result(..)) if n == "Err" => {
                    Ty::Result(bx(Ty::Error), bx(self.held(&x.value)?))
                }
                (ExprKind::Variant(n) | ExprKind::Field(_, n), xs, Ty::Named(of, _)) if self.has_variant(of, n) => {
                    let given = xs.iter().enumerate().map(|(i, x)| (i.to_string(), &x.value)).collect();
                    self.held_named(plain.clone(), n, given)?
                }
                // Lowering a variant asks for this type again.
                (ExprKind::Variant(_), ..) => plain,
                _ => self.expr(e, None).ty,
            },
            ExprKind::Struct { name, fields } => {
                let given = fields.iter().map(|(n, x)| (n.clone(), x)).collect();
                self.held_named(plain, name.last()?.trim_start_matches('.'), given)?
            }
            // It is there until the program ends, so it can be a borrow too.
            _ if is_written_text(e) => Ty::Error,
            ExprKind::RecordUpdate { .. } | ExprKind::Str(_) | ExprKind::Bytes(_) => plain,
            _ => self.expr(e, None).ty,
        })
    }

    pub(super) fn has_variant(&self, of: &str, name: &str) -> bool {
        self.enums.get(of).is_some_and(|e| e.variants.iter().any(|v| v.name == name))
    }

    /// `Held { item: &a }` is a `Held<&String>`.
    fn held_named(&mut self, plain: Ty, variant: &str, given: Vec<(String, E<'a>)>) -> Option<Ty> {
        let Ty::Named(of, args) = &plain else { return Some(plain) };
        let (generics, fields): (&'a [String], Vec<(String, &'a Type)>) =
            match (self.structs.get(of), self.enums.get(of)) {
                (Some(s), _) => (&s.generics, s.fields.iter().map(|(n, t)| (n.clone(), t)).collect()),
                (_, Some(e)) => (&e.generics, payload(&e.variants.iter().find(|v| v.name == variant)?.payload)),
                _ => return Some(plain),
            };
        if generics.is_empty() {
            return Some(plain);
        }

        let mut found = vec![Ty::Error; args.len()];

        for (name, x) in given {
            let held = self.held(x)?;
            let written = fields.iter().find(|f| f.0 == name)?.1;
            find_args(written, &held, generics, &mut found)?;
        }

        let args = found.iter().zip(args).map(|(t, plain)| filled(t, plain)).collect();
        Some(self.named(of, args))
    }

    fn held_all(&mut self, all: impl Iterator<Item = E<'a>>) -> Option<Ty> {
        let mut found = Ty::Error;

        for e in all {
            found = same(&found, &self.held(e)?)?;
        }

        Some(found)
    }
    fn held_arms(&mut self, arms: impl Iterator<Item = (&'a APat, E<'a>)>, of: &Ty) -> Option<Ty> {
        let mut found = Ty::Error;

        for (pat, body) in arms {
            let held = self.scoped(|l| {
                let first = alternatives(pat).into_iter().next()?;
                l.pat(&first, of);
                l.held(body)
            });
            found = same(&found, &held?)?;
        }

        Some(found)
    }
}

/// A text without holes.
fn is_written_text(e: E) -> bool {
    matches!(&e.kind, ExprKind::Str(parts) if matches!(parts.as_slice(), [] | [StrPart::Text(_)]))
}

/// The fields of a variant, or the numbers of what is in it.
pub(super) fn payload(p: &VariantPayload) -> Vec<(String, &Type)> {
    match p {
        VariantPayload::None => vec![],
        VariantPayload::Tuple(ts) => ts.iter().enumerate().map(|(i, t)| (i.to_string(), t)).collect(),
        VariantPayload::Record(fs) => fs.iter().map(|(n, t)| (n.clone(), t)).collect(),
    }
}

/// Finds the type arguments that make `t` from what is `written`.
fn find_args(written: &Type, t: &Ty, generics: &[String], found: &mut [Ty]) -> Option<()> {
    let (written, parts): (Vec<&Type>, Vec<&Ty>) = match (written, t) {
        (Type::Path { segments, .. }, t) if segments.len() == 1 && generics.contains(&segments[0]) => {
            let i = generics.iter().position(|g| *g == segments[0])?;
            found[i] = same(&found[i], t)?;
            return Some(());
        }
        (Type::Ref { inner, .. }, Ty::Ref(t) | Ty::RefMut(t)) => (vec![&**inner], vec![&**t]),
        (Type::Option(w), Ty::Option(t)) => (vec![&**w], vec![&**t]),
        (Type::Array { elem, .. }, Ty::Vector(t)) => (vec![&**elem], vec![&**t]),
        (Type::Tuple(ws), Ty::Tuple(ts)) => (ws.iter().collect(), ts.iter().collect()),
        (Type::Path { args, .. }, Ty::Vector(t) | Ty::Option(t) | Ty::Future(t)) => (args.iter().collect(), vec![&**t]),
        (Type::Path { args, .. }, Ty::Map(a, b) | Ty::Result(a, b)) => (args.iter().collect(), vec![&**a, &**b]),
        (Type::Path { args, .. }, Ty::Named(_, ts)) => (args.iter().collect(), ts.iter().collect()),
        _ => return Some(()),
    };

    written.into_iter().zip(parts).try_for_each(|(w, t)| find_args(w, t, generics, found))
}

/// What two branches have in common.
fn same(a: &Ty, b: &Ty) -> Option<Ty> {
    let one = |a: &Ty, b: &Ty| Some(bx(same(a, b)?));
    Some(match (a, b) {
        (Ty::Error, t) | (t, Ty::Error) => t.clone(),
        (Ty::Option(a), Ty::Option(b)) => Ty::Option(one(a, b)?),
        (Ty::Vector(a), Ty::Vector(b)) => Ty::Vector(one(a, b)?),
        (Ty::Future(a), Ty::Future(b)) => Ty::Future(one(a, b)?),
        (Ty::Result(a, b), Ty::Result(c, d)) => Ty::Result(one(a, c)?, one(b, d)?),
        (Ty::Tuple(a), Ty::Tuple(b)) => Ty::Tuple(a.iter().zip(b).map(|(a, b)| same(a, b)).collect::<Option<_>>()?),
        _ if a == b => a.clone(),
        _ => return None,
    })
}
/// With the parts of `plain` where nothing is known.
fn filled(t: &Ty, plain: &Ty) -> Ty {
    let one = |a: &Ty, b: &Ty| bx(filled(a, b));

    match (t, plain) {
        (Ty::Error, _) | (Ty::Fn(..), Ty::Stored(_)) => plain.clone(),
        (Ty::Option(a), Ty::Option(b)) => Ty::Option(one(a, b)),
        (Ty::Vector(a), Ty::Vector(b)) => Ty::Vector(one(a, b)),
        (Ty::Future(a), Ty::Future(b)) => Ty::Future(one(a, b)),
        (Ty::Result(a, b), Ty::Result(c, d)) => Ty::Result(one(a, c), one(b, d)),
        (Ty::Tuple(a), Ty::Tuple(b)) => Ty::Tuple(a.iter().zip(b).map(|(a, b)| filled(a, b)).collect()),
        _ => t.clone(),
    }
}
