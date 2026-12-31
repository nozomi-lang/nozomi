//! Works out the constants of a program, so that one that stops is an error here and not when the
//! program runs.

use super::names::refs_expr;
use super::*;
use crate::eval::{type_last_name, work_out};

pub struct Constant<'a> {
    pub name: &'a str,
    pub value: &'a Expr,
    span: Span,
    is_local: bool,
    /// The constants that it mentions, by their places in `Checker::constants`.
    pub uses: Vec<usize>,
    /// Can it be worked out here?
    pub is_plain: bool,
}

/// These do more than give a value, or can take any time and memory.
const NOT_NOW: [&str; 7] = ["print", "eprint", "Io", "Intrinsics", "Task", "repeat", "filled"];

impl<'a> Checker<'a> {
    /// Notes a `const`, unless it is a variable in disguise: `const X = n - 4` in a function with
    /// an `n`.
    pub(super) fn note_constant(
        &mut self,
        name: &'a str,
        value: &'a Expr,
        span: &Span,
        is_local: bool,
    ) -> Option<usize> {
        let mut names = Vec::new();
        refs_expr(value, &mut names, &mut Vec::new());
        let mut uses = Vec::new();

        for name in names {
            match self.scopes.iter().rev().enumerate().find_map(|(i, scope)| Some((i, scope.get(&name)?))) {
                Some((_, Binding { constant: Some(n), .. })) => uses.push(*n),
                Some((i, _)) if i + 1 < self.scopes.len() => return None,
                _ => {}
            }
        }

        self.constants.push(Constant { name, value, span: span.clone(), is_local, uses, is_plain: false });
        Some(self.constants.len() - 1)
    }

    /// Reports each constant that stops. Gives the names of those at the top of a file that only
    /// the program itself can work out, and does at its start.
    pub(super) fn check_constants(&mut self, file: &File, typed: &Typed, facts: &Facts) -> Vec<String> {
        let mut all = std::mem::take(&mut self.constants);
        let is_library = |at: &Span| file.library.iter().any(|part| part.contains(&at.start));

        if !all.iter().any(|c| !is_library(&c.span) && !is_literal(c.value)) {
            return Vec::new();
        }

        let impls = file.items.iter().filter_map(|item| match item {
            Stmt::Impl(d) if !is_library(&d.span) => {
                Some((type_last_name(d.trait_name.as_ref()?)?, type_last_name(&d.ty)?))
            }
            _ => None,
        });
        let (drops, by_hand): (Vec<_>, Vec<_>) = impls.partition(|(tr, _)| tr == "Drop");
        let by_hand: HashSet<String> = by_hand.into_iter().map(|(_, of)| of).collect();
        let is_built_in = |e: &Expr| typed.exprs.get(&(e as *const _)).is_none_or(|t| !has_any(t, &by_hand));

        for i in 0..all.len() {
            let (mut names, mut members) = (Vec::new(), Vec::new());
            refs_expr(all[i].value, &mut names, &mut members);
            all[i].is_plain = all[i].uses.iter().all(|n| all[*n].is_plain)
                && !names.iter().chain(&members).any(|name| NOT_NOW.contains(&name.as_str()))
                && !names.iter().any(|name| name.starts_with("Rust."))
                && is_plain(all[i].value, &is_built_in);
        }

        let parts: Vec<Span> = all.iter().filter(|c| c.is_plain).map(|c| c.value.span.clone()).collect();
        let mut errors = work_out(file, &all, facts.within(&parts));

        // The interpreter doesn't know all that a program can do.
        if errors.iter().any(Option::is_some) && crate::must_build::must_build(file) {
            all.iter_mut().zip(&mut errors).for_each(|(c, e)| c.is_plain &= e.take().is_none());
        }

        for (c, e) in all.iter().zip(errors) {
            let Some(e) = e else { continue };
            let why = e.msg.split(" (").next().unwrap_or(&e.msg);
            let is_inside = c.value.span.start <= e.span.start && e.span.end <= c.value.span.end;
            let at = if is_inside { &e.span } else { &c.span };
            let name = crate::link::short_name(c.name);
            self.error("const-stops", at, format!("this constant can't be made: {why}")).label =
                Some(format!("`{name}` is worked out before the program runs"));
        }

        let own = file.items.iter().filter_map(|item| match item {
            Stmt::Struct(s) => Some(s.name.clone()),
            Stmt::Enum(e) => Some(e.name.clone()),
            _ => None,
        });
        let own: HashSet<String> = own.collect();
        // A constant is there for ever, so no `drop` may run at the start.
        let may_drop = |c: &Constant| !drops.is_empty() && has_any(&typed.exprs[&(c.value as *const _)], &own);
        let late = all
            .iter()
            .filter(|c| !c.is_plain && !c.is_local && !is_library(&c.span) && !is_fun(c.value) && !may_drop(c));
        late.map(|c| c.name.to_string()).collect()
    }
}

