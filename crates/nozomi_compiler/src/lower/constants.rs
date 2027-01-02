//! Constants that a crate for Rust code has. A `pub const` there can be a number, text as
//! a `&str`, a list as a `&[T]`, and structs and enums of numbers. What needs memory of its
//! own is a function that gives it.

use super::*;
use crate::builtins::{int_neg, int_op};
use crate::check::int_range;
use crate::constants::KEPT;
use crate::rust_crates::{Path, Text};
use crate::Whole;

/// The constants with the numbers in `wanted`, each with those of its function that it can use.
pub(super) fn each_with_what_it_sees<'a>(all: &[Constant<'a>], wanted: &[usize]) -> Vec<Rc<LocalConst<'a>>> {
    let mut made: Vec<Rc<LocalConst>> = Vec::new();

    // A constant only uses those before it.
    for c in all {
        let uses = c.uses.iter().filter(|n| all[**n].is_local);
        let around = uses.map(|n| (all[*n].name.to_string(), Entry::Const(made[*n].clone()))).collect();
        let identity = format!("{}", made.len());
        made.push(Rc::new(LocalConst { ty: c.ty, value: c.value.on_its_own_line(), around, identity }));
    }

    wanted.iter().map(|n| made[*n].clone()).collect()
}

impl<'a> Lowerer<'a> {
    /// The function that gives the value of a constant.
    pub(super) fn worked_out(&mut self, number: usize, c: &LocalConst<'a>) -> Function {
        self.start_names();
        self.cx = Ctx { scopes: vec![c.around.clone()], ..Ctx::default() };
        let x = self.constant_value(c.ty, c.value);
        functions::made_function(format!("constant_{number}"), vec![], x)
    }

    pub(super) fn constant(&mut self, name: &str, span: &Span) -> (ListedFn, Option<Function>) {
        let (ty, value) = self.consts[name];
        self.start_names();
        self.cx = Ctx { scopes: vec![HashMap::new()], ..Ctx::default() };
        let x = self.global_constant(name, ty, value);
        let (core, ret) = (self.function_name(crate::link::short_name(name), ""), x.ty.clone());
        let constant = self.settled(&x, false);
        let listed = ListedFn { constant, ..ListedFn::new(core, vec![], ret, span) };

        if listed.constant.is_some() {
            return (listed, None);
        }

        let written = Some(crate::link::short_name(name).into());
        let f = Function { written, ..functions::made_function(listed.core.clone(), vec![], x) };
        (listed, Some(f))
    }

    /// The constants that nothing could work out before, for the start of `main`: if one stops, it
    /// does so there, whether the program uses it or not.
    pub(super) fn late_constants(&mut self) -> Vec<Stmt> {
        let scopes = std::mem::replace(&mut self.cx.scopes, vec![HashMap::new()]);
        let mut all = Vec::new();

        for name in self.t.late_constants.clone() {
            let (ty, value) = self.consts[&name];
            let x = self.global_constant(&name, ty, value);

            if !matches!(&x.kind, Kind::Rust(f, _) if f.is_constant) {
                all.push(Stmt::Expr(self.made_once(x, &name)));
            }
        }

        self.cx.scopes = scopes;
        all
    }

    /// The same for all constants of the program, also one that nothing uses.
    pub(super) fn constants_of_rust(&mut self, file: &ast::File) {
        let is_library = |at: &Span| file.library.iter().any(|part| part.contains(&at.start));

        for item in &file.items {
            if let ast::Stmt::Const { name, span, .. } = item {
                if !is_library(span) {
                    let (ty, value) = self.consts[name];
                    self.cx = Ctx { scopes: vec![HashMap::new()], ..Ctx::default() };
                    self.global_constant(name, ty, value);
                }
            }
        }
    }

