//! The names that an expression mentions, for what a `move fun` takes along.
//! More than that does no harm, so shadowing isn't followed.

use crate::ast::*;

pub fn named(e: &Expr) -> Vec<&str> {
    let mut names = Vec::new();
    expr(e, &mut names);
    names.sort_unstable();
    names.dedup();
    names
}

fn expr<'a>(e: &'a Expr, out: &mut Vec<&'a str>) {
    match &e.kind {
        ExprKind::Name(n) => out.push(n),
        ExprKind::Unit
        | ExprKind::Bool(_)
        | ExprKind::Int(..)
        | ExprKind::Float(..)
        | ExprKind::Char(_)
        | ExprKind::Bytes(_)
        | ExprKind::Variant(_)
        | ExprKind::End
        | ExprKind::Todo => {}
        ExprKind::Str(parts) | ExprKind::Tagged { parts, .. } => {
            for p in parts {
                if let StrPart::Hole { expr: hole, .. } = p {
                    expr(hole, out);
                }
            }
        }
        ExprKind::Field(a, _)
        | ExprKind::Unary(_, a)
        | ExprKind::Move(a)
        | ExprKind::Dyn(a)
        | ExprKind::Unsafe(a)
        | ExprKind::Await(a)
        | ExprKind::Exit(a)
        | ExprKind::Ref { expr: a, .. }
        | ExprKind::Closure { body: a, .. } => expr(a, out),
        ExprKind::Call(f, args) => {
            expr(f, out);
            args.iter().for_each(|a| expr(&a.value, out));
        }
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::Range { start: a, end: b, .. } => {
            expr(a, out);
            expr(b, out);
        }
        ExprKind::Tuple(items) | ExprKind::Array(items) => items.iter().for_each(|i| expr(i, out)),
        ExprKind::Struct { fields, .. } => fields.iter().for_each(|f| expr(&f.1, out)),
        ExprKind::RecordUpdate { base, fields } => {
            expr(base, out);
            fields.iter().for_each(|f| expr(&f.1, out));
        }
        ExprKind::Function(arms) => arms.iter().for_each(|a| arm(a, out)),
        ExprKind::If { cond, then, else_ } => {
            expr(cond, out);
            expr(then, out);
            else_.iter().for_each(|e| expr(e, out));
        }
        ExprKind::IfLet { value, then, else_, .. } => {
            expr(value, out);
            expr(then, out);
            else_.iter().for_each(|e| expr(e, out));
        }
        ExprKind::Match { scrutinee, arms } => {
            expr(scrutinee, out);
            arms.iter().for_each(|a| arm(a, out));
        }
        ExprKind::Block(stmts) => stmts.iter().for_each(|s| stmt(s, out)),
        ExprKind::Try { expr: inner, label } => {
            expr(inner, out);

            match label {
                Some(TryLabel::Context(c) | TryLabel::Error(c)) => expr(c, out),
                Some(TryLabel::Variant { payload: Some(p), .. }) => expr(p, out),
                _ => {}
            }
        }
    }
}

fn arm<'a>(a: &'a Arm, out: &mut Vec<&'a str>) {
    a.guard.iter().for_each(|g| expr(g, out));
    expr(&a.body, out);
}

fn stmt<'a>(s: &'a Stmt, out: &mut Vec<&'a str>) {
    match s {
        Stmt::Let { value, else_, .. } => {
            expr(value, out);
            else_.iter().for_each(|e| expr(e, out));
        }
        Stmt::Fns { fns, .. } => fns.iter().for_each(|f| expr(&f.body, out)),
        Stmt::Const { value, .. } => expr(value, out),
        Stmt::Assign { target, value, .. } => {
            expr(target, out);
            expr(value, out);
        }
        Stmt::For { iter, body, .. } => {
            expr(iter, out);
            expr(body, out);
        }
        Stmt::While { cond, body, .. } => {
            expr(cond, out);
            expr(body, out);
        }
        Stmt::Return { value, guard, .. } => {
            value.iter().for_each(|e| expr(e, out));
            guard.iter().for_each(|e| expr(e, out));
        }
        Stmt::Continue { guard, .. } | Stmt::Break { guard, .. } => guard.iter().for_each(|e| expr(e, out)),
        Stmt::Fail { value, guard, .. } => {
            expr(value, out);
            guard.iter().for_each(|e| expr(e, out));
        }
        Stmt::Expr(e) => expr(e, out),
        _ => {}
    }
}
