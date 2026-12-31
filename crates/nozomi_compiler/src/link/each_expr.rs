//! Every expression of a program, to change some of them. The parts of one come before itself.

use crate::ast::*;

type See<'a> = &'a mut dyn FnMut(&mut Expr);

pub(super) fn in_items(items: &mut [Stmt], see: See) {
    items.iter_mut().for_each(|item| in_stmt(item, see));
}

fn in_stmt(s: &mut Stmt, see: See) {
    match s {
        Stmt::Let { pat, value, else_, .. } => {
            in_pat(pat, see);
            in_expr(value, see);
            in_some(else_, see);
        }
        Stmt::Fns { fns, .. } => {
            for f in fns {
                for p in &mut f.params {
                    in_pat(&mut p.pat, see);
                    in_some(&mut p.default, see);
                }

                in_expr(&mut f.body, see);
            }
        }
        Stmt::Impl(ImplDef { items, .. }) | Stmt::Trait(TraitDef { items, .. }) => in_items(items, see),
        Stmt::Const { value, .. } => in_expr(value, see),
        Stmt::Val(v) => v.params.iter_mut().for_each(|p| in_some(&mut p.default, see)),
        Stmt::Assign { target, value, .. } => {
            in_expr(target, see);
            in_expr(value, see);
        }
        Stmt::For { pat, iter, body, .. } => {
            in_pat(pat, see);
            in_expr(iter, see);
            in_expr(body, see);
        }
        Stmt::While { cond, body, .. } => {
            in_expr(cond, see);
            in_expr(body, see);
        }
        Stmt::Return { value, guard, .. } => {
            in_some(value, see);
            in_some(guard, see);
        }
        Stmt::Fail { value, guard, .. } => {
            in_expr(value, see);
            in_some(guard, see);
        }
        Stmt::Continue { guard, .. } | Stmt::Break { guard, .. } => in_some(guard, see),
        Stmt::Expr(e) => in_expr(e, see),
        Stmt::Struct(_)
        | Stmt::Enum(_)
        | Stmt::Type(_)
        | Stmt::Extern(_)
        | Stmt::Mod { .. }
        | Stmt::Use { .. }
        | Stmt::Decl { .. } => {}
    }
}

fn in_some(e: &mut Option<Expr>, see: See) {
    if let Some(e) = e {
        in_expr(e, see);
    }
}

fn in_pat(p: &mut Pat, see: See) {
    match &mut p.kind {
        PatKind::Wild | PatKind::Unit | PatKind::Bind { .. } => {}
        PatKind::Lit(e) => in_expr(e, see),
        PatKind::Range { start, end, .. } => {
            in_expr(start, see);
            in_expr(end, see);
        }
        PatKind::Tuple(ps) | PatKind::Or(ps) => ps.iter_mut().for_each(|p| in_pat(p, see)),
        PatKind::Variant { args, record, .. } => {
            args.iter_mut().for_each(|p| in_pat(p, see));
            record.iter_mut().flat_map(|(fields, _)| fields).for_each(|(_, p)| in_pat(p, see));
        }
        PatKind::Struct { fields, .. } => fields.iter_mut().for_each(|(_, p)| in_pat(p, see)),
        PatKind::Slice { before, after, .. } => before.iter_mut().chain(after).for_each(|p| in_pat(p, see)),
        PatKind::As(p, _) => in_pat(p, see),
    }
}

fn in_arms(arms: &mut [Arm], see: See) {
    for arm in arms {
        in_pat(&mut arm.pat, see);
        in_some(&mut arm.guard, see);
        in_expr(&mut arm.body, see);
    }
}

fn in_expr(e: &mut Expr, see: See) {
    match &mut e.kind {
        ExprKind::Unit
        | ExprKind::Bool(_)
        | ExprKind::Int(..)
        | ExprKind::Float(..)
        | ExprKind::Char(_)
        | ExprKind::Bytes(_)
        | ExprKind::Name(_)
        | ExprKind::Variant(_)
        | ExprKind::End
        | ExprKind::Todo => {}
        ExprKind::Str(parts) | ExprKind::Tagged { parts, .. } => {
            for part in parts {
                if let StrPart::Hole { expr, .. } = part {
                    in_expr(expr, see);
                }
            }
        }
        ExprKind::Field(x, _)
        | ExprKind::Unary(_, x)
        | ExprKind::Ref { expr: x, .. }
        | ExprKind::Dyn(x)
        | ExprKind::Move(x)
        | ExprKind::Unsafe(x)
        | ExprKind::Await(x)
        | ExprKind::Exit(x)
        | ExprKind::Closure { body: x, .. } => in_expr(x, see),
        ExprKind::Call(f, args) => {
            in_expr(f, see);
            args.iter_mut().for_each(|a| in_expr(&mut a.value, see));
        }
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::Range { start: a, end: b, .. } => {
            in_expr(a, see);
            in_expr(b, see);
        }
        ExprKind::Tuple(all) | ExprKind::Array(all) => all.iter_mut().for_each(|x| in_expr(x, see)),
        ExprKind::Struct { fields, .. } => fields.iter_mut().for_each(|(_, x)| in_expr(x, see)),
        ExprKind::RecordUpdate { base, fields } => {
            in_expr(base, see);
            fields.iter_mut().for_each(|(_, x)| in_expr(x, see));
        }
        ExprKind::Function(arms) => in_arms(arms, see),
        ExprKind::If { cond, then, else_ } => {
            in_expr(cond, see);
            in_expr(then, see);
            else_.iter_mut().for_each(|e| in_expr(e, see));
        }
        ExprKind::IfLet { pat, value, then, else_ } => {
            in_pat(pat, see);
            in_expr(value, see);
            in_expr(then, see);
            else_.iter_mut().for_each(|e| in_expr(e, see));
        }
        ExprKind::Match { scrutinee, arms } => {
            in_expr(scrutinee, see);
            in_arms(arms, see);
        }
        ExprKind::Block(stmts) => in_items(stmts, see),
        ExprKind::Try { expr, label } => {
            in_expr(expr, see);

            match label {
                Some(TryLabel::Context(x) | TryLabel::Error(x) | TryLabel::Variant { payload: Some(x), .. }) => {
                    in_expr(x, see)
                }
                Some(TryLabel::Variant { payload: None, .. }) | None => {}
            }
        }
    }

    see(e);
}
