//! Finds the loops that only change each item, which the program can do in blocks:
//!
//! ```text
//! for mut x in xs             // nz::change_all(xs, |x| x *% 3 +% 1, |x| x * 3 + 1, …)
//!   x = x * 3 + 1
//! ```
//!
//! With a check after each step, a processor can only change one item at a time. `change_all` in
//! `runtime.rs` first looks at how large the items of a block are. If they are small enough for
//! every step, it changes them without checks, many at a time. If not, it changes them one by one,
//! with checks, and stops at the same item, with the same error, as the loop does.
//!
//! How small is small enough is found here: `largest`.

use super::sums::{closure, is_simple};
use super::*;

pub(super) fn find(e: &mut Expr, empty: &HashSet<Ty>) {
    e.parts(&mut |x| find(x, empty));

    if let Kind::Block(stmts, _) = &mut e.kind {
        stmts.iter_mut().for_each(|s| in_loop(s, empty));
    }
}

fn in_loop(s: &mut Stmt, empty: &HashSet<Ty>) {
    let Stmt::For { par: false, pat: Pat::Bind(name, _, false), iter: Iter::Items(items), body } = s else { return };
    let Ty::RefMut(list) = &items.ty else { return };
    let Ty::Vector(ty) = &**list else { return };
    let Some(mut checked) = made(body, name) else { return };

    if !by_value(&mut checked, name, ty) {
        return;
    }

    let mut quick = checked.clone();

    if !without_checks(&mut quick) || !is_simple(&quick, "") || always_fits(&checked, empty) {
        return;
    }

    let Some((most, others)) = largest(&checked, name, ty) else { return };
    let span = items.span.clone();
    let most = Expr { kind: Kind::Int(most.into()), ty: (**ty).clone(), span: span.clone() };
    let [quick, checked] = [quick, checked].map(|e| closure(vec![(name.clone(), (**ty).clone())], false, e));
    let mut parts = vec![items.clone(), quick, checked, most];
    parts.extend(others);
    *s = Stmt::Expr(Expr { kind: Kind::Std("items.change_all", parts), ty: Ty::Unit, span });
}

/// What the loop makes of the item, if that is all it does. An item that it leaves alone stays as
/// it is.
fn made(body: &Expr, item: &str) -> Option<Expr> {
    match &body.kind {
        Kind::Block(stmts, last) => {
            let (lets, value) = match (stmts.as_slice(), last) {
                (lets, Some(last)) if !matches!(last.kind, Kind::Unit) => (lets, made(last, item)?),
                ([lets @ .., Stmt::Expr(x)], _) => (lets, made(x, item)?),
                ([lets @ .., Stmt::Assign(place, value)], _) if is_item(place, item) => (lets, value.clone()),
                ([lets @ .., Stmt::Update(place, op, by, span, fits)], _) if is_item(place, item) => {
                    let kind = Kind::Arith(*op, Box::new(place.clone()), Box::new(by.clone()), *fits);
                    (lets, Expr { kind, ty: place.ty.clone(), span: span.clone() })
                }
                _ => return None,
            };

            if lets.is_empty() {
                return Some(value);
            }

            let (ty, span) = (value.ty.clone(), value.span.clone());
            Some(Expr { kind: Kind::Block(lets.to_vec(), Some(Box::new(value))), ty, span })
        }
        Kind::If(test, then, other) => {
            let then = made(then, item)?;
            let (ty, span) = (then.ty.clone(), then.span.clone());

            let other = match other {
                Some(other) => made(other, item)?,
                None => {
                    let borrow = Expr { kind: Kind::Local(item.to_string()), ty: ty.clone(), span: span.clone() };
                    Expr { kind: Kind::Deref(Box::new(borrow)), ty: ty.clone(), span: span.clone() }
                }
            };

            Some(Expr { kind: Kind::If(test.clone(), Box::new(then), Some(Box::new(other))), ty, span })
        }
        _ => None,
    }
}

fn is_item(place: &Expr, item: &str) -> bool {
    matches!(&place.kind, Kind::Deref(x) if matches!(&x.kind, Kind::Local(name) if name == item))
}

/// Reads the item itself instead of a borrow of it. False when something else needs the borrow.
fn by_value(e: &mut Expr, item: &str, ty: &Ty) -> bool {
    if is_item(e, item) {
        e.kind = Kind::Local(item.to_string());
        e.ty = ty.clone();
        return true;
    }

    let mut is_right = !matches!(&e.kind, Kind::Local(name) if name == item);
    e.parts(&mut |x| is_right &= by_value(x, item, ty));
    is_right
}

/// `if x > 100 then x -= 50` needs no check for any `x`. `rustc` sees that too, and then changes
/// many at a time without looking at them first.
fn always_fits(e: &Expr, empty: &HashSet<Ty>) -> bool {
    let mut e = e.clone();
    let mut names = Names::default();
    names.read(&mut e, false);
    Prover::new(&names, empty, &Others::default()).value(&mut e, &mut State::default());
    !without_checks(&mut e)
}

