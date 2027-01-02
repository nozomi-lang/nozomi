//! A `fun` in a function: a part of that, or a function of its own with what it takes along.

use super::super::place::Place;
use super::super::steps::{CallValue, Function, Here, NewFun, Step};
use super::used::{way_to, Finder, Used};
use super::{block, Made, Maker};
use crate::core::{Expr, Iter, Kind as Is, Stmt, Ty};

/// A `fun` stays with what `pair.first` leads to, also if `pair.first` gets another borrow later.
pub(super) struct TakenBorrow {
    way: String,
    slot: u32,
}

pub(super) type Written<'p> = (&'p [(String, Ty)], &'p Expr, bool);

/// The parts of a `fun`.
pub(super) fn written(e: &Expr) -> Option<Written<'_>> {
    match &e.kind {
        Is::Closure { params, body, moves } => Some((params, body, *moves)),
        _ => None,
    }
}

impl<'p> Maker<'p> {
    pub(super) fn used_by(&mut self, (params, body, _): Written<'p>) -> Vec<Used<'p>> {
        let own = params.iter().map(|p| p.0.as_str()).collect();
        Finder::of(self, own).used_by(body)
    }

    /// The slot with this borrow, if it is one that the `fun` took out of a field, or from behind
    /// a `&mut`.
    pub(super) fn taken_borrow(&self, e: &Expr) -> Option<u32> {
        let can_be = matches!((&e.kind, &e.ty), (Is::Field(..) | Is::Deref(_), Ty::Ref(_) | Ty::RefMut(_)));

        if self.taken_borrows.is_empty() || !can_be {
            return None;
        }

        let way = way_to(e)?;
        self.taken_borrows.iter().rev().find(|taken| taken.way == way).map(|taken| taken.slot)
    }
    /// A slot for such a borrow.
    fn take_borrow(&mut self, e: &Expr) {
        let slot = self.slot();
        self.taken_borrows.extend(way_to(e).map(|way| TakenBorrow { way, slot }));
    }

    /// A `fun` that is a part of the function around it sees each variable as it is now. If a
    /// variable gets another borrow while such a `fun` is still used, it has to stay with the
    /// earlier one.
    fn keeps_all(&mut self) -> bool {
        if self.keeps_all.is_none() {
            self.keeps_all = self.body.map(|body| self.changes_beside_a_fun(body));
        }

        self.keeps_all == Some(true)
    }
    fn changes_beside_a_fun(&self, e: &Expr) -> bool {
        let here = match &e.kind {
            Is::Closure { body, .. } => self.changes_a_borrow(body),
            Is::Block(stmts, _) => stmts.iter().any(|stmt| match stmt {
                Stmt::For { iter: Iter::Items(x) | Iter::User(x, _) | Iter::Rust(x, _), body, .. } => {
                    has_fun(x) && self.changes_a_borrow(body)
                }
                _ => false,
            }),
            _ => false,
        };
        here || any_part(e, &mut |x| self.changes_beside_a_fun(x))
    }
    fn changes_a_borrow(&self, e: &Expr) -> bool {
        let here = match &e.kind {
            Is::RefMut(x) => self.program.holds(&x.ty),
            Is::Block(stmts, _) => {
                stmts.iter().any(|stmt| matches!(stmt, Stmt::Assign(place, _) if self.program.holds(&place.ty)))
            }
            _ => false,
        };
        here || any_part(e, &mut |x| self.changes_a_borrow(x))
    }

    /// An argument of a function of the library. None of those keeps a function, except a chain
    /// that a name keeps.
    pub(super) fn argument_of_library(&mut self, e: &'p Expr) -> Made<Step> {
        match written(e) {
            Some(fun) if !self.is_kept && !self.keeps_all() && !self.ends_with_it(fun) => self.fun_here(fun),
            _ => self.step(e),
        }
    }

    /// Does a value that this `fun` takes along end with it, where somebody can see that?
    fn ends_with_it(&mut self, fun: Written<'p>) -> bool {
        let takes = |u: &Used| u.borrow.is_none() && (fun.2 || u.is_taken);
        self.sees_drops && self.used_by(fun).iter().any(|u| takes(u) && self.runs_code(u.ty))
    }

    /// A function that is a part of the one around it, and sees its variables.
    fn fun_here(&mut self, fun: Written<'p>) -> Made<Step> {
        let (names, borrows) = (self.names.len(), self.taken_borrows.len());
        let mut steps = self.taken_along(fun)?;
        let first = self.slots;

        for (name, ty) in fun.0 {
            self.form(ty)?;
            self.name(name);
        }

        let body = self.scope_from(first, |maker| maker.body_inside(fun.1))?;
        self.names.truncate(names);
        self.taken_borrows.truncate(borrows);
        self.here.push(Here { first, body });
        steps.push(Step::Here(self.here.len() as u32 - 1));
        Ok(block(steps))
    }
    /// A `move fun` has its own values from when it is made.
    fn taken_along(&mut self, fun: Written<'p>) -> Made<Vec<Step>> {
        let mut steps = Vec::new();

        if !fun.2 {
            return Ok(steps);
        }

        for used in self.used_by(fun) {
            let value = self.value_of(&used, fun.1)?;

            match used.borrow {
                Some(e) => self.take_borrow(e),
                None => _ = self.name(used.name),
            }

            self.unnamed.push(self.slots - 1);
            steps.push(Step::Let(self.slots - 1, Box::new(value)));
        }

        Ok(steps)
    }
    fn value_of(&mut self, used: &Used<'p>, body: &Expr) -> Made<Step> {
        if let Some(e) = used.borrow {
            self.form(&e.ty)?;
            return Ok(Step::Copy(self.place(e)?));
        }

        self.form(used.ty)?;

        let place = self.place_of(used.name)?;
        let is_copied = self.stays(used.ty) || self.is_copied(used.ty);

        if is_copied {
            return Ok(Step::Copy(place));
        }
        if !used.is_only_parts || used.is_moved && self.drops(used.ty) {
            return Ok(Step::Take(place));
        }

        // The others stay, so what the `fun` doesn't look at ends there.
        match self.runs_code(used.ty) {
            true if used.is_moved && used.takes_end => Err("a `fun` that takes a part with an own `drop`".into()),
            _ => Ok(Step::Glance(place, self.at(&body.span))),
        }
    }

    /// The body of a `fun`. A `return` in it leaves only that.
    fn body_inside(&mut self, body: &'p Expr) -> Made<Step> {
        let running = std::mem::take(&mut self.running);
        let step = self.quietly(body)?;
        self.running = running;
        Ok(if has_return(body) { Step::Inline(Box::new(step)) } else { step })
    }

    /// A function of its own.
    pub(super) fn new_fun(&mut self, e: &'p Expr) -> Made<Step> {
        let Some(fun) = written(e) else { return Err("this `fun`".into()) };
        let (params, body, moves) = fun;
        let mut captured = Vec::new();
        let mut names = Vec::new();

        for (name, ty) in params {
            self.form(ty)?;
            names.push((name.as_str(), None, false));
        }

        for used in self.used_by(fun) {
            if used.borrow.is_some() {
                captured.push((self.value_of(&used, fun.1)?, false));
                names.push((used.name, used.borrow, false));
                continue;
            }

            let is_small = self.is_small(used.ty);
            let is_own = (moves || used.is_taken) && (!is_small || used.is_changed);

            let value = if moves || used.is_taken {
                self.value_of(&used, fun.1)?
            } else {
                self.form(used.ty)?;
                let place = self.place_of(used.name)?;
                if is_small && !used.is_changed {
                    Step::Copy(place)
                } else {
                    Step::Lend(place)
                }
            };
            captured.push((value, is_own));
            names.push((used.name, None, !is_small || used.is_changed));
        }

        // The body has nothing else of the function around it.
        let around = (
            std::mem::take(&mut self.names),
            std::mem::take(&mut self.lent_names),
            std::mem::take(&mut self.taken_borrows),
            std::mem::take(&mut self.asked),
            std::mem::take(&mut self.unnamed),
            std::mem::take(&mut self.slots),
            std::mem::take(&mut self.is_kept),
            std::mem::take(&mut self.depth),
            std::mem::take(&mut self.deepest),
        );
        let parameters = names.len();

        for (name, borrow, is_lent) in names {
            if let Some(e) = borrow {
                self.take_borrow(e);
                continue;
            }

            let slot = self.name(name);

            if is_lent {
                self.lent_names.push(slot);
            }
        }

        let body = self.scope_from(0, |maker| maker.body_inside(body))?;
        let (slots, depth) = (self.slots as usize, self.deepest);
        (
            self.names,
            self.lent_names,
            self.taken_borrows,
            self.asked,
            self.unnamed,
            self.slots,
            self.is_kept,
            self.depth,
            self.deepest,
        ) = around;

        self.inside.push(Function {
            name: None,
            of_library: false,
            is_inside: true,
            at: 0,
            parameters,
            slots,
            depth,
            body,
        });
        let function = self.inside.len() as u32 - 1;
        Ok(Step::Fun(Box::new(NewFun { function, captured: captured.into() })))
    }

    /// `f x y`, for a value that is a function.
    pub(super) fn call_value(&mut self, f: &'p Expr, given: &'p [Expr], e: &'p Expr) -> Made<Step> {
        let fun = self.step(f)?;
        let fun = self.seen(fun, &f.ty)?;
        let (given, at) = (self.steps(given)?, self.at(&e.span));
        Ok(Step::CallValue(Box::new(CallValue { fun, given, at })))
    }

    /// The call of a function that runs at most once, right where it is written: what has to run
    /// before, and the call itself.
    pub(super) fn call_once(&mut self, f: &'p Expr, given: Option<Step>) -> Made<(Vec<Step>, Step)> {
        let own = written(f);
        let Some(fun) = own.filter(|fun| !self.ends_with_it(*fun)) else {
            let unnamed = self.unnamed.len();
            let (slot, step, at) = (self.slot(), self.step(f)?, self.at(&f.span));

            if self.sees_drops && self.unnamed.len() > unnamed {
                return Err("a value without a name in this function".into());
            }

            let (before, fun) = (Step::Let(slot, Box::new(step)), Step::Take(Place::Local(slot)));
            let given = given.into_iter().collect();
            return Ok((vec![before], Step::CallValue(Box::new(CallValue { fun, given, at }))));
        };
        let (names, borrows) = (self.names.len(), self.taken_borrows.len());
        let before = self.taken_along(fun)?;
        let call = self.scope(|maker| {
            let mut steps = Vec::new();

            if let (Some((name, ty)), Some(given)) = (fun.0.first(), given) {
                maker.form(ty)?;
                let slot = maker.name(name);
                steps.push(Step::Let(slot, Box::new(given)));
            }

            steps.push(maker.body_inside(fun.1)?);
            Ok(block(steps))
        })?;
        self.names.truncate(names);
        self.taken_borrows.truncate(borrows);
        Ok((before, call))
    }
}

/// Is there a `return` in it that leaves it? One in a `fun` in it doesn't.
fn has_return(e: &Expr) -> bool {
    match &e.kind {
        Is::Return(_) => true,
        Is::Closure { .. } | Is::Inline(_) => false,
        _ => any_part(e, &mut has_return),
    }
}
fn has_fun(e: &Expr) -> bool {
    matches!(e.kind, Is::Closure { .. }) || any_part(e, &mut has_fun)
}
fn any_part(e: &Expr, test: &mut dyn FnMut(&Expr) -> bool) -> bool {
    let mut found = false;
    e.parts_ref(&mut |x| found = found || test(x));
    found
}