    /// The constants outside of functions whose type is written, for `lengths.rs`.
    pub(super) fn constants_with_types(&mut self, file: &ast::File) {
        let is_library = |at: &Span| file.library.iter().any(|part| part.contains(&at.start));
        let errors = self.notes.errors.len();

        let vals = file.items.iter().filter_map(|i| if let ast::Stmt::Val(v) = i { Some(v) } else { None });
        let listed: HashMap<&str, &Type> = vals.map(|v| (v.name.as_str(), &v.ret)).collect();

        for item in &file.items {
            let ast::Stmt::Const { name, span, .. } = item else { continue };
            let (ty, value) = self.consts[name];

            if let Some(says) = ty.or(listed.get(name.as_str()).copied()).filter(|_| !is_library(span)) {
                self.cx = Ctx { scopes: vec![HashMap::new()], ..Ctx::default() };
                let x = self.constant_value(ty, value);
                self.typed_constants.push((says.clone(), x));
            }
        }

        // What is wrong with one is said where the program uses it.
        self.notes.errors.truncate(errors);
    }

    /// A `const` in a function: each use of it is its value, as outside. What can stop in it does so
    /// here, whether something uses it or not.
    #[inline(never)]
    pub(super) fn local_constant(&mut self, name: &str, ty: Option<&'a Type>, value: E<'a>) -> Option<Stmt> {
        let mut around = HashMap::new();

        for (name, entry) in self.cx.scopes.iter().flatten() {
            if matches!(entry, Entry::Const(_)) {
                around.insert(name.clone(), entry.clone());
            } else {
                around.remove(name);
            }
        }

        let x = self.in_scope(around.clone(), |l| l.global_constant(name, ty, value));

        if let Some(ty) = ty.filter(|_| self.t.writes_length) {
            self.typed_constants.push((ty.clone(), x.clone()));
        }

        // A generic function has one for each set of types.
        let identity = format!("{:?} {:?}", value.span, self.cx.key);
        let constant = Entry::Const(Rc::new(LocalConst { ty, value, around, identity: identity.clone() }));
        self.cx.scopes.last_mut().unwrap().insert(name.into(), constant);
        let is_late = self.t.late_in_functions.contains(&(value as *const _));
        let is_of_rust = matches!(&x.kind, Kind::Rust(f, _) if f.is_constant);
        (is_late && !is_of_rust).then(|| Stmt::Expr(self.made_once(x, &identity)))
    }

    /// The use at `at` of a constant of the whole program.
    pub(super) fn used_constant(&mut self, name: &str, ty: Option<&'a Type>, value: E<'a>, at: &Span) -> Expr {
        let all = LocalConst { ty, value, around: HashMap::new(), identity: name.into() };
        self.used_local_constant(name, &all, at)
    }
    /// The same of one that sees only the constants around it.
    pub(super) fn used_local_constant(&mut self, name: &str, c: &LocalConst<'a>, at: &Span) -> Expr {
        let before = self.atomics;
        let mut x = self.in_scope(c.around.clone(), |l| l.global_constant(name, c.ty, c.value));

        // An error about it is one about this use. What stops in it stops there.
        if !matches!(x.kind, Kind::Arith(..) | Kind::Neg(..) | Kind::Index(..)) {
            x.span = at.clone();
        }

        let name = crate::link::written_name(name).to_string();
        let used = UsedConstant { name, at: at.clone(), has_atomic: self.atomics > before };
        self.constants.insert(x.span.clone(), used);
        self.made_once(x, &c.identity)
    }

    /// Marks the value of a constant that takes some work, so that `nozomi run` makes it once.
    fn made_once(&mut self, x: Expr, identity: &str) -> Expr {
        let is_marked = matches!(x.kind, Kind::Std(KEPT, _));

        if !self.keeps_constants || is_marked || self.is_written(&x) || !self.can_be_shared(&x) {
            return x;
        }

        let (ty, span) = (x.ty.clone(), x.span.clone());
        let identity = ex(Kind::Str(identity.into()), Ty::Str, &span);
        ex(Kind::Std(KEPT, vec![x, identity]), ty, &span)
    }

    /// Is there nothing to work out in it but numbers? Such a list is a part of the program itself:
    /// see `constants::lend`.
    fn is_written(&mut self, x: &Expr) -> bool {
        match &x.kind {
            Kind::Closure { .. } => true,
            Kind::Vector(_) | Kind::Tuple(_) | Kind::Struct(_) | Kind::Variant(..) => {
                let mut is_written = !self.has_box(&x.ty);
                x.parts_ref(&mut |part| {
                    is_written &= !matches!(part.kind, Kind::Closure { .. }) && self.is_written(part);
                });
                is_written
            }
            Kind::Arith(..) | Kind::Neg(_) | Kind::Not(_) | Kind::Ref(_) | Kind::Range(..) => {
                let mut is_written = true;
                x.parts_ref(&mut |part| is_written &= self.is_written(part));
                is_written
            }
            Kind::Unit | Kind::Bool(_) | Kind::Int(_) | Kind::Float(_) | Kind::Char(_) => true,
            Kind::Str(_) | Kind::Limit(_) => true,
            _ => false,
        }
    }

