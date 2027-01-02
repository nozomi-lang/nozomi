//! Patterns: a test for whether a value fits, and the steps that give its parts their names.

use super::super::place::{From, Place, Turn, Way, LONGEST};
use super::super::steps::{Check, Kind, Step, Test};
use super::{block, Made, Maker};
use crate::core::{Expr, Pat, Ty};

/// Where a part of the value is that a pattern looks at.
#[derive(Clone)]
pub(super) struct Spot {
    slot: u32,
    /// The slot has a borrow of the value.
    is_behind: bool,
    /// Its fields, or its items from the end.
    turns: Vec<(u32, bool)>,
}

/// Does the pattern take the value apart, or give borrows of its parts?
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Held {
    Own,
    Ref,
    Mut,
}

/// Where a part without a name stays when a pattern takes a value apart.
#[derive(Clone, Copy, PartialEq)]
enum Left {
    /// In a slot of its own.
    Apart,
    /// Where it was.
    Inside,
}

impl Spot {
    fn of(slot: u32, is_behind: bool) -> Spot {
        Spot { slot, is_behind, turns: Vec::new() }
    }
    pub(super) fn further(&self, field: u32) -> Spot {
        let mut spot = self.clone();
        spot.turns.push((field, false));
        spot
    }
    fn from_end(&self, n: u32) -> Spot {
        let mut spot = self.clone();
        spot.turns.push((n, true));
        spot
    }
    pub(super) fn place(&self) -> Place {
        if self.turns.is_empty() {
            return if self.is_behind { Place::Behind(self.slot) } else { Place::Local(self.slot) };
        }

        let from = if self.is_behind { From::Behind(self.slot) } else { From::Local(self.slot) };
        let turns = self.turns.iter().map(|(n, is_end)| if *is_end { Turn::FromEnd(*n) } else { Turn::Field(*n) });
        Place::Far(Box::new(Way { from, turns: turns.collect() }))
    }
}

impl<'p> Maker<'p> {
    /// Gives a value a slot for as long as its pattern needs it.
    pub(super) fn keep(&mut self, value: Step, steps: &mut Vec<Step>) -> Spot {
        let slot = self.slot();
        steps.push(Step::Let(slot, Box::new(value)));
        Spot::of(slot, false)
    }

    /// What a pattern looks at, and how it has that.
    pub(super) fn subject(&mut self, subject: &'p Expr, steps: &mut Vec<Step>) -> Made<(Spot, Held)> {
        let value = self.step(subject)?;
        self.kept_subject(value, &subject.ty, steps)
    }
    pub(super) fn kept_subject(&mut self, value: Step, ty: &Ty, steps: &mut Vec<Step>) -> Made<(Spot, Held)> {
        self.form(ty)?;
        let slot = self.keep(value, steps).slot;
        Ok(self.spot_of(slot, ty))
    }
    pub(super) fn spot_of(&mut self, slot: u32, ty: &Ty) -> (Spot, Held) {
        match ty {
            Ty::Ref(t) => (Spot::of(slot, !self.is_small(t)), Held::Ref),
            Ty::RefMut(_) => (Spot::of(slot, true), Held::Mut),
            _ => (Spot::of(slot, false), Held::Own),
        }
    }

