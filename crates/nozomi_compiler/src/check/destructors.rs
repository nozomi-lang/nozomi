//! The `drop` of an `impl Drop`, which only the end of a value may call. A
//! call by hand would be the first of two.

use super::*;
use crate::eval::type_last_name;

const CODE: &str = "drop-by-hand";

impl<'a> Checker<'a> {
    pub(super) fn has_destructor(&self, tn: &str) -> bool {
        self.impls.get(tn).is_some_and(|all| all.iter().any(|tr| tr == "Drop"))
    }

    pub(super) fn dropped_by_hand(&mut self, span: &Span) -> Ty {
        let e = self.error(CODE, span, "the `drop` of an `impl Drop` can't be called by hand");
        e.label = Some("the value would be dropped again when its owner ends".into());
        e.help = Some("write `drop x` to end `x` early, where `x` is the variable that owns the value".into());
        Ty::Error
    }

    /// Offers `drop m` for each `m.drop` among these statements, if one before
    /// it made `m`, or it is one of `params`, and nothing uses `m` later.
    pub(super) fn offer_drop(&mut self, stmts: &[Stmt], params: &[Param], first_error: usize) {
        for i in first_error..self.errors.len() {
            let e = &self.errors[i];

            if e.code != CODE || e.fix.is_some() {
                continue;
            }

            let at = stmts.iter().position(|s| matches!(s, Stmt::Expr(call) if call.span.contains(&e.span.start)));
            let Some((at, Stmt::Expr(call))) = at.map(|at| (at, &stmts[at])) else { continue };
            let Some(name) = dropped(call) else { continue };

            if self.owns(name, &stmts[..at], params) && !stmts[at + 1..].iter().any(|s| uses(s, name)) {
                self.errors[i].help = Some(format!("write `drop {name}`, which ends `{name}` here"));
                self.errors[i].fix = Fix::replace(Applies::Machine, call.span.clone(), format!("drop {name}"));
            }
        }
    }

    /// Does `name` hold a value of its own after these statements? The types
    /// don't say it: here, a borrow has the type of what it borrows.
    fn owns(&self, name: &str, before: &[Stmt], params: &[Param]) -> bool {
        let own_drop = format!("{}drop", crate::link::OWN);

        if self.lookup("drop").is_some() || self.lookup(&own_drop).is_some() {
            return false;
        }

        let is_it = |p: &Pat| matches!(&p.kind, PatKind::Bind { name: n, .. } if n == name);
        let made = before.iter().rev().find_map(|s| match s {
            Stmt::Let { pat, ty, value, .. } if binds(pat, name) => Some((pat, ty, value)),
            _ => None,
        });

        match made {
            Some((pat, ty, value)) => is_it(pat) && ty.as_ref().map_or_else(|| self.makes_value(value), is_value),
            None => params.iter().any(|p| is_it(&p.pat) && p.ty.as_ref().is_some_and(is_value)),
        }
    }

    /// `Bell { … }`, or a call of a function that says it gives a `Bell`.
    fn makes_value(&self, value: &Expr) -> bool {
        let made = self.type_of(value);

        let f = match &value.kind {
            ExprKind::Struct { .. } => return true,
            ExprKind::Call(f, _) => f,
            _ => value,
        };

        let def = match &f.kind {
            ExprKind::Name(n) if self.lookup_is_global(n) => self.free_fns.iter().find(|d| d.name == *n).copied(),
            ExprKind::Field(of, name) => {
                let of = match &of.kind {
                    ExprKind::Name(n) if self.lookup(n).is_none() => Some(n.clone()),
                    _ => self.type_of(of),
                };

                let methods = of.and_then(|of| self.methods.get(&of));
                methods.and_then(|ms| ms.iter().find(|m| m.0 == *name)).map(|m| self.node_def(m.1))
            }
            _ => None,
        };

        let Some(given) = def.and_then(|d| d.ret.as_ref()).filter(|t| is_value(t)) else { return false };
        let given = type_last_name(given);
        // Of a function for any `T`, that may be a borrow.
        given.is_some() && (given == made || given.as_deref() == Some("Self"))
    }

    /// The name of the type that was found for `e`.
    fn type_of(&self, e: &Expr) -> Option<String> {
        let (_, t) = self.expr_types.iter().rev().find(|(p, _)| std::ptr::eq(*p, e))?;

        match self.resolve(t) {
            Ty::Con(n, _) => Some(n),
            _ => None,
        }
    }
}

/// The `m` of `m.drop` and of `Mutex.drop &mut m`.
fn dropped(call: &Expr) -> Option<&str> {
    let of = match &call.kind {
        ExprKind::Field(of, _) => of,
        ExprKind::Call(f, args) if matches!(f.kind, ExprKind::Field(..)) => match args.as_slice() {
            [Arg { value: Expr { kind: ExprKind::Ref { mutable: true, expr }, .. }, .. }] => expr,
            _ => return None,
        },
        _ => return None,
    };

    if let ExprKind::Name(n) = &of.kind {
        Some(n)
    } else {
        None
    }
}

fn binds(p: &Pat, name: &str) -> bool {
    let mut names = Vec::new();
    names::bound_by(p, &mut names);
    names.iter().any(|n| n == name)
}

fn is_value(t: &Type) -> bool {
    matches!(t, Type::Path { .. })
}

fn uses(s: &Stmt, name: &str) -> bool {
    let (mut names, mut members) = (Vec::new(), Vec::new());
    refs_stmt(s, &mut names, &mut members);
    names.iter().any(|n| n == name)
}
