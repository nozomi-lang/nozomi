//! An iterator as an argument of a Rust function: `numbers: impl Iterator<Item = u32>`. Rust
//! asks for the items one by one.

use super::library::{collect, lazy};
use super::rust_calls::is_written_lent;
use super::*;
use crate::rust_crates::{RustTy, Walk};

impl<'a> Lowerer<'a> {
    /// The steps of an argument that isn't a Vector.
    pub(super) fn walk(&mut self, a: &Arg<'a>, walk: Walk) -> Option<Expr> {
        let of = self.arg_type(a).strip().clone();

        // `total &sizes` copies each number, and no list. If the result keeps them, its type doesn't say
        // that `sizes` is still borrowed.
        if matches!(&of, Ty::Vector(item) if walk.is_kept || !is_written_lent(a) || !self.is_copy(item)) {
            return None;
        }

        let x = self.arg(a, None);

        let steps = match &of {
            Ty::Range(item) | Ty::Vector(item) => collect(self.items(x, item).0),
            _ => self.as_items(x),
        };

        let own = lazy(steps.clone());

        if let Some(own) = asked_iterator(&own).filter(|own| walk.is_static && self.holds(&own.ty)) {
            let message = "Rust can keep this iterator for the whole program, and it has a borrow in it";
            let e = self.error("borrow-outlives-value", &own.span, message);
            e.help = Some("`.collect` makes a Vector of its items first".into());
        }

        Some(steps)
    }

    /// Rust gets the steps of these arguments in place of a Vector. `own`: those that never
    /// were one.
    pub(super) fn walk_through(&mut self, walks: &[Walk], own: &[usize], xs: &mut [Expr]) {
        for walk in walks {
            let x = &mut xs[walk.arg];

            // One Rust function gives an iterator, and the next one takes it.
            if matches!(x.from_rust(), Some(RustTy::Iter(item)) if !walk.is_kept && !item.holds_borrow()) {
                *x = self.as_items(x.clone());
            }

            if own.contains(&walk.arg) || !walk.is_kept && can_wait(xs, walk.arg) {
                xs[walk.arg] = lazy(xs[walk.arg].clone());
            }
        }
    }
}

/// The iterator that a chain asks for its items: `countdown` in `countdown.map double`.
pub(crate) fn asked_iterator(steps: &Expr) -> Option<&Expr> {
    match &steps.kind {
        Kind::Std("steps.next", xs) => Some(&xs[0]),
        Kind::Each(_, x) => Some(x),
        Kind::Std(name, xs) if name.starts_with("steps.") => asked_iterator(&xs[0]),
        _ => None,
    }
}

/// Are these steps, and not the Vector that they would make?
pub(crate) fn is_steps(x: &Expr) -> bool {
    asked_iterator(x).is_some() || matches!(x.kind, Kind::Std("items.range" | "items.copied", _))
}

/// Can Rust ask for the items of this chain itself, so that it needs no end? Not if anything
/// could see that they are made later.
fn can_wait(xs: &[Expr], chain: usize) -> bool {
    let Kind::Std("items.collect", steps) = &xs[chain].kind else { return false };
    let used = locals(&steps[0]);
    let mut others = xs.iter().enumerate().filter(|(i, _)| *i != chain).map(|x| x.1);
    asked_iterator(&steps[0]).is_some() && others.all(|x| does_nothing(x) && locals(x).is_disjoint(&used))
}
fn does_nothing(x: &Expr) -> bool {
    match &x.kind {
        Kind::Unit | Kind::Bool(_) | Kind::Int(_) | Kind::Float(_) | Kind::Char(_) | Kind::Str(_) => true,
        Kind::Local(_) | Kind::Closure { .. } => true,
        Kind::Field(x, _) | Kind::Deref(x) | Kind::Copy(x) | Kind::Move(x) | Kind::Ref(x) | Kind::RefMut(x) => {
            does_nothing(x)
        }
        _ => false,
    }
}
/// The names that are used in it.
pub(super) fn locals(x: &Expr) -> HashSet<String> {
    fn collect(x: &mut Expr, out: &mut HashSet<String>) {
        if let Kind::Local(name) = &x.kind {
            out.insert(name.clone());
        }

        x.parts(&mut |x| collect(x, out));
    }

    let mut out = HashSet::new();
    collect(&mut x.clone(), &mut out);
    out
}