    /// Does the value at this place, of this type, fit? `None` if each one does.
    pub(super) fn test(&mut self, pat: &'p Pat, spot: &Spot, ty: &Ty) -> Made<Option<Step>> {
        if spot.turns.len() > LONGEST {
            return Err("a pattern this deep".into());
        }

        let is = |check| Some(Step::Is(Box::new((spot.place(), check))));

        Ok(match pat {
            Pat::Wild | Pat::Bind(..) => None,
            Pat::Bool(true) => Some(Step::Copy(spot.place())),
            Pat::Bool(false) => Some(Step::Not(Box::new(Step::Copy(spot.place())))),
            Pat::Int(_) | Pat::Char(_) => Some(self.test_simple(Test::Same, pat, spot, ty)?),
            Pat::Range(from, to, is_inclusive) => {
                let from = self.test_simple(Test::AtLeast, from, spot, ty)?;
                let end = if *is_inclusive { Test::AtMost } else { Test::Less };
                Some(Step::And(Box::new([from, self.test_simple(end, to, spot, ty)?])))
            }
            Pat::Str(text) => is(Check::Text(text.as_str().into())),
            Pat::Deref(_, inner) => {
                let mut steps = Vec::new();
                let (spot, _) = self.behind(spot, ty, &mut steps);

                self.test(inner, &spot, ty.strip_one())?.map(|test| {
                    steps.push(test);
                    block(steps)
                })
            }
            Pat::As(inner, _) => self.test(inner, spot, ty)?,
            Pat::Or(sides) => {
                let mut all = None;

                for side in sides.iter().rev() {
                    let Some(test) = self.test(side, spot, ty)? else { return Ok(None) };
                    all = Some(match all {
                        None => test,
                        Some(others) => Step::Or(Box::new([test, others])),
                    });
                }

                all
            }
            Pat::Tuple(types, parts) => {
                let mut all = None;

                for (i, (part, ty)) in parts.iter().zip(types).enumerate() {
                    all = and(all, self.test(part, &spot.further(i as u32), ty)?);
                }

                all
            }
            Pat::Struct(of, fields) => {
                let mut all = None;

                for (field, part) in fields {
                    let n = self.field(of, &field.name)?;
                    all = and(all, self.test(part, &spot.further(n), &field.ty)?);
                }

                all
            }
            Pat::Variant(of, variant, parts) => {
                let is_bare = self.is_bare(of);

                let mut all = match (is_bare, variant.name.as_str()) {
                    (true, "None") => is(Check::None),
                    (true, _) => is(Check::Some),
                    _ => is(Check::Tag(self.tag(of, &variant.name)?)),
                };

                for (i, (part, field)) in parts.iter().zip(&variant.fields).enumerate() {
                    let spot = if is_bare { spot.clone() } else { spot.further(i as u32) };
                    all = and(all, self.test(part, &spot, &field.ty)?);
                }

                all
            }
            Pat::Slice { before, open, after, .. } => {
                let Ty::Vector(item) = ty else { return Err(format!("this pattern for a `{ty}`")) };
                let mut all = is(Check::Length(before.len() + after.len(), *open));

                for (i, part) in before.iter().enumerate() {
                    all = and(all, self.test(part, &spot.further(i as u32), item)?);
                }

                for (i, part) in after.iter().enumerate() {
                    all = and(all, self.test(part, &spot.from_end((after.len() - i) as u32), item)?);
                }

                all
            }
            Pat::Rust(..) => return Err("a crate".into()),
        })
    }

    fn test_simple(&mut self, test: Test, pat: &Pat, spot: &Spot, ty: &Ty) -> Made<Step> {
        let value = Step::Copy(spot.place());

        Ok(match pat {
            Pat::Int(n) => {
                let sides = Box::new([value, self.number(*n, ty)?]);
                super::compared(test, Kind::of(self.width(ty)?), sides, 0)
            }
            Pat::Char(c) => Step::Compare(test, Kind::Other, Box::new([value, Step::Char(*c)]), 0),
            _ => return Err("this pattern".into()),
        })
    }

    /// What the borrow at this place leads to.
    fn behind(&mut self, spot: &Spot, ty: &Ty, steps: &mut Vec<Step>) -> (Spot, Held) {
        let held = if matches!(ty, Ty::RefMut(_)) { Held::Mut } else { Held::Ref };

        if matches!(ty, Ty::Ref(t) if self.is_small(t)) {
            return (spot.clone(), held);
        }

        let slot = self.keep(Step::Copy(spot.place()), steps).slot;
        (Spot::of(slot, true), held)
    }

