//! Finds the boxes that can be filled again. In
//!
//! ```text
//! match move e with
//!   | .Add a b -> .Add (simplify a) (simplify b)
//! ```
//!
//! the arm takes a value out of its box and puts one of the same type into a new box. So the
//! first box can stay, and nothing has to ask for memory or give it back.
//!
//! Each box goes to one new value at most on every way through the code. A loop, a closure and a
//! future have only the boxes that are emptied inside of them, because they may run more than
//! once, or later.
//!
//! `nozomi why reuse` shows the new values that find a box, but can't have it.

use super::order::sees_drops;
use super::{binds_any, is_boxed};
use crate::ast::Span;
use crate::core::*;
use nozomi_syntax::table::{HashMap, HashSet};

#[derive(Default)]
pub struct Reuse<'a> {
    /// The new values that get a box, and the pattern that emptied it.
    pub refilled: HashMap<*const Expr, *const Pat>,
    pub emptied: HashSet<*const Pat>,
    pub missed: Vec<Missed<'a>>,
}

/// A new value that needs a new box, though there is one that it would fit into.
pub struct Missed<'a> {
    pub value: &'a Expr,
    pub in_loop: bool,
    pub why: Refusal<'a>,
}

/// Why nothing can go into a box.
#[derive(Clone, Copy)]
pub enum Refusal<'a> {
    /// The value that is taken apart is only borrowed.
    Borrowed(&'a Expr),
    /// The pattern takes nothing out of it.
    Untouched,
    /// The pattern leaves out some fields, and somebody can see when those are dropped.
    LeavesFields,
    /// The box would have to last as long as what the new value borrows.
    Borrows,
    /// The new value there gets it.
    Taken(&'a Span),
    /// It was emptied outside of this loop, closure or future.
    Outside,
}

pub fn find<'a>(body: &'a Expr, program: &'a Program) -> Reuse<'a> {
    let mut finder = Finder { program, in_loop: false, boxes: Vec::new(), found: Reuse::default() };
    finder.expr(body);
    finder.found
}

/// A box with the fields of a struct, or of this variant.
#[derive(Clone, Copy)]
struct Opened<'a> {
    by: *const Pat,
    ty: &'a Ty,
    variant: Option<&'a str>,
    refusal: Option<Refusal<'a>>,
}

struct Finder<'a> {
    program: &'a Program,
    in_loop: bool,
    /// Those that the patterns around this code opened.
    boxes: Vec<Opened<'a>>,
    found: Reuse<'a>,
}

impl<'a> Finder<'a> {
    fn expr(&mut self, e: &'a Expr) {
        match &e.kind {
            Kind::If(test, then, other) => {
                self.expr(test);
                let start = self.boxes.clone();
                self.expr(then);
                let after = std::mem::replace(&mut self.boxes, start);
                other.iter().for_each(|x| self.expr(x));
                self.or_after(&after);
            }
            Kind::Match(subject, arms) => {
                self.expr(subject);
                let start = self.boxes.clone();
                let mut after = start.clone();

                for arm in arms {
                    // The guards of several arms can run.
                    arm.guard.iter().for_each(|(_, test)| self.apart(test, self.in_loop));
                    self.boxes.clone_from(&start);
                    self.open(&arm.pat, subject);
                    self.expr(&arm.body);
                    self.boxes.truncate(start.len());
                    self.or_after(&after);
                    after.clone_from(&self.boxes);
                }

                self.boxes = after;
            }
            Kind::Block(stmts, last) => {
                let outside = self.boxes.len();
                stmts.iter().for_each(|s| self.stmt(s));
                last.iter().for_each(|x| self.expr(x));
                self.boxes.truncate(outside);
            }
            Kind::Struct(_) | Kind::Variant(..) => {
                self.fill(e);
                e.parts_ref(&mut |x| self.expr(x));
            }
            Kind::Closure { body, .. } => self.apart(body, true),
            Kind::Await(_) => e.parts_ref(&mut |x| self.apart(x, self.in_loop)),
            _ if matches!(e.ty, Ty::Future(_)) => e.parts_ref(&mut |x| self.apart(x, self.in_loop)),
            _ => e.parts_ref(&mut |x| self.expr(x)),
        }
    }