/// Lets every step wrap around that needs a check. False when there is none.
fn without_checks(e: &mut Expr) -> bool {
    let mut found = false;
    e.parts(&mut |x| found |= without_checks(x));

    if let (Kind::Arith(op, _, _, false), Ty::Int(_)) = (&mut e.kind, &e.ty) {
        *op = match op {
            BinOp::Add => BinOp::WrapAdd,
            BinOp::Sub => BinOp::WrapSub,
            BinOp::Mul => BinOp::WrapMul,
            _ => return found,
        };
        return true;
    }

    found
}

/// The largest size, 1 less than a power of 2, with which no step overflows, and the other values
/// that have to be as small as the item. Nothing if even small numbers may be too large.
fn largest(e: &Expr, item: &str, ty: &Ty) -> Option<(i128, Vec<Expr>)> {
    let (least, most) = range_of(ty)?;
    let bits = (most - least + 1).ilog2();

    (bits / 4..bits).rev().find_map(|n| {
        let size = (1i128 << n) - 1;
        let small = (if least < 0 { -size - 1 } else { 0 }, size);
        let mut steps = Steps { item, ty, small, names: Vec::new(), others: Vec::new() };
        steps.range(e)?;
        Some((size, steps.others))
    })
}

struct Steps<'a> {
    item: &'a str,
    ty: &'a Ty,
    /// What the item and the `others` can be.
    small: Range,
    /// The names in the loop.
    names: Vec<(&'a str, Range)>,
    others: Vec<Expr>,
}

impl<'a> Steps<'a> {
    /// What a number can be, and anything for what isn't one. Nothing if a step might overflow.
    fn range(&mut self, e: &'a Expr) -> Option<Range> {
        let any = if let Ty::Int(_) = e.ty.strip() { range_of(&e.ty)? } else { (0, 0) };

        if let Some(name) = place(e) {
            if let Some(found) = self.names.iter().find(|x| x.0 == name) {
                return Some(if matches!(e.ty.strip(), Ty::Int(_)) && !has_field(e) { found.1 } else { any });
            }

            if e.ty != *self.ty {
                return match &e.kind {
                    Kind::Ref(x) | Kind::Copy(x) => self.range(x),
                    _ => Some(any),
                };
            }

            if name != self.item {
                self.others.push(e.clone());
            }

            return Some(self.small);
        }

        let found = match &e.kind {
            Kind::Int(n) => Some(n.to_string().parse().ok().map(|n| (n, n))?),
            Kind::Copy(x) | Kind::Ref(x) | Kind::Deref(x) => Some(self.range(x)?),
            Kind::Std("int.from" | "index.inside", xs) => {
                let found = self.range(&xs[0])?;
                matches!(xs[0].ty.strip(), Ty::Int(_)).then_some(found)
            }
            Kind::Std("int.min" | "int.max", xs) => {
                let (a, b) = (self.range(&xs[0])?, self.range(&xs[1])?);
                Some(either(a, b))
            }
            Kind::Arith(op, a, b, fits) => {
                let found = arith(*op, self.range(a)?, self.range(b)?).filter(|r| within(*r, any));
                let has_check = matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) && matches!(e.ty, Ty::Int(_));

                if found.is_none() && has_check && !fits {
                    return None;
                }

                found
            }
            Kind::If(test, a, Some(b)) => {
                self.range(test)?;
                Some(either(self.range(a)?, self.range(b)?))
            }
            Kind::Block(stmts, Some(last)) => {
                for s in stmts {
                    let Stmt::Let { pat: Pat::Bind(name, ..), value, .. } = s else { return None };
                    let range = self.range(value)?;
                    self.names.push((name, range));
                }

                Some(self.range(last)?)
            }
            Kind::Compare(_, a, b) => {
                // A number that is only compared can have any size.
                for x in [a, b] {
                    if place(x).is_none() {
                        self.range(x)?;
                    }
                }

                None
            }
            Kind::And(a, b) | Kind::Or(a, b) | Kind::Index(a, b) => {
                self.range(a)?;
                self.range(b)?;
                None
            }
            Kind::Not(x) | Kind::Field(x, _) => {
                self.range(x)?;
                None
            }
            Kind::Bool(_) | Kind::Float(_) | Kind::Char(_) | Kind::Limit(_) => None,
            _ => return None,
        };

        // A number that wraps around can be any.
        Some(found.filter(|r| within(*r, any)).unwrap_or(any))
    }
}

fn either(a: Range, b: Range) -> Range {
    (a.0.min(b.0), a.1.max(b.1))
}

/// The name that it reads, or reads a field of.
fn place(e: &Expr) -> Option<&str> {
    match &e.kind {
        Kind::Local(name) => Some(name),
        Kind::Field(x, _) | Kind::Deref(x) | Kind::Copy(x) | Kind::Ref(x) => place(x),
        _ => None,
    }
}

fn has_field(e: &Expr) -> bool {
    match &e.kind {
        Kind::Field(..) => true,
        Kind::Deref(x) | Kind::Copy(x) | Kind::Ref(x) => has_field(x),
        _ => false,
    }
}
