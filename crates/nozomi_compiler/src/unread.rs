//! Makes no text for an error that nobody reads:
//!
//! ```text
//! if let Ok n = word.parse then total += n
//! u8.try_from level |> .unwrap_or 255
//! ```
//!
//! To make "`tea` is not a number" takes far longer than to find out that it is none. The error
//! is an empty text then, which needs no memory. This comes after the ownership check, so it
//! never changes what a program may do.

use crate::core::{Arm, Expr, Function, Kind, Pat, Program, Stmt, Ty};
use nozomi_syntax::table::HashSet;

/// What makes a text when it fails, and the same without one.
const FAILING: [(&str, &str); 4] = [
    ("string.parse", "string.parse_quiet"),
    ("string.parse_base", "string.parse_base_quiet"),
    ("int.try_from", "int.try_from_quiet"),
    ("char.try_from", "char.try_from_quiet"),
];

pub fn leave_out(program: &mut Program) {
    // Such as `ok` and `or` of a Result.
    let careless = program.fns.iter_mut().filter_map(|f| leaves_error(f).then(|| f.name.clone())).collect();
    program.fns.iter_mut().for_each(|f| in_code(&mut f.body, &careless));
}

fn in_code(e: &mut Expr, careless: &HashSet<String>) {
    match &mut e.kind {
        Kind::Match(x, arms) if can_fail(x) => {
            if !reads_error(arms) {
                be_quiet(x);
            }
        }
        Kind::Std("result.unwrap_or", xs) => be_quiet(&mut xs[0]),
        Kind::Std("result.is_ok" | "result.is_err", xs) => {
            if let Kind::Ref(x) = &mut xs[0].kind {
                be_quiet(x);
            }
        }
        Kind::Std("result.unwrap_or_else" | "result.map_err", xs) if can_fail(&xs[0]) => {
            let is_read = match &mut xs[1].kind {
                Kind::Closure { params, body, .. } => reads(body, &params[0].0),
                _ => true,
            };

            if !is_read {
                be_quiet(&mut xs[0]);
            }
        }
        Kind::Call(name, xs) if !xs.is_empty() && careless.contains(name) => be_quiet(&mut xs[0]),
        Kind::Block(stmts, _) => {
            for s in stmts {
                if let Stmt::Let { pat, value, else_: Some(_) } = s {
                    if !keeps_error(pat) {
                        be_quiet(value);
                    }
                }
            }
        }
        _ => {}
    }

    e.parts(&mut |x| in_code(x, careless));
}

fn quiet(x: &Expr) -> Option<&'static str> {
    let Kind::Std(name, _) = &x.kind else { return None };
    FAILING.iter().find(|f| f.0 == *name).map(|f| f.1)
}
fn can_fail(x: &Expr) -> bool {
    quiet(x).is_some()
}
fn be_quiet(x: &mut Expr) {
    if let (Some(quiet), Kind::Std(name, _)) = (quiet(x), &mut x.kind) {
        *name = quiet;
    }
}

/// Does it take a Result as its first argument, and only look for the `Ok`?
fn leaves_error(f: &mut Function) -> bool {
    let Some((name, Ty::Result(_, error))) = f.params.first() else { return false };

    if **error != Ty::Str {
        return false;
    }

    match &mut last(&mut f.body).kind {
        Kind::Match(x, arms) if is_name(x, name) => {
            !reads_error(arms) && !arms.iter_mut().any(|arm| reads(&mut arm.body, name))
        }
        _ => false,
    }
}
fn last(body: &mut Expr) -> &mut Expr {
    if !matches!(&body.kind, Kind::Block(stmts, Some(_)) if stmts.is_empty()) {
        return body;
    }

    match &mut body.kind {
        Kind::Block(_, Some(x)) => last(x),
        _ => unreachable!(),
    }
}

fn reads_error(arms: &mut [Arm]) -> bool {
    arms.iter_mut().any(|arm| {
        let mut names = Vec::new();
        let is_kept = !names_of_error(&arm.pat, &mut names)
            || arm.guard.as_ref().is_some_and(|(pat, _)| !names_of_error(pat, &mut names));
        is_kept
            || names
                .iter()
                .any(|name| reads(&mut arm.body, name) || arm.guard.as_mut().is_some_and(|g| reads(&mut g.1, name)))
    })
}
fn keeps_error(pat: &Pat) -> bool {
    let mut names = Vec::new();
    !names_of_error(pat, &mut names) || !names.is_empty()
}
/// The names that a pattern for a Result gives the whole error. False if it looks inside.
fn names_of_error(pat: &Pat, names: &mut Vec<String>) -> bool {
    match pat {
        Pat::Wild => true,
        Pat::Variant(_, variant, _) if variant.name == "Ok" => true,
        Pat::Variant(_, _, parts) => parts.iter().all(|part| match part {
            Pat::Wild => true,
            Pat::Bind(name, ..) => {
                names.push(name.clone());
                true
            }
            _ => false,
        }),
        _ => false,
    }
}

fn is_name(e: &Expr, wanted: &str) -> bool {
    match &e.kind {
        Kind::Local(name) => name == wanted,
        Kind::Move(x) | Kind::Copy(x) => is_name(x, wanted),
        _ => false,
    }
}
fn reads(e: &mut Expr, name: &str) -> bool {
    if is_name(e, name) {
        return true;
    }

    // `fun _ -> …` is a `let _ = argument`.
    if let Kind::Block(stmts, last) = &mut e.kind {
        if let Some(Stmt::Let { pat: Pat::Wild, value, else_: None }) = stmts.first() {
            if is_name(value, name) {
                let rest = stmts[1..].iter_mut().any(|s| {
                    let one = Kind::Block(vec![s.clone()], None);
                    reads(&mut Expr { kind: one, ty: Ty::Unit, span: 0..0 }, name)
                });
                return rest || last.as_mut().is_some_and(|x| reads(x, name));
            }
        }
    }

    let mut found = false;
    e.parts(&mut |x| found = found || reads(x, name));
    found
}