    fn stmt(&mut self, s: &'a Stmt) {
        match s {
            Stmt::Let { pat, value, else_ } => {
                self.expr(value);

                // It leaves the block.
                if let Some(x) = else_ {
                    let start = self.boxes.clone();
                    self.expr(x);
                    self.boxes = start;
                }

                self.open(pat, value);
            }
            Stmt::Assign(place, value) | Stmt::Update(place, _, value, ..) => {
                self.expr(value);
                self.expr(place);
            }
            Stmt::For { iter, body, .. } => {
                match iter {
                    Iter::Range(a, b, _) => [a, b].into_iter().for_each(|x| self.expr(x)),
                    Iter::Items(x) | Iter::User(x, _) | Iter::Rust(x, _) => self.expr(x),
                }

                self.apart(body, true);
            }
            Stmt::While(test, body) => {
                self.apart(test, true);
                self.apart(body, true);
            }
            Stmt::Expr(x) => self.expr(x),
        }
    }

    /// Code that can't have the boxes from outside.
    fn apart(&mut self, e: &'a Expr, in_loop: bool) {
        let outside = self.boxes.clone();
        let was_in_loop = std::mem::replace(&mut self.in_loop, in_loop);

        for opened in &mut self.boxes {
            opened.refusal.get_or_insert(Refusal::Outside);
        }

        self.expr(e);
        self.boxes = outside;
        self.in_loop = was_in_loop;
    }

    /// Either this code ran, or the one that left the boxes like `other`.
    fn or_after(&mut self, other: &[Opened<'a>]) {
        for (opened, other) in self.boxes.iter_mut().zip(other) {
            opened.refusal = opened.refusal.or(other.refusal);
        }
    }

    /// The boxes that this pattern opens when it takes a value apart.
    fn open(&mut self, p: &'a Pat, value: &'a Expr) {
        let is_borrow = matches!(value.ty, Ty::Ref(_) | Ty::RefMut(_));
        self.open_in(p, value, is_borrow.then_some(Refusal::Borrowed(value)));
    }
    fn open_in(&mut self, p: &'a Pat, value: &'a Expr, refusal: Option<Refusal<'a>>) {
        match p {
            Pat::Deref(_, p) => self.open_in(p, value, Some(Refusal::Borrowed(value))),
            Pat::Tuple(_, ps) => ps.iter().for_each(|p| self.open_in(p, value, refusal)),
            Pat::Struct(ty, fields) => {
                let all = self.program.fields(ty);

                if all.iter().any(|f| f.boxed) {
                    let leaves_some = || fields.len() < all.len() && sees_drops(self.program);
                    let refusal = refusal.or_else(|| leaves_some().then_some(Refusal::LeavesFields));
                    self.add(p, ty, None, refusal);
                }

                fields.iter().for_each(|(_, p)| self.open_in(p, value, refusal));
            }
            Pat::Variant(ty, variant, ps) => {
                let is_untouched = !ps.iter().any(binds_any);
                let refusal = if is_untouched { Some(Refusal::Untouched) } else { refusal };

                if is_boxed(&variant.fields) {
                    self.add(p, ty, Some(&variant.name), refusal);
                }

                ps.iter().for_each(|p| self.open_in(p, value, refusal));
            }
            _ => {}
        }
    }
    fn add(&mut self, by: &'a Pat, ty: &'a Ty, variant: Option<&'a str>, refusal: Option<Refusal<'a>>) {
        let refusal = if self.program.holds(ty) { Some(Refusal::Borrows) } else { refusal };
        self.boxes.push(Opened { by, ty, variant, refusal });
    }

    /// A new value takes the last box that it can have.
    fn fill(&mut self, e: &'a Expr) {
        let variant = if let Kind::Variant(name, _) = &e.kind { Some(name.as_str()) } else { None };
        let fitting = || self.boxes.iter().enumerate().rev().filter(|(_, b)| *b.ty == e.ty && b.variant == variant);
        let Some((_, last)) = fitting().next() else { return };

        if let Some((at, opened)) = fitting().find(|(_, b)| b.refusal.is_none()) {
            self.found.refilled.insert(e, opened.by);
            self.found.emptied.insert(opened.by);
            self.boxes[at].refusal = Some(Refusal::Taken(&e.span));
        } else if let Some(why) = last.refusal {
            self.found.missed.push(Missed { value: e, in_loop: self.in_loop, why });
        }
    }
}
