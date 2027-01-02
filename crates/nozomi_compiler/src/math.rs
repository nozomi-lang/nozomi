//! Whole numbers of a type, as a program works with them.

use crate::ast::BinOp;
use crate::check::{by_int_type, int_range};
use crate::Whole;

/// `a op b` on numbers of this type, unless it overflows.
pub fn int_op(op: BinOp, a: Whole, b: Whole, ty: &str) -> Option<Whole> {
    use BinOp::*;
    by_int_type!(ty, T => {
        let shift = u32::try_from(b).ok();
        let (a, b) = (T::try_from(a).ok()?, T::try_from(b).ok()?);

        match op {
            Add => a.checked_add(b),
            Sub => a.checked_sub(b),
            Mul => a.checked_mul(b),
            Div => a.checked_div(b),
            Rem => a.checked_rem(b),
            WrapAdd => Some(a.wrapping_add(b)),
            WrapSub => Some(a.wrapping_sub(b)),
            WrapMul => Some(a.wrapping_mul(b)),
            // A bit shifted out is an overflow.
            Shl => shift.and_then(|n| a.checked_shl(n).filter(|r| r >> n == a)),
            WrapShl => shift.and_then(|n| a.checked_shl(n)),
            Shr | Compose => shift.and_then(|n| a.checked_shr(n)),
            Xor => Some(a ^ b),
            And => Some(a & b),
            Or => Some(a | b),
            _ => unreachable!(),
        }
        .map(Whole::from)
    })
}

/// What is wrong with the result of `op` on two numbers of this type. `reasons.rs` has the same.
pub fn overflow(op: &str, ty: &str) -> String {
    match op {
        "-" if ty.starts_with('u') => {
            format!("the result of `-` is below 0, and `{ty}` has no such numbers (`-%` goes on at the largest one)")
        }
        "+" | "-" | "*" => {
            format!("the result of `{op}` doesn't fit in `{ty}` (`{op}%` goes on at the other end of its numbers)")
        }
        "<<" => format!("the result of `<<` doesn't fit in `{ty}` (`<<%` lets bits fall out)"),
        "<<%" | ">>" => format!("`{op}` can't move the bits of `{ty}` this far"),
        "%" => format!("`%` can't divide the lowest `{ty}` by -1"),
        _ => format!("the result of `{op}` doesn't fit in `{ty}`"),
    }
}

/// `-a` on a number of this type.
pub fn int_neg(a: Whole, ty: &str) -> Option<Whole> {
    let (lo, hi) = int_range(ty);
    Some(-a).filter(|n| lo <= *n && *n <= hi)
}