fn is_literal(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Unit | ExprKind::Bool(_) | ExprKind::Int(..) | ExprKind::Float(..) | ExprKind::Char(_) => true,
        ExprKind::Str(parts) => parts.iter().all(|p| matches!(p, StrPart::Text(_))),
        ExprKind::Array(items) | ExprKind::Tuple(items) => items.iter().all(is_literal),
        _ => false,
    }
}

/// Nothing of it runs before someone calls it.
fn is_fun(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Closure { .. } | ExprKind::Function(_))
}

fn has_any(t: &Ty, types: &HashSet<String>) -> bool {
    match t {
        Ty::Con(n, args) => types.contains(n) || args.iter().any(|t| has_any(t, types)),
        Ty::Tuple(items) => items.iter().any(|t| has_any(t, types)),
        _ => false,
    }
}

/// Is this surely done soon, whatever its values are? A loop may not be, nor a function that the
/// program has for an operator of its types.
fn is_plain(e: &Expr, fits: &dyn Fn(&Expr) -> bool) -> bool {
    let plain = |e: &Expr| is_plain(e, fits);
    let some = |e: &Option<Box<Expr>>| e.as_ref().is_none_or(|e| is_plain(e, fits));
    let arms = |arms: &[Arm]| arms.iter().all(|arm| arm.guard.as_ref().is_none_or(plain) && plain(&arm.body));

    fits(e)
        && match &e.kind {
            ExprKind::Unit
            | ExprKind::Bool(_)
            | ExprKind::Int(..)
            | ExprKind::Float(..)
            | ExprKind::Char(_)
            | ExprKind::Bytes(_)
            | ExprKind::Name(_)
            | ExprKind::Variant(_)
            | ExprKind::End => true,
            ExprKind::Str(parts) => parts.iter().all(|part| match part {
                StrPart::Text(_) => true,
                // `:>1000000` makes a long text.
                StrPart::Hole { expr, spec } => plain(expr) && spec.as_ref().is_none_or(|spec| spec.len() < 6),
            }),
            ExprKind::Field(a, _)
            | ExprKind::Unary(_, a)
            | ExprKind::Dyn(a)
            | ExprKind::Move(a)
            | ExprKind::Ref { expr: a, .. }
            | ExprKind::Closure { body: a, .. } => plain(a),
            ExprKind::Call(f, args) => plain(f) && args.iter().all(|a| plain(&a.value)),
            ExprKind::Binary(_, a, b) => plain(a) && plain(b),
            ExprKind::Index(a, at) => {
                plain(a)
                    && match &at.kind {
                        ExprKind::Range { start, end, .. } => plain(start) && plain(end),
                        _ => plain(at),
                    }
            }
            ExprKind::Range { start, end, .. } => is_small(start) && is_small(end),
            ExprKind::Tuple(items) | ExprKind::Array(items) => items.iter().all(plain),
            ExprKind::Struct { fields, .. } => fields.iter().all(|(_, e)| plain(e)),
            ExprKind::RecordUpdate { base, fields } => plain(base) && fields.iter().all(|(_, e)| plain(e)),
            ExprKind::Function(all) => arms(all),
            ExprKind::Block(stmts) => stmts.iter().all(|s| match s {
                Stmt::Expr(e) | Stmt::Let { value: e, else_: None, .. } => plain(e),
                _ => false,
            }),
            ExprKind::If { cond, then, else_ } => plain(cond) && plain(then) && some(else_),
            ExprKind::IfLet { value, then, else_, .. } => plain(value) && plain(then) && some(else_),
            ExprKind::Match { scrutinee, arms: all } => plain(scrutinee) && arms(all),
            _ => false,
        }
}

fn is_small(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Int(n, _) if n < 1000.into())
}
