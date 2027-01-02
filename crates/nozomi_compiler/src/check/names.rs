//! The names an expression uses.

use super::*;
use crate::builtins::steps::is_of_chain;

/// The names an expression mentions, for finding what a local function
/// captures.
pub fn names_in(e: &Expr, names: &mut Vec<String>) {
    refs_expr(e, names, &mut Vec::new());
}

/// The names that the rest of `body` uses once the part at `at` is done, and `false` if that
/// part can come more often than once.
pub fn names_after(body: &Expr, at: &Span, names: &mut Vec<String>) -> bool {
    let has = |e: &Expr| e.span.start <= at.start && at.end <= e.span.end;

    if body.span == *at {
        return true;
    }

    let parts: Vec<&Expr> = match &body.kind {
        ExprKind::Block(stmts) => {
            let value = |s: &Stmt| match s {
                Stmt::Let { value, .. } | Stmt::Assign { value, .. } | Stmt::Expr(value) => has(value),
                Stmt::Return { value: Some(value), .. } => has(value),
                _ => false,
            };
            let Some(i) = stmts.iter().position(value) else { return false };
            stmts[i + 1..].iter().for_each(|s| refs_stmt(s, names, &mut Vec::new()));

            match &stmts[i] {
                Stmt::Let { value, else_, .. } => [value].into_iter().chain(else_).collect(),
                Stmt::Assign { value, .. } | Stmt::Expr(value) => vec![value],
                Stmt::Return { value, .. } => value.iter().collect(),
                _ => return false,
            }
        }
        ExprKind::If { then, else_, .. } | ExprKind::IfLet { then, else_, .. } => {
            let branches = [&**then].into_iter().chain(else_.as_deref());
            let Some(branch) = branches.into_iter().find(|e| has(e)) else { return false };
            return names_after(branch, at, names);
        }
        ExprKind::Match { arms, .. } => {
            let Some(arm) = arms.iter().find(|a| has(&a.body)) else { return false };
            return names_after(&arm.body, at, names);
        }
        ExprKind::Call(f, args) => [&**f].into_iter().chain(args.iter().map(|a| &a.value)).collect(),
        ExprKind::Binary(_, a, b) => vec![a, b],
        ExprKind::Field(of, _) => vec![of],
        ExprKind::Tuple(items) | ExprKind::Array(items) => items.iter().collect(),
        ExprKind::Struct { fields, .. } => fields.iter().map(|f| &f.1).collect(),
        _ => return false,
    };

    let Some(i) = parts.iter().position(|e| has(e)) else { return false };
    parts.iter().enumerate().filter(|(n, _)| *n != i).for_each(|(_, e)| names_in(e, names));
    names_after(parts[i], at, names)
}

/// The same for a function. Its own parameters aren't among them.
pub fn names_in_fn(f: &FnDef, names: &mut Vec<String>) {
    refs_fn(f, names, &mut Vec::new());
}

pub(crate) fn refs_fn(f: &FnDef, names: &mut Vec<String>, members: &mut Vec<String>) {
    f.params.iter().filter_map(|p| p.default.as_ref()).for_each(|d| refs_expr(d, names, members));
    without(f.params.iter().map(|p| &p.pat), names, |names| refs_expr(&f.body, names, members));
}

/// Calls `find`, and leaves out what it finds that these patterns bind.
fn without<'a>(pats: impl IntoIterator<Item = &'a Pat>, names: &mut Vec<String>, find: impl FnOnce(&mut Vec<String>)) {
    let mut bound = Vec::new();
    pats.into_iter().for_each(|p| bound_by(p, &mut bound));
    let mut found = Vec::new();
    find(&mut found);
    names.extend(found.into_iter().filter(|name| !bound.contains(name)));
}

pub(crate) fn bound_by(p: &Pat, names: &mut Vec<String>) {
    match &p.kind {
        PatKind::Wild | PatKind::Lit(_) | PatKind::Range { .. } | PatKind::Unit => {}
        PatKind::Bind { name, .. } => names.push(name.clone()),
        PatKind::Tuple(ps) | PatKind::Or(ps) => ps.iter().for_each(|p| bound_by(p, names)),
        PatKind::Variant { args, record, .. } => {
            args.iter().for_each(|p| bound_by(p, names));
            record.iter().flat_map(|r| &r.0).for_each(|(_, p)| bound_by(p, names));
        }
        PatKind::Struct { fields, .. } => fields.iter().for_each(|(_, p)| bound_by(p, names)),
        PatKind::Slice { before, rest, after } => {
            before.iter().chain(after).for_each(|p| bound_by(p, names));
            names.extend(rest.iter().filter_map(|r| r.name.clone()));
        }
        PatKind::As(inner, name) => {
            names.push(name.clone());
            bound_by(inner, names);
        }
    }
}

fn refs_arms(arms: &[Arm], names: &mut Vec<String>, members: &mut Vec<String>) {
    for a in arms {
        without([&a.pat], names, |names| {
            refs_expr(&a.body, names, members);

            if let Some(g) = &a.guard {
                refs_expr(g, names, members);
            }
        });
    }
}

/// A name that a statement binds isn't free in the ones after it.
fn refs_block(stmts: &[Stmt], names: &mut Vec<String>, members: &mut Vec<String>) {
    let Some((first, rest)) = stmts.split_first() else { return };
    refs_stmt(first, names, members);

    match first {
        Stmt::Let { pat, .. } => without([pat], names, |names| refs_block(rest, names, members)),
        Stmt::Fns { fns, .. } => {
            let mut found = Vec::new();
            refs_block(rest, &mut found, members);
            names.extend(found.into_iter().filter(|name| !fns.iter().any(|f| f.name == *name)));
        }
        _ => refs_block(rest, names, members),
    }
}

