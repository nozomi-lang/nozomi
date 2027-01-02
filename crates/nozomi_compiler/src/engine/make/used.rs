//! What a `fun` uses of the variables around it. It is what a closure of Rust would take: of
//! `pair.first.name`, where `pair.first` is a borrow, only that borrow.

use super::functions::written;
use super::{is_place, Maker};
use crate::constants::is_copy;
use crate::core::{Expr, Iter, Kind as Is, Pat, Stmt, Ty};

/// What a `fun` does with a variable around it.
pub(super) struct Used<'p> {
    pub name: &'p str,
    pub ty: &'p Ty,
    pub is_changed: bool,
    /// It takes the value, or a part of it.
    pub is_taken: bool,
    /// It only looks at some of its fields, so the function around it can still have the others.
    pub is_only_parts: bool,
    /// A value whose end somebody can see is in what it looks at.
    pub takes_end: bool,
    /// One of the fields that it uses isn't a `Copy`.
    pub is_moved: bool,
    /// The fields that it changes or takes, each with the way to it: `pair.first`.
    changes: Vec<String>,
    /// It is the borrow in this field, or behind this `&mut`, and not the variable itself.
    pub borrow: Option<&'p Expr>,
}

/// How a place is used.
#[derive(Clone, Copy, PartialEq)]
enum Use {
    Read,
    Change,
    Take,
}

pub(super) struct Finder<'m, 'p> {
    maker: &'m mut Maker<'p>,
    /// The names inside the function.
    own: Vec<&'p str>,
    used: Vec<Used<'p>>,
}

impl<'m, 'p> Finder<'m, 'p> {
    /// `own` are the parameters.
    pub fn of(maker: &'m mut Maker<'p>, own: Vec<&'p str>) -> Self {
        Finder { maker, own, used: Vec::new() }
    }
    pub fn used_by(mut self, body: &'p Expr) -> Vec<Used<'p>> {
        self.look(body);
        self.without_changed_borrows()
    }

    fn add(&mut self, new: Used<'p>) {
        if self.own.contains(&new.name) {
            return;
        }

        let way = |used: &Used| used.borrow.and_then(way_to);

        match self.used.iter_mut().find(|used| used.name == new.name && way(used) == way(&new)) {
            Some(used) => {
                used.changes.extend(new.changes);
                used.is_changed |= new.is_changed;
                used.is_taken |= new.is_taken;
                used.is_only_parts &= new.is_only_parts;
                used.takes_end |= new.takes_end;
                used.is_moved |= new.is_moved;
            }
            None => self.used.push(new),
        }
    }

    /// A borrow in a field that it changes itself isn't taken out of that.
    fn without_changed_borrows(mut self) -> Vec<Used<'p>> {
        let changes: Vec<String> = self.used.iter().flat_map(|used| used.changes.clone()).collect();
        let is_in =
            |way: &str, of: &String| way.strip_prefix(of.as_str()).is_some_and(|w| w.is_empty() || w.starts_with('.'));

        for mut used in std::mem::take(&mut self.used) {
            let way = used.borrow.and_then(way_to);

            if way.is_some_and(|way| changes.iter().any(|of| is_in(&way, of))) {
                used.borrow = None;
            }

            self.add(used);
        }

        self.used
    }

    fn look(&mut self, e: &'p Expr) {
        match &e.kind {
            Is::Copy(x) if is_place(x) && matches!(x.ty, Ty::Ref(_) | Ty::RefMut(_)) => self.behind(x),
            _ if is_place(e) => self.place(e, Use::Read, false),
            Is::Copy(x) | Is::Ref(x) if is_place(x) => self.place(x, Use::Read, false),
            Is::RefMut(x) if is_place(x) => self.place(x, Use::Change, false),
            Is::Move(x) if is_place(x) => {
                let how = if self.maker.stays(&x.ty) { Use::Read } else { Use::Take };
                self.place(x, how, false);
            }
            Is::Closure { moves, .. } => {
                let Some(fun) = written(e) else { return };

                for mut used in self.maker.used_by(fun) {
                    if *moves && used.borrow.is_none() {
                        let stays = self.maker.stays(used.ty) || is_copy(used.ty, self.maker.program);
                        (used.is_changed, used.is_taken) = (false, !stays);
                        used.changes = if stays { vec![] } else { vec![used.name.into()] };
                    }

                    self.add(used);
                }
            }
            Is::Block(stmts, last) => {
                let own = self.own.len();
                stmts.iter().for_each(|stmt| self.stmt(stmt));
                last.iter().for_each(|last| self.look(last));
                self.own.truncate(own);
            }
            Is::Match(subject, arms) => {
                self.look(subject);

                for arm in arms {
                    if let Some((pat, guard)) = &arm.guard {
                        self.with_names(pat, |finder| finder.look(guard));
                    }

                    self.with_names(&arm.pat, |finder| finder.look(&arm.body));
                }
            }
            _ => e.parts_ref(&mut |x| self.look(x)),
        }
    }

