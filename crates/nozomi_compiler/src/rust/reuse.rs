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

use super::order::sees_drops;
use super::{binds_any, is_boxed};
use crate::core::*;
use nozomi_syntax::table::{HashMap, HashSet};

#[derive(Default)]
pub struct Reuse {
    /// The new values that get a box, and the pattern that emptied it.
    pub refilled: HashMap<*const Expr, *const Pat>,
    pub emptied: HashSet<*const Pat>,
}

pub fn find(body: &Expr, program: &Program) -> Reuse {
    let mut finder = Finder { program, empty: Vec::new(), found: Reuse::default() };
    finder.expr(body);
    finder.found
}

/// An empty box for the fields of a struct, or of this variant.
#[derive(Clone, Copy, PartialEq)]
struct Empty<'a> {
    from: *const Pat,
    ty: &'a Ty,
    variant: Option<&'a str>,
}

struct Finder<'a> {
    program: &'a Program,
    /// The boxes that the code has here.
    empty: Vec<Empty<'a>>,
    found: Reuse,
}

impl<'a> Finder<'a> {
    fn expr(&mut self, e: &'a Expr) {
        match &e.kind {
            Kind::If(test, then, other) => {
                self.expr(test);
                let start = self.empty.clone();
                self.expr(then);
                let left = std::mem::replace(&mut self.empty, start);
                other.iter().for_each(|x| self.expr(x));
                self.empty.retain(|b| left.contains(b));
            }
            Kind::Match(subject, arms) => {
                self.expr(subject);
                let start = self.empty.clone();
                let mut left = start.clone();

                for arm in arms {
                    // The guards of several arms can run.
                    arm.guard.iter().for_each(|(_, test)| self.alone(test));
                    self.empty.clone_from(&start);
                    self.open(&arm.pat, &subject.ty);
                    self.expr(&arm.body);
                    left.retain(|b| self.empty.contains(b));
                }

                self.empty = left;
            }
            Kind::Block(stmts, last) => {
                let start = self.empty.clone();
                stmts.iter().for_each(|s| self.stmt(s));
                last.iter().for_each(|x| self.expr(x));
                self.empty.retain(|b| start.contains(b));
            }
            Kind::Closure { body, .. } => self.alone(body),
            Kind::Keeping(..) | Kind::Scope(..) | Kind::Await(_) => e.parts_ref(&mut |x| self.alone(x)),
            Kind::InRust { .. } | Kind::Rust(..) | Kind::Std(..) => e.parts_ref(&mut |x| self.alone(x)),
            Kind::Struct(_) | Kind::Variant(..) => {
                self.fill(e);
                e.parts_ref(&mut |x| self.expr(x));
            }
            _ if matches!(e.ty, Ty::Future(_)) => e.parts_ref(&mut |x| self.alone(x)),
            _ => e.parts_ref(&mut |x| self.expr(x)),
        }
    }

    fn stmt(&mut self, s: &'a Stmt) {
        match s {
            Stmt::Let { pat, value, else_ } => {
                self.expr(value);
                // It leaves the block.
                else_.iter().for_each(|x| self.alone(x));
                self.open(pat, &value.ty);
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

                self.alone(body);
            }
            Stmt::While(test, body) => {
                self.alone(test);
                self.alone(body);
            }
            Stmt::Expr(x) => self.expr(x),
        }
    }

    /// With none of the boxes from outside.
    fn alone(&mut self, e: &'a Expr) {
        let outside = std::mem::take(&mut self.empty);
        self.expr(e);
        self.empty = outside;
    }

    /// The boxes that this pattern empties when it takes a value apart.
    fn open(&mut self, p: &'a Pat, of: &Ty) {
        if !matches!(of, Ty::Ref(_) | Ty::RefMut(_)) {
            self.open_own(p);
        }
    }
    fn open_own(&mut self, p: &'a Pat) {
        match p {
            Pat::Tuple(_, ps) => ps.iter().for_each(|p| self.open_own(p)),
            Pat::Struct(ty, fields) => {
                let all = self.program.fields(ty);
                // The other fields end where the value does, and somebody may see when.
                let is_whole = || fields.len() == all.len() || !sees_drops(self.program);

                if all.iter().any(|f| f.boxed) && is_whole() {
                    self.add(p, ty, None);
                }

                fields.iter().for_each(|(_, p)| self.open_own(p));
            }
            Pat::Variant(ty, variant, ps) if ps.iter().any(binds_any) => {
                if is_boxed(&variant.fields) {
                    self.add(p, ty, Some(&variant.name));
                }

                ps.iter().for_each(|p| self.open_own(p));
            }
            _ => {}
        }
    }
    fn add(&mut self, from: &'a Pat, ty: &'a Ty, variant: Option<&'a str>) {
        // The box would have to last as long as what the new value borrows.
        if !self.program.holds(ty) {
            self.empty.push(Empty { from, ty, variant });
        }
    }

    fn fill(&mut self, e: &Expr) {
        let variant = if let Kind::Variant(name, _) = &e.kind { Some(name.as_str()) } else { None };
        let fits = |b: &Empty| *b.ty == e.ty && b.variant == variant;

        if let Some(at) = self.empty.iter().rposition(fits) {
            let Empty { from, .. } = self.empty.remove(at);
            self.found.refilled.insert(e, from);
            self.found.emptied.insert(from);
        }
    }
}
