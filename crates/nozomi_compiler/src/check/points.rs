//! Whole numbers among floats, as in `c * 9 / 5`. Most languages take them for floats there.

use super::{Checker, Kind, Ty};
use crate::ast::{BinOp, Expr, ExprKind};
use crate::fix::Applies;

/// The first whole number that an `f64` has no place for.
const TOO_LARGE: u64 = 1 << 53;

/// Is it only a number that says no type?
fn is_plain_number(e: &Expr) -> bool {
    let n = match &e.kind {
        ExprKind::Int(n, None) => n.to_string(),
        _ => return false,
    };
    n.trim_start_matches('-').parse::<u64>().is_ok_and(|n| n < TOO_LARGE)
}

impl Checker<'_> {
    /// Beside a float, a number that was written without a point can't be anything else than a
    /// float. Gives the type that both sides have then.
    #[inline(never)]
    pub(super) fn point_beside(&mut self, op: BinOp, a: (&Expr, &Ty), b: (&Expr, &Ty)) -> Option<Ty> {
        use BinOp::*;

        if !op.is_comparison() && !matches!(op, Add | Sub | Mul | Div | Rem) {
            return None;
        }

        let is_open = |t: &Ty| matches!(self.resolve(t), Ty::Var(v) if self.vars[v as usize].kind == Kind::Int);
        let is_it = |(e, t): &(&Expr, &Ty)| is_plain_number(e) && is_open(t);
        let (number, of_number, float) = match (is_it(&a), is_it(&b)) {
            (true, false) if self.is_float(b.1) => (a.0, a.1, b.1),
            (false, true) if self.is_float(a.1) => (b.0, b.1, a.1),
            _ => return None,
        };

        let errors = self.errors.len();
        self.expect(float, of_number, &number.span);
        self.needs_point(errors, number);
        Some(float.clone())
    }

    /// `let total: f64 = 0`: only the point can be missing, so `nozomi fix` writes it.
    pub(super) fn needs_point(&mut self, errors: usize, number: &Expr) {
        if !is_plain_number(number) {
            return;
        }

        let is_it = |e: &&mut super::CheckError| e.span == number.span && e.message.ends_with("{integer}`");
        let fix = self.errors[errors..].iter_mut().find(is_it).and_then(|e| e.fix.as_mut());
        fix.into_iter().for_each(|fix| fix.applies = Applies::Machine);
    }
}

/// `9 / 5 * c` is `1 * c` in C and Go, and `1.8 * c` in Python and JavaScript.
pub(super) fn divides_numbers(e: &Expr) -> Option<String> {
    let ExprKind::Binary(op, a, b) = &e.kind else { return None };

    match (op, &a.kind, &b.kind) {
        (BinOp::Div, ExprKind::Int(a, None), ExprKind::Int(b, None)) => {
            Some(format!("`{a} / {b}` is a whole number here, as in C and Go: write `{a}.0 / {b}.0` for the fraction"))
        }
        _ => divides_numbers(a).or_else(|| divides_numbers(b)),
    }
}
