//! Places of the lowered form, and borrows of them.

use super::super::library::place_of_item;
use super::super::place::{From, Item, Place, Turn, Way, LONGEST};
use super::super::steps::{Call, Do, Step};
use super::constants::is_of_constant;
use super::library::native;
use super::{is_place, Made, Maker};
use crate::core::{is_part, Expr, Kind as Is, Ty};

/// A way that isn't finished.
pub(super) struct Path {
    from: From,
    turns: Vec<Turn>,
}

impl Path {
    fn of(from: From) -> Path {
        Path { from, turns: Vec::new() }
    }
    fn further(mut self, turn: Turn) -> Path {
        if self.turns.len() == LONGEST {
            self = Path::of(From::Borrow(Step::Lend(self.place())));
        }

        self.turns.push(turn);
        self
    }
    pub(super) fn place(self) -> Place {
        match self.from {
            From::Local(n) if self.turns.is_empty() => Place::Local(n),
            From::Behind(n) if self.turns.is_empty() => Place::Behind(n),
            From::Fixed(n) if self.turns.is_empty() => Place::Fixed(n),
            from => Place::Far(Box::new(Way { from, turns: self.turns.into() })),
        }
    }
}

impl<'p> Maker<'p> {
    pub(super) fn place(&mut self, e: &'p Expr) -> Made<Place> {
        Ok(self.path(e)?.place())
    }

    /// What this borrow leads to.
    pub(super) fn place_behind(&mut self, borrow: &'p Expr) -> Made<Place> {
        Ok(self.path_behind(borrow)?.place())
    }

