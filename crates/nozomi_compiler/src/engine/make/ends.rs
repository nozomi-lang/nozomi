//! Where the values of a function end, in a program that can see it. Each has a slot, and the slots
//! of a block are emptied from last to first. `rust.rs` prints a program so that Rust does the same:
//! what it gives a variable of its own there, ends here with the names.

use super::super::ends::Ends;
use super::super::place::Place;
use super::super::steps::Step;
use super::{Made, Maker};
use crate::core::{Expr, Field, Iter, Kind, Stmt, Ty, TypeKind};
use crate::rust::{find_borrowed, order};

impl<'p> Maker<'p> {
    /// How a value of this type ends.
    pub(super) fn ends_of(&mut self, ty: &Ty) -> Ends {
        if !self.sees_drops || !matches!(ty, Ty::Named(..) | Ty::Tuple(_)) {
            return Ends::Quietly;
        }
        if let Some(known) = self.ends.get(ty) {
            return *known;
        }

        let program = self.program;
        let several = |fields: &[Field]| fields.iter().filter(|f| runs_code(program, &f.ty)).count() > 1;
        let def = program.types.get(ty);

        let is_in_order = match (ty, def.map(|def| &def.kind)) {
            (Ty::Tuple(ts), _) => order::is_last_first(program, ts),
            (_, Some(TypeKind::Struct(fields))) => several(fields),
            (_, Some(TypeKind::Enum(variants))) => variants.iter().any(|v| several(&v.fields)),
            _ => false,
        };

        let ends = match def.and_then(|def| def.drop.as_ref()) {
            Some(function) if !order::only_frees(ty) || self.runs_code(ty) => Ends::Drops(self.function(function)),
            _ if is_in_order => Ends::InOrder,
            _ => Ends::Quietly,
        };
        self.ends.insert(ty.clone(), ends);
        ends
    }
    pub(super) fn runs_code(&self, ty: &Ty) -> bool {
        self.sees_drops && runs_code(self.program, ty)
    }

    /// Has it an own `drop`?
    pub(super) fn drops(&mut self, ty: &Ty) -> bool {
        matches!(self.ends_of(ty), Ends::Drops(_))
    }

    /// A step that is a block for Rust: every slot that it asks for is empty after it.
    pub(super) fn scoped(&mut self, e: &'p Expr) -> Made<Step> {
        if self.is_quiet(e) {
            return self.quietly(e);
        }

        self.scope(|maker| maker.step(e))
    }

    /// Nothing ends in it that somebody sees, so it is made as in a program without a `drop`.
    pub(super) fn quietly(&mut self, e: &'p Expr) -> Made<Step> {
        let sees_drops = self.sees_drops && !self.is_quiet(e);
        let before = std::mem::replace(&mut self.sees_drops, sees_drops);
        let unnamed = self.unnamed.len();
        let step = self.step(e);

        if !sees_drops {
            self.unnamed.truncate(unnamed);
        }

        self.sees_drops = before;
        step
    }
    fn is_quiet(&self, e: &Expr) -> bool {
        self.quiet.contains(&std::ptr::from_ref(e))
    }
    /// Finds all those in this one, from their types. A borrow or pointer counts as what it leads to.
    pub(super) fn find_quiet(&mut self, e: &Expr) -> bool {
        let mut is_quiet = self.is_quiet_type(e.ty.strip());
        e.parts_ref(&mut |part| is_quiet &= self.find_quiet(part));

        if let Kind::Block(stmts, _) = &e.kind {
            // Nothing in the loop has to say what type `next` gives.
            let gives = |stmt: &Stmt| match stmt {
                Stmt::For { iter: Iter::User(_, next), .. } => self.program.fns.get(next).map(|f| f.ret.clone()),
                _ => None,
            };
            let all: Vec<Ty> = stmts.iter().filter_map(gives).collect();
            is_quiet &= all.iter().all(|ty| self.is_quiet_type(ty));
        }
        if is_quiet {
            self.quiet.insert(e);
        }

        is_quiet
    }
    fn is_quiet_type(&mut self, ty: &Ty) -> bool {
        if let Some(known) = self.quiet_types.get(ty) {
            return *known;
        }

        let is_quiet = match ty {
            Ty::Ptr(to, _) => self.is_quiet_type(to.strip()),
            ty => !self.runs_code(ty),
        };
        self.quiet_types.insert(ty.clone(), is_quiet);
        is_quiet
    }
    pub(super) fn scope(&mut self, make: impl FnOnce(&mut Self) -> Made<Step>) -> Made<Step> {
        let first = self.slots;
        self.scope_from(first, make)
    }
    pub(super) fn scope_from(&mut self, first: u32, make: impl FnOnce(&mut Self) -> Made<Step>) -> Made<Step> {
        let unnamed = self.unnamed.len();
        let step = make(self)?;
        self.unnamed.truncate(unnamed);

        if !self.sees_drops || first == self.slots && ends_nothing(&step) {
            return Ok(step);
        }

        Ok(Step::Scope(Box::new((step, first..self.slots))))
    }

    /// The steps of a statement, and the end of the values without a name in it.
    pub(super) fn statement(
        &mut self,
        steps: &mut Vec<Step>,
        make: impl FnOnce(&mut Self, &mut Vec<Step>) -> Made<()>,
    ) -> Made<()> {
        let unnamed = self.unnamed.len();
        make(self, steps)?;
        let ended = self.unnamed.split_off(unnamed);

        if self.sees_drops {
            steps.push(Step::End(ended.into_iter().rev().collect()));
        }

        Ok(())
    }
    /// What a value of a name borrows lasts as long as the name.
    pub(super) fn lasts(&mut self, value: &'p Expr) {
        if self.sees_drops {
            find_borrowed(value, false, &mut self.lasting);
        }
    }
    /// A slot for a value without a name.
    pub(super) fn unnamed_slot(&mut self, e: &Expr) -> u32 {
        let slot = self.slot();

        if !self.lasting.contains(&std::ptr::from_ref(e)) {
            self.unnamed.push(slot);
        }

        slot
    }
}

fn runs_code(program: &crate::core::Program, ty: &Ty) -> bool {
    order::runs_code(program, ty, &mut Vec::new())
}

/// Does nothing end in it, or because of it?
fn ends_nothing(step: &Step) -> bool {
    match step {
        Step::Empty | Step::Bool(_) | Step::Int(_) | Step::Float(_) | Step::Single(_) | Step::Char(_) => true,
        Step::Copy(Place::Local(_) | Place::Behind(_)) | Step::Take(Place::Local(_)) => true,
        Step::Less(of) | Step::Same(of) | Step::Compare(_, _, of, _) => of.iter().all(ends_nothing),
        Step::Add(_, of, _) | Step::Sub(_, of, _) | Step::Mul(_, of, _) => of.iter().all(ends_nothing),
        _ => false,
    }
}
