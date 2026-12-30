//! Calls that end at once.
//!
//! Half of the calls that go down a tree find no node and end:
//!
//! ```text
//! let sum (nodes: &Vector<Node>) (at: u32) : u64 =
//!   return 0 if at == u32.MAX
//!   …
//! ```
//!
//! A test at the start of a function that calls itself becomes a part of its
//! callers, and only the rest is called. `rustc` doesn't do that by itself: a
//! call that finds nothing would save and load the registers of a whole one.

use super::is_quiet;
use crate::core::{Expr, Function, Kind, Stmt, Ty};

/// `if test then end`, and what follows it.
pub(super) struct Early<'a> {
    pub test: &'a Expr,
    pub end: &'a Expr,
    pub rest: Rest<'a>,
}

pub(super) enum Rest<'a> {
    Else(&'a Expr),
    /// The other statements of the block, and its value.
    After(&'a [Stmt], Option<&'a Expr>),
}

pub(super) fn find(f: &Function) -> Option<Early<'_>> {
    let early = split(&f.body)?;
    let is_short = is_short_test(early.test) && is_short(early.end);
    (!f.is_async && is_short && calls_itself(&mut f.body.clone(), f)).then_some(early)
}

/// Is there a call of itself that isn't a loop?
fn calls_itself(e: &mut Expr, f: &Function) -> bool {
    let mut found = matches!(&e.kind, Kind::Call(name, _) if *name == f.name && !f.last_calls.contains(&e.span));
    e.parts(&mut |x| found = found || calls_itself(x, f));
    found
}

fn split(body: &Expr) -> Option<Early<'_>> {
    match &body.kind {
        Kind::Block(stmts, Some(last)) if stmts.is_empty() => split(last),
        Kind::Block(stmts, last) => {
            let (Stmt::Expr(first), after) = stmts.split_first()? else { return None };
            let Kind::If(test, then, None) = &first.kind else { return None };
            let Kind::Return(end) = &only(then).kind else { return None };
            Some(Early { test, end, rest: Rest::After(after, last.as_deref()) })
        }
        Kind::If(test, then, Some(other)) => Some(Early { test, end: only(then), rest: Rest::Else(other) }),
        _ => None,
    }
}

/// What a block with one thing in it does.
fn only(e: &Expr) -> &Expr {
    match &e.kind {
        Kind::Block(stmts, last) => match (&stmts[..], last.as_deref()) {
            ([], Some(x)) | ([Stmt::Expr(x)], None) => only(x),
            _ => e,
        },
        _ => e,
    }
}

/// A comparison of numbers, or a few.
fn is_short_test(e: &Expr) -> bool {
    match &e.kind {
        Kind::Compare(_, a, b) => [a, b].iter().all(|x| is_number(&x.ty) && is_short(x)),
        Kind::And(a, b) | Kind::Or(a, b) => is_short_test(a) && is_short_test(b),
        Kind::Not(x) => is_short_test(x),
        _ => false,
    }
}

fn is_number(ty: &Ty) -> bool {
    matches!(ty.strip(), Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char)
}

fn is_short(e: &Expr) -> bool {
    match &e.kind {
        Kind::Limit(_) => true,
        Kind::Copy(x) | Kind::Ref(x) => is_short(x),
        Kind::Closure { .. } => false,
        _ => is_quiet(e),
    }
}