    fn path(&mut self, e: &'p Expr) -> Made<Path> {
        if let Some(slot) = self.taken_borrow(e) {
            return Ok(Path::of(From::Local(slot)));
        }

        Ok(match &e.kind {
            Is::Local(name) => Path::of(self.home_of(name)?),
            Is::Field(of, name) => {
                let field = self.field(&of.ty, name)?;
                self.path_into(of)?.further(Turn::Field(field))
            }
            Is::Index(of, index) => {
                if let Some(name) = self.program.index_places.get(&of.ty) {
                    return Ok(Path::of(From::Borrow(self.item_of_pool(name, [&**of, &**index], e)?)));
                }
                if let Some(part) = self.part_to_change(e)? {
                    return Ok(Path::of(From::Borrow(part)));
                }

                let is_second = matches!(of.kind, Is::Index(..)) || has_index(of);
                let path = self.path_into(of)?;
                let span = self.program.piped_indexes.get(&index.span).unwrap_or(&index.span);
                let (at, step) = (self.at(span), self.step(index)?);
                let is_checked_before = is_second && !is_quiet(&step);
                path.further(Turn::Item(Item { index: step, at, is_checked_before }))
            }
            Is::Deref(borrow) => self.path_behind(borrow)?,
            _ if is_part(e) => Path::of(From::Borrow(self.step(e)?)),
            Is::Std("vector.remove", xs) if is_of_constant(e) => {
                let Is::RefMut(list) = &xs[0].kind else { unreachable!("just seen") };
                let (path, at, index) = (self.path_into(list)?, self.at(&e.span), self.step(&xs[1])?);
                path.further(Turn::Item(Item { index, at, is_checked_before: false }))
            }
            _ => {
                // A borrow of a small one would be a copy, and that gets a slot below.
                if let Some(constant) = self.kept(e)?.filter(|_| !self.is_small(&e.ty)) {
                    return Ok(Path::of(From::Borrow(constant)));
                }

                self.form(&e.ty)?;
                let step = self.step(e)?;
                Path::of(From::Value(step, self.unnamed_slot(e)))
            }
        })
    }
    /// `pool[id]`, for which a function of the library gives the place, or null.
    fn item_of_pool(&mut self, name: &'p str, [of, id]: [&'p Expr; 2], e: &'p Expr) -> Made<Step> {
        let given = [self.lent(of)?, self.step(id)?].into();
        let (function, at) = (self.function(name), self.at(&e.span));
        let place = Step::Call(Box::new(Call { function, given, at }));
        Ok(Step::Do(Box::new(Do { at, ..native(place_of_item, [place]) })))
    }
    /// The way to something in `of`, which can be a borrow.
    fn path_into(&mut self, of: &'p Expr) -> Made<Path> {
        match of.ty {
            Ty::Ref(_) | Ty::RefMut(_) => self.path_behind(of),
            _ => self.path(of),
        }
    }
    fn path_behind(&mut self, borrow: &'p Expr) -> Made<Path> {
        // Such a borrow is the value itself.
        if matches!(&borrow.ty, Ty::Ref(t) if self.is_small(t)) {
            return self.path(borrow);
        }
        if let Some(slot) = self.taken_borrow(borrow) {
            return Ok(Path::of(From::Behind(slot)));
        }

        Ok(match &borrow.kind {
            Is::Ref(x) | Is::RefMut(x) if is_place(x) => self.path(x)?,
            Is::Local(name) => Path::of(match self.home_of(name)? {
                From::Local(slot) => From::Behind(slot),
                // The variable itself is behind a borrow.
                home => From::Borrow(Step::Copy(Path::of(home).place())),
            }),
            Is::Std(crate::constants::LENT | crate::constants::VALUE, of) => {
                Path::of(From::Fixed(self.constant(&of[0])?))
            }
            Is::Copy(x) | Is::Move(x) if matches!(x.kind, Is::Local(_)) => self.path_behind(x)?,
            _ => Path::of(From::Borrow(self.step(borrow)?)),
        })
    }

    /// Where the value of this name is.
    fn home_of(&mut self, name: &str) -> Made<From> {
        let slot = self.slot_of(name)?;
        Ok(if self.lent_names.contains(&slot) { From::Behind(slot) } else { From::Local(slot) })
    }
    pub(super) fn place_of(&mut self, name: &str) -> Made<Place> {
        Ok(Path::of(self.home_of(name)?).place())
    }
    pub(super) fn slot_of(&mut self, name: &str) -> Made<u32> {
        let found = self.names.iter().rev().find(|n| n.0 == name);
        let slot = found.map(|n| n.1).ok_or_else(|| format!("the name `{name}`"))?;
        self.asked.push(slot);
        Ok(slot)
    }

    /// `&x`
    pub(super) fn lent(&mut self, x: &'p Expr) -> Made<Step> {
        if let Is::Str(text) = &x.kind {
            return Ok(Step::Lend(Place::Fixed(self.text(text))));
        }
        if let Some(part) = self.part(x)? {
            return Ok(part);
        }
        if let Some(constant) = self.kept(x)? {
            return Ok(constant);
        }

        Ok(match self.is_small(&x.ty) {
            true if is_place(x) => Step::Copy(self.place(x)?),
            true => self.step(x)?,
            false => Step::Lend(self.place(x)?),
        })
    }

    /// A text of the program, which is there once.
    pub(super) fn text(&mut self, text: &str) -> u32 {
        if let Some(at) = self.texts.get(text) {
            return *at;
        }

        let at = self.fix(Step::Text(text.into()));
        self.texts.insert(text.into(), at);
        at
    }
    pub(super) fn fix(&mut self, step: Step) -> u32 {
        self.fixed.push(step);
        self.fixed.len() as u32 - 1
    }
}

fn has_index(e: &Expr) -> bool {
    match &e.kind {
        Is::Index(..) => true,
        Is::Field(x, _) | Is::Deref(x) => has_index(x),
        _ => false,
    }
}

/// Does nobody see when it runs?
fn is_quiet(step: &Step) -> bool {
    match step {
        Step::Int(_) => true,
        Step::Copy(place) => !matches!(place, Place::Far(_)),
        _ => false,
    }
}