    /// Can all uses share this value? Each use of an `Atomic` has its own, and a program can count
    /// the values that end with a `drop`.
    fn can_be_shared(&mut self, x: &Expr) -> bool {
        let is_open = |_: &mut Self, t: &Ty| match t {
            Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Str | Ty::Lanes(..) => false,
            Ty::Fn(..) | Ty::Stored(_) | Ty::Vector(_) | Ty::Option(_) | Ty::Ref(_) | Ty::Tuple(_) => false,
            Ty::Map(..) | Ty::Result(..) => false,
            Ty::Named(name, _) => is_rust(t) || is_dyn(name),
            _ => true,
        };
        !self.has_part(&x.ty, &is_open, &mut HashSet::new()) && !self.ends_something(x)
    }
    fn ends_something(&mut self, x: &Expr) -> bool {
        let mut ends = self.has_part(&x.ty, &|l, t| l.has_drop(t), &mut HashSet::new());
        x.parts_ref(&mut |part| ends = ends || self.ends_something(part));
        ends
    }

    fn in_scope<T>(&mut self, scope: HashMap<String, Entry<'a>>, f: impl FnOnce(&mut Self) -> T) -> T {
        let scopes = std::mem::replace(&mut self.cx.scopes, vec![scope]);
        let x = f(self);
        self.cx.scopes = scopes;
        x
    }

    /// What a use of a constant is.
    pub(super) fn global_constant(&mut self, name: &str, ty: Option<&Type>, value: E<'a>) -> Expr {
        let mut x = self.constant_value(ty, value);

        if self.crates.is_used() {
            self.worked_out_by_rust(name, &mut x);
        }

        x
    }

    /// Marks each call of a crate in this constant, so that `rustc` works it out and no use of it
    /// does.
    fn worked_out_by_rust(&mut self, constant: &str, x: &mut Expr) {
        if let Some(call) = in_rust(x) {
            *x = call;
        }

        if matches!(x.kind, Kind::Closure { .. }) {
            return;
        }

        if !uses_rust(x) {
            return x.parts(&mut |part| self.worked_out_by_rust(constant, part));
        }

        x.parts(&mut |part| self.settle(part));
        let Kind::Rust(f, _) = &mut x.kind else { unreachable!() };
        f.is_constant = true;

        if !self.rust_constants.iter().any(|(_, other)| other.span == x.span) {
            self.rust_constants.push((constant.to_string(), x.clone()));
        }
    }

    fn settle(&mut self, x: &mut Expr) {
        if let Some(settled) = self.settled(x, false) {
            *x = settled;
        } else if let Some(call) = in_rust(x) {
            *x = call;
            self.settle(x);
        } else {
            x.parts(&mut |part| self.settle(part));
        }
    }

    /// What a use of a constant is. If its type has a `&`, as in `[&String; 3]`, it holds borrows.
    pub(super) fn constant_value(&mut self, ty: Option<&Type>, value: E<'a>) -> Expr {
        let Some(ty) = ty.filter(|ty| borrows::has_borrow(ty)) else {
            let x = self.expr(value, None);
            return self.take(x);
        };

        let found = self.type_of(value);
        let want = self.with_borrows(ty, found);
        self.tail(value, &want)
    }

