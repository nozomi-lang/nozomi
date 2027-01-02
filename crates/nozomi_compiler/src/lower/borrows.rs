//! Borrows inside other values: `(&K, &V)?` and a struct with a `&T` field.
//!
//! The checker's types say nothing about borrows, so what is written puts
//! them back, and with them the `PathBuf` of a `Found<PathBuf>`.

use super::*;
use crate::rust_crates::{near, text_name};

/// What a function has said before something is only tried: how many errors, warnings, jobs, asked
/// functions and `dyn`s, and what goes with having asked for a function.
struct SoFar {
    errors: usize,
    warnings: usize,
    jobs: usize,
    asked: usize,
    dyns: usize,
    index_places: HashMap<Ty, String>,
    filled: HashMap<Ty, String>,
    twins: HashSet<Ty>,
}

impl<'a> Lowerer<'a> {
    /// The type `ty`, with a borrow wherever `written` has one. A borrow of a
    /// `Copy` value is the value.
    pub(super) fn with_borrows(&mut self, written: &Type, ty: Ty) -> Ty {
        match (written, ty) {
            (Type::Ref { mutable: true, inner }, t) => {
                let t = match t {
                    Ty::RefMut(t) => *t,
                    // Without a sign, a `dyn` is a `&dyn`.
                    Ty::Ref(t) if matches!(&*t, Ty::Named(n, _) if is_dyn(n)) => *t,
                    t => t,
                };
                Ty::RefMut(bx(self.with_borrows(inner, t)))
            }
            (Type::Ref { inner, .. }, t) => {
                let is_in_type = matches!(&**inner, Type::Path { args, .. } if args.iter().any(says_more));
                let t = match t {
                    // The type has this borrow already.
                    Ty::Ref(t) if self.is_exact || is_in_type => *t,
                    t => t,
                };
                let t = self.with_borrows(inner, t);
                self.lent(t)
            }
            (Type::Fn { .. }, Ty::Stored(f)) => self.with_borrows(written, *f).stored(),
            // A function gets another one as a borrow, without a sign for it.
            (Type::Fn { .. }, Ty::Ref(f)) if matches!(*f, Ty::Fn(..)) => Ty::Ref(bx(self.with_borrows(written, *f))),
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
            (Type::Path { segments, .. }, Ty::Str) if segments.first().is_some_and(|n| text_name(n).is_some()) => {
                Ty::Named(segments[0].clone(), vec![])
            }
            (Type::Path { segments, .. }, ty) if *segments == ["Self"] => match self.self_type {
                Some(own) => self.with_borrows(own, ty),
                None => ty,
            },
            (Type::Path { args, .. }, ty) if args.iter().any(says_more) || self.self_type.is_some() => {
                match (args.as_slice(), ty) {
                    ([t], Ty::Vector(ty)) => Ty::Vector(bx(self.with_borrows(t, *ty))),
                    ([t], Ty::Future(ty)) => Ty::Future(bx(self.with_borrows(t, *ty))),
                    ([t], Ty::Lazy(ty)) => Ty::Lazy(bx(self.with_borrows(t, *ty))),
                    ([t], Ty::Option(ty)) => Ty::Option(bx(self.with_borrows(t, *ty))),
                    ([a, b], Ty::Result(x, y)) => {
                        Ty::Result(bx(self.with_borrows(a, *x)), bx(self.with_borrows(b, *y)))
                    }
                    (args, Ty::Map(k, v)) => {
                        let tys = args.iter().zip([*k, *v]).map(|(t, ty)| self.with_borrows(t, ty)).collect();
                        self.named("Map", tys)
                    }
                    (args, Ty::Named(n, tys)) => {
                        let tys = self
                            .in_brackets(&n, |l| args.iter().zip(tys).map(|(t, ty)| l.with_borrows(t, ty)).collect());
                        self.named(&n, tys)
                    }
                    (_, ty) => ty,
                }
            }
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
        if let Some(&cached) = self.holds_cache.get(t) {
            return cached;
        }

        let mut seen = HashSet::new();
        let found = self.holds_in(t, &mut seen);

        if !found {
            for ty in seen {
                self.holds_cache.insert(ty, false);
            }
        }

        found
    }
    fn holds_in(&mut self, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        if let Some(&cached) = self.holds_cache.get(t) {
            return cached;
        }

        match t {
            Ty::Ref(_) | Ty::RefMut(_) | Ty::Stored(_) | Ty::Future(_) | Ty::Lazy(_) => true,
            Ty::Vector(t) | Ty::Option(t) => self.holds_in(t, seen),
            Ty::Map(a, b) | Ty::Result(a, b) => self.holds_in(a, seen) || self.holds_in(b, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.holds_in(t, seen)),
            Ty::Named(_, args) if is_rust(t) => args.iter().any(|t| self.holds_in(t, seen)),
            Ty::Named(n, _) if !is_dyn(n) && seen.insert(t.clone()) => {
                let fields = self.variants(t).into_iter().flat_map(|v| v.fields);
                let found = fields.collect::<Vec<_>>().iter().any(|f| self.holds_in(&f.ty, seen));

                if found {
                    self.holds_cache.insert(t.clone(), true);
                }

                found
            }
            _ => false,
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
        Ty::Lazy(t) => Ty::Lazy(one(t)),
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

/// Are the types the same without their borrows, also those in the type of a function?
pub(super) fn only_borrows_differ(a: &Ty, b: &Ty) -> bool {
    let plain = |t: &Ty| without_borrows(&t.strip().clone().stored());
    plain(a) == plain(b)
}

/// Is `want` the type `t`, or `t` with more borrows in it?
pub(super) fn adds_borrows(want: &Ty, t: &Ty) -> bool {
    let all = |xs: &[Ty], ys: &[Ty]| xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| adds_borrows(x, y));

    match (want, t) {
        _ if want == t || without_borrows(want) == *t => true,
        (Ty::Ref(a), Ty::Ref(b)) | (Ty::RefMut(a), Ty::RefMut(b)) if adds_borrows(a, b) => true,
        // Without a sign, a `dyn` is a `&dyn`.
        (Ty::RefMut(a), Ty::Ref(b)) if matches!(&**b, Ty::Named(n, _) if is_dyn(n)) => a == b,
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
        Ty::Vector(t) | Ty::Future(t) | Ty::Lazy(t) => path(&[t]),
        Ty::Map(a, b) | Ty::Result(a, b) => path(&[a, b]),
        Ty::Tuple(ts) => Type::Tuple(ts.iter().map(borrows_in).collect()),
        Ty::Stored(f) => borrows_in(f),
        Ty::Fn(ps, r) => Type::Fn { params: ps.iter().map(borrows_in).collect(), ret: one(r) },
        Ty::Named(_, ts) => path(&ts.iter().collect::<Vec<_>>()),
        _ => Type::Infer,
    }
}

/// Does a written type say more than the checker's: a borrow, or a `PathBuf`?
pub(super) fn says_more(t: &Type) -> bool {
    match t {
        Type::Ref { .. } => true,
        Type::Fn { params, ret } => params.iter().any(says_more) || says_more(ret),
        Type::Option(t) | Type::Slice(t) | Type::Array { elem: t, .. } => says_more(t),
        Type::Tuple(ts) => ts.iter().any(says_more),
        Type::Path { segments, args } => {
            segments.first().is_some_and(|name| text_name(name).is_some()) || args.iter().any(says_more)
        }
        _ => false,
    }
}
pub(crate) fn has_borrow(t: &Type) -> bool {
    borrow_count(t) > 0
}
/// Are all of its borrows `&String` or `&Vector<u8>`, the two that `serde` can read?
pub(crate) fn lends_text_only(t: &Type) -> bool {
    let is_bytes = |t: &Type| {
        let Type::Ref { mutable: false, inner } = t else { return false };
        matches!(&**inner, Type::Path { segments, args } if *segments == ["Vector"] && is_byte(args))
    };

    match t {
        t if t.is_lent_text() || is_bytes(t) => true,
        Type::Option(t) => lends_text_only(t),
        Type::Tuple(ts) | Type::Path { args: ts, .. } => ts.iter().all(lends_text_only),
        t => !has_borrow(t),
    }
}
fn is_byte(args: &[Type]) -> bool {
    matches!(args, [Type::Path { segments, .. }] if *segments == ["u8"])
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

// ------------------------------------------------- the parts of a value

/// Where a part of a value goes.
#[derive(Clone, Copy)]
pub(super) enum Inside<'t> {
    Tuple,
    List,
    /// The type, its variant and the field.
    Field(&'t Ty, &'t str, &'t str),
}

impl<'a> Lowerer<'a> {
    /// A part of a value of type `want`. A `&mut` has to be written there, as in a call.
    pub(super) fn put(&mut self, e: E<'a>, want: &Ty, at: Inside) -> Expr {
        if self.has_written(at, has_borrow) {
            self.notes.typed_borrows.insert(e.span.clone());
        }

        let (Ty::RefMut(_), Some(part)) = (want, not_lent(e)) else { return self.tail(e, want) };
        let is_written = self.has_written(at, |t| matches!(t, Type::Ref { mutable: true, .. }));

        // `Some value` with a `value: T`: the function doesn't know that it is a `&mut`.
        if !is_written && self.cx.subst.params.values().chain(self.cx.subst.vars.values()).any(|t| t == want) {
            return self.tail(e, want);
        }

        let errors = self.notes.errors.len();
        let is_whole = std::ptr::eq(part, e);
        let x = if is_whole { self.expr(e, None) } else { self.tail(e, want) };

        // A `T` takes a `&mut` that is there already, as `(x: T)` does.
        let is_there = matches!(x.ty, Ty::RefMut(_)) && !matches!(part.kind, ExprKind::Name(_));

        if self.notes.errors.len() > errors {
            return x;
        }

        if is_there && !is_written {
            return if is_whole { self.own_as(x, want) } else { x };
        }

        if is_whole && self.refuse_shared(&x) {
            return x;
        }

        let place = match at {
            Inside::Tuple => "this place in the tuple".to_string(),
            Inside::List => "this list".to_string(),
            Inside::Field(_, variant, field) if field.starts_with(|c: char| c.is_ascii_digit()) => {
                format!("`{variant}`")
            }
            Inside::Field(_, _, field) => format!("`{field}`"),
        };
        let e =
            self.error("missing-mut-borrow", &part.span, format!("{place} takes a `&mut`, and this doesn't say so"));
        e.help = Some("write `&mut` before it, since a change can come back here".into());
        e.fix = Fix::insert(Applies::Machine, part.span.start, "&mut ");
        x
    }

    /// Is the type that is written for this field like this, and not only what a `T` stands for?
    fn has_written(&self, at: Inside, is_it: fn(&Type) -> bool) -> bool {
        let Inside::Field(Ty::Named(of, _), variant, field) = at else { return false };

        if let Some(s) = self.structs.get(of) {
            return s.fields.iter().any(|(n, t)| n == field && is_it(t));
        }

        let variant = self.enums.get(of).and_then(|e| e.variants.iter().find(|v| v.name == variant));
        variant.is_some_and(|v| payload(&v.payload).iter().any(|(n, t)| n == field && is_it(t)))
    }
}

/// The value in `e` that has no `&mut` before it. Each branch of an `if` can have its own.
fn not_lent(e: E) -> Option<E> {
    match &e.kind {
        ExprKind::Ref { mutable: true, .. } | ExprKind::Todo | ExprKind::Exit(_) => None,
        ExprKind::Dyn(e) | ExprKind::Unsafe(e) => not_lent(e),
        ExprKind::If { then, else_: Some(other), .. } | ExprKind::IfLet { then, else_: Some(other), .. } => {
            not_lent(then).or_else(|| not_lent(other))
        }
        ExprKind::Match { arms, .. } => arms.iter().find_map(|a| not_lent(&a.body)),
        ExprKind::Block(stmts) => match stmts.last() {
            Some(ast::Stmt::Expr(e)) => not_lent(e),
            _ => None,
        },
        _ => Some(e),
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
        // What a `fun` borrows stands in the `fun` itself.
        let has_inner = matches!(
            e.kind,
            ExprKind::Block(_) | ExprKind::If { .. } | ExprKind::IfLet { .. } | ExprKind::Match { .. }
        );

        let is_number = self.is_copy(&plain) && !lends_mut(e);

        if matches!(plain, Ty::Fn(..)) && !has_inner {
            return self.kept_function(e, plain);
        }

        if is_number && !self.may_lend_mut(e, &mut Vec::new()) {
            return plain;
        }

        let mut disagree = false;
        let held = self.tried(|l| {
            let errors = l.notes.errors.len();
            let held = l.held(e);
            disagree = held.is_none() && l.notes.errors.len() == errors;
            held
        });

        if is_number && !held.as_ref().is_some_and(has_mut) {
            return plain;
        }

        if disagree && lends_mut(e) {
            self.error("type-mismatch", &e.span, "one branch gives a `&mut`, and another one a value").help =
                Some("give a `&mut` in both".into());
        }

        self.held_or_plain(held, &plain)
    }

    /// The type of a function. Only the place that it is kept in says what it borrows.
    pub(super) fn kept_function(&mut self, e: E<'a>, plain: Ty) -> Ty {
        let kept = match &e.kind {
            ExprKind::Ref { .. } => self.tried(|l| Some(l.expr(e, None).ty)),
            ExprKind::Name(n) => match self.lookup(n) {
                Some(Entry::Var(core)) => Some(self.cx.vars[&core].ty.clone()),
                _ => None,
            },
            _ => None,
        };

        match kept.as_ref().map(Ty::strip) {
            Some(Ty::Stored(f)) => (**f).clone(),
            Some(f @ Ty::Fn(..)) => f.clone(),
            _ => plain,
        }
    }

    /// The same, or `Ty::Error` if any text in it is written there.
    pub(super) fn held_or_text(&mut self, e: E<'a>) -> Ty {
        if is_written_text(e) {
            return Ty::Error;
        }

        let ty = self.held_type(e);
        let ty = self.mut_place(e).unwrap_or(ty);
        self.keep_guard(e);
        ty
    }

    /// The same for what a function gives, if it takes `params`. If that is a closure, it is lowered
    /// next, and doesn't have to ask again.
    pub(super) fn held_result(&mut self, f: &Arg<'a>, params: &[Ty], plain: &Ty) -> Ty {
        let Arg::Ast(f) = f else { return plain.clone() };
        let f: E = if let ExprKind::Move(f) = &f.kind { f } else { f };
        let held = self.result_of(f, params, plain);

        if matches!(f.kind, ExprKind::Closure { .. } | ExprKind::Function(_)) {
            self.asked_results.insert(f, (params.to_vec(), held.clone()));
        }

        held
    }
    /// The same for a closure that is lowered now.
    pub(super) fn own_result(&mut self, f: E<'a>, params: &[Ty], plain: &Ty) -> Ty {
        match self.asked_results.remove(&(f as *const _)) {
            Some((of, held)) if of == params && held == *plain => held,
            _ => self.result_of(f, params, plain),
        }
    }
    fn result_of(&mut self, f: E<'a>, params: &[Ty], plain: &Ty) -> Ty {
        let is_number = self.is_copy(plain);

        if is_number && !params.iter().any(|t| self.has_mut_inside(t)) {
            return plain.clone();
        }

        let held = self.tried(|l| {
            l.cx.ret.push(plain.clone());
            let outer = l.cx.returned.replace((l.cx.ret.len(), Vec::new()));
            let held = l.scoped(|l| match &f.kind {
                ExprKind::Closure { params: names, body, .. } => {
                    names.iter().zip(params).for_each(|(p, t)| drop(l.pat(p, t)));
                    l.held(body)
                }
                ExprKind::Function(arms) => l.held_arms(arms.iter().map(|a| (&a.pat, &a.body)), &params[0]),
                _ => l.given_by(f, params, plain),
            });
            l.cx.ret.pop();
            let (_, returned) = std::mem::replace(&mut l.cx.returned, outer)?;
            returned.into_iter().try_fold(held?, |all, t| same(&all, &t?))
        });

        if is_number && !held.as_ref().is_some_and(has_mut) {
            return plain.clone();
        }

        self.held_or_plain(held, plain)
    }

    fn held_or_plain(&mut self, held: Option<Ty>, plain: &Ty) -> Ty {
        let Some(held) = held else { return plain.clone() };
        let ty = filled(&held, plain);
        self.find_named(&ty);
        ty
    }

    /// Finds the types in this one, now that all of it is known.
    fn find_named(&mut self, t: &Ty) {
        match t {
            Ty::Ref(t) | Ty::RefMut(t) | Ty::Vector(t) | Ty::Option(t) | Ty::Future(t) | Ty::Lazy(t) => {
                self.find_named(t)
            }
            Ty::Map(a, b) | Ty::Result(a, b) => [a, b].into_iter().for_each(|t| self.find_named(t)),
            Ty::Tuple(ts) => ts.iter().for_each(|t| self.find_named(t)),
            Ty::Named(n, args) => {
                args.iter().for_each(|t| self.find_named(t));
                self.named(n, args.clone());
            }
            _ => {}
        }
    }

    /// What the function `f` gives for these arguments.
    fn given_by(&mut self, f: E<'a>, params: &[Ty], plain: &Ty) -> Option<Ty> {
        let mut args = Vec::new();

        for t in params {
            let name = self.fresh("arg");
            self.cx.vars.insert(name.clone(), Var { ty: t.clone(), mutable: false, param: None });
            args.push((None, Arg::Core(self.local(&name, &f.span))));
        }

        let ExprKind::Name(n) = &f.kind else {
            // An operator, such as `(+)`, can't lend.
            let can_lend = matches!(
                f.kind,
                ExprKind::Field(..)
                    | ExprKind::Call(..)
                    | ExprKind::Index(..)
                    | ExprKind::If { .. }
                    | ExprKind::IfLet { .. }
                    | ExprKind::Match { .. }
            );
            return can_lend.then(|| self.apply(f, args, Some(plain.clone()), f, None).ty);
        };

        match self.lookup(n) {
            Some(Entry::Var(core)) => {
                let x = self.local(&core, &f.span);
                Some(self.call_value(x, args, &f.span).ty)
            }
            _ => Some(self.apply(f, args, Some(plain.clone()), f, None).ty),
        }
    }

    /// Is this `return` in the closure whose type is looked for? Then its value is only asked
    /// for what it holds.
    pub(super) fn is_asked(&mut self, value: E<'a>) -> bool {
        if !self.cx.returned.as_ref().is_some_and(|(depth, _)| *depth == self.cx.ret.len()) {
            return false;
        }

        let held = self.held(value);
        self.cx.returned.iter_mut().for_each(|(_, all)| all.push(held.clone()));
        true
    }

    /// Lowers something only to see its type.
    pub(super) fn tried(&mut self, f: impl FnOnce(&mut Self) -> Option<Ty>) -> Option<Ty> {
        let before = self.so_far();
        let found = f(self).filter(|_| self.notes.errors.len() == before.errors);
        self.forget(before);
        found
    }

    /// Lowers something in a way that isn't always possible. `None` leaves everything as it was.
    pub(super) fn attempt<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let before = self.so_far();
        let found = f(self).filter(|_| self.notes.errors.len() == before.errors);

        if found.is_none() {
            self.forget(before);
        }

        found
    }

    fn so_far(&self) -> SoFar {
        SoFar {
            errors: self.notes.errors.len(),
            warnings: self.notes.warnings.len(),
            jobs: self.jobs.len(),
            asked: self.notes.asked.len(),
            dyns: self.notes.dyns.len(),
            index_places: self.notes.index_places.clone(),
            filled: self.notes.filled.clone(),
            twins: self.notes.twins.clone(),
        }
    }

    fn forget(&mut self, before: SoFar) {
        self.notes.errors.truncate(before.errors);
        self.notes.warnings.truncate(before.warnings);
        self.notes.asked[before.asked..].iter_mut().for_each(|(_, is_needed)| *is_needed = false);
        self.notes.dyns.truncate(before.dyns);
        self.notes.index_places = before.index_places;
        self.notes.filled = before.filled;
        self.notes.twins = before.twins;

        for job in self.jobs.split_off(before.jobs) {
            self.names.remove(&job.key);
            self.generic_names.retain(|_, (name, _)| *name != job.name);
        }
    }

    /// `Ty::Error` stands for a part that can be anything, like what is in a
    /// `None`. There is no answer if one branch gives a borrow and another a
    /// value.
    fn held(&mut self, e: E<'a>) -> Option<Ty> {
        let plain = self.type_of(e);
        Some(match &e.kind {
            ExprKind::Todo | ExprKind::Exit(_) => Ty::Error,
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
            ExprKind::Variant(n) if n == "None" && matches!(plain, Ty::Option(_)) => Ty::Option(bx(Ty::Error)),
            _ if self.is_copy(&plain) && !lends_mut(e) && !self.may_lend_mut(e, &mut Vec::new()) => plain,
            ExprKind::If { then, else_: Some(other), .. } => {
                let (then, other) = (self.held(then)?, self.held(other)?);
                same(&then, &other)?
            }
            ExprKind::IfLet { pat, value, then, else_: Some(other) } => {
                let of = self.subject(value, names_a_rest(pat)).ty;
                let (then, other) = (self.held_arms([(pat, &**then)].into_iter(), &of)?, self.held(other)?);
                same(&then, &other)?
            }
            ExprKind::Match { scrutinee, arms } => {
                let of = self.subject(scrutinee, arms.iter().any(|arm| names_a_rest(&arm.pat))).ty;
                self.held_arms(arms.iter().map(|a| (&a.pat, &a.body)), &of)?
            }
            ExprKind::Array(items) => vector(self.held_all(items.iter())?),
            ExprKind::Tuple(items) => Ty::Tuple(items.iter().map(|x| self.held_part(x)).collect::<Option<_>>()?),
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
                    Ty::Option(bx(self.held_part(&x.value)?))
                }
                (ExprKind::Name(n) | ExprKind::Variant(n), [x], Ty::Result(..)) if n == "Ok" => {
                    Ty::Result(bx(self.held_part(&x.value)?), bx(Ty::Error))
                }
                (ExprKind::Name(n) | ExprKind::Variant(n), [x], Ty::Result(..)) if n == "Err" => {
                    Ty::Result(bx(Ty::Error), bx(self.held_part(&x.value)?))
                }
                (ExprKind::Variant(n) | ExprKind::Field(_, n), xs, Ty::Named(of, _)) if self.has_variant(of, n) => {
                    let given = xs.iter().enumerate().map(|(i, x)| (i.to_string(), &x.value)).collect();
                    self.held_named(plain.clone(), n, given)?
                }
                // Lowering a variant asks for this type again.
                (ExprKind::Variant(_), ..) => plain,
                _ => self.expr(e, None).ty,
            },
            // Nothing says yet what a `Tree.End` has in its other variants.
            ExprKind::Variant(n) | ExprKind::Field(_, n) if matches!(&plain, Ty::Named(of, _) if self.has_variant(of, n)) => {
                self.held_named(plain, n, vec![])?
            }
            ExprKind::Struct { name, fields } => {
                let given = fields.iter().map(|(n, x)| (n.clone(), x)).collect();
                self.held_named(plain, name[0].trim_start_matches('.'), given)?
            }
            // It is there until the program ends, so it can be a borrow too.
            _ if is_written_text(e) => Ty::Error,
            ExprKind::RecordUpdate { .. } | ExprKind::Str(_) | ExprKind::Bytes(_) => plain,
            _ => {
                let x = self.expr(e, None);

                // A number is read where it is, and only a `&mut` that comes from a call is new.
                if self.is_copy(&plain) && (is_place(&x) || !has_mut(&x.ty)) {
                    plain
                } else {
                    x.ty
                }
            }
        })
    }

    /// The same for a part of a value that is built. A `&mut` in a field or an item stays one
    /// there, also for a number. A name for one is a number by itself, so that is copied.
    fn held_part(&mut self, e: E<'a>) -> Option<Ty> {
        let ty = self.mut_place(e).or_else(|| self.held(e));
        self.keep_guard(e);
        ty
    }

    /// What a call gives, if that is a `&mut`.
    pub(super) fn mut_given(&mut self, e: E<'a>) -> Option<Expr> {
        let is_call = matches!(e.kind, ExprKind::Call(..) | ExprKind::Field(..));

        if !is_call || !self.may_lend_mut(e, &mut Vec::new()) {
            return None;
        }

        let before = self.so_far();
        let x = self.expr(e, None);

        if matches!(x.ty, Ty::RefMut(_)) && !is_place(&x) {
            return Some(x);
        }

        self.keep_guard(e);
        self.forget(before);
        None
    }

    /// The type of a field or an item, if that is a `&mut`.
    fn mut_place(&mut self, e: E<'a>) -> Option<Ty> {
        if !matches!(e.kind, ExprKind::Field(..) | ExprKind::Index(..)) || !self.may_lend_mut(e, &mut Vec::new()) {
            return None;
        }

        let ty = self.tried(|l| Some(l.expr(e, None).ty))?;
        (matches!(ty, Ty::RefMut(_)) && borrow_there(&ty).is_none()).then_some(ty)
    }

    /// Is there a `&mut` in this type, or in the fields of its structs?
    pub(super) fn has_mut_inside(&mut self, t: &Ty) -> bool {
        let mut types = vec![t.clone()];
        let mut i = 0;

        while let Some(t) = types.get(i).cloned() {
            if has_mut(&t) {
                return true;
            }

            let parts: Vec<Ty> = match &t {
                Ty::Ref(t) | Ty::Vector(t) | Ty::Option(t) | Ty::Future(t) | Ty::Lazy(t) => vec![(**t).clone()],
                Ty::Map(a, b) | Ty::Result(a, b) => vec![(**a).clone(), (**b).clone()],
                Ty::Tuple(ts) => ts.clone(),
                Ty::Named(n, _) if !is_rust(&t) && !is_dyn(n) => {
                    self.variants(&t).into_iter().flat_map(|v| v.fields).map(|f| f.ty).collect()
                }
                _ => Vec::new(),
            };

            for part in parts {
                if !types.contains(&part) {
                    types.push(part);
                }
            }

            i += 1;
        }

        false
    }

    /// Can there be a `&mut` in the value of `e`, though none is written there? This only
    /// looks at names, since lowering each number of nested branches twice would take long.
    /// `inner` has the names that `e` itself binds.
    fn may_lend_mut(&mut self, e: E<'a>, inner: &mut Vec<String>) -> bool {
        match &e.kind {
            ExprKind::Name(n) if inner.contains(n) => true,
            ExprKind::Name(n) => match self.lookup(n) {
                Some(Entry::Var(core)) => {
                    let ty = self.cx.vars[&core].ty.clone();
                    matches!(ty, Ty::Fn(..) | Ty::Stored(_)) || self.has_mut_inside(&ty)
                }
                Some(Entry::Fn(f)) => gives_mut(f.def),
                _ => self.t.free_fns.get(n).is_some_and(|f| gives_mut(f)),
            },
            ExprKind::Ref { mutable, .. } => *mutable,
            ExprKind::Array(items) | ExprKind::Tuple(items) => items.iter().any(|x| self.may_lend_mut(x, inner)),
            ExprKind::Struct { fields, .. } => fields.iter().any(|f| self.may_lend_mut(&f.1, inner)),
            ExprKind::Field(of, name) => self.lending.contains(name) || self.may_lend_mut(of, inner),
            ExprKind::Call(f, args) => {
                let def = match &f.kind {
                    ExprKind::Name(n) if inner.contains(n) => None,
                    ExprKind::Name(n) => match self.lookup(n) {
                        Some(Entry::Fn(f)) => Some(f.def),
                        Some(_) => None,
                        None => self.t.free_fns.get(n).copied(),
                    },
                    _ => None,
                };

                // `let double (n: u32) : u32` gives no `&mut`, whatever it gets.
                if def.is_some_and(|f| !gives_mut(f) && f.ret.as_ref().is_some_and(|t| !mentions(t, &f.generics))) {
                    return false;
                }

                self.may_lend_mut(f, inner) || args.iter().any(|a| self.may_lend_mut(&a.value, inner))
            }
            ExprKind::Index(of, _) => self.may_lend_mut(of, inner),
            ExprKind::Move(e) | ExprKind::Unsafe(e) | ExprKind::Await(e) | ExprKind::Try { expr: e, .. } => {
                self.may_lend_mut(e, inner)
            }
            ExprKind::Closure { .. } | ExprKind::Function(_) => true,
            ExprKind::If { then, else_: Some(other), .. } => {
                self.may_lend_mut(then, inner) || self.may_lend_mut(other, inner)
            }
            ExprKind::IfLet { pat, then, else_: Some(other), .. } => {
                check::bound_by(pat, inner);
                self.may_lend_mut(then, inner) || self.may_lend_mut(other, inner)
            }
            ExprKind::Match { arms, .. } => arms.iter().any(|a| {
                check::bound_by(&a.pat, inner);
                self.may_lend_mut(&a.body, inner)
            }),
            ExprKind::Block(stmts) => {
                for s in stmts {
                    match s {
                        ast::Stmt::Let { pat, .. } => check::bound_by(pat, inner),
                        ast::Stmt::Fns { fns, .. } => inner.extend(fns.iter().map(|f| f.name.clone())),
                        _ => {}
                    }
                }

                matches!(stmts.last(), Some(ast::Stmt::Expr(e)) if self.may_lend_mut(e, inner))
            }
            _ => false,
        }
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
            let held = self.held_part(x)?;
            let written = fields.iter().find(|f| f.0 == name)?.1;
            find_args(written, &held, generics, &mut found)?;
        }

        let is_known = found.iter().zip(args).all(|(t, plain)| filled(t, plain) == *t);
        Some(if is_known { self.named(of, found) } else { Ty::Named(of.clone(), found) })
    }