/// Names and member names an expression mentions, for the call graph.
pub(crate) fn refs_expr(e: &Expr, names: &mut Vec<String>, members: &mut Vec<String>) {
    match &e.kind {
        ExprKind::Name(n) => names.push(n.clone()),
        ExprKind::Field(a, m) => {
            members.push(m.clone());
            refs_expr(a, names, members);

            // `team.map` goes over what `team.iter` gives.
            if is_of_chain(m) {
                members.push("iter".into());
            }
        }
        ExprKind::Call(f, args) => {
            refs_expr(f, names, members);
            args.iter().for_each(|a| refs_expr(&a.value, names, members));
        }
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            refs_expr(a, names, members);
            refs_expr(b, names, members);
        }
        ExprKind::Range { start, end, .. } => {
            refs_expr(start, names, members);
            refs_expr(end, names, members);
        }
        ExprKind::Unary(_, a) | ExprKind::Dyn(a) | ExprKind::Move(a) | ExprKind::Unsafe(a) | ExprKind::Await(a) => {
            refs_expr(a, names, members)
        }
        ExprKind::Ref { expr, .. } => refs_expr(expr, names, members),
        ExprKind::Try { expr, label } => {
            refs_expr(expr, names, members);

            match label {
                Some(TryLabel::Context(c) | TryLabel::Error(c)) => refs_expr(c, names, members),
                Some(TryLabel::Variant { payload: Some(p), .. }) => refs_expr(p, names, members),
                _ => {}
            }
        }
        ExprKind::Tuple(items) | ExprKind::Array(items) => items.iter().for_each(|i| refs_expr(i, names, members)),
        ExprKind::Struct { fields, .. } => fields.iter().for_each(|(_, v)| refs_expr(v, names, members)),
        ExprKind::RecordUpdate { base, fields } => {
            refs_expr(base, names, members);
            fields.iter().for_each(|(_, v)| refs_expr(v, names, members));
        }
        ExprKind::Closure { params, body, .. } => without(params, names, |names| refs_expr(body, names, members)),
        ExprKind::Function(arms) => refs_arms(arms, names, members),
        ExprKind::If { cond, then, else_ } => {
            refs_expr(cond, names, members);
            refs_expr(then, names, members);

            if let Some(e) = else_ {
                refs_expr(e, names, members);
            }
        }
        ExprKind::IfLet { pat, value, then, else_ } => {
            refs_expr(value, names, members);
            without([pat], names, |names| refs_expr(then, names, members));

            if let Some(e) = else_ {
                refs_expr(e, names, members);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            refs_expr(scrutinee, names, members);
            refs_arms(arms, names, members);
        }
        ExprKind::Block(stmts) => refs_block(stmts, names, members),
        ExprKind::Str(parts) | ExprKind::Tagged { parts, .. } => parts.iter().for_each(|p| {
            if let StrPart::Hole { expr, .. } = p {
                refs_expr(expr, names, members);
            }
        }),
        _ => {}
    }
}

pub(crate) fn refs_stmt(s: &Stmt, names: &mut Vec<String>, members: &mut Vec<String>) {
    match s {
        Stmt::Let { value, else_, .. } => {
            refs_expr(value, names, members);

            if let Some(e) = else_ {
                refs_expr(e, names, members);
            }
        }
        Stmt::Fns { fns, .. } => fns.iter().for_each(|f| refs_fn(f, names, members)),
        Stmt::Const { value, .. } => refs_expr(value, names, members),
        Stmt::Assign { target, value, .. } => {
            refs_expr(target, names, members);
            refs_expr(value, names, members);
        }
        Stmt::For { pat, iter, body, .. } => {
            refs_expr(iter, names, members);
            without([pat], names, |names| refs_expr(body, names, members));
            members.extend(["iter".into(), "next".into()]);
        }
        Stmt::While { cond, body, .. } => {
            refs_expr(cond, names, members);
            refs_expr(body, names, members);
        }
        Stmt::Return { value, guard, .. } => {
            if let Some(v) = value {
                refs_expr(v, names, members);
            }

            if let Some(g) = guard {
                refs_expr(g, names, members);
            }
        }
        Stmt::Continue { guard, .. } | Stmt::Break { guard, .. } => {
            if let Some(g) = guard {
                refs_expr(g, names, members);
            }
        }
        Stmt::Fail { value, guard, .. } => {
            refs_expr(value, names, members);

            if let Some(g) = guard {
                refs_expr(g, names, members);
            }
        }
        Stmt::Expr(e) => refs_expr(e, names, members),
        _ => {}
    }
}

/// The constants on the way from `from` to one that needs `to`, where `uses` says what each needs.
pub(crate) fn way(from: &str, to: &str, uses: &dyn Fn(&str) -> Vec<String>) -> Option<Vec<String>> {
    let mut seen = HashSet::new();
    let mut ways = std::collections::VecDeque::from([vec![from.to_string()]]);

    while let Some(way) = ways.pop_front() {
        for used in uses(&way[way.len() - 1]) {
            if used == to {
                return Some(way);
            }

            if seen.insert(used.clone()) {
                ways.push_back([&way[..], &[used]].concat());
            }
        }
    }

    None
}
