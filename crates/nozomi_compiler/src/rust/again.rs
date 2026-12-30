//! A function whose last step is a call of itself becomes a loop. That call gives the new
//! arguments, and they go into the parameters once everything else in the body is gone:
//!
//! ```text
//! loop {
//!     let next: (u64,) = 'again: { return { … break 'again (n - 1,) … } };
//!     (n,) = next;
//! }
//! ```
//!
//! `rustc` knows that nobody changes what a `&` parameter borrows, but not of a variable: a
//! walk over a tree would read each node again after the call for its first branch. So where
//! such a parameter changes, each round is a closure that has it as a parameter:
//!
//! ```text
//! let next: (&Tree,) = match nz::round((tree,), |(tree,)| End('end: { … return Again((left,)) … })) {
//!     Again(next) => next,
//!     End(result) => return result,
//! };
//! ```

use super::early::Early;
use super::Printer;
use crate::core::*;
use crate::ownership::graph::is_early;
use crate::ownership::last_calls;
use std::fmt::Write;

impl Printer<'_> {
    /// Gives whether there is one.
    pub(super) fn start_loop(&mut self, f: &Function) -> bool {
        let (calls, changed) = last_calls::loops_of(f);
        let is_loop = !calls.is_empty();
        self.last_calls = calls.into_iter().map(std::ptr::from_ref).collect();
        self.changed = changed;

        for (i, (name, t)) in f.params.iter().enumerate() {
            if self.gets_another(t, &f.body, name) || self.program.holds(t) && self.changed.contains(&i) {
                put!(self, "let mut {name} = {name};\n");
            }
        }

        if !is_loop {
            return false;
        }

        let types: String = self.changed_params(f).map(|(_, t)| self.ty(t) + ", ").collect();
        put!(self, "loop {{\nlet next: ({types}) = ");
        self.has_rounds = self.can_have_rounds(f);

        if self.has_rounds {
            let borrows = self.changed_borrows(f);
            put!(self, "match nz::round(({borrows}), #[inline(always)] |({borrows})| nz::Round::End('end: {{ ");
            self.inline = Some("'end".to_string());
        } else {
            put!(self, "'again: {{ return ");
        }

        true
    }

    /// Does this parameter get another borrow? Then it needs a variable: Rust finds out how long the
    /// borrows of one have to last, but not those of a parameter.
    pub(super) fn gets_another(&self, t: &Ty, body: &Expr, name: &str) -> bool {
        self.program.holds(t) && is_changed_in(body, name)
    }

    pub(super) fn end_loop(&mut self, f: &Function, early: Option<&Early>) {
        if self.has_rounds {
            put!(self, " }})) {{ nz::Round::Again(next) => next, nz::Round::End(result) => return result }}");
            self.inline = None;
        } else {
            put!(self, " }}");
        }

        let names: String = self.changed_params(f).map(|(name, _)| format!("{name}, ")).collect();
        put!(self, ";\n({names}) = next;\n");

        if let Some(early) = early {
            self.end_early(early);
        }

        put!(self, "}}");
    }

    /// The new arguments of a call that starts the function again.
    pub(super) fn again(&mut self, xs: &[Expr]) {
        let (start, end) = if self.has_rounds { ("return nz::Round::Again((", "))") } else { ("break 'again (", ")") };
        let is_early = self.changed.first() == Some(&0) && is_early(xs);
        let mut given = self.changed.clone().into_iter().map(|i| &xs[i]);

        if !is_early {
            self.out.push_str(start);
            given.for_each(|x| {
                self.expr(x);
                put!(self, ", ");
            });
            return self.out.push_str(end);
        }

        let place = given.next().expect("the first one");
        let names = self.early(Some(place), given);
        self.out.push_str(start);
        self.expr(place);
        put!(self, ", {names}{end} }}");
    }

    fn changed_params<'f>(&self, f: &'f Function) -> impl Iterator<Item = &'f (String, Ty)> {
        self.changed.clone().into_iter().map(|i| &f.params[i])
    }

    /// `left, right, ` of those that borrow something.
    fn changed_borrows(&self, f: &Function) -> String {
        self.changed_params(f).filter(|(_, t)| self.program.holds(t)).map(|(name, _)| format!("{name}, ")).collect()
    }

    /// A closure can only take the other parameters from around it if none of them moves.
    fn can_have_rounds(&self, f: &Function) -> bool {
        let is_kept = |(name, t): &(String, Ty)| match t {
            Ty::RefMut(_) => !self.program.holds(&f.ret) && is_only_followed(&mut f.body.clone(), name),
            t => is_shared(t),
        };
        let changes_mut = self.changed_params(f).any(|(_, t)| matches!(t, Ty::RefMut(_)));
        !changes_mut && !self.changed_borrows(f).is_empty() && f.params.iter().all(is_kept)
    }
}

/// Does each use of a `&mut` go to what it borrows?
fn is_only_followed(e: &mut Expr, name: &str) -> bool {
    match &mut e.kind {
        Kind::Local(n) => n != name,
        Kind::Deref(x) if matches!(&x.kind, Kind::Local(_)) => true,
        _ => {
            let mut is_all = true;
            e.parts(&mut |x| is_all = is_all && is_only_followed(x, name));
            is_all
        }
    }
}

/// Can it be used twice, because it holds nothing but numbers and `&`?
fn is_shared(t: &Ty) -> bool {
    match t {
        Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Ref(_) => true,
        Ty::Option(t) => is_shared(t),
        Ty::Tuple(ts) => ts.iter().all(is_shared),
        _ => false,
    }
}

/// Does the body change this parameter itself, and not only what it leads to?
fn is_changed_in(e: &Expr, name: &str) -> bool {
    let changes = |place: &Expr| variable_of(place) == Some(name);
    let mut found = match &e.kind {
        Kind::RefMut(place) => changes(place),
        Kind::Block(stmts, _) => {
            stmts.iter().any(|s| matches!(s, Stmt::Assign(place, _) | Stmt::Update(place, ..) if changes(place)))
        }
        _ => false,
    };
    e.parts_ref(&mut |x| found = found || is_changed_in(x, name));
    found
}

/// The variable that has this place in it.
fn variable_of(place: &Expr) -> Option<&str> {
    match &place.kind {
        Kind::Local(name) => Some(name),
        Kind::Field(of, _) | Kind::Index(of, _) => variable_of(of),
        _ => None,
    }
}