    /// The names of a pattern that is known to fit.
    pub(super) fn bind(&mut self, pat: &'p Pat, spot: &Spot, ty: &Ty, held: Held, steps: &mut Vec<Step>) -> Made<()> {
        if spot.turns.len() > LONGEST {
            return Err("a pattern this deep".into());
        }

        match pat {
            Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Range(..) | Pat::Str(_) => {}
            Pat::Bind(name, of, is_copied) => {
                self.form(of)?;
                let is_small = match held {
                    Held::Own => self.stays(ty),
                    Held::Ref => self.is_small(ty),
                    Held::Mut => false,
                };
                let value = match held {
                    _ if *is_copied || is_small => Step::Copy(spot.place()),
                    Held::Own => Step::Take(spot.place()),
                    _ => Step::Lend(spot.place()),
                };
                let slot = self.name(name);
                steps.push(Step::Let(slot, Box::new(value)));
            }
            Pat::Deref(_, inner) => {
                let (spot, held) = self.behind(spot, ty, steps);
                self.bind(inner, &spot, ty.strip_one(), held, steps)?;
            }
            Pat::As(inner, name) => {
                self.bind(inner, spot, ty, held, steps)?;
                self.bind(name, spot, ty, held, steps)?;
            }
            Pat::Or(sides) => self.bind_side(sides, spot, ty, held, steps)?,
            Pat::Tuple(types, parts) => {
                let parts = parts.iter().zip(types).enumerate();
                let parts = parts.map(|(i, (part, ty))| (part, spot.further(i as u32), ty)).collect();
                self.bind_parts(parts, Left::Apart, held, steps)?;
            }
            Pat::Struct(of, fields) => {
                let parts = fields.iter().map(|(field, part)| {
                    let n = self.field(of, &field.name)?;
                    Ok((part, spot.further(n), &field.ty))
                });
                let parts = parts.collect::<Made<_>>()?;
                self.bind_parts(parts, Left::Apart, held, steps)?;
            }
            Pat::Variant(of, variant, parts) => {
                let is_bare = self.is_bare(of);

                let parts = parts.iter().zip(&variant.fields).enumerate().map(|(i, (part, field))| {
                    let spot = if is_bare { spot.clone() } else { spot.further(i as u32) };
                    (part, spot, &field.ty)
                });
                self.bind_parts(parts.collect(), Left::Inside, held, steps)?;
            }
            Pat::Slice { before, rest, after, .. } => {
                let Ty::Vector(item) = ty else { return Err(format!("this pattern for a `{ty}`")) };

                let ends = held == Held::Own && self.runs_code(item);
                let spot = &if ends { self.keep(Step::Take(spot.place()), steps) } else { spot.clone() };
                let before_rest = before.iter().enumerate().map(|(i, part)| (part, spot.further(i as u32)));
                let after_rest =
                    after.iter().enumerate().map(|(i, part)| (part, spot.from_end((after.len() - i) as u32)));
                let mut parts: Vec<_> = before_rest.chain(after_rest).collect();

                // Rust takes the items after the rest from the end.
                if ends {
                    parts[before.len()..].reverse();
                }

                for (part, spot) in parts {
                    self.bind_parts(vec![(part, spot, item)], Left::Apart, held, steps)?;
                }

                if let Some(Pat::Bind(name, ..)) = rest.as_deref() {
                    let list = Step::Lend(spot.place());
                    let rest = super::library::rest_of(list, before.len(), after.len());
                    let slot = self.name(name);
                    steps.push(Step::Let(slot, Box::new(rest)));
                }
            }
            Pat::Rust(..) => return Err("a crate".into()),
        }

        Ok(())
    }

    /// The names of several parts of a value. A part that is taken apart itself gets a slot before
    /// all of them, so it ends after them.
    fn bind_parts(
        &mut self,
        mut parts: Vec<(&'p Pat, Spot, &Ty)>,
        left: Left,
        held: Held,
        steps: &mut Vec<Step>,
    ) -> Made<()> {
        if held == Held::Own && self.sees_drops {
            for (pat, spot, ty) in &mut parts {
                let is_apart = left == Left::Apart || !pat.names().is_empty();

                if is_apart && !matches!(pat, Pat::Bind(..)) && self.runs_code(ty) {
                    *spot = self.keep(Step::Take(spot.place()), steps);
                }
            }
        }

        parts.into_iter().try_for_each(|(pat, spot, ty)| self.bind(pat, &spot, ty, held, steps))
    }

    /// The names of the first side that fits. Each side has the same ones.
    fn bind_side(&mut self, sides: &'p [Pat], spot: &Spot, ty: &Ty, held: Held, steps: &mut Vec<Step>) -> Made<()> {
        let names: Vec<&'p String> = sides[0].names().into_iter().map(|n| n.0).collect();

        if names.is_empty() {
            return Ok(());
        }

        let slots: Vec<u32> = names.iter().map(|_| self.slot()).collect();
        let mut all = Step::Empty;

        for side in sides.iter().rev() {
            let before = self.names.len();
            let test = self.test(side, spot, ty)?;
            let binds = self.scope(|maker| {
                let mut binds = Vec::new();
                maker.bind(side, spot, ty, held, &mut binds)?;

                for (name, slot) in names.iter().zip(&slots) {
                    let (_, from) = maker.names[before..].iter().rev().find(|n| n.0 == *name).ok_or("this pattern")?;
                    binds.push(Step::Let(*slot, Box::new(Step::Take(Place::Local(*from)))));
                }

                Ok(block(binds))
            })?;

            self.names.truncate(before);
            all = match test {
                Some(test) => Step::If(Box::new([test, binds, all])),
                None => binds,
            };
        }

        steps.push(all);
        self.names.extend(names.into_iter().map(|n| n.as_str()).zip(slots));
        Ok(())
    }
}

fn and(all: Option<Step>, more: Option<Step>) -> Option<Step> {
    match (all, more) {
        (Some(all), Some(more)) => Some(Step::And(Box::new([all, more]))),
        (all, more) => all.or(more),
    }
}