    /// The value without anything to work out, if Rust can have it as a constant. `in_type`:
    /// it is in a struct or an enum, whose text is a `String`.
    fn settled(&mut self, e: &Expr, in_type: bool) -> Option<Expr> {
        let kind = match &e.kind {
            Kind::Unit | Kind::Bool(_) | Kind::Int(_) | Kind::Char(_) | Kind::Float(_) | Kind::Limit(_) => {
                e.kind.clone()
            }
            Kind::Str(_) if !in_type => e.kind.clone(),
            Kind::Vector(xs) if !in_type => Kind::Vector(self.all_settled(xs, false)?),
            Kind::Tuple(xs) => Kind::Tuple(self.all_settled(xs, in_type)?),
            Kind::Variant(name, xs) if matches!(e.ty, Ty::Option(_)) => {
                Kind::Variant(name.clone(), self.all_settled(xs, in_type)?)
            }
            Kind::Variant(name, xs) if !self.has_box(&e.ty) => Kind::Variant(name.clone(), self.all_settled(xs, true)?),
            Kind::Struct(fields) if !self.has_box(&e.ty) && !self.crates.is_hidden(&e.ty) => {
                let settled = fields.iter().map(|(name, x)| Some((name.clone(), self.settled(x, true)?)));
                Kind::Struct(settled.collect::<Option<_>>()?)
            }
            // The fields by name first, then the variant with them in order.
            Kind::Block(stmts, Some(last)) if !self.has_box(&e.ty) => {
                let Kind::Variant(name, parts) = &last.kind else { return None };
                let mut fields = HashMap::new();

                for s in stmts {
                    let Stmt::Let { pat: Pat::Bind(name, ..), value, else_: None } = s else { return None };
                    fields.insert(name, self.settled(value, true)?);
                }

                let field = |x: &Expr| {
                    let x = if let Kind::Copy(x) | Kind::Move(x) = &x.kind { x } else { x };
                    if let Kind::Local(n) = &x.kind {
                        fields.remove(n)
                    } else {
                        None
                    }
                };
                Kind::Variant(name.clone(), parts.iter().map(field).collect::<Option<_>>()?)
            }
            Kind::Neg(x) => match (self.settled(x, in_type)?.kind, &e.ty) {
                (Kind::Int(n), Ty::Int(ty)) => Kind::Int(int_neg(n, ty)?),
                (Kind::Float(n), _) => Kind::Float(-n),
                _ => return None,
            },
            Kind::Arith(op, a, b, _) => {
                let [a, b] = [a, b].map(|x| self.settled(x, in_type));
                Kind::Int(whole(*op, &a?, &b?)?)
            }
            _ => return None,
        };
        Some(Expr { kind, ..e.clone() })
    }
    fn all_settled(&mut self, xs: &[Expr], in_type: bool) -> Option<Vec<Expr>> {
        xs.iter().map(|x| self.settled(x, in_type)).collect()
    }
    fn has_box(&mut self, t: &Ty) -> bool {
        self.variants(t).iter().flat_map(|v| &v.fields).any(|f| f.boxed)
    }
}

/// Is this a call of a crate that is more than a variant or a struct?
fn uses_rust(x: &Expr) -> bool {
    let Kind::Rust(f, xs) = &x.kind else { return false };
    !matches!(f.path, Path::Variant(..) | Path::Record(..)) || xs.iter().any(uses_rust)
}
/// `NonZeroU32.new 3 |> .unwrap` as Rust writes it, so that `rustc` finds one that stops.
fn in_rust(x: &Expr) -> Option<Expr> {
    let Kind::Std(name @ ("option.unwrap" | "option.expect"), xs) = &x.kind else { return None };
    let Kind::Rust(f, _) = &xs[0].kind else { return None };
    let RustTy::Option(t) = &f.ret else { return None };
    let text = RustTy::Ref(false, RustTy::Text(Text::Str).boxed());
    let params = [f.ret.clone(), text].into_iter().take(xs.len()).collect();
    let path = Path::Method(f.ret.clone(), None, name.trim_start_matches("option.").into());
    Some(rust_calls::made(path, params, xs.clone(), (**t).clone(), x.ty.clone(), &x.span))
}

/// `a op b` on two whole numbers, unless it overflows.
pub(crate) fn whole(op: BinOp, a: &Expr, b: &Expr) -> Option<Whole> {
    let Ty::Int(ty) = a.ty else { return None };
    let limit = |e: &Expr| match &e.kind {
        Kind::Int(n) => Some(*n),
        Kind::Limit("MIN") => Some(int_range(ty).0),
        Kind::Limit("MAX") => Some(int_range(ty).1),
        _ => None,
    };
    int_op(op, limit(a)?, limit(b)?, ty)
}
