//! `dyn &circle`, and the calls of its methods.
//!
//! Such a borrow is a variant: its tag says which type the value has, and its field is the borrow of
//! the value.

use super::super::place::{From, Place, Turn, Way};
use super::super::steps::{Call, Check, Step};
use super::{behind, block, Made, Maker};
use crate::ast::Span;
use crate::core::{DynType, Expr, Ty};

impl<'p> Maker<'p> {
    pub(super) fn dyn_type(&self, ty: &Ty) -> Made<&'p DynType> {
        self.program.dyns.iter().find(|d| d.ty == *ty).ok_or_else(|| format!("the type `{ty}`"))
    }

    pub(super) fn new_dyn(&mut self, borrow: &'p Expr, ty: &Ty) -> Made<Step> {
        self.form(ty)?;
        let of = borrow.ty.strip();
        let tag = self.dyn_type(ty.strip())?.impls.iter().position(|(ty, _)| ty == of);
        let tag = tag.ok_or_else(|| format!("a `{of}` as a `{ty}`"))?;
        Ok(Step::Variant(tag as u32, [self.step(borrow)?].into()))
    }

    /// The arguments are in slots, since the type of the value says what its method does with them.
    pub(super) fn call_of_dyn(&mut self, name: &'p str, given: &'p [Expr], span: &Span) -> Made<Step> {
        let given = self.steps(given)?;
        let first = self.slots;
        let mut steps = Vec::with_capacity(given.len() + 1);
        let mut slots = Vec::with_capacity(given.len());

        for step in given {
            let slot = self.slot();
            slots.push(slot);
            steps.push(Step::Let(slot, Box::new(step)));
        }

        self.scope_from(first, |maker| {
            steps.push(maker.method_of_dyn(&slots, name, span)?);
            Ok(block(steps))
        })
    }

    /// Calls the method of the type that the value has. `name` is the function for all of them.
    pub(super) fn method_of_dyn(&mut self, slots: &[u32], name: &str, span: &Span) -> Made<Step> {
        let mut methods = self.program.dyns.iter().flat_map(|d| d.methods.iter().enumerate().map(move |m| (d, m)));
        let (of, (n, method)) =
            methods.find(|(_, (_, method))| method.call == name).ok_or_else(|| format!("the method `{name}`"))?;
        let at = self.at(span);
        let mut arms = Vec::with_capacity(of.impls.len());

        for (tag, (ty, functions)) in of.impls.iter().enumerate() {
            let (function, needed) = &functions[n];
            let mut given = vec![self.itself(ty, slots[0], &needed[0])];

            for ((slot, is), needed) in slots.iter().zip(&method.params).zip(needed).skip(1) {
                given.push(self.as_needed(*slot, is, needed));
            }

            let call = Call { function: self.function(function), given: given.into(), at };
            // There is no other type for the last one.
            let test = match tag + 1 == of.impls.len() {
                true => Step::Bool(true),
                false => Step::Is(Box::new((Place::Local(slots[0]), Check::Tag(tag as u32)))),
            };
            arms.push((test, Step::Call(Box::new(call))));
        }

        Ok(Step::Match(arms.into()))
    }

    /// The value behind the `dyn` in this slot, as its own method takes `self`.
    fn itself(&mut self, ty: &Ty, slot: u32, needed: &Ty) -> Step {
        let way = Way { from: From::Local(slot), turns: [Turn::Field(0)].into() };
        let borrow = Step::Copy(Place::Far(Box::new(way)));

        match needed {
            Ty::RefMut(_) => borrow,
            Ty::Ref(_) if !self.is_small(ty) => borrow,
            // A `&mut` of something small isn't the value itself.
            _ => Step::Copy(behind(borrow)),
        }
    }
    /// Another argument, which each type can take by value or only look at.
    fn as_needed(&mut self, slot: u32, given: &Ty, needed: &Ty) -> Step {
        let place = Place::Local(slot);

        match needed {
            _ if given == needed && self.stays(given) => Step::Copy(place),
            _ if given == needed => Step::Take(place),
            Ty::Ref(_) if self.is_small(given) => Step::Copy(place),
            _ => Step::Lend(place),
        }
    }
}
