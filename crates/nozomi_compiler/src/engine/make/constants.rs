//! The constants of a program. Each is there once, and every use looks at that or copies it.
//!
//! What is only written down, as `[1, 2, 3]`, is made before the program starts. What takes some
//! work is made at its first use, so that a program pays only for what it uses, and so that an error
//! comes where it would without this.

use super::super::library as does;
use super::super::place::Place;
use super::super::steps::{Do, Kept, Step};
use super::library::native;
use super::{Made, Maker};
use crate::constants::KEPT;
use crate::core::{Expr, Kind as Is, Ty};

impl<'p> Maker<'p> {
    /// The number of a constant that is only written down.
    pub(super) fn constant(&mut self, value: &'p Expr) -> Made<u32> {
        let first = first_item(value).span.clone();
        let known = self.written.get(&first).and_then(|all| all.iter().find(|known| is_same(known.0, value)));

        if let Some(known) = known {
            return Ok(known.1);
        }

        self.form(&value.ty)?;
        let (step, slots) = self.apart(value, 0)?;
        self.fixed_slots = self.fixed_slots.max(slots);
        let number = self.fix(step);
        self.written.entry(first).or_default().push((value, number));
        Ok(number)
    }

    /// A borrow of a constant that takes some work, if this is one. If it is small, it is the value
    /// itself.
    pub(super) fn kept(&mut self, e: &'p Expr) -> Made<Option<Step>> {
        let Is::Std(KEPT, given) = &e.kind else { return Ok(None) };
        let [value, Expr { kind: Is::Str(identity), .. }] = &given[..] else { unreachable!("made like this") };

        let number = match self.kept.get(identity.as_str()) {
            Some(number) => *number,
            None => self.new_kept(value, identity)?,
        };
        let constant = native(does::constant, [Step::Int(number.into())]);
        Ok(Some(Step::Do(Box::new(Do { at: self.at(&e.span), ..constant }))))
    }
    fn new_kept(&mut self, value: &'p Expr, identity: &'p str) -> Made<u32> {
        self.form(&value.ty)?;
        let at = self.at(&value.span);
        // The first slot is for the value.
        let (step, slots) = self.apart(value, 1)?;
        let (is_small, needs_slots) = (self.is_small(&value.ty), self.program.holds(&value.ty));
        let number = self.keeps.len() as u32;
        self.keeps.push(Kept { value: step, at, first: self.kept_slots, slots, is_small, needs_slots });
        self.kept_slots += slots;
        self.kept.insert(identity, number);
        Ok(number)
    }

    /// The steps of something that has nothing to do with the function around it, and how many slots
    /// it needs, where the first ones aren't for it.
    fn apart(&mut self, value: &'p Expr, first: u32) -> Made<(Step, u32)> {
        let slots = std::mem::replace(&mut self.slots, first);
        let lent_names = std::mem::take(&mut self.lent_names);
        let (asked, unnamed) = (std::mem::take(&mut self.asked), std::mem::take(&mut self.unnamed));
        let (is_kept, keeps_all) = (std::mem::take(&mut self.is_kept), self.keeps_all.take());
        let body = self.body.replace(value);

        if self.sees_drops {
            self.find_quiet(value);
        }

        let step = self.quietly(value)?;
        (self.body, self.keeps_all, self.is_kept) = (body, keeps_all, is_kept);
        (self.asked, self.unnamed, self.lent_names) = (asked, unnamed, lent_names);
        Ok((step, std::mem::replace(&mut self.slots, slots)))
    }

    /// A borrow of the list, where this is a constant whose items somebody wants one by one.
    pub(super) fn list_of_constant(&mut self, e: &'p Expr) -> Made<Option<Step>> {
        if !matches!(e.ty, Ty::Vector(_)) {
            return Ok(None);
        }
        if matches!(&e.kind, Is::Vector(items) if !items.is_empty()) && is_written(e) {
            return Ok(Some(Step::Lend(Place::Fixed(self.constant(e)?))));
        }

        self.kept(e)
    }
}

/// Is it a part of a kept constant, or all of it?
pub(super) fn is_of_constant(e: &Expr) -> bool {
    match &e.kind {
        Is::Std(KEPT, _) => true,
        Is::Field(of, _) | Is::Index(of, _) => is_of_constant(of),
        // `S[i]`, and not `S.remove i`.
        Is::Std("vector.remove", xs) if e.span == xs[1].span => match &xs[0].kind {
            Is::RefMut(list) => is_of_constant(list),
            _ => false,
        },
        _ => false,
    }
}

/// Where a list and the like begins, in the text of the program.
fn first_item(e: &Expr) -> &Expr {
    match &e.kind {
        Is::Vector(xs) | Is::Tuple(xs) | Is::Variant(_, xs) => xs.first().map_or(e, first_item),
        Is::Struct(fields) => fields.first().map_or(e, |field| first_item(&field.1)),
        _ => e,
    }
}

/// Is it only numbers, texts and lists of them?
fn is_written(e: &Expr) -> bool {
    match &e.kind {
        Is::Bool(_) | Is::Int(_) | Is::Float(_) | Is::Char(_) | Is::Str(_) | Is::Limit(_) => true,
        Is::Ref(x) => matches!(x.kind, Is::Str(_)),
        Is::Neg(x) => matches!(x.kind, Is::Int(_) | Is::Float(_)),
        Is::Vector(xs) | Is::Tuple(xs) => xs.iter().all(is_written),
        _ => false,
    }
}

/// Are these two the same value? A list and the first list in it begin at the same place.
fn is_same(a: &Expr, b: &Expr) -> bool {
    let all = |a: &[Expr], b: &[Expr]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| is_same(a, b));

    a.ty == b.ty
        && match (&a.kind, &b.kind) {
            (Is::Unit, Is::Unit) => true,
            (Is::Bool(a), Is::Bool(b)) => a == b,
            (Is::Int(a), Is::Int(b)) => a == b,
            (Is::Float(a), Is::Float(b)) => a.to_bits() == b.to_bits(),
            (Is::Char(a), Is::Char(b)) => a == b,
            (Is::Str(a), Is::Str(b)) => a == b,
            (Is::Limit(a), Is::Limit(b)) => a == b,
            (Is::Ref(a), Is::Ref(b)) | (Is::Neg(a), Is::Neg(b)) => is_same(a, b),
            (Is::Vector(a), Is::Vector(b)) | (Is::Tuple(a), Is::Tuple(b)) => all(a, b),
            (Is::Variant(a, xs), Is::Variant(b, ys)) => a == b && all(xs, ys),
            (Is::Struct(a), Is::Struct(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.0 == b.0 && is_same(&a.1, &b.1))
            }
            _ => false,
        }
}
