//! `orders.lazy.filter .is_active`: the steps of a chain as a value, which run when something
//! asks for the items.

use super::*;
use crate::builtins::steps::gives_steps;

/// The expressions that give a lazy chain, and those whose chain has a place to go.
#[derive(Default)]
pub(super) struct Chains<'a> {
    made: Vec<&'a Expr>,
    taken: HashSet<*const Expr>,
}

impl<'a> Checker<'a> {
    /// `orders.lazy`, and the methods of such a chain: its steps give a chain again.
    pub(super) fn lazy_member(&mut self, t: &Ty, name: &str, span: &Span) -> Option<Ty> {
        let Ty::Con(of, args) = t else { return None };
        let lazy = |item: Ty| Ty::Con(LAZY.into(), vec![item]);

        if of != LAZY {
            let can_start = matches!(of.as_str(), "Vector" | "Map") || self.has_items(t);
            return (name == LAZY && can_start).then(|| lazy(self.elem_type(t, span)));
        }

        if matches!(name, LAZY | "clone") {
            return Some(t.clone());
        }

        if !self.is_iterator_method(name) {
            let help = match name {
                "len" => "`.count` runs the steps, and counts the items",
                _ => "`.collect` runs the steps, and makes a Vector of the items",
            };
            let message = format!("a `{}` has no `{name}`", self.show(t));
            self.error("type-mismatch", span, message).help = Some(help.into());
            return Some(Ty::Error);
        }

        let given = self.member(&Ty::Con("Vector".into(), args.clone()), name, span);
        let is_step = gives_steps(name);
        let made = |t: Ty| match t {
            Ty::Con(n, args) if is_step && n == "Vector" => Ty::Con(LAZY.into(), args),
            t => t,
        };
        Some(match given {
            Ty::Fn(params, ret) => Ty::Fn(params, made(*ret).into()),
            t => made(t),
        })
    }

    pub(super) fn note_chain(&mut self, e: &'a Expr, t: &Ty) {
        if self.is_chain(t) {
            self.chains.made.push(e);
        }
    }

    /// What is around `e` knows what to do with a lazy chain.
    pub(super) fn takes_chain(&mut self, e: &'a Expr) {
        self.chains.taken.insert(e);
    }

    /// The steps have no type that a field, a Vector or a parameter could have. So a chain goes
    /// from its `let` to what uses it.
    pub(super) fn check_chains(&mut self) {
        let Chains { made, taken } = std::mem::take(&mut self.chains);

        for e in made {
            // A chain that nothing uses gets another error.
            let is_ignored = self.ignored.iter().any(|(span, ..)| *span == e.span);

            if is_ignored || taken.contains(&(e as *const _)) || self.errors.iter().any(|other| other.span == e.span) {
                continue;
            }

            let error = self.error("unsupported", &e.span, "a lazy chain can't go here yet");
            error.help = Some("keep it in a `let`, or make a Vector of its items with `.collect`".into());
        }
    }

    pub(super) fn is_chain(&self, t: &Ty) -> bool {
        matches!(self.resolve(t), Ty::Con(n, _) if n == LAZY)
    }

    /// Is there a lazy chain in this type? A program can't write such a type yet.
    pub(super) fn has_chain(&self, t: &Ty) -> bool {
        match self.resolve(t) {
            Ty::Con(n, _) if n == LAZY => true,
            Ty::Con(_, items) | Ty::Tuple(items) => items.iter().any(|t| self.has_chain(t)),
            Ty::Fn(params, result) => params.iter().any(|p| self.has_chain(&p.ty)) || self.has_chain(&result),
            Ty::Var(_) | Ty::Param(_) | Ty::Error => false,
        }
    }
}
