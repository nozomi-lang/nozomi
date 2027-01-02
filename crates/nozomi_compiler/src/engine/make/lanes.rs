//! The steps for values with several numbers, such as an `f32x8`.

use super::super::lanes::{Does, Lane, Lanes};
use super::super::steps::{Math, Step};
use super::{Made, Maker};
use crate::ast::Span;
use crate::core::{Expr, Ty};
use std::cmp::Ordering;

/// The type of one of them, by its name.
pub(super) fn type_of(name: &'static str) -> Ty {
    match name {
        "bool" => Ty::Bool,
        "f32" | "f64" => Ty::Float(name),
        name => Ty::Int(name),
    }
}

impl<'p> Maker<'p> {
    pub(super) fn lanes<const N: usize>(&mut self, does: Does, given: [&'p Expr; N], e: &Expr) -> Made<Step> {
        let of = self.lane(&given[0].ty)?;
        let given = given.iter().map(|x| self.step(x)).collect::<Made<_>>()?;
        Ok(Step::Lanes(Box::new(Lanes { does, of, given, at: self.at(&e.span) })))
    }
    /// `place += value`
    pub(super) fn change_lanes(&mut self, math: Math, place: &'p Expr, value: &'p Expr, span: &Span) -> Made<Step> {
        let (of, value) = (self.lane(&place.ty)?, self.step(value)?);
        let given = [value, Step::Lend(self.place(place)?)].into();
        Ok(Step::Lanes(Box::new(Lanes { does: Does::Change(math), of, given, at: self.at(span) })))
    }
    fn lane(&mut self, ty: &Ty) -> Made<Lane> {
        Ok(match ty.strip() {
            Ty::Lanes("bool", _) => Lane::Bool,
            Ty::Lanes("f32", _) => Lane::Single,
            Ty::Lanes("f64", _) => Lane::Float,
            Ty::Lanes(of, _) => Lane::Whole(self.width(&type_of(of))?),
            // They all come from the same number, or from the items of a Vector.
            _ => Lane::Bool,
        })
    }

    pub(super) fn lanes_step(&mut self, name: &str, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        self.form(&e.ty)?;
        let count = if let Ty::Lanes(_, count) = e.ty { count } else { 0 };

        let does = match name {
            "lanes.all" => Does::All(count),
            "lanes.load" => Does::Load(count),
            "lanes.store" => Does::Store,
            "lanes.from" => Does::To(self.lane(&e.ty)?),
            "lanes.at" => Does::Lane,
            "lanes.equal" => Does::Is(Ordering::Equal),
            "lanes.less" => Does::Is(Ordering::Less),
            "lanes.greater" => Does::Is(Ordering::Greater),
            "lanes.min" => Does::Min,
            "lanes.max" => Does::Max,
            "lanes.abs" => Does::Abs,
            "lanes.sqrt" => Does::Sqrt,
            "lanes.mul_add" => Does::MulAdd,
            "lanes.sum" => Does::Sum,
            "lanes.largest" => Does::Largest,
            "lanes.smallest" => Does::Smallest,
            "lanes.any" => Does::Any,
            "lanes.every" => Does::Every,
            "lanes.count" => Does::Count,
            "lanes.places" | "lanes.each_place" => Does::Places,
            "lanes.choose" => Does::Choose,
            name => return Err(format!("`{name}`")),
        };

        let (of, at) = (self.lane(&given[0].ty)?, self.at(&e.span));
        Ok(Step::Lanes(Box::new(Lanes { does, of, given: self.steps(given)?, at })))
    }
}