    fn held_all(&mut self, all: impl Iterator<Item = E<'a>>) -> Option<Ty> {
        let mut found = Ty::Error;

        for e in all {
            found = same(&found, &self.held_part(e)?)?;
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

/// Is there a `&mut` in this type? What a struct has in its fields doesn't count.
pub(super) fn has_mut(t: &Ty) -> bool {
    match t {
        Ty::RefMut(_) => true,
        Ty::Option(t) | Ty::Vector(t) | Ty::Future(t) | Ty::Lazy(t) => has_mut(t),
        Ty::Map(a, b) | Ty::Result(a, b) => has_mut(a) || has_mut(b),
        Ty::Tuple(ts) | Ty::Named(_, ts) => ts.iter().any(has_mut),
        _ => false,
    }
}

/// Does its result have a `&mut`, as far as is written?
pub(super) fn gives_mut(f: &FnDef) -> bool {
    fn is_mut(t: &Type) -> bool {
        match t {
            Type::Ref { mutable, inner, .. } => *mutable || is_mut(inner),
            Type::Option(t) | Type::Array { elem: t, .. } | Type::Slice(t) => is_mut(t),
            Type::Tuple(ts) | Type::Path { args: ts, .. } => ts.iter().any(is_mut),
            _ => false,
        }
    }
    f.ret.as_ref().is_none_or(is_mut)
}

/// Can it stand for a borrow and for a value? `""` and `None` can, and a pair with one of them.
pub(super) fn can_be_lent(e: E) -> bool {
    match &e.kind {
        ExprKind::Tuple(parts) => parts.iter().any(|e| can_be_lent(e)),
        _ => is_written_text(e) || empty::is_empty(e),
    }
}

/// The type of such a start if it is a borrow.
pub(super) fn lent_start(e: E, plain: &Ty) -> Ty {
    match (&e.kind, plain) {
        (ExprKind::Tuple(parts), Ty::Tuple(ts)) => {
            Ty::Tuple(parts.iter().zip(ts).map(|(e, t)| lent_start(e, t)).collect())
        }
        (ExprKind::Name(n) | ExprKind::Variant(n), Ty::Option(t)) if n == "None" => option((**t).clone().by_ref()),
        _ if is_written_text(e) => plain.clone().by_ref(),
        _ => plain.clone(),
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
        (Type::Path { args, .. }, Ty::Vector(t) | Ty::Option(t) | Ty::Future(t) | Ty::Lazy(t)) => {
            (args.iter().collect(), vec![&**t])
        }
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
        (Ty::Lazy(a), Ty::Lazy(b)) => Ty::Lazy(one(a, b)?),
        (Ty::Result(a, b), Ty::Result(c, d)) => Ty::Result(one(a, c)?, one(b, d)?),
        (Ty::Tuple(a), Ty::Tuple(b)) => Ty::Tuple(a.iter().zip(b).map(|(a, b)| same(a, b)).collect::<Option<_>>()?),
        (Ty::Named(n, a), Ty::Named(m, b)) if n == m => {
            Ty::Named(n.clone(), a.iter().zip(b).map(|(a, b)| same(a, b)).collect::<Option<_>>()?)
        }
        (Ty::Stored(f), t) | (t, Ty::Stored(f)) if **f == *t => Ty::Stored(f.clone()),
        _ if a == b => a.clone(),
        _ => return None,
    })
}
/// With the parts of `plain` where nothing is known.
fn filled(t: &Ty, plain: &Ty) -> Ty {
    let one = |a: &Ty, b: &Ty| bx(filled(a, b));

    match (t, plain) {
        (Ty::Error, _) => plain.clone(),
        (Ty::Fn(..), Ty::Stored(_)) => t.clone().stored(),
        (Ty::Option(a), Ty::Option(b)) => Ty::Option(one(a, b)),
        (Ty::Vector(a), Ty::Vector(b)) => Ty::Vector(one(a, b)),
        (Ty::Future(a), Ty::Future(b)) => Ty::Future(one(a, b)),
        (Ty::Lazy(a), Ty::Lazy(b)) => Ty::Lazy(one(a, b)),
        (Ty::Result(a, b), Ty::Result(c, d)) => Ty::Result(one(a, c), one(b, d)),
        (Ty::Tuple(a), Ty::Tuple(b)) => Ty::Tuple(a.iter().zip(b).map(|(a, b)| filled(a, b)).collect()),
        (Ty::Named(n, a), Ty::Named(m, b)) if n == m => {
            // A type of a crate has a `fun` itself, and not a stored one.
            let is_as_it_is = |a: &Ty| is_rust(t) && matches!(a, Ty::Fn(..));
            let one = |(a, b): (&Ty, &Ty)| if is_as_it_is(a) { a.clone() } else { filled(a, b) };
            Ty::Named(n.clone(), a.iter().zip(b).map(one).collect())
        }
        _ => t.clone(),
    }
}