    fn with_names(&mut self, pat: &'p Pat, look: impl FnOnce(&mut Self)) {
        let own = self.own.len();
        self.names_of(pat);
        look(self);
        self.own.truncate(own);
    }
    fn names_of(&mut self, pat: &'p Pat) {
        self.own.extend(pat.names().into_iter().map(|name| name.0.as_str()));
    }

    fn stmt(&mut self, stmt: &'p Stmt) {
        match stmt {
            Stmt::Let { pat, value, else_ } => {
                self.look(value);
                else_.iter().for_each(|other| self.look(other));
                self.names_of(pat);
            }
            Stmt::Assign(place, value) | Stmt::Update(place, _, value, ..) => {
                self.look(value);
                self.place(place, Use::Change, false);
            }
            Stmt::For { pat, iter, body, .. } => {
                match iter {
                    Iter::Range(from, to, _) => {
                        self.look(from);
                        self.look(to);
                    }
                    Iter::Items(x) | Iter::User(x, _) | Iter::Rust(x, _) => self.look(x),
                }

                self.with_names(pat, |finder| finder.look(body));
            }
            Stmt::While(test, body) => {
                self.look(test);
                self.look(body);
            }
            Stmt::Expr(x) => self.look(x),
        }
    }

    /// The variable that a place starts at is used in this way.
    fn place(&mut self, e: &'p Expr, how: Use, is_part: bool) {
        let changes = match how {
            Use::Change | Use::Take if !is_part => way_to(e).into_iter().collect(),
            _ => Vec::new(),
        };

        match &e.kind {
            Is::Local(name) => self.add(Used {
                name,
                ty: &e.ty,
                is_changed: how == Use::Change,
                is_taken: how == Use::Take,
                is_only_parts: is_part,
                takes_end: false,
                is_moved: false,
                changes,
                borrow: None,
            }),
            Is::Field(of, _) => {
                // Nothing can take a field out of a value with an own `drop`.
                let takes_end = if is_part { self.maker.drops(&e.ty) } else { self.maker.runs_code(&e.ty) };
                let is_moved = !is_part && !is_copy(&e.ty, self.maker.program);
                self.place_into(of, how, true);
                self.changes_in(e, changes, takes_end, is_moved);
            }
            Is::Index(of, index) => {
                self.place_into(of, how, false);
                self.look(index);
            }
            // What a borrow leads to can change, and the borrow stays the same.
            Is::Deref(of) if is_place(of) => {
                self.behind(of);
                self.changes_in(e, changes, false, false);
            }
            _ => e.parts_ref(&mut |x| self.look(x)),
        }
    }
    fn place_into(&mut self, of: &'p Expr, how: Use, is_part: bool) {
        match of.ty {
            Ty::Ref(_) | Ty::RefMut(_) if is_place(of) => self.behind(of),
            _ if is_place(of) => self.place(of, how, is_part),
            _ => self.look(of),
        }
    }
    fn changes_in(&mut self, e: &Expr, changes: Vec<String>, takes_end: bool, is_moved: bool) {
        let Some(way) = way_to(e) else { return };
        let name = way.split('.').next();

        if let Some(used) = self.used.iter_mut().find(|used| Some(used.name) == name) {
            used.changes.extend(changes);
        }

        for used in self.used.iter_mut().filter(|used| used.borrow.is_none() && Some(used.name) == name) {
            used.takes_end |= takes_end;
            used.is_moved |= is_moved;
        }
    }

    /// What this borrow leads to is used.
    fn behind(&mut self, of: &'p Expr) {
        match (variable(of), &of.kind) {
            (Some((name, ty)), Is::Field(..) | Is::Deref(_)) => self.add(Used {
                name,
                ty,
                is_changed: false,
                is_taken: false,
                is_only_parts: true,
                takes_end: false,
                is_moved: false,
                changes: Vec::new(),
                borrow: Some(of),
            }),
            _ => self.place(of, Use::Read, false),
        }
    }
}

/// The variable that this starts at, if it goes only through fields.
fn variable(e: &Expr) -> Option<(&str, &Ty)> {
    match &e.kind {
        Is::Local(name) => Some((name, &e.ty)),
        Is::Field(of, _) | Is::Deref(of) | Is::Copy(of) => variable(of),
        _ => None,
    }
}

/// `pair.first`, if it goes only through fields, and through the borrows in them.
pub(super) fn way_to(e: &Expr) -> Option<String> {
    match &e.kind {
        Is::Local(name) => Some(name.clone()),
        Is::Field(of, name) => Some(format!("{}.{name}", way_to(of)?)),
        // The borrow behind a `&mut`, and not that itself.
        Is::Deref(of) if matches!(e.ty, Ty::Ref(_) | Ty::RefMut(_)) => Some(format!("{}.*", way_to(of)?)),
        Is::Deref(of) | Is::Copy(of) => way_to(of),
        _ => None,
    }
}
